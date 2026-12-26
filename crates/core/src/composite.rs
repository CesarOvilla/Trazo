use crate::{Document, IRect, Px, TILE, mul};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Add,
    Darken,
    Lighten,
    SoftLight,
    HardLight,
    ColorDodge,
    ColorBurn,
    Difference,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl Blend {
    pub const ALL: [Self; 16] = [
        Self::Normal, Self::Multiply, Self::Screen, Self::Overlay, Self::Add, Self::Darken, Self::Lighten,
        Self::SoftLight, Self::HardLight, Self::ColorDodge, Self::ColorBurn, Self::Difference, Self::Hue,
        Self::Saturation, Self::Color, Self::Luminosity,
    ];
    /// Nombre para la interfaz.
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Multiply => "Multiplicar",
            Self::Screen => "Trama",
            Self::Overlay => "Superponer",
            Self::Add => "Sumar (brillo)",
            Self::Darken => "Oscurecer",
            Self::Lighten => "Aclarar",
            Self::SoftLight => "Luz suave",
            Self::HardLight => "Luz fuerte",
            Self::ColorDodge => "Sobreexponer color",
            Self::ColorBurn => "Subexponer color",
            Self::Difference => "Diferencia",
            Self::Hue => "Tono",
            Self::Saturation => "Saturación",
            Self::Color => "Color",
            Self::Luminosity => "Luminosidad",
        }
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    let mut c = c.map(|v| v + d);
    let l = lum(c);
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    if n < 0.0 {
        c = c.map(|v| l + (v - l) * l / (l - n));
    }
    if x > 1.0 {
        c = c.map(|v| l + (v - l) * (1.0 - l) / (x - l));
    }
    c
}
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let n = c[0].min(c[1]).min(c[2]);
    let d = sat(c);
    if d <= 0.0 { [0.0; 3] } else { c.map(|v| (v - n) * s / d) }
}

/// Función de mezcla sobre colores sin premultiplicar: `b` fondo, `s` frente.
fn mix(mode: Blend, b: [f32; 3], s: [f32; 3]) -> [f32; 3] {
    let each = |f: fn(f32, f32) -> f32| [f(b[0], s[0]), f(b[1], s[1]), f(b[2], s[2])];
    fn hard(b: f32, s: f32) -> f32 {
        if s <= 0.5 { 2.0 * b * s } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - s) }
    }
    match mode {
        Blend::Normal => s,
        Blend::Multiply => each(|b, s| b * s),
        Blend::Screen => each(|b, s| b + s - b * s),
        Blend::Overlay => each(|b, s| hard(s, b)),
        Blend::Add => each(|b, s| (b + s).min(1.0)),
        Blend::Darken => each(f32::min),
        Blend::Lighten => each(f32::max),
        Blend::HardLight => each(hard),
        Blend::SoftLight => each(|b, s| {
            if s <= 0.5 {
                b - (1.0 - 2.0 * s) * b * (1.0 - b)
            } else {
                let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
                b + (2.0 * s - 1.0) * (d - b)
            }
        }),
        Blend::ColorDodge => {
            each(|b, s| if b <= 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (b / (1.0 - s)).min(1.0) })
        }
        Blend::ColorBurn => {
            each(|b, s| if b >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b) / s).min(1.0) })
        }
        Blend::Difference => each(|b, s| (b - s).abs()),
        Blend::Hue => set_lum(set_sat(s, sat(b)), lum(b)),
        Blend::Saturation => set_lum(set_sat(b, sat(s)), lum(b)),
        Blend::Color => set_lum(s, lum(b)),
        Blend::Luminosity => set_lum(b, lum(s)),
    }
}

