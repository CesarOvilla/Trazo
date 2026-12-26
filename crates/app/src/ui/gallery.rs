//! Inicio: los dibujos guardados.
use crate::app::{App, FileFor};
use crate::icons::{self, Icon};
use crate::theme::{RADIUS, bold, pal, text};
use crate::ui::modals::{Modal, NewDrawing};
use crate::widgets::*;
use eframe::egui::{
    self, Align, Align2, CentralPanel, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2,
};
use std::collections::HashMap;
use trazo_io::Artwork;

#[derive(Default)]
pub struct GalleryUi {
    pub items: Option<Vec<Artwork>>,
    /// Miniatura por obra y la fecha a la que corresponde.
    pub thumbs: HashMap<String, (u64, Option<TextureHandle>)>,
    pub asked: HashMap<String, u64>,
    pub trash: bool,
}

pub fn ago(modified: u64, now: u64) -> String {
    let s = now.saturating_sub(modified);
    let plural = |n: u64, one: &str, many: &str| format!("Hace {n} {}", if n == 1 { one } else { many });
    match s {
        0..60 => "Hace un momento".into(),
        60..3600 => plural(s / 60, "minuto", "minutos"),
        3600..86400 => plural(s / 3600, "hora", "horas"),
        86400..172800 => "Ayer".into(),
        172800..2592000 => plural(s / 86400, "día", "días"),
        2592000..31536000 => plural(s / 2592000, "mes", "meses"),
        _ => plural(s / 31536000, "año", "años"),
    }
}

impl App {
    pub fn gallery_screen(&mut self, root: &mut Ui) {
        let p = pal(root);
        CentralPanel::default().frame(Frame::new().fill(p.panel).inner_margin(Margin::symmetric(28, 18))).show(root, |ui| {
            let narrow = ui.available_width() < 700.0;
            ui.horizontal(|ui| {
                ui.set_min_height(48.0);
                if self.gallery.trash {
                    if icon_button(ui, Icon::Left, "Volver", false).clicked() {
                        self.gallery.trash = false;
                        self.gallery.items = None;
                        self.refresh_gallery();
                    }
                    ui.label(RichText::new("Papelera").font(bold(26.0)));
                } else {
                    logo(ui);
                    ui.label(RichText::new("Trazo").font(bold(28.0)));
                    if !narrow {
                        ui.label(RichText::new(crate::update::CURRENT).color(p.ink2).size(13.0));
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (icon, name) = self.theme_icon();
                    if icon_button(ui, icon, name, false).clicked() {
                        self.toggle_theme();
                    }
                    if !self.gallery.trash {
                        let r = if narrow {
                            icon_button(ui, Icon::Trash, "Papelera", false)
                        } else {
                            action_button(ui, Some(Icon::Trash), "Papelera", Kind::Normal)
                        };
                        if r.clicked() {
                            self.gallery.trash = true;
                            self.gallery.items = None;
                            self.refresh_gallery();
                        }
                        if action_button(ui, Some(Icon::Import), "Importar imagen", Kind::Normal).clicked() {
                            self.ask_file(FileFor::NewDrawing);
                        }
                        if self.update.is_some() && self.busy.is_none() {
                            let r = action_button(ui, Some(Icon::Down), "Actualizar", Kind::Primary);
                            if r.on_hover_text("Hay una versión nueva. Trazo se cierra, se actualiza y se vuelve a abrir.").clicked() {
                                self.update_now();
                            }
                        }
                    }
                });
            });
            ui.add_space(10.0);
            let Some(items) = self.gallery.items.clone() else {
                ui.centered_and_justified(|ui| ui.spinner());
                return;
            };
            if self.gallery.trash {
                ui.label(RichText::new("Lo que borras se queda aquí 30 días por si te arrepientes.").color(p.ink2));
                if items.is_empty() {
                    ui.add_space(60.0);
                    ui.vertical_centered(|ui| ui.label(RichText::new("La papelera está vacía.").color(p.ink2)));
                    return;
                }
            }
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.grid(ui, &items));
        });
    }

    fn grid(&mut self, ui: &mut Ui, items: &[Artwork]) {
        const GAP: f32 = 18.0;
        let full = ui.available_width() - 6.0;
        let cols = ((full + GAP) / (208.0 + GAP)).floor().max(1.0) as usize;
        let w = (full - GAP * (cols - 1) as f32) / cols as f32;
        let size = vec2(w, w * 0.78 + 58.0);
        let trash = self.gallery.trash;
        let extra = usize::from(!trash);
        let total = items.len() + extra;
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        for row in 0..total.div_ceil(cols) {
            ui.horizontal(|ui| {
                for i in row * cols..((row + 1) * cols).min(total) {
                    if i < extra {
                        if new_card(ui, size, items.is_empty()).clicked() {
                            self.modal = Modal::New(NewDrawing::default());
                        }
                    } else {
                        self.card(ui, size, &items[i - extra]);
                    }
                }
            });
        }
        if items.is_empty() && !trash {
            ui.add_space(4.0);
            ui.label(RichText::new("Tus dibujos aparecerán aquí. Se guardan solos.").color(pal(ui).ink2));
        }
    }

    fn card(&mut self, ui: &mut Ui, size: egui::Vec2, a: &Artwork) {
        let p = pal(ui);
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let fresh = self.gallery.thumbs.get(&a.id).is_some_and(|t| t.0 == a.modified);
        if !fresh && self.gallery.asked.get(&a.id) != Some(&a.modified) {
            self.gallery.asked.insert(a.id.clone(), a.modified);
            self.request_thumb(a);
        }
        let trash = self.gallery.trash;
        let pic = Rect::from_min_size(rect.min, vec2(size.x, size.y - 58.0));
        let lit = r.hovered() && !trash;
        ui.painter().rect_filled(pic, CornerRadius::same(14), p.inset);
        let inner = pic.shrink(10.0);
        if let Some((_, Some(t))) = self.gallery.thumbs.get(&a.id) {
            let s = t.resolution_vec2();
            let k = (inner.width() / s.x).min(inner.height() / s.y);
            let at = Rect::from_center_size(inner.center(), s * k);
            checker(ui.painter(), at, 8.0);
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(t.id(), at, uv, Color32::WHITE);
        } else if fresh {
            icons::paint(ui.painter(), Icon::Gallery, inner.center(), 34.0, p.ink2);
        }
        if lit {
            ui.painter().rect_stroke(pic, CornerRadius::same(14), Stroke::new(3.0, p.accent), StrokeKind::Inside);
        }
        let y = pic.bottom() + 8.0;
        let g = fit_text(ui, &a.title, bold(15.0), p.ink, size.x - 52.0);
        ui.painter().galley(pos2(rect.left() + 4.0, y), g, p.ink);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let g = fit_text(ui, &ago(a.modified, now), text(13.0), p.ink2, size.x - 52.0);
        ui.painter().galley(pos2(rect.left() + 4.0, y + 21.0), g, p.ink2);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &a.title));

        let more = Rect::from_center_size(pos2(rect.right() - 22.0, y + 19.0), vec2(44.0, 44.0));
        let icon = if trash { Icon::Restore } else { Icon::More };
        let rm = ui.interact(more, r.id.with("más"), Sense::click());
        if rm.hovered() {
            ui.painter().rect_filled(more, RADIUS, p.hover);
        }
        icons::paint(ui.painter(), icon, more.center(), 22.0, p.ink);
        let rm = rm.on_hover_text(if trash { "Recuperar" } else { "Más opciones" });
        if trash {
            if rm.clicked() || r.clicked() {
                let done = self.studio.gallery.restore(a);
                self.after_file(done, format!("«{}» volvió a tu galería.", a.title));
            }
            return;
        }
        egui::Popup::menu(&rm).show(|ui| {
            ui.set_width(210.0);
            if row_button(ui, Icon::Rename, "Cambiar el nombre", false).clicked() {
                self.modal = Modal::Rename(a.clone(), a.title.clone());
                ui.close();
            }
            if row_button(ui, Icon::Copy, "Duplicar", false).clicked() {
                let done = self.studio.gallery.duplicate(a).map(|_| ());
                self.after_file(done, "Se hizo una copia.".into());
                ui.close();
            }
            if row_button(ui, Icon::Trash, "Mandar a la papelera", false).clicked() {
                let done = self.studio.gallery.trash(a);
                self.after_file(done, format!("«{}» está en la papelera.", a.title));
                ui.close();
            }
        });
        if r.clicked() {
            self.open_artwork(a);
        }
    }

    pub fn after_file(&mut self, r: Result<(), String>, ok: String) {
        match r {
            Ok(()) => self.toast(ok, false),
            Err(e) => self.error(e),
        }
        self.refresh_gallery();
    }
}

