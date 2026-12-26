//! Herramientas que no son pincel. Las funciones que devuelven `IRect` modifican la
//! capa activa (respetando selección, `alpha_lock` y `can_paint`) y dan la zona cambiada.
//! El historial lo lleva quien llama.
mod blur;
mod canvas;
mod dist;
mod fill;
mod filter;
mod floating;
mod mask;
mod paint;
mod path;
mod shape;
mod text;

pub use canvas::{CanvasOp, canvas_op, flip_layer};
pub use fill::{FillOptions, Reference, bucket_fill, magic_wand, pick_color};
pub use filter::{Filter, apply_filter};
pub use floating::{Affine, Floating};
pub use mask::{
    MaskOp, clear_selection, combine, fill_selection, grow_mask, invert_mask, lasso_mask, mask_from_layer, rect_mask,
};
pub use shape::{Shape, ShapeStyle, draw_gradient, draw_shape};
pub use text::{TextStyle, draw_text};

/// 0..=1 a byte.
#[inline]
fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Píxel premultiplicado en 0..=255 a bytes, sin que un color supere su alfa.
#[inline]
fn to_px(p: [f32; 4]) -> trazo_core::Px {
    let a = (p[3].clamp(0.0, 255.0) + 0.5) as u8;
    let f = |v: f32| ((v.max(0.0) + 0.5) as u8).min(a);
    [f(p[0]), f(p[1]), f(p[2]), a]
}
