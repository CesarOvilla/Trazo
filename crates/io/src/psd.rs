//! PSD de 8 bits RGB con capas, según la especificación de Adobe.
mod read;
mod write;

use trazo_core::Blend;

pub use read::import_psd;
pub(crate) use write::encode;

/// Nombre de la capa en que se exporta el color de fondo (y con el que se reconoce).
const BACKGROUND_NAME: &str = "Color de fondo";

const KEYS: [(Blend, &[u8; 4]); 16] = [
    (Blend::Normal, b"norm"),
    (Blend::Multiply, b"mul "),
    (Blend::Screen, b"scrn"),
    (Blend::Overlay, b"over"),
    (Blend::Add, b"lddg"),
    (Blend::Darken, b"dark"),
    (Blend::Lighten, b"lite"),
    (Blend::SoftLight, b"sLit"),
    (Blend::HardLight, b"hLit"),
    (Blend::ColorDodge, b"div "),
    (Blend::ColorBurn, b"idiv"),
    (Blend::Difference, b"diff"),
    (Blend::Hue, b"hue "),
    (Blend::Saturation, b"sat "),
    (Blend::Color, b"colr"),
    (Blend::Luminosity, b"lum "),
];