fn new_card(ui: &mut Ui, size: egui::Vec2, first: bool) -> egui::Response {
    let p = pal(ui);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let pic = Rect::from_min_size(rect.min, vec2(size.x, size.y - 58.0));
    let grow = if r.hovered() { 3.0 } else { 0.0 };
    ui.painter().rect_filled(pic.expand(grow), CornerRadius::same(14), p.accent);
    icons::paint(ui.painter(), Icon::Plus, pic.center() - vec2(0.0, 14.0), 44.0, p.on_accent);
    ui.painter().text(pic.center() + vec2(0.0, 30.0), Align2::CENTER_CENTER, "Nuevo dibujo", bold(18.0), p.on_accent);
    if first {
        ui.painter().text(rect.left_bottom() + vec2(4.0, -40.0), Align2::LEFT_CENTER, "Empieza por aquí", text(14.0), p.ink2);
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Nuevo dibujo"));
    r
}

/// La marca: un trazo que se afina, sobre un cuadro del color de acento.
pub fn logo(ui: &mut Ui) {
    let p = pal(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
    ui.painter().rect_filled(rect, RADIUS, p.accent);
    for (at, r) in crate::ui::gallery::logo_dots() {
        ui.painter().circle_filled(rect.min + vec2(at.x, at.y) * 40.0, r * 40.0, p.on_accent);
    }
}
/// Puntos del trazo de la marca en un cuadro de lado 1: centro y radio.
pub fn logo_dots() -> Vec<(Pos2, f32)> {
    (0..=90)
        .map(|i| {
            let t = i as f32 / 90.0;
            let u = 1.0 - t;
            let b = |a: f32, b: f32, c: f32, d: f32| {
                u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
            };
            let at = pos2(b(0.2, 0.42, 0.42, 0.82), b(0.72, -0.12, 1.25, 0.24));
            (at, 0.012 + 0.075 * (std::f32::consts::PI * t.powf(0.8)).sin().max(0.0))
        })
        .collect()
}
