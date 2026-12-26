use crate::{Floating, to_px};
use rayon::prelude::*;
use std::sync::Arc;
use trazo_core::{Document, IRect, Mask, Px, Raster, TILE, Tile};

/// Operaciones sobre el lienzo completo (todas las capas).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CanvasOp {
    FlipH,
    FlipV,
    RotateCw,
    RotateCcw,
    /// Cambia los márgenes sin escalar; el rectángulo puede salirse del lienzo.
    Crop(IRect),
    /// Escala todo el dibujo.
    Resize { w: i32, h: i32 },
}

fn build(w: i32, h: i32, f: impl Fn(i32, i32) -> Px + Sync) -> Raster {
    let mut out = Raster::new(w, h);
    let tiles: Vec<_> = out
        .tiles_in(out.bounds())
        .into_par_iter()
        .filter_map(|(tx, ty)| {
            let r = out.tile_rect(tx, ty);
            let mut t = Tile::empty();
            let mut any = false;
            for y in r.y0..r.y1 {
                let row = ((y - r.y0) * TILE) as usize;
                for x in r.x0..r.x1 {
                    let p = f(x, y);
                    any |= p[3] != 0;
                    t.pixels_mut()[row + (x - r.x0) as usize] = p;
                }
            }
            any.then(|| (tx, ty, Arc::new(t)))
        })
        .collect();
    for (tx, ty, t) in tiles {
        out.set_tile(tx, ty, Some(t));
    }
    out
}

/// Pesos de cada píxel de salida: primer píxel de entrada y contribuciones.
fn weights(from: i32, to: i32) -> Vec<(usize, Vec<f32>)> {
    let scale = from as f32 / to as f32;
    // Al reducir, el núcleo se ensancha y promedia todo lo que cae en el píxel.
    let s = scale.max(1.0);
    let k = |x: f32| {
        let x = x.abs();
        if x < 1.0 {
            (1.5 * x - 2.5) * x * x + 1.0
        } else if x < 2.0 {
            ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
        } else {
            0.0
        }
    };
    (0..to)
        .map(|i| {
            let c = (i as f32 + 0.5) * scale - 0.5;
            let (a, b) = ((c - 2.0 * s).floor() as i32, (c + 2.0 * s).ceil() as i32);
            let first = a.clamp(0, from - 1);
            let mut v = vec![0f32; (b.clamp(0, from - 1) - first + 1) as usize];
            for j in a..=b {
                v[(j.clamp(0, from - 1) - first) as usize] += k((j as f32 - c) / s);
            }
            let sum: f32 = v.iter().sum();
            v.iter_mut().for_each(|x| *x /= sum);
            (first as usize, v)
        })
        .collect()
}

fn resize(r: &Raster, w: i32, h: i32) -> Raster {
    let (sw, sh) = (r.width() as usize, r.height() as usize);
    let src = r.read_region(r.bounds());
    let (wx, wy) = (weights(sw as i32, w), weights(sh as i32, h));
    let mut mid = vec![[0f32; 4]; w as usize * sh];
    mid.par_chunks_mut(w as usize).zip(src.par_chunks(sw)).for_each(|(out, row)| {
        for (o, (first, k)) in out.iter_mut().zip(&wx) {
            for (p, k) in row[*first..].iter().zip(k) {
                for c in 0..4 {
                    o[c] += p[c] as f32 * k;
                }
            }
        }
    });
    drop(src);
    let mut out = vec![[0u8; 4]; w as usize * h as usize];
    out.par_chunks_mut(w as usize).zip(&wy).for_each_init(
        || vec![[0f32; 4]; w as usize],
        |acc, (out, (first, k))| {
            acc.fill([0.0; 4]);
            for (row, k) in mid[first * w as usize..].chunks(w as usize).zip(k) {
                for (a, p) in acc.iter_mut().zip(row) {
                    for c in 0..4 {
                        a[c] += p[c] * k;
                    }
                }
            }
            for (o, a) in out.iter_mut().zip(acc) {
                *o = to_px(*a);
            }
        },
    );
    Raster::from_pixels(w, h, &out)
}

/// Quita la selección. Un tamaño vacío no hace nada.
pub fn canvas_op(doc: &mut Document, op: CanvasOp) {
    let (w, h) = (doc.width(), doc.height());
    let (nw, nh) = match op {
        CanvasOp::FlipH | CanvasOp::FlipV => (w, h),
        CanvasOp::RotateCw | CanvasOp::RotateCcw => (h, w),
        CanvasOp::Crop(r) => (r.width(), r.height()),
        CanvasOp::Resize { w, h } => (w, h),
    };
    if nw <= 0 || nh <= 0 {
        return;
    }
    doc.map_rasters(nw, nh, |r| {
        if r.tiles_in(r.bounds()).iter().all(|&(x, y)| r.tile(x, y).is_none()) {
            return Raster::new(nw, nh);
        }
        match op {
            CanvasOp::FlipH => build(nw, nh, |x, y| r.get(w - 1 - x, y)),
            CanvasOp::FlipV => build(nw, nh, |x, y| r.get(x, h - 1 - y)),
            CanvasOp::RotateCw => build(nw, nh, |x, y| r.get(y, h - 1 - x)),
            CanvasOp::RotateCcw => build(nw, nh, |x, y| r.get(w - 1 - y, x)),
            CanvasOp::Crop(c) => build(nw, nh, |x, y| r.get(x + c.x0, y + c.y0)),
            CanvasOp::Resize { .. } if (nw, nh) == (w, h) => r.clone(),
            CanvasOp::Resize { .. } => resize(r, nw, nh),
        }
    });
}

/// Voltea solo la capa activa. Con selección, voltea lo seleccionado sobre su centro.
pub fn flip_layer(doc: &mut Document, horizontal: bool) -> IRect {
    let c = doc.selection.as_ref().map_or(doc.bounds(), Mask::bounds);
    let Some(f) = Floating::lift(doc) else { return IRect::EMPTY };
    let m = if horizontal {
        [-1.0, 0.0, 0.0, 1.0, (c.x0 + c.x1) as f32, 0.0]
    } else {
        [1.0, 0.0, 0.0, -1.0, 0.0, (c.y0 + c.y1) as f32]
    };
    f.render(doc, &m, false)
}
