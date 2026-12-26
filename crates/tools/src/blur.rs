//! Desenfoques sobre búferes por filas. Fuera del búfer se repite el borde.
use rayon::prelude::*;

pub(crate) fn transpose<T: Copy + Send + Sync + Default>(src: &[T], w: usize, h: usize) -> Vec<T> {
    const B: usize = 16;
    let mut out = vec![T::default(); w * h];
    out.par_chunks_mut(h * B).enumerate().for_each(|(b, block)| {
        let x0 = b * B;
        for y in 0..h {
            let row = &src[y * w + x0..y * w + (x0 + B).min(w)];
            for (i, &v) in row.iter().enumerate() {
                block[i * h + y] = v;
            }
        }
    });
    out
}

/// Radio entero y peso fraccionario de las tres cajas que imitan una gaussiana.
fn boxes(sigma: f32) -> (usize, f32) {
    let v = sigma * sigma / 3.0;
    let l = (((12.0 * v + 1.0).sqrt() - 1.0) / 2.0).floor();
    let a = (2.0 * l + 1.0) * (l * (l + 1.0) - 3.0 * v) / (6.0 * (v - (l + 1.0) * (l + 1.0)));
    (l as usize, a.clamp(0.0, 1.0))
}
/// Hasta dónde llega `gaussian`.
pub(crate) fn reach(sigma: f32) -> i32 {
    3 * (boxes(sigma).0 as i32 + 1)
}

fn rows<const C: usize>(buf: &mut [[f32; C]], w: usize, l: usize, a: f32) {
    let norm = 1.0 / (2.0 * l as f32 + 1.0 + 2.0 * a);
    let p = l + 1;
    buf.par_chunks_mut(w).for_each_init(
        || vec![[0f32; C]; w + 2 * p],
        |pad, row| {
            for _ in 0..3 {
                pad[..p].fill(row[0]);
                pad[p..p + w].copy_from_slice(row);
                pad[p + w..].fill(row[w - 1]);
                let mut sum = [0f32; C];
                for v in &pad[1..=2 * l + 1] {
                    for c in 0..C {
                        sum[c] += v[c];
                    }
                }
                let (first, last) = (&pad[..w], &pad[2 * p..]);
                for x in 0..w {
                    let (e0, e1, drop) = (first[x], last[x], pad[x + 1]);
                    for c in 0..C {
                        row[x][c] = (sum[c] + a * (e0[c] + e1[c])) * norm;
                        sum[c] += e1[c] - drop[c];
                    }
                }
            }
        },
    );
}

/// Gaussiana aproximada con tres medias móviles: su coste no depende de `sigma`.
pub(crate) fn gaussian<const C: usize>(buf: Vec<[f32; C]>, w: usize, h: usize, sigma: f32) -> Vec<[f32; C]>
where
    [f32; C]: Default,
{
    if sigma < 0.05 || buf.is_empty() {
        return buf;
    }
    let (l, a) = boxes(sigma);
    let mut buf = buf;
    rows(&mut buf, w, l, a);
    let mut t = transpose(&buf, w, h);
    drop(buf);
    rows(&mut t, h, l, a);
    transpose(&t, h, w)
}

/// Media de `n` muestras separadas `(sx, sy)` y centradas en cada píxel.
fn smear(src: &[[f32; 4]], w: usize, h: usize, n: usize, sx: f32, sy: f32) -> Vec<[f32; 4]> {
    let taps: Vec<(i64, i64, f32)> = (0..n)
        .flat_map(|i| {
            let t = i as f32 - (n - 1) as f32 / 2.0;
            let (x, y) = (t * sx, t * sy);
            let (ix, iy) = (x.floor(), y.floor());
            let (fx, fy) = (x - ix, y - iy);
            let (ix, iy) = (ix as i64, iy as i64);
            [
                (ix, iy, (1.0 - fx) * (1.0 - fy)),
                (ix + 1, iy, fx * (1.0 - fy)),
                (ix, iy + 1, (1.0 - fx) * fy),
                (ix + 1, iy + 1, fx * fy),
            ]
        })
        .filter(|t| t.2 > 1e-4)
        .collect();
    let norm = 1.0 / taps.iter().map(|t| t.2).sum::<f32>();
    let mut out = vec![[0f32; 4]; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for &(ox, oy, k) in &taps {
            let k = k * norm;
            let sy = (y as i64 + oy).clamp(0, h as i64 - 1) as usize;
            let s = &src[sy * w..(sy + 1) * w];
            let mut add = |x: usize, p: [f32; 4]| {
                for c in 0..4 {
                    row[x][c] += p[c] * k;
                }
            };
            let a = (-ox).clamp(0, w as i64) as usize;
            let b = (w as i64 - ox).clamp(a as i64, w as i64) as usize;
            for x in 0..a {
                add(x, s[0]);
            }
            if a < b {
                let from = (a as i64 + ox) as usize;
                for (x, p) in (a..b).zip(&s[from..]) {
                    add(x, *p);
                }
            }
            for x in b..w {
                add(x, s[w - 1]);
            }
        }
    });
    out
}

/// Movimiento recto. Dos pasadas de √n muestras equivalen a una de n.
pub(crate) fn motion(src: Vec<[f32; 4]>, w: usize, h: usize, angle: f32, distance: f32) -> Vec<[f32; 4]> {
    let n = (distance.ceil().max(1.0).sqrt().ceil()) as usize;
    if n < 2 || src.is_empty() {
        return src;
    }
    let step = distance / (n * n) as f32;
    let (s, c) = angle.to_radians().sin_cos();
    let a = smear(&src, w, h, n, c * step, s * step);
    drop(src);
    smear(&a, w, h, n, c * step * n as f32, s * step * n as f32)
}
