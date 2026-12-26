//! Ventanas de diálogo, avisos y espera.
use crate::app::App;
use crate::icons::{self, Icon};
use crate::model::{MAX_SIDE, shortcuts::HELP};
use crate::theme::{RADIUS, bold, pal, text};
use crate::ui::floating_frame;
use crate::widgets::*;
use eframe::egui::{
    self, Align, Align2, Area, Color32, CornerRadius, Id, Key, Layout, Order, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, pos2, vec2,
};
use std::time::{Duration, Instant};
use trazo_brush::BrushMode;
use trazo_core::Document;
use trazo_io::Artwork;
use trazo_tools::CanvasOp;

pub struct NewDrawing {
    pub choice: usize,
    pub w: String,
    pub h: String,
    pub transparent: bool,
}
impl Default for NewDrawing {
    fn default() -> Self {
        Self { choice: 0, w: "2000".into(), h: "2000".into(), transparent: false }
    }
}

pub enum Modal {
    None,
    New(NewDrawing),
    Rename(Artwork, String),
    RenameLayer(usize, String),
    SaveBrush(BrushMode, String),
    Resize { w: String, h: String, size: (i32, i32) },
    Shortcuts,
    SaveFailed(String),
}
impl Modal {
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::None)
    }
}

const SIZES: [(&str, i32, i32); 6] = [
    ("Cuadrado", 2048, 2048),
    ("Hoja parada", 2100, 2970),
    ("Hoja acostada", 2970, 2100),
    ("Fondo de celular", 1440, 2560),
    ("Fondo de compu", 2560, 1440),
    ("Boceto rápido", 1200, 1200),
];

fn side(s: &str) -> Option<i32> {
    s.trim().parse().ok().filter(|v| (1..=MAX_SIDE).contains(v))
}
fn field(ui: &mut Ui, s: &mut String, w: f32) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(s)
            .desired_width(w)
            .font(text(16.0))
            .align(Align2::LEFT_CENTER)
            .min_size(vec2(w, 44.0)),
    )
}
fn title(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).font(bold(20.0)));
    ui.add_space(4.0);
}
/// Botones del pie; devuelve (cancelar, aceptar).
fn footer(ui: &mut Ui, ok: &str, enabled: bool) -> (bool, bool) {
    ui.add_space(8.0);
    let mut out = (false, false);
    // Dentro de una fila: suelto ocuparía el alto que tuvo antes el diálogo.
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            out.1 = ui.add_enabled_ui(enabled, |ui| action_button(ui, None, ok, Kind::Primary)).inner.clicked()
                || (enabled && ui.input(|i| i.key_pressed(Key::Enter)));
            out.0 = action_button(ui, None, "Cancelar", Kind::Normal).clicked();
        });
    });
    out
}

