//! De la curva a estampas: separación, dinámica, azar, afinado y simetría.
use crate::paper::{Rng, clamp01, paper, smooth, SIDE};
use crate::path::PathPt;
use crate::{BrushMode, BrushPreset, Guide, Tip};
use trazo_core::{IRect, Raster};

/// Copia simétrica: parte ortogonal `m` (por filas) alrededor de `c`.
#[derive(Clone, Copy)]
pub struct Copy2 {
    m: [f32; 4],
    c: (f32, f32),
}

impl Copy2 {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let (dx, dy) = (x - self.c.0, y - self.c.1);
        (self.c.0 + self.m[0] * dx + self.m[1] * dy, self.c.1 + self.m[2] * dx + self.m[3] * dy)
    }
}

pub fn copies(guide: Guide) -> Vec<Copy2> {
    // Sin este ajuste, cos(90°) ≈ -4e-8 y la simetría exacta se pierde en el redondeo.
    let snap = |v: f32| if (v - v.round()).abs() < 1e-6 { v.round() } else { v };
    let id = Copy2 { m: [1.0, 0.0, 0.0, 1.0], c: (0.0, 0.0) };
    match guide {
        Guide::Mirror { cx, cy, angle } => {
            let (s, c) = (2.0 * angle.to_radians()).sin_cos();
            let (s, c) = (snap(s), snap(c));
            vec![id, Copy2 { m: [c, s, s, -c], c: (cx, cy) }]
        }
        Guide::Kaleidoscope { cx, cy, n, mirror } => {
            let n = n.clamp(1, 64);
            let mut v = vec![];
            for k in 0..n {
                let (s, c) = (k as f32 * std::f32::consts::TAU / n as f32).sin_cos();
                let (s, c) = (snap(s), snap(c));
                v.push(Copy2 { m: [c, -s, s, c], c: (cx, cy) });
                if mirror {
                    // Reflejo en el eje vertical y luego el giro.
                    v.push(Copy2 { m: [-c, -s, -s, c], c: (cx, cy) });
                }
            }
            v
        }
        _ => vec![id],
    }
}

/// Una estampa lista para rasterizar.
#[derive(Clone, Copy)]
pub struct Dab {
    pub cx: f32,
    pub cy: f32,
    /// Lienzo → ejes de la punta, en píxeles.
    m: [f32; 4],
    rx: f32,
    ry: f32,
    /// 1 / ancho del borde y cuánto se curva su perfil.
    inv_w: f32,
    curve: f32,
    pub kind: Tip,
    /// Tope de cobertura (presión) y aporte de cada estampa.
    pub cap: f32,
    pub flow: f32,
    pub pressure: f32,
    pub rgb: [f32; 3],
    /// Todas las copias simétricas de un mismo instante comparten `step`.
    pub step: u32,
    pub copy: u16,
    /// 0: las copias simétricas de este instante coinciden; 1: ya son trazos distintos.
    pub apart: f32,
    pub rect: IRect,
}

/// Afinado en función de la distancia al principio y al final.
#[derive(Clone, Copy, Default)]
pub struct Taper {
    pub lin: f32,
    pub lout: f32,
    /// Longitud total cuando ya se conoce.
    pub total: Option<f64>,
    pub strength: f32,
}

impl Taper {
    /// Longitudes en píxeles para este pincel.
    pub fn new(b: &BrushPreset) -> Self {
        let len = |t: f32| if t > 0.0 { t.min(1.0) * (16.0 + 5.0 * b.size).min(320.0) } else { 0.0 };
        Self { lin: len(b.taper_in), lout: len(b.taper_out), total: None, strength: 1.0 }
    }
    pub fn lag(&self) -> f32 {
        self.lin + self.lout
    }
    /// Versión final, con el largo conocido: los trazos cortos reparten el afinado y los
    /// toques lo pierden, para que un punto sea un punto.
    pub fn closed(mut self, total: f64, size: f32) -> Self {
        let k = (total as f32 / self.lag().max(1e-3)).min(1.0);
        self.lin *= k;
        self.lout *= k;
        self.total = Some(total);
        self.strength = clamp01((total as f32 - 0.3 * size) / size.max(1.0));
        self
    }
    fn at(&self, s: f64) -> f32 {
        let ease = |d: f32, l: f32| {
            if l <= 0.0 {
                return 1.0;
            }
            let t = clamp01(d / l);
            0.06 + 0.94 * (1.0 - (1.0 - t) * (1.0 - t))
        };
        let mut f = ease(s as f32, self.lin);
        if let Some(t) = self.total {
            f *= ease((t - s) as f32, self.lout);
        }
        1.0 + (f - 1.0) * self.strength
    }
}

