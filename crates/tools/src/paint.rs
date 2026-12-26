//! Único camino por el que las herramientas escriben en la capa activa.
use rayon::prelude::*;
use std::sync::Arc;
use trazo_core::{Blend, Document, IRect, Px, Raster, TILE, Tile, blend_px, mul, premul, unpremul};

/// Qué hacer con un píxel.
pub(crate) enum Out {
    Keep,
    /// Pintar encima (premultiplicado).
    Over(Px),
    /// Reemplazar (premultiplicado).
    Set(Px),
}

pub(crate) struct Rules<'a> {
    /// Contenido sobre el que se pinta en lugar del actual; lo que quede fuera del
    /// área también vuelve a él.
    pub base: Option<&'a Raster>,
    pub selection: bool,
    pub alpha_lock: bool,
}

pub(crate) fn lerp_px(a: Px, b: Px, t: u8) -> Px {
    let t = t as u32;
    std::array::from_fn(|i| ((a[i] as u32 * (255 - t) + b[i] as u32 * t + 127) / 255) as u8)
}

fn apply(old: Px, out: Out, lock: bool, cov: u8) -> Px {
    if lock && old[3] == 0 {
        return old;
    }
    let new = match out {
        Out::Keep => return old,
        Out::Over(s) if lock => {
            let f = |i: usize| mul(s[i], old[3]).saturating_add(mul(old[i], 255 - s[3])).min(old[3]);
            [f(0), f(1), f(2), old[3]]
        }
        Out::Over(s) => blend_px(Blend::Normal, old, s),
        Out::Set(p) if lock && p[3] != old[3] => {
            if p[3] == 0 {
                return old;
            }
            premul(unpremul(p), old[3])
        }
        Out::Set(p) => p,
    };
    if cov == 255 { new } else { lerp_px(old, new, cov) }
}

pub(crate) fn paint(doc: &mut Document, area: IRect, f: impl Fn(i32, i32, Px) -> Out + Sync) -> IRect {
    paint_with(doc, Rules { base: None, selection: true, alpha_lock: true }, area, f)
}

/// Aplica `f` a cada píxel de `area` respetando las reglas y devuelve la zona cambiada.
pub(crate) fn paint_with(
    doc: &mut Document,
    rules: Rules,
    area: IRect,
    f: impl Fn(i32, i32, Px) -> Out + Sync,
) -> IRect {
    if !doc.can_paint() {
        return IRect::EMPTY;
    }
    let sel = doc.selection.as_ref().filter(|_| rules.selection);
    let layer = doc.active_layer();
    let lock = rules.alpha_lock && layer.alpha_lock;
    let cur = &layer.raster;
    let base = rules.base.unwrap_or(cur);
    let tiles = cur.tiles_in(if rules.base.is_some() { cur.bounds() } else { area });
    let edits: Vec<_> = tiles
        .into_par_iter()
        .filter_map(|(tx, ty)| {
            let from = base.tile(tx, ty);
            let full = cur.tile_rect(tx, ty);
            let r = full.intersect(area);
            let mut new: Option<Tile> = None;
            let mut ch = IRect::EMPTY;
            if !(lock && from.is_none()) {
                for y in r.y0..r.y1 {
                    let (mut a, mut b) = (i32::MAX, i32::MIN);
                    for x in r.x0..r.x1 {
                        let cov = sel.map_or(255, |m| m.get(x, y));
                        if cov == 0 {
                            continue;
                        }
                        let i = ((y - ty * TILE) * TILE + x - tx * TILE) as usize;
                        let old = from.map_or([0; 4], |t| t.pixels()[i]);
                        let px = apply(old, f(x, y, old), lock, cov);
                        if px != old {
                            new.get_or_insert_with(|| from.map_or_else(Tile::empty, |t| (**t).clone())).pixels_mut()[i] = px;
                            a = a.min(x);
                            b = b.max(x + 1);
                        }
                    }
                    if a < b {
                        ch = ch.union(IRect::new(a, y, b, y + 1));
                    }
                }
            }
            let tile = match new {
                Some(t) if t.pixels().iter().all(|p| p[3] == 0) => None,
                Some(t) => Some(Arc::new(t)),
                None => from.cloned(),
            };
            let same = match (&tile, cur.tile(tx, ty)) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            (!same).then_some((tx, ty, tile, if rules.base.is_some() { full } else { ch }))
        })
        .collect();
    let raster = &mut doc.active_layer_mut().raster;
    let mut changed = IRect::EMPTY;
    for (tx, ty, t, r) in edits {
        raster.set_tile(tx, ty, t);
        changed = changed.union(r);
    }
    changed
}
