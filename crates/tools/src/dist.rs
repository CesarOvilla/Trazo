//! Distancia euclídea exacta y crecimiento de coberturas.
use crate::blur::transpose;
use rayon::prelude::*;
use trazo_core::IRect;

const NONE: u32 = u32::MAX;

/// Índice de la semilla más cercana a cada píxel (`u32::MAX` si no hay ninguna).
pub(crate) fn nearest(w: usize, h: usize, seed: impl Fn(usize) -> bool + Sync) -> Vec<u32> {
    // Primero la más cercana dentro de cada fila; luego, por columnas, la envolvente
    // inferior de parábolas (Felzenszwalb y Huttenlocher).
    let mut nx = vec![NONE; w * h];
    nx.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let mut last = NONE;
        for x in 0..w {
            if seed(y * w + x) {
                last = x as u32;
            }
            row[x] = last;
        }
        let mut next = NONE;
        for x in (0..w).rev() {
            if row[x] == x as u32 {
                next = x as u32;
            }
            if next != NONE && (row[x] == NONE || next - (x as u32) < x as u32 - row[x]) {
                row[x] = next;
            }
        }
    });
    let mut cols = transpose(&nx, w, h);
    cols.par_chunks_mut(h).enumerate().for_each_init(
        || (Vec::<(usize, i64)>::new(), Vec::<f64>::new(), Vec::<u32>::new()),
        |(v, z, src), (x, col)| {
            v.clear();
            z.clear();
            src.clear();
            src.extend_from_slice(col);
            for (y, &n) in src.iter().enumerate() {
                if n == NONE {
                    continue;
                }
                let dx = n as i64 - x as i64;
                let g = dx * dx + (y * y) as i64;
                let mut s = f64::NEG_INFINITY;
                while let Some(&(vy, vg)) = v.last() {
                    s = (g - vg) as f64 / (2 * (y - vy)) as f64;
                    if s > z[z.len() - 1] {
                        break;
                    }
                    v.pop();
                    z.pop();
                    s = f64::NEG_INFINITY;
                }
                v.push((y, g));
                z.push(s);
            }
            if v.is_empty() {
                return;
            }
            let mut k = 0;
            for (y, c) in col.iter_mut().enumerate() {
                while k + 1 < v.len() && z[k + 1] < y as f64 {
                    k += 1;
                }
                let vy = v[k].0;
                *c = (vy * w) as u32 + src[vy];
            }
        },
    );
    transpose(&cols, h, w)
}

/// Distancia al cuadrado de `i` a la semilla `n`.
#[inline]
pub(crate) fn dist2(w: usize, i: usize, n: u32) -> f32 {
    if n == NONE {
        return f32::INFINITY;
    }
    let n = n as usize;
    let dx = (i % w) as f32 - (n % w) as f32;
    let dy = (i / w) as f32 - (n / w) as f32;
    dx * dx + dy * dy
}

pub(crate) fn cov_bounds(w: usize, data: &[u8]) -> IRect {
    data.par_chunks(w)
        .enumerate()
        .filter_map(|(y, row)| {
            let a = row.iter().position(|&v| v > 0)?;
            let b = row.iter().rposition(|&v| v > 0)?;
            Some(IRect::new(a as i32, y as i32, b as i32 + 1, y as i32 + 1))
        })
        .reduce(|| IRect::EMPTY, IRect::union)
}

/// Crece (o encoge) una cobertura con borde antialias. El borde del búfer no cuenta
/// como exterior al encoger.
pub(crate) fn grow(w: usize, h: usize, cov: &[u8], px: f32) -> Vec<u8> {
    if px == 0.0 || !px.is_finite() {
        return cov.to_vec();
    }
    if px < 0.0 {
        let inv: Vec<u8> = cov.iter().map(|v| 255 - v).collect();
        let mut g = grow(w, h, &inv, -px);
        g.par_iter_mut().for_each(|v| *v = 255 - *v);
        return g;
    }
    let px = px.min((w + h) as f32);
    let full = IRect::new(0, 0, w as i32, h as i32);
    let mut out = vec![0; w * h];
    let b = cov_bounds(w, cov);
    if b.is_empty() {
        return out;
    }
    let r = b.expand(px.ceil() as i32 + 1).intersect(full);
    let (rw, rh) = (r.width() as usize, r.height() as usize);
    let at = |i: usize| cov[(r.y0 as usize + i / rw) * w + r.x0 as usize + i % rw];
    let near = nearest(rw, rh, |i| at(i) > 0);
    // La cobertura en p es px + máx(v_q - |p-q|): exacta para bordes rectos, y con
    // px = 0 devuelve la original. Basta mirar alrededor de la semilla más cercana.
    let value = |i: usize| -> u8 {
        let v = at(i);
        if v == 255 {
            return 255;
        }
        let n = near[i];
        if dist2(rw, i, n) >= (px + 1.0) * (px + 1.0) {
            return 0;
        }
        let (nx, ny) = (n as i32 % rw as i32, n as i32 / rw as i32);
        let (x, y) = ((i % rw) as i32, (i / rw) as i32);
        let mut best = if v > 0 { v as f32 / 255.0 } else { f32::NEG_INFINITY };
        for qy in (ny - 1).max(0)..=(ny + 1).min(rh as i32 - 1) {
            for qx in (nx - 1).max(0)..=(nx + 1).min(rw as i32 - 1) {
                let q = at((qy * rw as i32 + qx) as usize);
                if q > 0 {
                    let d = (((qx - x) * (qx - x) + (qy - y) * (qy - y)) as f32).sqrt();
                    best = best.max(q as f32 / 255.0 - d);
                }
            }
        }
        ((px + best).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
    };
    out.par_chunks_mut(w).enumerate().skip(r.y0 as usize).take(rh).for_each(|(y, row)| {
        for x in 0..rw {
            row[r.x0 as usize + x] = value((y - r.y0 as usize) * rw + x);
        }
    });
    out
}
