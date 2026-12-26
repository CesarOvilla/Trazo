use crate::paint::{Out, paint};
use crate::{dist, path};
use rayon::prelude::*;
use trazo_core::{Document, IRect, Mask, TILE, premul};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MaskOp {
    #[default]
    Replace,
    Add,
    Subtract,
    Intersect,
}

/// Sin selección previa se parte de todo el lienzo al restar o intersecar, y de nada
/// al agregar.
pub fn combine(old: Option<&Mask>, new: Mask, op: MaskOp) -> Mask {
    let f: fn(u8, u8) -> u8 = match op {
        MaskOp::Replace => return new,
        MaskOp::Add => |a, b| a.max(b),
        MaskOp::Subtract => |a, b| a.saturating_sub(b),
        MaskOp::Intersect => |a, b| a.min(b),
    };
    let none = if op == MaskOp::Add { 0 } else { 255 };
    let w = new.w;
    let data = new
        .data
        .par_iter()
        .enumerate()
        .map(|(i, &n)| f(old.map_or(none, |m| m.get(i as i32 % w, i as i32 / w)), n))
        .collect();
    Mask::new(new.w, new.h, data)
}

fn from_cover(w: i32, h: i32, c: &path::Cover) -> Mask {
    let mut data = vec![0; (w * h) as usize];
    let n = c.r.width() as usize;
    if n > 0 {
        for (i, row) in c.data.chunks(n).enumerate() {
            let d = (c.r.y0 as usize + i) * w as usize + c.r.x0 as usize;
            data[d..d + n].copy_from_slice(row);
        }
    }
    Mask::new(w, h, data)
}

/// El trazo se cierra solo. Donde se cruza sigue contando como dentro.
pub fn lasso_mask(w: i32, h: i32, points: &[(f32, f32)]) -> Mask {
    let pts: Vec<_> = points.iter().copied().filter(|p| p.0.is_finite() && p.1.is_finite()).collect();
    from_cover(w, h, &path::fill(&path::closed(&pts), IRect::new(0, 0, w, h)))
}

pub fn rect_mask(w: i32, h: i32, r: IRect, ellipse: bool) -> Mask {
    let clip = IRect::new(0, 0, w, h);
    if ellipse && !r.is_empty() {
        let (rx, ry) = (r.width() as f32 / 2.0, r.height() as f32 / 2.0);
        let e = path::ellipse((r.x0 as f32 + rx, r.y0 as f32 + ry), rx, ry);
        return from_cover(w, h, &path::fill(&path::closed(&e), clip));
    }
    let r = r.intersect(clip);
    from_cover(w, h, &path::Cover { r, data: vec![255; (r.width() * r.height()) as usize] })
}

pub fn invert_mask(m: &Mask) -> Mask {
    Mask::new(m.w, m.h, m.data.iter().map(|v| 255 - v).collect())
}

/// Positivo expande, negativo contrae. Al contraer, el borde del lienzo no se mueve.
pub fn grow_mask(m: &Mask, px: f32) -> Mask {
    Mask::new(m.w, m.h, dist::grow(m.w as usize, m.h as usize, &m.data, px))
}

/// Selección a partir de lo pintado en la capa activa.
pub fn mask_from_layer(doc: &Document) -> Mask {
    let r = &doc.active_layer().raster;
    let (w, h) = (doc.width() as usize, doc.height() as usize);
    let mut data = vec![0u8; w * h];
    for (tx, ty) in r.tiles_in(r.bounds()) {
        let Some(t) = r.tile(tx, ty) else { continue };
        let c = r.tile_rect(tx, ty);
        for y in c.y0..c.y1 {
            let s = ((y - c.y0) * TILE) as usize;
            let d = y as usize * w + c.x0 as usize;
            for (o, p) in data[d..d + c.width() as usize].iter_mut().zip(&t.pixels()[s..]) {
                *o = p[3];
            }
        }
    }
    Mask::new(doc.width(), doc.height(), data)
}

fn selected_area(doc: &Document) -> IRect {
    doc.selection.as_ref().map_or(doc.bounds(), Mask::bounds)
}

/// Rellena la selección (o toda la capa) con el color.
pub fn fill_selection(doc: &mut Document, color: [u8; 3], opacity: f32) -> IRect {
    let px = premul(color, crate::byte(opacity));
    paint(doc, selected_area(doc), |_, _, _| Out::Over(px))
}

/// Borra lo seleccionado (o toda la capa). Con el alfa bloqueado no hace nada.
pub fn clear_selection(doc: &mut Document) -> IRect {
    paint(doc, selected_area(doc), |_, _, _| Out::Set([0; 4]))
}