impl App {
    pub fn show_modal(&mut self, ctx: &egui::Context) {
        let mut m = std::mem::replace(&mut self.modal, Modal::None);
        if !m.is_open() {
            return;
        }
        let mut keep = true;
        let frame = |ui: &Ui| floating_frame(ui).inner_margin(20);
        let max_h = ctx.content_rect().height() - 90.0;
        let style = ctx.global_style();
        let r = egui::Modal::new(Id::unique("dialogo"))
            .area(egui::Modal::default_area(Id::unique("dialogo")).fade_in(false))
            .frame(egui::Frame::NONE)
            .backdrop_color(Color32::from_black_alpha(if style.visuals.dark_mode { 150 } else { 90 }))
            .show(ctx, |ui| {
                frame(ui).show(ui, |ui| match &mut m {
                    Modal::None => {}
                    Modal::New(f) => {
                        ui.set_width(480.0);
                        title(ui, "Nuevo dibujo");
                        ScrollArea::vertical().max_height(max_h - 130.0).show(ui, |ui| {
                            ui.set_width(480.0);
                            size_cards(ui, f, if max_h < 480.0 { 82.0 } else { 118.0 });
                        });
                        let size = match f.choice {
                            i if i < SIZES.len() => Some((SIZES[i].1, SIZES[i].2)),
                            _ => side(&f.w).zip(side(&f.h)),
                        };
                        if size.is_none() {
                            let s = format!("Escribe medidas entre 1 y {MAX_SIDE}.");
                            ui.label(RichText::new(s).color(pal(ui).danger));
                        }
                        let (cancel, ok) = footer(ui, "Empezar a dibujar", size.is_some());
                        if let Some((w, h)) = size.filter(|_| ok) {
                            self.new_drawing(w, h, f.transparent);
                        }
                        keep = !(cancel || ok);
                    }
                    Modal::Rename(a, s) => {
                        if let Some(name) = ask_name(ui, "Cambiar el nombre", s, "Listo", &mut keep) {
                            let r = self.studio.gallery.rename(a, &name).map(|_| ());
                            self.after_file(r, "Nombre cambiado.".into());
                        }
                    }
                    Modal::RenameLayer(i, s) => {
                        if let Some(name) = ask_name(ui, "Nombre de la capa", s, "Listo", &mut keep)
                            && let Some(e) = self.editor()
                        {
                            let i = *i;
                            e.apply(|d: &mut Document| {
                                if let Some(l) = d.layers.get_mut(i) {
                                    l.name = name;
                                }
                            });
                        }
                    }
                    Modal::SaveBrush(mode, s) => {
                        if let Some(name) = ask_name(ui, "Guardar pincel mío", s, "Guardar", &mut keep) {
                            self.studio.prefs.brushes.save_as(*mode, &name);
                            self.studio.save_prefs();
                            self.toast(format!("«{name}» está en Mis pinceles."), false);
                        }
                    }
                    Modal::Resize { w, h, size } => {
                        ui.set_width(340.0);
                        title(ui, "Tamaño del dibujo");
                        ui.label(RichText::new("Todo se agranda o achica sin deformarse.").color(pal(ui).ink2));
                        ui.horizontal(|ui| {
                            let scale = |v: i32, a: i32, b: i32| ((v as f32 * b as f32 / a as f32).round() as i32).max(1);
                            ui.label("Ancho");
                            if field(ui, w, 90.0).changed()
                                && let Some(v) = side(w)
                            {
                                *h = scale(v, size.0, size.1).to_string();
                            }
                            ui.label("Alto");
                            if field(ui, h, 90.0).changed()
                                && let Some(v) = side(h)
                            {
                                *w = scale(v, size.1, size.0).to_string();
                            }
                        });
                        let new = side(w).zip(side(h));
                        if new.is_none() {
                            let s = format!("Cada lado puede medir de 1 a {MAX_SIDE}.");
                            ui.label(RichText::new(s).color(pal(ui).danger));
                        }
                        let (cancel, ok) = footer(ui, "Cambiar", new.is_some());
                        if let (Some((w, h)), Some(e), true) = (new, self.editor(), ok) {
                            e.canvas_op(CanvasOp::Resize { w, h });
                        }
                        keep = !(cancel || ok);
                    }
                    Modal::Shortcuts => {
                        let wide = ctx.content_rect().width() > 860.0;
                        ui.set_width(if wide { 780.0 } else { 400.0 });
                        title(ui, "Atajos del teclado");
                        ScrollArea::vertical().max_height(max_h - 110.0).show(ui, |ui| {
                            let col = |ui: &mut Ui, (name, list): &(&str, &[(&str, &str)])| {
                                section(ui, name);
                                for (keys, what) in *list {
                                    ui.label(RichText::new(*keys).font(bold(14.0)));
                                    ui.add_space(-7.0);
                                    ui.label(RichText::new(*what).color(pal(ui).ink2).size(14.0));
                                }
                            };
                            if wide {
                                ui.columns(3, |c| HELP.iter().zip(c).for_each(|(h, ui)| col(ui, h)));
                            } else {
                                HELP.iter().for_each(|h| col(ui, h));
                            }
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                keep = !action_button(ui, None, "Cerrar", Kind::Primary).clicked();
                            });
                        });
                    }
                    Modal::SaveFailed(why) => {
                        ui.set_width(430.0);
                        title(ui, "No se pudo guardar tu dibujo");
                        ui.label(why.as_str());
                        ui.label(RichText::new("Sigue abierto y completo. Puedes intentarlo otra vez o guardar una copia en otro lugar.").color(pal(ui).ink2));
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if action_button(ui, None, "Intentar otra vez", Kind::Primary).clicked() {
                                self.leave_editor(self.quitting);
                                keep = false;
                            }
                            if action_button(ui, None, "Seguir dibujando", Kind::Normal).clicked() {
                                keep = false;
                            }
                            if action_button(ui, None, "Guardar una copia", Kind::Normal).clicked() {
                                self.ask_file(crate::app::FileFor::Export(trazo_io::ExportFormat::Psd));
                                keep = false;
                            }
                            if action_button(ui, None, "Salir sin guardar", Kind::Danger).clicked() {
                                self.studio.discard();
                                if self.quitting { self.quit() } else { self.show_gallery() }
                                keep = false;
                            }
                        });
                    }
                })
            });
        if r.should_close() && !matches!(m, Modal::SaveFailed(_)) {
            keep = false;
        }
        if keep && !self.modal.is_open() {
            self.modal = m;
        }
    }

    pub fn show_toasts(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
        let Some(next) = self.toasts.iter().map(|t| t.until - now).min() else { return };
        ctx.request_repaint_after(next);
        let top = if self.studio.editor.is_some() { 74.0 } else { 18.0 };
        let mut close = None;
        Area::new(Id::unique("avisos")).fade_in(false)
            .order(Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(ctx.content_rect().center().x, top))
            .show(ctx, |ui| {
                for (i, t) in self.toasts.iter().enumerate() {
                    let p = pal(ui);
                    let r = floating_frame(ui).fill(p.ink).inner_margin(12).show(ui, |ui| {
                        ui.set_max_width(460.0);
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                            let icon = if t.error { Icon::Close } else { Icon::Check };
                            icons::paint(ui.painter(), icon, r.center(), 17.0, p.accent);
                            ui.add(egui::Label::new(RichText::new(&t.text).color(p.panel).size(15.0)).wrap());
                        });
                    });
                    if r.response.interact(Sense::click()).clicked() {
                        close = Some(i);
                    }
                }
            });
        if let Some(i) = close {
            self.toasts.remove(i);
        }
    }

    /// Indicador para lo que tarda más de un instante.
    pub fn show_busy(&mut self, ctx: &egui::Context) {
        let job = self.studio.editor.as_ref().and_then(|e| e.busy().filter(|_| e.ready_mode()));
        let label = match (self.busy, job) {
            (Some(l), _) => l,
            _ if self.studio.is_closing() => "Guardando…",
            (_, Some((l, s))) if s > 0.25 => l,
            (_, Some(_)) => {
                ctx.request_repaint_after(Duration::from_millis(120));
                return;
            }
            _ => return,
        };
        Area::new(Id::unique("espera")).fade_in(false)
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .interactable(false)
            .show(ctx, |ui| {
                floating_frame(ui).inner_margin(18).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(label).font(bold(15.0)));
                    });
                });
            });
    }
}

