//! Documento, capas y composición. Sin interfaz ni entrada/salida.
//!
//! Píxeles: RGBA de 8 bits, sRGB, alfa **premultiplicado**. Los tiles son `Arc`
//! con copia al escribir: clonar un `Raster` o un `Document` es barato y por eso
//! deshacer guarda documentos completos.
mod composite;
mod document;
mod geom;
mod history;
mod raster;

pub use composite::{Blend, blend_px, composite_region, composite_tile, flatten};
pub use document::{Document, Layer, LayerId, Mask, MAX_LAYERS};
pub use geom::IRect;
pub use history::History;
pub use raster::{Px, Raster, TILE, Tile};

/// Color opaco a píxel premultiplicado con la cobertura `a` (0..=255).
#[inline]
pub fn premul(rgb: [u8; 3], a: u8) -> Px {
    [mul(rgb[0], a), mul(rgb[1], a), mul(rgb[2], a), a]
}
/// Deshace la premultiplicación. Transparente devuelve negro.
#[inline]
pub fn unpremul(p: Px) -> [u8; 3] {
    let a = p[3] as u32;
    if a == 0 {
        return [0; 3];
    }
    let f = |c: u8| ((c as u32 * 255 + a / 2) / a).min(255) as u8;
    [f(p[0]), f(p[1]), f(p[2])]
}
/// Producto de dos valores 0..=255 con redondeo exacto.
#[inline]
pub fn mul(a: u8, b: u8) -> u8 {
    let t = a as u32 * b as u32 + 128;
    ((t + (t >> 8)) >> 8) as u8
}
