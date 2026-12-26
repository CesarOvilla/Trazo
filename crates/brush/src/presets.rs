//! Pinceles de fábrica. Los `id` son estables: se guardan en favoritos y ajustes.
use crate::{BrushMode, BrushPreset, Tip};

pub fn builtin_presets() -> Vec<BrushPreset> {
    // La textura del papel tarda unos milisegundos: que no le toquen al primer trazo.
    rayon::spawn(|| {
        crate::paper::paper();
    });
    let mut v = vec![];
    let mut add = |cat: &str, id: &str, name: &str, b: BrushPreset| {
        v.push(BrushPreset { id: id.into(), name: name.into(), category: cat.into(), ..b })
    };
    let d = BrushPreset::default;

    let c = "Básicos";
    add(c, "pluma", "Pluma", BrushPreset {
        size: 10.0, hardness: 0.92, spacing: 0.06, min_size: 0.12, taper_in: 0.35, taper_out: 0.45, ..d()
    });
    add(c, "pluma-dura", "Pluma dura", BrushPreset {
        size: 10.0, hardness: 1.0, spacing: 0.06, min_size: 0.75, ..d()
    });
    add(c, "pluma-g", "Pluma G", BrushPreset {
        size: 16.0, hardness: 1.0, spacing: 0.05, min_size: 0.02, taper_in: 0.6, taper_out: 0.8, ..d()
    });
    add(c, "plumilla-fina", "Plumilla fina", BrushPreset {
        size: 4.0, hardness: 1.0, spacing: 0.08, min_size: 0.2, taper_in: 0.5, taper_out: 0.7, ..d()
    });
    add(c, "marcador", "Marcador", BrushPreset {
        tip: Tip::Flat, size: 34.0, opacity: 0.6, hardness: 0.95, spacing: 0.04, roundness: 0.45, angle: -35.0,
        pressure_size: false, ..d()
    });

    let c = "Lápices";
    add(c, "lapiz", "Lápiz", BrushPreset {
        size: 6.0, opacity: 0.95, flow: 0.6, hardness: 0.4, spacing: 0.1, min_size: 0.45, min_opacity: 0.12,
        pressure_opacity: true, grain: 0.8, taper_in: 0.15, taper_out: 0.25, ..d()
    });
    add(c, "portaminas", "Portaminas", BrushPreset {
        size: 3.0, opacity: 0.9, flow: 0.8, hardness: 0.8, spacing: 0.12, min_size: 0.7, min_opacity: 0.2,
        pressure_opacity: true, grain: 0.45, taper_out: 0.2, ..d()
    });
    add(c, "carboncillo", "Carboncillo", BrushPreset {
        tip: Tip::Chalk, size: 34.0, opacity: 0.9, flow: 0.55, hardness: 0.55, spacing: 0.08, min_size: 0.4,
        min_opacity: 0.15, pressure_opacity: true, grain: 0.95, roundness: 0.6, angle: -40.0, ..d()
    });
    add(c, "crayon", "Crayón", BrushPreset {
        tip: Tip::Chalk, size: 20.0, opacity: 0.95, flow: 0.8, hardness: 0.8, spacing: 0.08, min_size: 0.6,
        min_opacity: 0.45, pressure_opacity: true, grain: 0.85, ..d()
    });
    add(c, "pastel", "Pastel", BrushPreset {
        tip: Tip::Chalk, size: 44.0, opacity: 0.9, flow: 0.4, hardness: 0.3, spacing: 0.08, min_size: 0.6,
        min_opacity: 0.25, pressure_opacity: true, grain: 0.6, wet_mix: 0.25, ..d()
    });

    let c = "Pintura";
    add(c, "acuarela", "Acuarela", BrushPreset {
        size: 48.0, opacity: 0.55, flow: 0.4, hardness: 0.75, spacing: 0.06, min_size: 0.25, min_opacity: 0.7,
        pressure_opacity: true, grain: 0.18, wet_mix: 0.3, wet_edge: 0.6, ..d()
    });
    add(c, "acuarela-humeda", "Acuarela húmeda", BrushPreset {
        size: 64.0, opacity: 0.5, flow: 0.16, hardness: 0.15, spacing: 0.06, min_size: 0.4, min_opacity: 0.4,
        pressure_opacity: true, grain: 0.12, wet_mix: 0.7, wet_edge: 0.25, ..d()
    });
    add(c, "oleo", "Óleo", BrushPreset {
        tip: Tip::Bristle, size: 40.0, hardness: 0.85, spacing: 0.04, min_size: 0.5, wet_mix: 0.55, roundness: 0.9,
        follow_direction: true, ..d()
    });
    add(c, "gouache", "Gouache", BrushPreset {
        size: 36.0, opacity: 0.97, flow: 0.75, hardness: 0.85, spacing: 0.06, min_size: 0.35, min_opacity: 0.75,
        pressure_opacity: true, grain: 0.1, wet_mix: 0.2, ..d()
    });
    add(c, "aerografo", "Aerógrafo", BrushPreset {
        size: 90.0, flow: 0.12, hardness: 0.0, spacing: 0.05, min_size: 0.7, min_opacity: 0.1,
        pressure_size: false, pressure_opacity: true, ..d()
    });
    add(c, "aerografo-suave", "Aerógrafo suave", BrushPreset {
        size: 180.0, opacity: 0.6, flow: 0.05, hardness: 0.0, spacing: 0.05, min_opacity: 0.05,
        pressure_size: false, pressure_opacity: true, ..d()
    });

    let c = "Efectos";
    add(c, "brillos", "Brillos", BrushPreset {
        tip: Tip::Star, size: 46.0, hardness: 0.95, spacing: 0.7, min_size: 0.3, scatter: 0.55, size_jitter: 0.75,
        roundness: 0.3, ..d()
    });
    add(c, "estrellas", "Estrellas", BrushPreset {
        tip: Tip::Star, size: 38.0, hardness: 1.0, spacing: 0.95, min_size: 0.4, scatter: 0.35, angle_jitter: 0.2,
        size_jitter: 0.5, ..d()
    });
    add(c, "corazones", "Corazones", BrushPreset {
        tip: Tip::Heart, size: 36.0, hardness: 1.0, spacing: 1.0, min_size: 0.4, scatter: 0.3, angle_jitter: 0.12,
        size_jitter: 0.45, ..d()
    });
    add(c, "hojas", "Hojas", BrushPreset {
        tip: Tip::Leaf, size: 44.0, hardness: 1.0, spacing: 0.5, min_size: 0.4, scatter: 0.3, angle_jitter: 0.35,
        size_jitter: 0.4, roundness: 0.42, follow_direction: true, ..d()
    });
    add(c, "salpicadura", "Salpicadura", BrushPreset {
        tip: Tip::Spray, size: 90.0, hardness: 1.0, spacing: 0.16, min_size: 0.4, size_jitter: 0.3, ..d()
    });

    let c = "Gomas y mezcla";
    add(c, "goma-dura", "Goma dura", BrushPreset {
        size: 30.0, hardness: 0.95, spacing: 0.06, min_size: 0.4, mode: BrushMode::Erase, ..d()
    });
    add(c, "goma-suave", "Goma suave", BrushPreset {
        size: 80.0, flow: 0.2, hardness: 0.0, spacing: 0.05, min_opacity: 0.1, pressure_size: false,
        pressure_opacity: true, mode: BrushMode::Erase, ..d()
    });
    add(c, "difuminador", "Difuminador", BrushPreset {
        size: 40.0, flow: 0.65, hardness: 0.35, spacing: 0.05, min_size: 0.6, min_opacity: 0.2,
        pressure_opacity: true, mode: BrushMode::Smudge, ..d()
    });
    add(c, "desenfoque", "Desenfoque", BrushPreset {
        size: 60.0, flow: 0.6, hardness: 0.2, spacing: 0.08, min_opacity: 0.15, pressure_size: false,
        pressure_opacity: true, mode: BrushMode::Blur, ..d()
    });
    v
}
