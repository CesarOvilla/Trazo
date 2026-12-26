use crate::paint::{Out, paint};
use crate::shape::hash;
use crate::{blur, dist, to_px};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use trazo_core::{Blend, Document, IRect, Px, blend_px, mul, premul, unpremul};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Filter {
    /// Todos en -1..=1.
    BrightnessContrast { brightness: f32, contrast: f32 },
    /// Tono en grados -180..=180; el resto -1..=1.
    HueSatLight { hue: f32, saturation: f32, lightness: f32 },
    /// Negro, blanco (0..=1) y gamma (0.1..=5).
    Levels { black: f32, white: f32, gamma: f32 },
    ColorBalance { r: f32, g: f32, b: f32 },
    Grayscale,
    Invert,
    Posterize { levels: u8 },
    /// Pasa dibujo escaneado a línea: el brillo se vuelve transparencia.
    LineArt { black: f32, white: f32 },
    GaussianBlur { radius: f32 },
    MotionBlur { angle: f32, distance: f32 },
    Sharpen { amount: f32 },
    Pixelate { size: u32 },
    Glow { radius: f32, amount: f32 },
    /// Contorno alrededor de lo pintado.
    Outline { color: [u8; 3], width: f32 },
    DropShadow { dx: f32, dy: f32, blur: f32, opacity: f32 },
    Noise { amount: f32 },
    /// Trama de puntos para manga.
    Halftone { size: f32, angle: f32 },
}

impl Filter {
    /// Uno de cada tipo con valores iniciales razonables, en el orden del menú.
    pub fn defaults() -> Vec<Self> {
        vec![
            Self::BrightnessContrast { brightness: 0.1, contrast: 0.1 },
            Self::HueSatLight { hue: 0.0, saturation: 0.2, lightness: 0.0 },
            Self::Levels { black: 0.05, white: 0.95, gamma: 1.0 },
            Self::ColorBalance { r: 0.1, g: 0.0, b: -0.1 },
            Self::Grayscale,
            Self::Invert,
            Self::Posterize { levels: 4 },
            Self::LineArt { black: 0.2, white: 0.8 },
            Self::GaussianBlur { radius: 8.0 },
            Self::MotionBlur { angle: 0.0, distance: 30.0 },
            Self::Sharpen { amount: 0.5 },
            Self::Pixelate { size: 12 },
            Self::Glow { radius: 20.0, amount: 0.7 },
            Self::Outline { color: [255; 3], width: 6.0 },
            Self::DropShadow { dx: 8.0, dy: 8.0, blur: 12.0, opacity: 0.5 },
            Self::Noise { amount: 0.15 },
            Self::Halftone { size: 10.0, angle: 45.0 },
        ]
    }
    pub fn label(&self) -> &'static str {
        match self {
            Self::BrightnessContrast { .. } => "Brillo y contraste",
            Self::HueSatLight { .. } => "Tono y saturación",
            Self::Levels { .. } => "Niveles de luz y sombra",
            Self::ColorBalance { .. } => "Balance de color",
            Self::Grayscale => "Blanco y negro",
            Self::Invert => "Invertir colores",
            Self::Posterize { .. } => "Reducir colores",
            Self::LineArt { .. } => "Sacar líneas de un escaneo",
            Self::GaussianBlur { .. } => "Desenfocar",
            Self::MotionBlur { .. } => "Desenfoque de movimiento",
            Self::Sharpen { .. } => "Enfocar",
            Self::Pixelate { .. } => "Pixelar",
            Self::Glow { .. } => "Resplandor",
            Self::Outline { .. } => "Contorno",
            Self::DropShadow { .. } => "Sombra",
            Self::Noise { .. } => "Grano",
            Self::Halftone { .. } => "Trama de manga",
        }
    }
}

/// Limita un parámetro; lo que no sea un número queda en el mínimo.
fn lim(v: f32, lo: f32, hi: f32) -> f32 {
    if v.is_nan() { lo } else { v.clamp(lo, hi) }
}

