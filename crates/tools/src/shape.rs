use crate::paint::{Out, paint};
use crate::path::{self, P};
use serde::{Deserialize, Serialize};
use trazo_core::{Document, IRect, mul, premul};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    Line,
    Rect,
    Ellipse,
    Polygon { sides: u8 },
    Star { points: u8 },
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeStyle {
    pub color: [u8; 3],
    pub opacity: f32,
    /// Grosor de línea; `None` rellena la figura.
    pub stroke: Option<f32>,
}

/// Estira los puntos para que toquen los cuatro lados de la caja.
fn fit(pts: &mut [P], lo: P, hi: P) {
    let (mut a, mut b) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for p in pts.iter() {
        a = (a.0.min(p.0), a.1.min(p.1));
        b = (b.0.max(p.0), b.1.max(p.1));
    }
    for p in pts {
        p.0 = lo.0 + (p.0 - a.0) / (b.0 - a.0) * (hi.0 - lo.0);
        p.1 = lo.1 + (p.1 - a.1) / (b.1 - a.1) * (hi.1 - lo.1);
    }
}

/// Figura inscrita entre dos esquinas (línea: de `a` a `b`). El grosor va centrado en
/// el borde; una línea sin grosor mide 1 px.
pub fn draw_shape(doc: &mut Document, s: Shape, a: (f32, f32), b: (f32, f32), st: &ShapeStyle) -> IRect {
    if ![a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite()) {
        return IRect::EMPTY;
    }
    let (lo, hi) = ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
    let ring = |n: usize, inner: Option<f32>| {
        let total = if inner.is_some() { n * 2 } else { n };
        let mut pts: Vec<P> = (0..total)
            .map(|i| {
                let r = if i % 2 == 1 { inner.unwrap_or(1.0) } else { 1.0 };
                let (s, c) = (i as f32 / total as f32 * std::f32::consts::TAU).sin_cos();
                (s * r, -c * r)
            })
            .collect();
        fit(&mut pts, lo, hi);
        pts
    };
    let pts = match s {
        Shape::Line => vec![a, b],
        Shape::Rect => vec![lo, (hi.0, lo.1), hi, (lo.0, hi.1)],
        Shape::Ellipse => {
            path::ellipse(((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0), (hi.0 - lo.0) / 2.0, (hi.1 - lo.1) / 2.0)
        }
        Shape::Polygon { sides } => ring(sides.max(3) as usize, None),
        Shape::Star { points } => ring(points.max(3) as usize, Some(0.45)),
    };
    let edges = match (s, st.stroke) {
        (Shape::Line, w) => path::stroke(&pts, false, w.unwrap_or(1.0).max(0.1)),
        (_, Some(w)) => path::stroke(&pts, true, w.max(0.1)),
        (_, None) => path::closed(&pts),
    };
    let c = path::fill(&edges, doc.bounds());
    let op = crate::byte(st.opacity);
    paint(doc, c.r, |x, y, _| Out::Over(premul(st.color, mul(c.get(x, y), op))))
}

/// Valor pseudoaleatorio fijo por píxel, en [0, 1).
pub(crate) fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / 4_294_967_296.0 * 0.999_999
}

/// Degradado lineal o radial de `a` a `b`; colores RGBA sin premultiplicar.
/// Si los dos puntos coinciden no pinta nada.
pub fn draw_gradient(doc: &mut Document, a: (f32, f32), b: (f32, f32), from: [u8; 4], to: [u8; 4], radial: bool) -> IRect {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if !len2.is_finite() || len2 < 1e-6 {
        return IRect::EMPTY;
    }
    // Interpolar premultiplicado evita tonos oscuros hacia un extremo transparente.
    let pre = |c: [u8; 4]| {
        let k = c[3] as f32 / 255.0;
        [c[0] as f32 * k, c[1] as f32 * k, c[2] as f32 * k, c[3] as f32]
    };
    let (from, to) = (pre(from), pre(to));
    let len = len2.sqrt();
    let area = doc.selection.as_ref().map_or(doc.bounds(), |m| m.bounds());
    paint(doc, area, |x, y, _| {
        let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
        let t = if radial { px.hypot(py) / len } else { (px * dx + py * dy) / len2 }.clamp(0.0, 1.0);
        // Ruido menor a un nivel para que no se vean bandas.
        let n = hash(x, y);
        Out::Over(std::array::from_fn(|i| {
            let v = from[i] + (to[i] - from[i]) * t;
            let near = v.round();
            (if (v - near).abs() < 0.002 { near } else { (v + n).floor() }).clamp(0.0, 255.0) as u8
        }))
    })
}
