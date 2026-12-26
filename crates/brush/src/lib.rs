//! Motor de pinceles: muestras de la pluma → trazo sobre la capa activa.
use serde::{Deserialize, Serialize};

mod cover;
mod dab;
mod paper;
mod path;
mod presets;
mod stroke;
mod work;

pub use presets::builtin_presets;
pub use stroke::{Stroke, preview};

/// Una lectura de la pluma en coordenadas del lienzo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PenSample {
    pub x: f32,
    pub y: f32,
    /// 0.0..=1.0. El ratón manda 1.0.
    pub pressure: f32,
    /// Inclinación en grados; 0 si la tableta no la da (la H420X no la da).
    pub tilt_x: f32,
    pub tilt_y: f32,
    /// Segundos, monótono.
    pub time: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BrushMode {
    #[default]
    Paint,
    Erase,
    Smudge,
    Blur,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Tip {
    #[default]
    Round,
    Flat,
    Chalk,
    Bristle,
    Spray,
    Star,
    Heart,
    Leaf,
}

/// Pincel. Todos los campos con `serde(default)` para poder crecer sin romper archivos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrushPreset {
    pub id: String,
    pub name: String,
    pub category: String,
    pub tip: Tip,
    /// Diámetro en píxeles del lienzo.
    pub size: f32,
    /// Opacidad máxima del trazo completo, 0..=1.
    pub opacity: f32,
    /// Opacidad de cada estampa, 0..=1.
    pub flow: f32,
    /// Borde: 0 muy suave, 1 duro (con antialias).
    pub hardness: f32,
    /// Separación entre estampas como fracción del diámetro.
    pub spacing: f32,
    /// Tamaño con presión cero, como fracción del tamaño.
    pub min_size: f32,
    /// Opacidad con presión cero, como fracción.
    pub min_opacity: f32,
    pub pressure_size: bool,
    pub pressure_opacity: bool,
    /// Afinado de entrada y salida del trazo, 0..=1.
    pub taper_in: f32,
    pub taper_out: f32,
    /// Grano de papel, 0..=1.
    pub grain: f32,
    /// Dispersión, giro y tamaño al azar, 0..=1.
    pub scatter: f32,
    pub angle_jitter: f32,
    pub size_jitter: f32,
    /// Ángulo fijo de la punta en grados y si sigue la dirección del trazo.
    pub angle: f32,
    pub follow_direction: bool,
    /// Alto/ancho de la punta, 0.05..=1. En `Star`, menos de 0.5 da un destello de cuatro puntas.
    pub roundness: f32,
    /// Mezcla con el color que ya hay (acuarela), 0..=1.
    pub wet_mix: f32,
    /// Pigmento acumulado en el borde (acuarela), 0..=1.
    pub wet_edge: f32,
    pub mode: BrushMode,
}

impl Default for BrushPreset {
    fn default() -> Self {
        Self {
            id: String::new(), name: String::new(), category: String::new(), tip: Tip::Round, size: 12.0,
            opacity: 1.0, flow: 1.0, hardness: 0.9, spacing: 0.08, min_size: 0.1, min_opacity: 1.0,
            pressure_size: true, pressure_opacity: false, taper_in: 0.0, taper_out: 0.0, grain: 0.0,
            scatter: 0.0, angle_jitter: 0.0, size_jitter: 0.0, angle: 0.0, follow_direction: false,
            roundness: 1.0, wet_mix: 0.0, wet_edge: 0.0, mode: BrushMode::Paint,
        }
    }
}

/// Regla o simetría que afecta al trazo. Coordenadas del lienzo, ángulos en grados.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub enum Guide {
    #[default]
    None,
    /// El trazo se pega a rectas con este ángulo que pasan por donde empezó.
    Line { angle: f32 },
    /// Se pega a rectas que salen del punto (perspectiva de un punto).
    Radial { cx: f32, cy: f32 },
    /// Se pega a circunferencias con este centro.
    Circle { cx: f32, cy: f32 },
    /// Repite el trazo reflejado en el eje.
    Mirror { cx: f32, cy: f32, angle: f32 },
    /// `n` repeticiones giradas, reflejadas (en el eje vertical) si `mirror`.
    Kaleidoscope { cx: f32, cy: f32, n: u8, mirror: bool },
}

#[derive(Clone, Debug)]
pub struct StrokeParams {
    pub brush: BrushPreset,
    pub color: [u8; 3],
    /// Estabilizador 0..=10.
    pub stabilizer: u8,
    pub guide: Guide,
    /// Zoom: píxeles de pantalla por píxel del lienzo. El estabilizador mide en pantalla.
    /// Un valor no finito o <= 0 cuenta como 1.
    pub scale: f32,
}

impl Default for StrokeParams {
    fn default() -> Self {
        Self { brush: BrushPreset::default(), color: [0; 3], stabilizer: 0, guide: Guide::None, scale: 1.0 }
    }
}