/// Lo que no cambia durante el trazo.
pub struct Ctx<'a> {
    pub brush: &'a BrushPreset,
    pub copies: &'a [Copy2],
    pub base: &'a Raster,
    pub color: [f32; 3],
    pub taper: Taper,
}

/// Recorre la curva dejando estampas. Es determinista y se puede clonar: dos caminantes
/// con el mismo estado y los mismos puntos dan exactamente las mismas estampas.
#[derive(Clone)]
pub struct Walker {
    last: Option<PathPt>,
    next: f64,
    gap: f64,
    pub step: u32,
    rng: Rng,
    dir: Option<(f32, f32)>,
    /// Color recogido del lienzo, premultiplicado.
    load: [f32; 4],
}

fn stampy(b: &BrushPreset) -> bool {
    b.scatter > 0.0 || b.spacing > 0.3 || matches!(b.tip, Tip::Spray | Tip::Star | Tip::Heart | Tip::Leaf)
}

impl Walker {
    pub fn new(seed: u64) -> Self {
        Self { last: None, next: 0.0, gap: 1.0, step: 0, rng: Rng(seed), dir: None, load: [0.0; 4] }
    }
    /// ¿Puede estampar ya el primer punto? Si no, espera a saber la dirección y a que la
    /// presión inicial, siempre casi cero, haya subido.
    fn eager(b: &BrushPreset) -> bool {
        !b.follow_direction && b.flow >= 0.9 && !stampy(b)
    }
    pub fn walk(&mut self, c: &Ctx, pt: PathPt, out: &mut Vec<Dab>) {
        let Some(last) = self.last else {
            self.last = Some(pt);
            if Self::eager(c.brush) {
                self.gap = self.place(c, pt, 1.0, out);
                self.next = self.gap;
            }
            return;
        };
        let len = pt.s - last.s;
        if len <= 1e-9 {
            if pt.p > last.p {
                self.last = Some(PathPt { p: pt.p, ..last });
                if pt.s == 0.0 && self.step > 0 {
                    self.gap = self.place(c, pt, 1.0, out);
                    self.next = self.gap;
                }
            }
            return;
        }
        let l = len as f32;
        let (dx, dy) = ((pt.x - last.x) / l, (pt.y - last.y) / l);
        let (px, py) = self.dir.unwrap_or((dx, dy));
        let k = 1.0 - (-l / (0.2 * c.brush.size + 1.0)).exp();
        let (nx, ny) = (px + (dx - px) * k, py + (dy - py) * k);
        let n = nx.hypot(ny);
        self.dir = Some(if n > 1e-3 { (nx / n, ny / n) } else { (dx, dy) });
        while self.next <= pt.s {
            let t = ((self.next - last.s) / len).max(0.0) as f32;
            let q = PathPt {
                x: last.x + (pt.x - last.x) * t,
                y: last.y + (pt.y - last.y) * t,
                p: last.p + (pt.p - last.p) * t,
                s: self.next,
            };
            self.gap = self.place(c, q, 1.0, out);
            self.next += self.gap;
        }
        self.last = Some(pt);
    }
    /// Última estampa, justo donde se levantó la pluma.
    pub fn end(&mut self, c: &Ctx, out: &mut Vec<Dab>) {
        let Some(last) = self.last else { return };
        if self.step == 0 {
            self.place(c, last, 1.0, out);
        } else if !stampy(c.brush) {
            let rest = last.s - (self.next - self.gap);
            if rest > 0.02 {
                self.place(c, last, (rest / self.gap).min(1.0) as f32, out);
            }
        }
    }

