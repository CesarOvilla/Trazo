//! Geometría de los tiradores de transformar y de recortar.
use super::view::P2;
use trazo_core::IRect;
use trazo_tools::Affine;

/// Esquinas en orden horario desde arriba a la izquierda, en coordenadas del lienzo.
pub type Quad = [P2; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Inside,
    Corner(usize),
    /// Lado entre la esquina `i` y la siguiente.
    Edge(usize),
    Rotate,
}

pub fn rect_quad(r: IRect) -> Quad {
    let (a, b, c, d) = (r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32);
    [(a, b), (c, b), (c, d), (a, d)]
}
pub fn sub(a: P2, b: P2) -> P2 {
    (a.0 - b.0, a.1 - b.1)
}
pub fn add(a: P2, b: P2) -> P2 {
    (a.0 + b.0, a.1 + b.1)
}
pub fn mid(a: P2, b: P2) -> P2 {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}
pub fn dist(a: P2, b: P2) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn dot(a: P2, b: P2) -> f32 {
    a.0 * b.0 + a.1 * b.1
}
fn cross(a: P2, b: P2) -> f32 {
    a.0 * b.1 - a.1 * b.0
}
pub fn center(q: &Quad) -> P2 {
    mid(mid(q[0], q[1]), mid(q[2], q[3]))
}
pub fn inside(q: &Quad, p: P2) -> bool {
    let s: Vec<f32> = (0..4).map(|i| cross(sub(q[(i + 1) % 4], q[i]), sub(p, q[i]))).collect();
    s.iter().all(|v| *v >= 0.0) || s.iter().all(|v| *v <= 0.0)
}
fn convex(q: &Quad) -> bool {
    let s: Vec<f32> =
        (0..4).map(|i| cross(sub(q[(i + 1) % 4], q[i]), sub(q[(i + 2) % 4], q[(i + 1) % 4]))).collect();
    s.iter().all(|v| *v > 1.0) || s.iter().all(|v| *v < -1.0)
}
pub fn is_parallelogram(q: &Quad) -> bool {
    dist(add(q[0], q[2]), add(q[1], q[3])) < 0.02
}

/// Matriz que lleva `r` a un paralelogramo, en coordenadas del lienzo.
pub fn affine_from(r: IRect, q: &Quad) -> Affine {
    let (w, h) = (r.width().max(1) as f32, r.height().max(1) as f32);
    let (u, v) = (sub(q[1], q[0]), sub(q[3], q[0]));
    let (a, b, c, d) = (u.0 / w, u.1 / w, v.0 / h, v.1 / h);
    let (x, y) = (r.x0 as f32, r.y0 as f32);
    [a, b, c, d, q[0].0 - a * x - c * y, q[0].1 - b * x - d * y]
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DragOptions {
    pub perspective: bool,
    pub proportional: bool,
    /// Giro de 15 en 15 grados.
    pub snap: bool,
}

/// Nueva posición de las esquinas al arrastrar `h` de `from` a `to`.
pub fn drag(q: &Quad, h: Handle, from: P2, to: P2, o: DragOptions) -> Quad {
    let d = sub(to, from);
    match h {
        Handle::Inside => q.map(|p| add(p, d)),
        Handle::Rotate => {
            let c = center(q);
            let (a, b) = (sub(from, c), sub(to, c));
            let mut t = b.1.atan2(b.0) - a.1.atan2(a.0);
            if o.snap {
                let step = 15f32.to_radians();
                t = (t / step).round() * step;
            }
            rotate(q, t)
        }
        Handle::Corner(i) | Handle::Edge(i) if o.perspective => {
            let mut n = *q;
            n[i] = add(n[i], d);
            if matches!(h, Handle::Edge(_)) {
                n[(i + 1) % 4] = add(n[(i + 1) % 4], d);
            }
            if convex(&n) { n } else { *q }
        }
        Handle::Corner(i) | Handle::Edge(i) => {
            let anchor = q[(i + 2) % 4];
            let (u, v) = (sub(q[1], q[0]), sub(q[3], q[0]));
            let det = cross(u, v);
            if det.abs() < 1e-6 {
                return *q;
            }
            // Coordenadas de un punto en la base de los lados.
            let solve = |p: P2| (cross(p, v) / det, cross(u, p) / det);
            let was = sub(q[i], anchor);
            let now = add(was, d);
            let ((a0, b0), (a1, b1)) = (solve(was), solve(now));
            let ratio = |x: f32, y: f32| if y.abs() < 1e-6 { 1.0 } else { x / y };
            let (mut sx, mut sy) = (ratio(a1, a0), ratio(b1, b0));
            match h {
                Handle::Edge(e) if e % 2 == 0 => sx = 1.0,
                Handle::Edge(_) => sy = 1.0,
                _ if o.proportional => {
                    let k = dot(now, was) / dot(was, was).max(1e-6);
                    (sx, sy) = (k, k);
                }
                _ => {}
            }
            // Nunca menos de un píxel: después no habría cómo volver a agrandar.
            let least = |s: f32, len: f32| {
                let m = 1.0 / len.max(1.0);
                if s.abs() < m { m.copysign(s) } else { s }
            };
            sx = least(sx, u.0.hypot(u.1));
            sy = least(sy, v.0.hypot(v.1));
            q.map(|p| {
                let (a, b) = solve(sub(p, anchor));
                add(anchor, (u.0 * a * sx + v.0 * b * sy, u.1 * a * sx + v.1 * b * sy))
            })
        }
    }
}

pub fn rotate(q: &Quad, t: f32) -> Quad {
    let c = center(q);
    let (s, k) = t.sin_cos();
    q.map(|p| {
        let r = sub(p, c);
        add(c, (r.0 * k - r.1 * s, r.0 * s + r.1 * k))
    })
}

pub fn flip(q: &Quad, horizontal: bool) -> Quad {
    if horizontal { [q[1], q[0], q[3], q[2]] } else { [q[3], q[2], q[1], q[0]] }
}

/// Cambia un rectángulo de recorte; siempre queda derecho y con al menos un píxel.
pub fn drag_rect(r: IRect, h: Handle, d: (i32, i32)) -> IRect {
    let mut n = r;
    let (left, top, right, bottom) = match h {
        Handle::Inside | Handle::Rotate => {
            return IRect::new(r.x0 + d.0, r.y0 + d.1, r.x1 + d.0, r.y1 + d.1);
        }
        Handle::Corner(0) => (true, true, false, false),
        Handle::Corner(1) => (false, true, true, false),
        Handle::Corner(2) => (false, false, true, true),
        Handle::Corner(_) => (true, false, false, true),
        Handle::Edge(0) => (false, true, false, false),
        Handle::Edge(1) => (false, false, true, false),
        Handle::Edge(2) => (false, false, false, true),
        Handle::Edge(_) => (true, false, false, false),
    };
    let max = super::MAX_SIDE;
    if left {
        n.x0 = (r.x0 + d.0).clamp(r.x1 - max, r.x1 - 1);
    }
    if right {
        n.x1 = (r.x1 + d.0).clamp(r.x0 + 1, r.x0 + max);
    }
    if top {
        n.y0 = (r.y0 + d.1).clamp(r.y1 - max, r.y1 - 1);
    }
    if bottom {
        n.y1 = (r.y1 + d.1).clamp(r.y0 + 1, r.y0 + max);
    }
    n
}
