//! Pantallas y paneles.
pub mod color;
pub mod editor;
pub mod gallery;
pub mod input;
pub mod layers;
pub mod mini;
pub mod modals;
pub mod panels;

use crate::theme::pal;
use eframe::egui::{self, Color32, ColorImage, CornerRadius, Frame, Margin, Stroke, TextureHandle, TextureOptions, vec2};
use std::collections::HashMap;
use trazo_brush::BrushPreset;
use trazo_core::{LayerId, Raster};

/// Miniaturas ya subidas, con aquello de lo que salieron para saber si siguen al día.
#[derive(Default)]
pub struct Textures {
    pub brushes: HashMap<String, (BrushPreset, TextureHandle)>,
    pub layers: HashMap<LayerId, (Raster, TextureHandle)>,
}

pub const BRUSH_SAMPLE: egui::Vec2 = vec2(150.0, 40.0);

impl Textures {
    pub fn brush(&mut self, ctx: &egui::Context, b: &BrushPreset, ink: Color32) -> TextureHandle {
        if let Some((old, t)) = self.brushes.get(&b.id)
            && old == b
        {
            return t.clone();
        }
        let mut shown = b.clone();
        // La goma también se muestra como trazo; si no, saldría vacía.
        if b.mode != trazo_brush::BrushMode::Paint {
            shown.mode = trazo_brush::BrushMode::Paint;
        }
        let (w, h) = (BRUSH_SAMPLE.x as u32 * 2, BRUSH_SAMPLE.y as u32 * 2);
        let px = trazo_brush::preview(&shown, [ink.r(), ink.g(), ink.b()], w, h);
        let img = ColorImage::from_rgba_premultiplied([w as usize, h as usize], px.as_flattened());
        let t = ctx.load_texture(format!("pincel-{}", b.id), img, TextureOptions::LINEAR);
        self.brushes.insert(b.id.clone(), (b.clone(), t.clone()));
        t
    }

    pub fn layer(&mut self, ctx: &egui::Context, id: LayerId, r: &Raster, still: bool) -> TextureHandle {
        if let Some((old, t)) = self.layers.get(&id)
            && (!still || old.diff(r).is_empty())
        {
            return t.clone();
        }
        let t = ctx.load_texture(format!("capa-{id}"), thumbnail(r, 88), TextureOptions::LINEAR);
        self.layers.insert(id, (r.clone(), t.clone()));
        t
    }
}

/// Reduce una capa promediando unas pocas muestras por píxel: basta para reconocerla.
fn thumbnail(r: &Raster, side: usize) -> ColorImage {
    let k = r.width().max(r.height()) as f32 / side as f32;
    let (w, h) = (((r.width() as f32 / k) as usize).max(1), ((r.height() as f32 / k) as usize).max(1));
    const N: usize = 4;
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let mut s = [0u32; 4];
            for i in 0..N * N {
                let (sx, sy) = ((i % N) as f32 + 0.5, (i / N) as f32 + 0.5);
                let p = r.get(((x as f32 + sx / N as f32) * k) as i32, ((y as f32 + sy / N as f32) * k) as i32);
                for c in 0..4 {
                    s[c] += p[c] as u32;
                }
            }
            // Se refuerza lo tenue: un dibujo de líneas finas casi no se vería.
            let gain = (255.0 * (N * N) as f32 / s[3].max(1) as f32).min(2.5);
            let c = s.map(|v| (v as f32 * gain / (N * N) as f32) as u8);
            out.push(Color32::from_rgba_premultiplied(c[0], c[1], c[2], c[3]));
        }
    }
    ColorImage::new([w, h], out)
}

/// Marco de los paneles que flotan sobre el lienzo.
pub fn floating_frame(ui: &egui::Ui) -> Frame {
    let p = pal(ui);
    Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(CornerRadius::same(14))
        .shadow(ui.visuals().popup_shadow)
        .inner_margin(Margin::same(12))
}