    /// Deja una estampa (con sus copias) y devuelve la distancia hasta la siguiente.
    fn place(&mut self, c: &Ctx, q: PathPt, part: f32, out: &mut Vec<Dab>) -> f64 {
        let b = c.brush;
        // Siempre los mismos números por estampa, se usen o no.
        let (r_size, r_ang, r_sa, r_sr) = (self.rng.unit(), self.rng.signed(), self.rng.unit(), self.rng.unit());
        let burst = self.rng.next();
        let tf = c.taper.at(q.s);
        let full = b.size.clamp(0.3, 4000.0);
        let mut d = full * tf * (1.0 - b.size_jitter.clamp(0.0, 1.0) * r_size);
        if b.pressure_size {
            d *= b.min_size + (1.0 - b.min_size) * q.p;
        }
        let mut cap = if b.pressure_opacity { b.min_opacity + (1.0 - b.min_opacity) * q.p } else { 1.0 };
        // Por debajo de un píxel no se adelgaza: se aclara.
        if d < 1.0 {
            cap *= d.max(0.0);
            d = 1.0;
        }
        let r = d * 0.5;
        let nominal = (b.spacing.max(0.01) * d).max(0.01);
        let mut gap = nominal.max(0.35);
        if matches!(b.tip, Tip::Round | Tip::Flat) && !stampy(b) {
            // Más separadas, el borde se ve festoneado; manda la curva más cerrada.
            let minor = r * b.roundness.clamp(0.05, 1.0);
            let w = ((1.0 - b.hardness) * minor).max(1.0);
            let bend = if b.tip == Tip::Flat { corner(r, minor) } else { minor * minor / r };
            gap = gap.min((2.0 * (0.2 * bend * w).sqrt()).max(0.5)).max(0.35);
        }
        // La densidad no debe cambiar porque la separación real no sea la pedida.
        let flow = b.flow.clamp(0.0, 1.0);
        let flow = if flow >= 0.999 { 1.0 } else { 1.0 - (1.0 - flow).powf(gap * part / nominal) };

        let step = self.step;
        self.step += 1;
        let rgb = self.pick_up(c, &q, r);
        let (dx, dy) = self.dir.unwrap_or((1.0, 0.0));
        let mut ang = b.angle.to_radians() + r_ang * b.angle_jitter * std::f32::consts::PI;
        if b.follow_direction {
            ang += dy.atan2(dx);
        }
        let (sx, sy) = {
            let (s, co) = (r_sa * std::f32::consts::TAU).sin_cos();
            let m = r_sr.sqrt() * b.scatter * full * 1.5;
            (co * m, s * m)
        };
        let proto = Dab {
            cx: q.x + sx, cy: q.y + sy, m: [0.0; 4], rx: r, ry: r, inv_w: 1.0, curve: 0.0, kind: b.tip, cap, flow,
            pressure: q.p, rgb, step, copy: 0, apart: 0.0, rect: IRect::EMPTY,
        };
        if b.tip == Tip::Spray && !matches!(b.mode, BrushMode::Smudge | BrushMode::Blur) {
            let mut rng = Rng(burst);
            let n = (3.0 + d * 0.10).min(48.0) as i32;
            for _ in 0..n {
                let (s, co) = (rng.unit() * std::f32::consts::TAU).sin_cos();
                let rho = r * rng.unit().powf(0.65);
                let u = rng.unit();
                let sr = (d * (0.006 + 0.035 * u * u * u)).max(0.55);
                let dot = Dab { cx: proto.cx + co * rho, cy: proto.cy + s * rho, rx: sr, ry: sr, kind: Tip::Round, ..proto };
                Self::emit(c, dot, 0.0, b.hardness, out);
            }
        } else {
            let mut p = proto;
            if matches!(b.tip, Tip::Round | Tip::Flat | Tip::Chalk | Tip::Bristle | Tip::Leaf) {
                p.ry = (r * b.roundness.clamp(0.05, 1.0)).max(0.5);
            }
            Self::emit(c, p, ang, b.hardness, out);
        }
        gap as f64
    }

    fn emit(c: &Ctx, mut d: Dab, ang: f32, hardness: f32, out: &mut Vec<Dab>) {
        let w = ((1.0 - hardness.clamp(0.0, 1.0)) * d.rx.min(d.ry)).max(1.0);
        d.inv_w = 1.0 / w;
        d.curve = clamp01((w - 1.0) / 2.0);
        if d.kind == Tip::Star && c.brush.roundness < 0.5 {
            d.ry = 0.0; // marca del destello de cuatro puntas
        }
        let (s, co) = ang.sin_cos();
        let (x, y) = (d.cx, d.cy);
        // Media diagonal de la punta girada más el píxel de antialias.
        let ext = match d.kind {
            Tip::Flat => d.rx.hypot(d.ry),
            _ => d.rx,
        } + 1.5;
        // Por simetría basta medir desde la primera copia.
        let home = c.copies[0].at(x, y);
        let near = c.copies[1..].iter().map(|k| k.at(x, y)).map(|p| (p.0 - home.0).hypot(p.1 - home.1));
        d.apart = clamp01(near.fold(f32::MAX, f32::min) / d.rx.max(1.0)) * d.curve;
        for (i, k) in c.copies.iter().enumerate() {
            (d.cx, d.cy) = k.at(x, y);
            // L · Oᵀ, con O la simetría.
            let o = k.m;
            d.m = [co * o[0] + s * o[1], co * o[2] + s * o[3], -s * o[0] + co * o[1], -s * o[2] + co * o[3]];
            d.copy = i as u16;
            d.rect = IRect::new(
                (d.cx - ext).floor() as i32,
                (d.cy - ext).floor() as i32,
                (d.cx + ext).ceil() as i32,
                (d.cy + ext).ceil() as i32,
            );
            out.push(d);
        }
    }

