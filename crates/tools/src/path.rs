//! Relleno antialias de contornos con la regla no-cero.
use rayon::prelude::*;
use trazo_core::IRect;

pub(crate) type P = (f32, f32);
pub(crate) type Edge = (P, P);

/// Cobertura de una zona del lienzo.
pub(crate) struct Cover {
    pub r: IRect,
    pub data: Vec<u8>,
}
impl Cover {
    pub fn get(&self, x: i32, y: i32) -> u8 {
        if self.r.contains(x, y) {
            self.data[((y - self.r.y0) * self.r.width() + x - self.r.x0) as usize]
        } else {
            0
        }
    }
}

/// Líneas por píxel; en horizontal la cobertura es exacta.
const SUB: i32 = 16;

pub(crate) fn fill(edges: &[Edge], clip: IRect) -> Cover {
    let ok = |p: P| p.0.is_finite() && p.1.is_finite();
    let edges: Vec<Edge> = edges.iter().copied().filter(|e| ok(e.0) && ok(e.1)).collect();
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for p in edges.iter().flat_map(|e| [e.0, e.1]) {
        lo = (lo.0.min(p.0), lo.1.min(p.1));
        hi = (hi.0.max(p.0), hi.1.max(p.1));
    }
    let r = if edges.is_empty() {
        IRect::EMPTY
    } else {
        IRect::new(lo.0.floor() as i32, lo.1.floor() as i32, hi.0.ceil() as i32, hi.1.ceil() as i32).intersect(clip)
    };
    let (w, h) = (r.width() as usize, r.height() as usize);
    let mut data = vec![0u8; w * h];
    if data.is_empty() {
        return Cover { r: IRect::EMPTY, data: vec![] };
    }
    let mut by_row: Vec<Vec<u32>> = vec![vec![]; h];
    for (i, (a, b)) in edges.iter().enumerate() {
        if a.1 == b.1 {
            continue;
        }
        let y0 = (a.1.min(b.1).floor() as i32).max(r.y0);
        let y1 = (a.1.max(b.1).ceil() as i32).min(r.y1);
        for y in y0..y1 {
            by_row[(y - r.y0) as usize].push(i as u32);
        }
    }
    data.par_chunks_mut(w).zip(by_row).enumerate().for_each_init(
        || (vec![0f32; w + 1], vec![0f32; w + 2], Vec::<(f32, i32)>::new()),
        |(part, delta, xs), (row, (out, list))| {
            if list.is_empty() {
                return;
            }
            part.fill(0.0);
            delta.fill(0.0);
            for s in 0..SUB {
                let y = (r.y0 + row as i32) as f32 + (s as f32 + 0.5) / SUB as f32;
                xs.clear();
                for &i in &list {
                    let (a, b) = edges[i as usize];
                    if (a.1 <= y) != (b.1 <= y) {
                        let x = a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0);
                        xs.push(((x - r.x0 as f32).clamp(0.0, w as f32), if b.1 > a.1 { 1 } else { -1 }));
                    }
                }
                xs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let (mut wind, mut start) = (0, 0.0);
                for &(x, d) in xs.iter() {
                    if wind == 0 {
                        start = x;
                    }
                    wind += d;
                    if wind == 0 && x > start {
                        let (i, j) = (start as usize, x as usize);
                        if i == j {
                            part[i] += x - start;
                        } else {
                            part[i] += (i + 1) as f32 - start;
                            part[j] += x - j as f32;
                            delta[i + 1] += 1.0;
                            delta[j] -= 1.0;
                        }
                    }
                }
            }
            let mut run = 0.0;
            for (x, o) in out.iter_mut().enumerate() {
                run += delta[x];
                *o = ((run + part[x]) / SUB as f32 * 255.0 + 0.5) as u8;
            }
        },
    );
    Cover { r, data }
}

pub(crate) fn closed(pts: &[P]) -> Vec<Edge> {
    (0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).collect()
}

pub(crate) fn ellipse(c: P, rx: f32, ry: f32) -> Vec<P> {
    // Error de cuerda menor a 0.03 px.
    let r = rx.abs().max(ry.abs()).max(0.5);
    let n = ((std::f32::consts::PI / (0.03 / r).sqrt()).ceil() as usize).clamp(12, 2000);
    (0..n)
        .map(|i| {
            let (s, k) = (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
            (c.0 + rx * k, c.1 + ry * s)
        })
        .collect()
}

/// Agrega un polígono siempre con el mismo sentido, para que los trozos de un trazo
/// se unan en lugar de cancelarse.
fn push_oriented(out: &mut Vec<Edge>, pts: &[P]) {
    let e = closed(pts);
    let area: f32 = e.iter().map(|(a, b)| (a.0 - pts[0].0) * (b.1 - pts[0].1) - (b.0 - pts[0].0) * (a.1 - pts[0].1)).sum();
    if area >= 0.0 { out.extend(e) } else { out.extend(e.into_iter().map(|(a, b)| (b, a))) }
}

/// Contorno del trazo de una línea. Cerrada: esquinas en punta; abierta: puntas redondas.
pub(crate) fn stroke(pts: &[P], close: bool, width: f32) -> Vec<Edge> {
    let hw = width / 2.0;
    let mut out = vec![];
    let n = pts.len();
    let normal = |a: P, b: P| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy);
        (l > 1e-6).then(|| (-dy / l * hw, dx / l * hw))
    };
    let segs: Vec<(P, P, P)> = (0..if close { n } else { n.saturating_sub(1) })
        .filter_map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            normal(a, b).map(|m| (a, b, m))
        })
        .collect();
    for &(a, b, m) in &segs {
        push_oriented(&mut out, &[(a.0 + m.0, a.1 + m.1), (b.0 + m.0, b.1 + m.1), (b.0 - m.0, b.1 - m.1), (a.0 - m.0, a.1 - m.1)]);
    }
    if !close {
        for p in [pts.first(), pts.last()].into_iter().flatten() {
            push_oriented(&mut out, &ellipse(*p, hw, hw));
        }
        return out;
    }
    for i in 0..segs.len() {
        let (_, p, m) = segs[i];
        let k = segs[(i + 1) % segs.len()].2;
        let cross = m.0 * k.1 - m.1 * k.0;
        let s = if cross > 0.0 { -1.0 } else { 1.0 };
        let (m, k) = ((m.0 * s, m.1 * s), (k.0 * s, k.1 * s));
        let (a, b) = ((p.0 + m.0, p.1 + m.1), (p.0 + k.0, p.1 + k.1));
        let sum = (m.0 + k.0, m.1 + k.1);
        let q = (sum.0 * sum.0 + sum.1 * sum.1) / (2.0 * hw * hw);
        if q > 0.04 {
            push_oriented(&mut out, &[p, a, (p.0 + sum.0 / q, p.1 + sum.1 / q), b]);
        } else {
            push_oriented(&mut out, &[p, a, b]);
        }
    }
    out
}