fn ask_name(ui: &mut Ui, heading: &str, s: &mut String, ok: &str, keep: &mut bool) -> Option<String> {
    ui.set_width(340.0);
    title(ui, heading);
    let r = field(ui, s, 340.0);
    if ui.ctx().memory(|m| m.focused().is_none()) {
        r.request_focus();
    }
    let (cancel, done) = footer(ui, ok, !s.trim().is_empty());
    *keep = !(cancel || done);
    done.then(|| s.trim().to_string())
}

fn size_cards(ui: &mut Ui, f: &mut NewDrawing, tall: f32) {
    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
    let w = (ui.available_width() - 16.0) / 3.0;
    for row in 0..2 {
        ui.horizontal(|ui| {
            for i in row * 3..row * 3 + 3 {
                let (name, sw, sh) = SIZES[i];
                let p = pal(ui);
                let (rect, r) = ui.allocate_exact_size(vec2(w, tall), Sense::click());
                let on = f.choice == i;
                let bg = if on { p.fill } else if r.hovered() { p.hover } else { p.raised };
                ui.painter().rect_filled(rect, RADIUS, bg);
                if on {
                    ui.painter().rect_stroke(rect, RADIUS, Stroke::new(2.0, p.ink), StrokeKind::Inside);
                }
                let k = (tall - 66.0).max(30.0) / sw.max(sh) as f32;
                let page = Rect::from_center_size(pos2(rect.center().x, rect.top() + (tall - 37.0) / 2.0), vec2(sw as f32 * k, sh as f32 * k));
                ui.painter().rect(page, CornerRadius::same(2), Color32::WHITE, Stroke::new(1.5, p.ink2), StrokeKind::Inside);
                let c = rect.center_bottom();
                ui.painter().text(c - vec2(0.0, 27.0), Align2::CENTER_CENTER, name, bold(14.0), p.ink);
                let c2 = if on { p.ink } else { p.ink2 };
                ui.painter().text(c - vec2(0.0, 11.0), Align2::CENTER_CENTER, format!("{sw} × {sh}"), text(12.5), c2);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                if r.clicked() {
                    f.choice = i;
                }
            }
        });
    }
    ui.horizontal(|ui| {
        ui.label("A tu medida");
        let (a, b) = (field(ui, &mut f.w, 86.0), {
            ui.label("×");
            field(ui, &mut f.h, 86.0)
        });
        ui.label("px");
        if a.gained_focus() || b.gained_focus() || a.changed() || b.changed() {
            f.choice = SIZES.len();
        }
    });
    segmented(ui, &mut f.transparent, &[(false, "Fondo blanco"), (true, "Sin fondo")]);
}