fn luma(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn rgb_to_hsl(c: [f32; 3]) -> [f32; 3] {
    let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d <= 0.0 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = if max == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if max == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    };
    [h * 60.0, s.min(1.0), l]
}
fn hsl_to_rgb([h, s, l]: [f32; 3]) -> [f32; 3] {
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n: f32| {
        let k = (n + h / 30.0).rem_euclid(12.0);
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

/// Zona con tiles pintados.
fn painted(doc: &Document) -> IRect {
    let r = &doc.active_layer().raster;
    r.tiles_in(r.bounds())
        .into_iter()
        .filter(|&(x, y)| r.tile(x, y).is_some())
        .fold(IRect::EMPTY, |a, (x, y)| a.union(r.tile_rect(x, y)))
}

/// Entrada de un filtro que mira a los vecinos.
struct Input {
    /// Zona que puede cambiar.
    area: IRect,
    /// Zona leída: `area` más lo que alcanza el filtro, sin salir del lienzo.
    r: IRect,
    w: usize,
    h: usize,
    px: Vec<Px>,
}
impl Input {
    fn new(doc: &Document, reach: i32) -> Option<Self> {
        let mut area = painted(doc);
        if area.is_empty() || !doc.can_paint() {
            return None;
        }
        area = area.expand(reach).intersect(doc.bounds());
        if let Some(m) = &doc.selection {
            area = area.intersect(m.bounds());
        }
        let r = area.expand(reach).intersect(doc.bounds());
        let px = doc.active_layer().raster.read_region(r);
        (!area.is_empty()).then(|| Self { area, r, w: r.width() as usize, h: r.height() as usize, px })
    }
    fn i(&self, x: i32, y: i32) -> usize {
        (y - self.r.y0) as usize * self.w + (x - self.r.x0) as usize
    }
    fn float(&self) -> Vec<[f32; 4]> {
        self.px.par_iter().map(|p| p.map(|v| v as f32)).collect()
    }
    fn alpha(&self, dx: i32, dy: i32) -> Vec<[f32; 1]> {
        let (w, h) = (self.w as i32, self.h as i32);
        (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = ((i % w - dx).clamp(0, w - 1), (i / w - dy).clamp(0, h - 1));
                [self.px[(y * w + x) as usize][3] as f32]
            })
            .collect()
    }
}

/// Cambia cada color (0..=1, sin premultiplicar) sin tocar el alfa.
fn per_color(doc: &mut Document, f: impl Fn(i32, i32, [f32; 3]) -> [f32; 3] + Sync) -> IRect {
    paint(doc, painted(doc), |x, y, old| {
        if old[3] == 0 {
            return Out::Keep;
        }
        let c = f(x, y, unpremul(old).map(|v| v as f32 / 255.0));
        Out::Set(premul(c.map(crate::byte), old[3]))
    })
}
/// Igual cuando cada canal se calcula por separado.
fn per_channel(doc: &mut Document, f: impl Fn(usize, f32) -> f32) -> IRect {
    let lut: [[u8; 256]; 3] =
        std::array::from_fn(|c| std::array::from_fn(|v| crate::byte(f(c, v as f32 / 255.0))));
    paint(doc, painted(doc), |_, _, old| {
        if old[3] == 0 {
            return Out::Keep;
        }
        let c = unpremul(old);
        Out::Set(premul(std::array::from_fn(|i| lut[i][c[i] as usize]), old[3]))
    })
}

/// `under` detrás de `top`.
fn behind(top: Px, under: Px) -> Out {
    Out::Set(blend_px(Blend::Normal, under, top))
}

/// El radio de los desenfoques es hasta donde se nota: dos desviaciones típicas.
fn sigma(radius: f32) -> f32 {
    lim(radius, 0.0, 1000.0) / 2.0
}

pub fn apply_filter(doc: &mut Document, f: &Filter) -> IRect {
    match *f {
        Filter::BrightnessContrast { brightness, contrast } => {
            let k = ((lim(contrast, -1.0, 0.98) + 1.0) * std::f32::consts::FRAC_PI_4).tan();
            let b = lim(brightness, -1.0, 1.0) * 0.7;
            per_channel(doc, |_, v| (v - 0.5) * k + 0.5 + b)
        }
        Filter::HueSatLight { hue, saturation, lightness } => {
            let (sat, light) = (lim(saturation, -1.0, 1.0), lim(lightness, -1.0, 1.0));
            let hue = lim(hue, -360.0, 360.0);
            let ks = if sat > 0.0 { 1.0 / (1.0 - sat * 0.95) } else { 1.0 + sat };
            per_color(doc, |_, _, c| {
                let [h, s, l] = rgb_to_hsl(c);
                let c = hsl_to_rgb([h + hue, (s * ks).min(1.0), l]);
                c.map(|v| if light > 0.0 { v + (1.0 - v) * light } else { v * (1.0 + light) })
            })
        }
        Filter::Levels { black, white, gamma } => {
            let black = lim(black, 0.0, 1.0);
            let span = (lim(white, 0.0, 1.0) - black).max(1.0 / 255.0);
            let g = 1.0 / lim(gamma, 0.1, 5.0);
            per_channel(doc, |_, v| ((v - black) / span).clamp(0.0, 1.0).powf(g))
        }
        Filter::ColorBalance { r, g, b } => {
            let k = [r, g, b].map(|v| lim(v, -1.0, 1.0) * 0.5);
            // Los medios tonos cambian más que los extremos.
            per_channel(doc, |c, v| v + k[c] * (0.5 + 2.0 * v * (1.0 - v)))
        }
        Filter::Grayscale => per_color(doc, |_, _, c| [luma(c); 3]),
        Filter::Invert => per_channel(doc, |_, v| 1.0 - v),
        Filter::Posterize { levels } => {
            let n = levels.max(2) as f32;
            per_channel(doc, |_, v| (v * n).floor().min(n - 1.0) / (n - 1.0))
        }
        Filter::LineArt { black, white } => {
            let black = lim(black, 0.0, 1.0);
            let span = (lim(white, 0.0, 1.0) - black).max(1.0 / 255.0);
            paint(doc, painted(doc), |_, _, p| {
                let a = 255.0 - p[3] as f32;
                let l = luma([0, 1, 2].map(|i| (p[i] as f32 + a) / 255.0));
                Out::Set([0, 0, 0, crate::byte(1.0 - (l - black) / span)])
            })
        }
        Filter::GaussianBlur { radius } => {
            let s = sigma(radius);
            let Some(i) = Input::new(doc, blur::reach(s)) else { return IRect::EMPTY };
            if s < 0.05 {
                return IRect::EMPTY;
            }
            let b = blur::gaussian(i.float(), i.w, i.h, s);
            paint(doc, i.area, |x, y, _| Out::Set(to_px(b[i.i(x, y)])))
        }
        Filter::MotionBlur { angle, distance } => {
            let d = lim(distance, 0.0, 2000.0);
            let Some(i) = Input::new(doc, (d / 2.0).ceil() as i32 + 2) else { return IRect::EMPTY };
            if d <= 1.0 {
                return IRect::EMPTY;
            }
            let b = blur::motion(i.float(), i.w, i.h, lim(angle, -3600.0, 3600.0), d);
            paint(doc, i.area, |x, y, _| Out::Set(to_px(b[i.i(x, y)])))
        }
        Filter::Sharpen { amount } => {
            let k = lim(amount, 0.0, 5.0) * 2.0;
            let Some(i) = Input::new(doc, blur::reach(1.0)) else { return IRect::EMPTY };
            let b = blur::gaussian(i.float(), i.w, i.h, 1.0);
            paint(doc, i.area, |x, y, old| {
                let m = b[i.i(x, y)];
                if old[3] == 0 || m[3] <= 0.0 {
                    return Out::Keep;
                }
                let c = unpremul(old);
                let c = std::array::from_fn(|j| {
                    let v = c[j] as f32 / 255.0;
                    crate::byte(v + k * (v - m[j] / m[3]))
                });
                Out::Set(premul(c, old[3]))
            })
        }
        Filter::Pixelate { size } => pixelate(doc, size.clamp(1, 4096) as i32),
        Filter::Glow { radius, amount } => {
            let s = sigma(radius);
            let k = lim(amount, 0.0, 4.0) / 255.0;
            let Some(i) = Input::new(doc, blur::reach(s)) else { return IRect::EMPTY };
            if k == 0.0 {
                return IRect::EMPTY;
            }
            let b = blur::gaussian(i.float(), i.w, i.h, s);
            paint(doc, i.area, |x, y, old| {
                let g = b[i.i(x, y)].map(|v| (v * k).clamp(0.0, 1.0));
                Out::Set(to_px(std::array::from_fn(|c| {
                    let v = old[c] as f32;
                    v + g[c] * (255.0 - v)
                })))
            })
        }
        Filter::Outline { color, width } => outline(doc, color, lim(width, 0.0, 500.0)),
        Filter::DropShadow { dx, dy, blur, opacity } => {
            let (dx, dy) = (lim(dx, -4000.0, 4000.0).round() as i32, lim(dy, -4000.0, 4000.0).round() as i32);
            let (s, op) = (sigma(blur), lim(opacity, 0.0, 1.0));
            let Some(i) = Input::new(doc, blur::reach(s) + dx.abs().max(dy.abs())) else { return IRect::EMPTY };
            let b = blur::gaussian(i.alpha(dx, dy), i.w, i.h, s);
            paint(doc, i.area, |x, y, old| behind(old, [0, 0, 0, (b[i.i(x, y)][0] * op + 0.5) as u8]))
        }
        Filter::Noise { amount } => {
            let k = lim(amount, 0.0, 1.0);
            per_color(doc, |x, y, c| {
                let n = (hash(x, y) - 0.5) * k;
                c.map(|v| v + n)
            })
        }
        Filter::Halftone { size, angle } => halftone(doc, lim(size, 2.0, 500.0), lim(angle, -3600.0, 3600.0)),
    }
}

fn pixelate(doc: &mut Document, n: i32) -> IRect {
    let p = painted(doc);
    if n < 2 || p.is_empty() {
        return IRect::EMPTY;
    }
    // La rejilla sale siempre del origen: aplicarlo dos veces da lo mismo.
    let (bx, by) = (p.x0 / n, p.y0 / n);
    let (cols, rows) = ((p.x1 - 1) / n - bx + 1, (p.y1 - 1) / n - by + 1);
    let layer = &doc.active_layer().raster;
    let block = |i: i32| {
        let (x, y) = ((bx + i % cols) * n, (by + i / cols) * n);
        IRect::new(x, y, x + n, y + n).intersect(doc.bounds())
    };
    let avg: Vec<Px> = (0..cols * rows)
        .into_par_iter()
        .map(|i| {
            let r = block(i);
            let mut s = [0u64; 4];
            for y in r.y0..r.y1 {
                for x in r.x0..r.x1 {
                    let p = layer.get(x, y);
                    for c in 0..4 {
                        s[c] += p[c] as u64;
                    }
                }
            }
            let k = r.width() as u64 * r.height() as u64;
            s.map(|v| ((v + k / 2) / k) as u8)
        })
        .collect();
    let area = block(0).union(block(cols * rows - 1));
    paint(doc, area, |x, y, _| Out::Set(avg[((y / n - by) * cols + x / n - bx) as usize]))
}

fn outline(doc: &mut Document, color: [u8; 3], width: f32) -> IRect {
    /// Por debajo de este alfa no se considera pintado: el contorno sigue lo que se ve.
    const SEEN: u8 = 40;
    let Some(i) = Input::new(doc, width.ceil() as i32 + 2) else { return IRect::EMPTY };
    if width <= 0.0 {
        return IRect::EMPTY;
    }
    let a: Vec<u8> = i.px.par_iter().map(|p| if p[3] >= SEEN { p[3] } else { 0 }).collect();
    let g = dist::grow(i.w, i.h, &a, width);
    let empty = dist::nearest(i.w, i.h, |j| a[j] == 0);
    paint(doc, i.area, |x, y, old| {
        let j = i.i(x, y);
        // Solo entra bajo el borde: así no tiñe el interior de una pintura traslúcida.
        let d = if a[j] == 0 { 0.0 } else { dist::dist2(i.w, j, empty[j]).sqrt() };
        behind(old, premul(color, mul(g[j], crate::byte(2.5 - d))))
    })
}

fn halftone(doc: &mut Document, size: f32, angle: f32) -> IRect {
    use std::f32::consts::TAU;
    let spot = |u: f32, v: f32| (2.0 + (u * TAU).cos() + (v * TAU).cos()) / 4.0;
    // Umbral que cubre cada fracción de área, medido sobre un punto de la trama.
    let mut all: Vec<f32> = (0..128 * 128).map(|i| spot((i % 128) as f32 / 128.0, (i / 128) as f32 / 128.0)).collect();
    all.sort_unstable_by(|a, b| b.total_cmp(a));
    let cut: Vec<f32> = (0..256).map(|t| all[(t * (all.len() - 1)) / 255]).collect();
    let (s, c) = angle.to_radians().sin_cos();
    paint(doc, painted(doc), |x, y, p| {
        // Oscuridad por opacidad: un aerógrafo negro también se vuelve puntos.
        let tone = p[3] as f32 / 255.0 - luma([0, 1, 2].map(|i| p[i] as f32 / 255.0));
        let t = crate::byte(tone);
        let a = match t {
            0..=2 => 0.0,
            253..=255 => 1.0,
            _ => {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let (u, v) = ((px * c + py * s) / size, (py * c - px * s) / size);
                let slope = (u * TAU).sin().hypot((v * TAU).sin()) * TAU / 4.0 / size;
                (spot(u, v) - cut[t as usize]) / slope.max(0.3 / size) + 0.5
            }
        };
        Out::Set([0, 0, 0, crate::byte(a)])
    })
}
