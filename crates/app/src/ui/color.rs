//! Panel de color: cuadro grande de tono, saturación y brillo.
use crate::app::App;
use crate::theme::{RADIUS, bold, pal, text};
use crate::widgets::*;
use eframe::egui::{
    self, Color32, CornerRadius, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

pub fn to_hsv(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, if max == 0.0 { 0.0 } else { d / max }, max]
}
pub fn to_rgb([h, s, v]: [f32; 3]) -> [u8; 3] {
    let f = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)].map(|c| (c * 255.0).round() as u8)
}
pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if !s.is_ascii() {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    match s.len() {
        6 => Some([(v >> 16) as u8, (v >> 8) as u8, v as u8]),
        3 => Some([(v >> 8) as u8 & 15, (v >> 4) as u8 & 15, v as u8 & 15].map(|c| c * 17)),
        _ => None,
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn gradient(p: &egui::Painter, r: Rect, corners: [Color32; 4]) {
    let mut m = Mesh::default();
    for (at, c) in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].into_iter().zip(corners) {
        m.colored_vertex(at, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

/// Posición del puntero dentro de un rectángulo, de 0 a 1.
fn drag_in(ui: &mut Ui, r: Rect, name: &str) -> Option<Pos2> {
    let resp = ui.interact(r.expand(3.0), ui.scope_id().with(name), Sense::click_and_drag());
    let at = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on() || resp.dragged())?;
    Some(pos2(((at.x - r.left()) / r.width()).clamp(0.0, 1.0), ((at.y - r.top()) / r.height()).clamp(0.0, 1.0)))
}

impl App {
    pub fn color_panel(&mut self, ui: &mut Ui, shared: bool) {
        let color = &mut self.studio.prefs.color;
        if to_rgb(self.hsv) != *color {
            let old = self.hsv;
            self.hsv = to_hsv(*color);
            // En los grises el tono no existe: se conserva el que estaba a la vista.
            if self.hsv[1] == 0.0 {
                self.hsv[0] = old[0];
            }
        }
        let hsv = &mut self.hsv;
        let p = pal(ui);
        ui.spacing_mut().item_spacing.y = 6.0;
        // En ventanas bajas el cuadro cede para que quepa lo demás.
        let tall = if shared { 170.0 } else { (ui.available_height() - 262.0).clamp(130.0, 256.0) };
        let (sq, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
        let (hue, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let hue = hue.shrink2(vec2(0.0, 3.0));
        let mut changed = false;
        if let Some(t) = drag_in(ui, sq, "cuadro") {
            (hsv[1], hsv[2]) = (t.x, 1.0 - t.y);
            changed = true;
        }
        if let Some(t) = drag_in(ui, hue, "tono") {
            hsv[0] = t.x.min(0.9999);
            changed = true;
        }
        if changed {
            *color = to_rgb(*hsv);
        }
        let full = rgb(to_rgb([hsv[0], 1.0, 1.0]));
        let clear = Color32::TRANSPARENT;
        gradient(ui.painter(), sq, [Color32::WHITE, full, full, Color32::WHITE]);
        gradient(ui.painter(), sq, [clear, clear, Color32::BLACK, Color32::BLACK]);
        ui.painter().rect_stroke(sq, 0, Stroke::new(1.0, p.line), StrokeKind::Outside);
        for i in 0..6 {
            let w = hue.width() / 6.0;
            let r = Rect::from_min_size(pos2(hue.left() + w * i as f32, hue.top()), vec2(w, hue.height()));
            let (a, b) = (rgb(to_rgb([i as f32 / 6.0, 1.0, 1.0])), rgb(to_rgb([(i + 1) as f32 / 6.0, 1.0, 1.0])));
            gradient(ui.painter(), r, [a, b, b, a]);
        }
        // La marca se queda dentro del cuadro para no cortarse en las esquinas.
        let at = sq.shrink(12.5).clamp(pos2(sq.left() + hsv[1] * sq.width(), sq.top() + (1.0 - hsv[2]) * sq.height()));
        ui.painter().circle(at, 10.0, rgb(*color), Stroke::new(3.0, Color32::WHITE));
        ui.painter().circle_stroke(at, 11.8, Stroke::new(1.0, Color32::from_black_alpha(150)));
        let x = hue.left() + hsv[0] * hue.width();
        let mark = Rect::from_center_size(pos2(x.clamp(hue.left() + 5.0, hue.right() - 5.0), hue.center().y), vec2(11.0, 34.0));
        ui.painter().rect(mark, CornerRadius::same(5), full, Stroke::new(3.0, Color32::WHITE), StrokeKind::Inside);
        ui.painter().rect_stroke(mark, CornerRadius::same(5), Stroke::new(1.0, Color32::from_black_alpha(150)), StrokeKind::Outside);

        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(56.0, 40.0), Sense::hover());
            ui.painter().rect(r, RADIUS, rgb(*color), Stroke::new(1.0, p.line), StrokeKind::Inside);
            let id = ui.scope_id().with("hex");
            let focused = ui.memory(|m| m.has_focus(id));
            if !focused {
                self.hex = format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2]);
            }
            let edit = egui::TextEdit::singleline(&mut self.hex)
                .id(id)
                .desired_width(88.0)
                .char_limit(7)
                .font(text(15.0))
                .align(egui::Align2::LEFT_CENTER)
                .min_size(vec2(88.0, 40.0));
            if ui.add(edit).on_hover_text("Código del color").changed()
                && let Some(c) = parse_hex(&self.hex)
            {
                *color = c;
            }
        });

        const PER_ROW: usize = 6;
        let size = (ui.available_width() - 4.0 * (PER_ROW - 1) as f32) / PER_ROW as f32;
        let grid = |ui: &mut Ui, list: &[[u8; 3]], color: &mut [u8; 3]| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for row in list.chunks(PER_ROW) {
                ui.horizontal(|ui| {
                    for c in row {
                        if swatch(ui, *c, c == color, size).clicked() {
                            *color = *c;
                        }
                    }
                });
            }
        };
        let prefs = &mut self.studio.prefs;
        if !prefs.recent.is_empty() {
            section(ui, "Recientes");
            let recent: Vec<_> = prefs.recent.iter().take(PER_ROW).copied().collect();
            grid(ui, &recent, &mut prefs.color);
        }
        let in_palette = prefs.palette.contains(&prefs.color);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Mi paleta").font(bold(13.0)).color(p.ink2));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if in_palette { "Quitar" } else { "Agregar" };
                let r = ui.add(egui::Button::new(RichText::new(label).size(13.5)).min_size(vec2(76.0, 34.0)));
                if r.clicked() {
                    if in_palette {
                        let c = prefs.color;
                        prefs.palette.retain(|x| *x != c);
                    } else {
                        prefs.add_to_palette();
                    }
                }
            });
        });
        let palette = prefs.palette.clone();
        let h = if shared { size * 2.0 + 4.0 } else { ui.available_height().max(size) };
        egui::ScrollArea::vertical().id_salt("paleta").max_height(h).show(ui, |ui| {
            ui.set_width(ui.available_width());
            grid(ui, &palette, &mut prefs.color);
        });
    }
}