    /// Mezcla húmeda: la punta recoge el color que había antes del trazo y lo va soltando.
    fn pick_up(&mut self, c: &Ctx, q: &PathPt, r: f32) -> [f32; 3] {
        let wet = c.brush.wet_mix.clamp(0.0, 1.0);
        if wet <= 0.0 || c.brush.mode != BrushMode::Paint {
            return c.color;
        }
        let mut sum = [0f32; 4];
        const RING: [(f32, f32); 9] = [
            (0.0, 0.0), (0.35, 0.0), (-0.35, 0.0), (0.0, 0.35), (0.0, -0.35),
            (0.5, 0.5), (-0.5, 0.5), (0.5, -0.5), (-0.5, -0.5),
        ];
        for (ox, oy) in RING {
            let p = c.base.get((q.x + ox * r).floor() as i32, (q.y + oy * r).floor() as i32);
            for i in 0..4 {
                sum[i] += p[i] as f32 / (255.0 * RING.len() as f32);
            }
        }
        let k = if self.step <= 1 { 1.0 } else { 1.0 - (-(self.gap as f32) / (0.8 * r + 1.0)).exp() };
        for (l, s) in self.load.iter_mut().zip(sum) {
            *l += (s - *l) * k;
        }
        let a = self.load[3];
        if a < 1e-3 {
            return c.color;
        }
        let k = wet * a;
        [0, 1, 2].map(|i| clamp01(c.color[i] * (1.0 - k) + self.load[i] / a * k))
    }
}

/// Bandas de las cerdas: relieve de una dimensión que dura todo el trazo.
pub const BRISTLES: usize = 256;
pub fn bristles(seed: u64, size: f32) -> Vec<f32> {
    let mut rng = Rng(seed ^ 0xB215);
    let n = (size / 2.2).clamp(5.0, 42.0) as usize;
    let knots: Vec<f32> = (0..n + 2).map(|_| rng.unit()).collect();
    (0..BRISTLES)
        .map(|i| {
            let t = i as f32 / BRISTLES as f32 * n as f32;
            let k = t as usize;
            knots[k] + (knots[k + 1] - knots[k]) * smooth(t - k as f32)
        })
        .collect()
}

impl Dab {
    /// Combina (por máximo) la máscara 0..=1 de la fila `y` desde `x0` sobre `out`.
    pub fn mask_row(&self, y: i32, x0: i32, out: &mut [f32], bristles: &[f32]) {
        let dy = y as f32 + 0.5 - self.cy;
        let dx0 = x0 as f32 + 0.5 - self.cx;
        let (inv_w, curve) = (self.inv_w, self.curve);
        let edge = move |sd: f32| {
            let t = clamp01((0.5 - sd) * inv_w);
            t + (smooth(t) - t) * curve
        };
        let r = self.rx;
        if self.kind == Tip::Round && self.rx == self.ry {
            let dy2 = dy * dy;
            for (i, o) in out.iter_mut().enumerate() {
                let dx = dx0 + i as f32;
                *o = o.max(edge((dx * dx + dy2).sqrt() - r));
            }
            return;
        }
        let [a, b, c, d] = self.m;
        let (ry, kind) = (self.ry, self.kind);
        let ellipse = move |u: f32, v: f32| {
            let (eu, ev) = (u / r, v / ry);
            let k0 = (eu * eu + ev * ev).sqrt();
            let k1 = ((eu / r) * (eu / r) + (ev / ry) * (ev / ry)).sqrt();
            if k1 < 1e-6 { -r.min(ry) } else { k0 * (k0 - 1.0) / k1 }
        };
        let row = &paper().rough[(y as usize & (SIDE - 1)) * SIDE..][..SIDE];
        for (i, o) in out.iter_mut().enumerate() {
            let dx = dx0 + i as f32;
            let (u, v) = (a * dx + b * dy, c * dx + d * dy);
            let m = match kind {
                Tip::Round | Tip::Spray => edge(ellipse(u, v)),
                Tip::Flat => {
                    let k = corner(r, ry);
                    let (x, y) = (u.abs() - r + k, v.abs() - ry + k);
                    edge(x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - k)
                }
                // El borde roto va anclado al lienzo: si girase con cada estampa, la suma
                // de todas lo volvería liso otra vez.
                Tip::Chalk => {
                    let n = row[(x0 + i as i32) as usize & (SIDE - 1)];
                    edge(ellipse(u, v) + n * (0.45 * r.min(ry)).min(14.0))
                }
                Tip::Bristle => {
                    let e = edge(ellipse(u, v));
                    if e <= 0.0 {
                        continue;
                    }
                    let t = clamp01(v / ry * 0.5 + 0.5) * (BRISTLES - 1) as f32;
                    let h = bristles[t as usize];
                    let n = row[(x0 + i as i32) as usize & (SIDE - 1)];
                    e * clamp01((h + 0.35 * n - 0.42 + 0.42 * self.pressure) * 2.4)
                }
                Tip::Star if ry == 0.0 => edge(glint(u, v, r)).max(0.75 * glow(u, v, r)),
                Tip::Star => edge(star5(u, v, r)),
                Tip::Heart => edge(heart(u / r, v / r) * r),
                Tip::Leaf => {
                    let rib = clamp01(v.abs() - (0.035 * r * (1.0 - u / r)).max(0.2) + 0.5);
                    edge(leaf(u, v, r, ry)) * (0.45 + 0.55 * if u < 0.75 * r { rib } else { 1.0 })
                }
            };
            *o = o.max(m);
        }
    }
}