/// Mezcla `s` sobre `b`, los dos premultiplicados.
#[inline]
pub fn blend_px(mode: Blend, b: Px, s: Px) -> Px {
    if s[3] == 0 {
        return b;
    }
    if mode == Blend::Normal || b[3] == 0 {
        let k = 255 - s[3];
        let f = |i: usize| s[i].saturating_add(mul(b[i], k));
        return [f(0), f(1), f(2), f(3)];
    }
    let (ab, a_s) = (b[3] as f32 / 255.0, s[3] as f32 / 255.0);
    let un = |p: Px| [0, 1, 2].map(|i| (p[i] as f32 / p[3] as f32).min(1.0));
    let m = mix(mode, un(b), un(s));
    let mut out = [0u8; 4];
    for i in 0..3 {
        let (cb, cs) = (b[i] as f32 / 255.0, s[i] as f32 / 255.0);
        let v = cs * (1.0 - ab) + cb * (1.0 - a_s) + ab * a_s * m[i].clamp(0.0, 1.0);
        out[i] = (v * 255.0 + 0.5) as u8;
    }
    out[3] = ((ab + a_s - ab * a_s) * 255.0 + 0.5) as u8;
    for i in 0..3 {
        out[i] = out[i].min(out[3]);
    }
    out
}

/// Un píxel de capa sobre `dst` con opacidad y, si recorta, el alfa de su base.
#[inline]
pub(crate) fn layer_px(dst: Px, src: Px, opacity: f32, mode: Blend, clip: Option<u8>) -> Px {
    let mut k = (opacity.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    if let Some(c) = clip {
        k = mul(k, c);
    }
    blend_px(mode, dst, if k == 255 { src } else { src.map(|v| mul(v, k)) })
}

/// Compone el dibujo en un tile: `TILE*TILE` píxeles premultiplicados. No incluye la
/// imagen para calcar. Fuera del lienzo queda transparente.
pub fn composite_tile(doc: &Document, tx: i32, ty: i32) -> Vec<Px> {
    compose(doc, tx, ty, false)
}

fn compose(doc: &Document, tx: i32, ty: i32, trace: bool) -> Vec<Px> {
    let mut out = vec![[0u8; 4]; (TILE * TILE) as usize];
    if let Some(c) = doc.background {
        let r = doc.layers[0].raster.tile_rect(tx, ty);
        for y in r.y0..r.y1 {
            let s = (y % TILE * TILE) as usize;
            out[s..s + r.width() as usize].fill([c[0], c[1], c[2], 255]);
        }
    }
    let mut base: Option<usize> = None;
    for (i, l) in doc.layers.iter().enumerate() {
        // Una capa con recorte sin nada debajo se comporta como normal.
        let clip_to = if l.clip && !l.trace { base } else { None };
        // La imagen para calcar no cambia contra qué recortan las demás.
        if !l.clip && !l.trace {
            base = Some(i);
        }
        if !l.visible || l.opacity <= 0.0 || (l.trace && !trace) {
            continue;
        }
        let Some(t) = l.raster.tile(tx, ty) else { continue };
        match clip_to {
            None => {
                for (d, s) in out.iter_mut().zip(t.pixels()) {
                    if s[3] != 0 {
                        *d = layer_px(*d, *s, l.opacity, l.blend, None);
                    }
                }
            }
            Some(b) => {
                let bl = &doc.layers[b];
                let Some(bt) = bl.raster.tile(tx, ty).filter(|_| bl.visible) else { continue };
                for ((d, s), c) in out.iter_mut().zip(t.pixels()).zip(bt.pixels()) {
                    if s[3] != 0 && c[3] != 0 {
                        *d = layer_px(*d, *s, l.opacity * bl.opacity, l.blend, Some(c[3]));
                    }
                }
            }
        }
    }
    out
}

/// Lo que se ve en pantalla, con la imagen para calcar: compone en paralelo los tiles
/// que toca `r`.
pub fn composite_region(doc: &Document, r: IRect) -> Vec<((i32, i32), Vec<Px>)> {
    let t = doc.layers[0].raster.tiles_in(r);
    t.into_par_iter().map(|(x, y)| ((x, y), compose(doc, x, y, true))).collect()
}

/// El dibujo completo por filas, premultiplicado, sin la imagen para calcar.
pub fn flatten(doc: &Document) -> Vec<Px> {
    let mut r = crate::Raster::new(doc.width(), doc.height());
    let tiles: Vec<_> = r.tiles_in(r.bounds()).into_par_iter().map(|(x, y)| ((x, y), composite_tile(doc, x, y))).collect();
    for ((tx, ty), px) in tiles {
        r.tile_mut(tx, ty).pixels_mut().copy_from_slice(&px);
    }
    r.read_region(r.bounds())
}