/// Radio de las esquinas de la punta plana.
fn corner(rx: f32, ry: f32) -> f32 {
    0.45 * rx.min(ry)
}
fn glow(u: f32, v: f32, r: f32) -> f32 {
    let t = clamp01(1.0 - u.hypot(v) / (0.42 * r));
    t * t
}
/// Destello de cuatro puntas (astroide).
fn glint(u: f32, v: f32, r: f32) -> f32 {
    let (u, v) = (u.abs().max(0.3), v.abs().max(0.3));
    let f = (u / r).sqrt() + (v / r).sqrt() - 1.0;
    let g = (0.25 / (u * r) + 0.25 / (v * r)).sqrt();
    (f / g).max(u.max(v) - r)
}
/// Estrella de cinco puntas redondeadas, apuntando hacia arriba (y crece hacia abajo).
fn star5(u: f32, v: f32, r: f32) -> f32 {
    use std::f32::consts::PI;
    let round = 0.07 * r;
    let r = r - round;
    let an = PI / 5.0;
    let bn = u.atan2(-v).rem_euclid(2.0 * an) - an;
    let l = u.hypot(v);
    // En el sector, la punta queda en ±an y el valle en 0.
    let (x, y) = (l * bn.abs().cos(), l * bn.abs().sin());
    let (tx, ty) = (r * an.cos(), r * an.sin());
    let inner = 0.48 * r;
    let (ex, ey) = (tx - inner, ty);
    let (wx, wy) = (x - inner, y);
    let h = clamp01((wx * ex + wy * ey) / (ex * ex + ey * ey));
    let d = (wx - ex * h).hypot(wy - ey * h);
    let side = ex * wy - ey * wx;
    (if side > 0.0 { -d } else { d }) - round
}
/// Corazón de radio ~1 centrado (y hacia abajo).
fn heart(u: f32, v: f32) -> f32 {
    const K: f32 = 1.62;
    let (x, y) = (u.abs() / K * 2.0 * 0.62, (0.86 - v) / K * 2.0 * 0.62 * 0.92 - 0.12);
    let d = if x + y > 1.0 {
        (x - 0.25).hypot(y - 0.75) - 0.125f32.sqrt()
    } else {
        let m = 0.5 * (x + y).max(0.0);
        let a = x * x + (y - 1.0) * (y - 1.0);
        let b = (x - m) * (x - m) + (y - m) * (y - m);
        a.min(b).sqrt() * (x - y).signum()
    };
    d * K / 1.24
}
/// Hoja: intersección de dos círculos, con las puntas en ±r sobre el eje u.
fn leaf(u: f32, v: f32, r: f32, ry: f32) -> f32 {
    let h = ry.min(0.95 * r);
    let big = (r * r + h * h) / (2.0 * h);
    let k = big - h;
    u.hypot(v.abs() + k) - big
}
