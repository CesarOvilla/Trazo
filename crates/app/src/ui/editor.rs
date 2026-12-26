//! Pantalla de dibujo: lienzo, barra inferior y botones de arriba a la derecha.
use crate::app::{App, FileFor, Grab};
use crate::icons::{self, Icon};
use crate::model::{
    brushes::{MAX_SIZE, MIN_SIZE},
    editor::{Drag, Editor, Mode, Tool, guide_center, rotate_handle},
    studio::{SaveState, Studio},
    transform as tf,
    view::Viewport,
};
use crate::theme::{RADIUS, bold, pal, text};
use crate::ui::panels::Popup;
use crate::widgets::*;
use eframe::egui::{
    self, Align, Align2, Area, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Order, Panel, Pos2, Rect,
    Sense, Shape, Stroke, Ui, UiBuilder, pos2, vec2,
};
use std::time::Duration;
use trazo_brush::Guide;

const COLUMN: f32 = 280.0;
/// Con menos alto que esto, color y capas no caben a la vez.
const BOTH_PANELS: f32 = 800.0;

impl App {
    pub fn editor_screen(&mut self, root: &mut Ui) {
        let ctx = self.ctx.clone();
        self.anchors.clear();
        let p = pal(root);
        if !self.hidden_ui {
            Panel::bottom("barra")
                .frame(Frame::new().fill(p.panel).inner_margin(Margin::symmetric(8, 5)))
                .show_separator_line(false)
                .show(root, |ui| self.bottom_bar(ui));
            self.side_column(root);
        }
        let rect = root.available_rect_before_wrap();
        self.canvas_rect = rect;
        self.canvas_layer = root.layer_id();
        // Quita el foco de los campos de texto al tocar el lienzo.
        root.interact(rect, Id::unique("lienzo"), Sense::click());

        let ppp = ctx.pixels_per_point();
        let vp = Viewport { x: rect.left() * ppp, y: rect.top() * ppp, w: rect.width() * ppp, h: rect.height() * ppp, ppp };
        let fitted = self.fitted;
        if let Some(e) = self.editor() {
            e.viewport = vp;
            // Si estaba encuadrado, lo sigue estando al cambiar de tamaño la ventana.
            if e.needs_fit || fitted == Some(e.view) {
                e.needs_fit = false;
                self.fit();
            }
        }
        self.canvas_input(&ctx);
        self.paint_canvas(root, rect);
        if !self.hidden_ui {
            self.title_chip(&ctx, rect);
            self.top_right(&ctx, rect);
            self.mini_view(&ctx, rect);
            self.show_popup(&ctx);
            self.mode_card(&ctx, rect);
            self.hints(&ctx, rect);
        } else {
            self.show_ui_button(&ctx, rect);
        }
        if let Some(e) = self.editor() {
            let notices = std::mem::take(&mut e.notices);
            for n in notices {
                self.toast(n, true);
            }
        }
    }

    fn paint_canvas(&mut self, ui: &mut Ui, rect: Rect) {
        let surround = pal(ui).surround;
        let grabbed = self.grab != Grab::None;
        let ppp = ui.ctx().pixels_per_point();
        // Solo hay cursor de lienzo sobre el lienzo libre, o mientras se dibuja.
        let hover = self.studio.editor.as_ref().and_then(|e| e.hover).map(|h| pos2(h.0 / ppp, h.1 / ppp));
        let hover = hover.filter(|h| grabbed || self.over_canvas(*h));
        let Studio { editor: Some(e), prefs, .. } = &mut self.studio else { return };
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0, surround);
        // El contorno camina mientras hay actividad y descansa cuando no la hay.
        let mut phase = 0.0;
        if e.doc.selection.is_some() {
            let idle = ui.input(|i| i.pointer.time_since_last_movement());
            if idle < 6.0 {
                phase = (ui.input(|i| i.time) * 0.9).fract() as f32;
                ui.ctx().request_repaint_after(Duration::from_millis(90));
            }
        }
        if let Some(c) = &mut self.canvas {
            c.sync(e.shown());
            c.paint(&painter, rect, &e.view, &e.viewport, surround, phase);
        }
        let at = |p: tf::Quad| p.map(|c| pt(e, c));
        guide_overlay(&painter, e, self.popup == Popup::Guides);
        match (&e.drag, &e.mode) {
            (Drag::Lasso(v), _) => {
                let pts: Vec<Pos2> = v.iter().map(|c| pt(e, *c)).collect();
                two_tone(&painter, pts, false);
            }
            (Drag::Span { from, to, preview: false, .. }, _) => {
                let q = [*from, (to.0, from.1), *to, (from.0, to.1)];
                if e.ellipse {
                    let (c, r) = (tf::mid(*from, *to), ((to.0 - from.0) / 2.0, (to.1 - from.1) / 2.0));
                    let pts = (0..64).map(|i| {
                        let t = i as f32 / 64.0 * std::f32::consts::TAU;
                        pt(e, (c.0 + r.0 * t.cos(), c.1 + r.1 * t.sin()))
                    });
                    two_tone(&painter, pts.collect(), true);
                } else {
                    two_tone(&painter, at(q).to_vec(), true);
                }
            }
            (Drag::Span { from, to, .. }, _) if e.tool == Tool::Gradient => {
                two_tone(&painter, vec![pt(e, *from), pt(e, *to)], false);
                knob(&painter, pt(e, *from), false);
                knob(&painter, pt(e, *to), false);
            }
            (_, Mode::Transform(t)) => {
                let s = at(t.quad);
                two_tone(&painter, s.to_vec(), true);
                let r = rotate_handle(&t.quad.map(|c| e.to_screen(c)), ppp);
                let r = pos2(r.0 / ppp, r.1 / ppp);
                two_tone(&painter, vec![s[0] + (s[1] - s[0]) / 2.0, r], false);
                handles(&painter, &s);
                knob(&painter, r, true);
            }
            (_, Mode::Crop(r)) => {
                let s = at(tf::rect_quad(*r));
                let shade = Color32::from_black_alpha(120);
                let b = Rect::from_points(&s);
                if e.view.angle == 0.0 {
                    for part in [
                        Rect::from_min_max(rect.min, pos2(rect.right(), b.top())),
                        Rect::from_min_max(pos2(rect.left(), b.bottom()), rect.max),
                        Rect::from_min_max(pos2(rect.left(), b.top()), pos2(b.left(), b.bottom())),
                        Rect::from_min_max(pos2(b.right(), b.top()), pos2(rect.right(), b.bottom())),
                    ] {
                        if part.is_positive() {
                            painter.rect_filled(part, 0, shade);
                        }
                    }
                }
                two_tone(&painter, s.to_vec(), true);
                handles(&painter, &s);
            }
            _ => {}
        }

        // Cursor.
        let mode = e.tool.brush_mode().filter(|_| matches!(e.mode, Mode::Draw));
        let held = ui.input(|i| (i.key_down(egui::Key::Space), i.key_down(egui::Key::R), i.modifiers.alt));
        let picking = matches!(e.drag, Drag::Pick) || held.2 || e.hover_pick || e.tool == Tool::Picker;
        let mode_here = if e.hover_erase { Some(trazo_brush::BrushMode::Erase) } else { mode };
        let ring = |c: Pos2, r: f32| {
            painter.circle_stroke(c, r, Stroke::new(3.6, Color32::from_white_alpha(230)));
            painter.circle_stroke(c, r, Stroke::new(1.6, Color32::from_black_alpha(235)));
        };
        // La cruz de Windows cambia según la PC y sobre el lienzo blanco puede no verse.
        let cross = |c: Pos2| {
            for (width, extra, color) in [(4.0, 1.2, Color32::from_white_alpha(230)), (1.8, 0.0, Color32::from_black_alpha(235))] {
                for d in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
                    painter.line_segment([c + d * (4.5 - extra), c + d * (11.0 + extra)], Stroke::new(width, color));
                }
                painter.circle_filled(c, width * 0.6, color);
            }
        };
        if let Some(h) = hover {
            let icon = if held.0 || matches!(e.drag, Drag::Pan(_)) {
                if !grabbed { CursorIcon::Grab } else { CursorIcon::Grabbing }
            } else if held.1 || matches!(e.drag, Drag::Spin(_)) {
                CursorIcon::AllScroll
            } else if !matches!(e.mode, Mode::Draw) {
                CursorIcon::Default
            } else if let Some(m) = mode_here.filter(|_| !picking) {
                let r = prefs.brushes.current(m).size * e.view.scale / ppp / 2.0;
                if r >= 3.0 {
                    ring(h, r);
                    if r > 14.0 {
                        painter.circle_filled(h, 1.2, Color32::from_black_alpha(160));
                    }
                    CursorIcon::None
                } else {
                    cross(h);
                    CursorIcon::None
                }
            } else {
                cross(h);
                CursorIcon::None
            };
            ui.ctx().set_cursor_icon(icon);
            if matches!(e.drag, Drag::Pick) {
                let c = prefs.color;
                let at = h - vec2(0.0, 58.0);
                painter.circle_filled(at, 30.0, Color32::WHITE);
                painter.circle_filled(at, 27.0, Color32::from_rgb(c[0], c[1], c[2]));
                painter.circle_stroke(at, 30.0, Stroke::new(1.0, Color32::from_black_alpha(120)));
            }
        }
        if let Some(t) = self.size_preview {
            let left = Duration::from_millis(900).saturating_sub(t.elapsed());
            let size = match mode {
                Some(m) => Some(prefs.brushes.current(m).size),
                None if e.tool == Tool::Shape => Some(prefs.shape_width),
                None => None,
            };
            if left.is_zero() {
                self.size_preview = None;
            } else if let Some(s) = size {
                ring(rect.center(), s * e.view.scale / ppp / 2.0);
                ui.ctx().request_repaint_after(left);
            }
        }
    }

    // ---- Barra inferior ----

    fn bottom_bar(&mut self, ui: &mut Ui) {
        let Some(e) = self.editor() else { return };
        ui.spacing_mut().item_spacing.x = 4.0;
        match &e.mode {
            Mode::Draw => {
                // En ventanas angostas los deslizadores suben a su propio renglón.
                if ui.available_width() < 880.0 {
                    let w = ui.available_width();
                    ui.allocate_ui(vec2(w, 44.0), |ui| self.main_sliders(ui, w));
                    ui.horizontal(|ui| self.main_buttons(ui));
                } else {
                    let full = ui.available_rect_before_wrap();
                    ui.horizontal(|ui| {
                        let used = self.buttons_width(ui);
                        let w = (full.width() - used - 12.0).min(620.0);
                        ui.allocate_ui_with_layout(vec2(w, 52.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(w);
                            self.main_sliders(ui, w);
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let r = ui.max_rect();
                            let start = r.right() - used;
                            let b = UiBuilder::new()
                                .max_rect(Rect::from_min_max(pos2(start, r.top()), r.max))
                                .layout(Layout::left_to_right(Align::Center));
                            ui.scope_builder(b, |ui| self.main_buttons(ui));
                        });
                    });
                }
            }
            _ => self.mode_bar(ui),
        }
    }

    fn main_sliders(&mut self, ui: &mut Ui, w: f32) {
        ui.horizontal(|ui| {
            let half = (w - 8.0) / 2.0;
            let Studio { editor: Some(e), prefs, .. } = &mut self.studio else { return };
            let brush = e.tool.brush_mode();
            let (mut size, mut alpha, has_size) = match (brush, e.tool) {
                (Some(m), _) => {
                    let b = prefs.brushes.current(m);
                    (b.size, b.opacity, true)
                }
                (_, Tool::Shape) => (prefs.shape_width, prefs.shape_opacity, true),
                (_, Tool::Gradient) => (1.0, prefs.gradient_opacity, false),
                (_, Tool::Bucket) => (1.0, prefs.fill_opacity, false),
                _ => (1.0, 1.0, false),
            };
            let has_alpha = has_size || matches!(e.tool, Tool::Gradient | Tool::Bucket);
            let mut slot = |on: bool, f: &mut dyn FnMut(&mut Ui) -> bool| {
                ui.allocate_ui(vec2(half, 44.0), |ui| {
                    ui.set_width(half);
                    ui.add_enabled_ui(on, |ui| f(ui)).inner
                })
                .inner
            };
            let b = Bar { min: MIN_SIZE, max: MAX_SIZE, curved: true };
            let shown = if has_size { format!("{size:.0} px") } else { "—".into() };
            let resized = slot(has_size, &mut |ui| {
                let r = bar_slider(ui, "Grosor", &mut size, b, &shown);
                size = size.round();
                r.changed()
            });
            let faded = slot(has_alpha, &mut |ui| {
                let shown = if has_alpha { format!("{:.0} %", alpha * 100.0) } else { "—".into() };
                bar_slider(ui, "Opacidad", &mut alpha, Bar { min: 0.01, max: 1.0, curved: false }, &shown).changed()
            });
            if resized {
                self.size_preview = Some(std::time::Instant::now());
            }
            if resized || faded {
                match (brush, e.tool) {
                    (Some(m), _) => prefs.brushes.edit(m, |b| (b.size, b.opacity) = (size, alpha)),
                    (_, Tool::Shape) => (prefs.shape_width, prefs.shape_opacity) = (size, alpha),
                    (_, Tool::Gradient) => prefs.gradient_opacity = alpha,
                    (_, Tool::Bucket) => prefs.fill_opacity = alpha,
                    _ => {}
                }
            }
        });
    }

    fn bar_items(&self) -> [(Icon, &'static str); 9] {
        let e = self.studio.editor.as_ref();
        let tool = e.map_or(Tool::Brush, |e| e.tool);
        let (icon, label) = if tool == Tool::Eraser { (Icon::Eraser, "Goma") } else { (Icon::Brush, "Pincel") };
        [
            (icon, label),
            (Icon::Tools, "Herramientas"),
            (Icon::Sliders, "Ajustes"),
            (Icon::Circle, "Color"),
            (Icon::Hide, "Ocultar"),
            (Icon::Undo, "Deshacer"),
            (Icon::Redo, "Rehacer"),
            (Icon::Layers, "Capas"),
            (Icon::Gallery, "Galería"),
        ]
    }
    fn buttons_width(&self, ui: &Ui) -> f32 {
        let wide = |s: &str| ui.painter().layout_no_wrap(s.into(), text(12.0), Color32::WHITE).size().x + 10.0;
        self.bar_items().iter().map(|(_, l)| wide(l).max(54.0) + 4.0).sum()
    }

    fn main_buttons(&mut self, ui: &mut Ui) {
        let Some(e) = &self.studio.editor else { return };
        let (tool, undo, redo) = (e.tool, e.can_undo(), e.can_redo());
        let (color, items) = (self.studio.prefs.color, self.bar_items());
        for (i, (icon, label)) in items.into_iter().enumerate() {
            let selected = match i {
                0 => matches!(tool, Tool::Brush | Tool::Eraser),
                1 => self.is_open(Popup::Tools) || self.is_open(Popup::Filters) || self.is_open(Popup::Canvas) || self.is_open(Popup::Trace),
                2 => self.is_open(Popup::Settings),
                3 => self.studio.prefs.color_open,
                7 => self.studio.prefs.layers_open,
                _ => false,
            };
            // Los paneles abiertos se marcan suave: el acento es de la herramienta en uso.
            let strong = i == 0 && selected;
            let enabled = !matches!((i, undo, redo), (5, false, _) | (6, _, false));
            // Fuera del pincel y la goma, el botón de herramientas muestra cuál está en uso.
            let (icon, label2) = if i == 1 && !matches!(tool, Tool::Brush | Tool::Eraser) {
                (crate::ui::panels::tool_icon(tool), label)
            } else {
                (icon, label)
            };
            let r = ui.add_enabled_ui(enabled, |ui| {
                if selected && !strong {
                    let w = tool_width(ui, label2);
                    let at = Rect::from_min_size(ui.cursor().min, vec2(w, 52.0));
                    ui.painter().rect_filled(at, RADIUS, pal(ui).fill);
                }
                tool_button(ui, icon, label2, strong, 54.0)
            });
            let r = r.inner;
            if i == 3 {
                let c = pos2(r.rect.center().x, r.rect.top() + 19.0);
                ui.painter().circle(c, 11.5, Color32::from_rgb(color[0], color[1], color[2]), Stroke::new(2.0, pal(ui).ink));
                ui.painter().circle_stroke(c, 9.6, Stroke::new(1.2, pal(ui).raised));
            }
            match i {
                1 => {
                    for p in [Popup::Tools, Popup::Filters, Popup::Canvas, Popup::Trace] {
                        self.anchors.insert(p, r.rect);
                    }
                }
                2 => {
                    self.anchors.insert(Popup::Settings, r.rect);
                }
                _ => {}
            }
            if !r.clicked() {
                continue;
            }
            match i {
                0 => {
                    if let Some(e) = self.editor() {
                        e.toggle_eraser();
                    }
                }
                1 => self.toggle_popup(Popup::Tools),
                2 => self.toggle_popup(Popup::Settings),
                3 => {
                    let v = !self.studio.prefs.color_open;
                    self.studio.prefs.color_open = v;
                    self.last_panel_layers = false;
                    self.one_panel(ui.ctx());
                }
                4 => {
                    self.hidden_ui = true;
                    self.popup = Popup::None;
                }
                5 => {
                    if let Some(e) = self.editor() {
                        e.undo();
                    }
                }
                6 => {
                    if let Some(e) = self.editor() {
                        e.redo();
                    }
                }
                7 => {
                    let v = !self.studio.prefs.layers_open;
                    self.studio.prefs.layers_open = v;
                    self.last_panel_layers = true;
                    self.one_panel(ui.ctx());
                }
                _ => self.leave_editor(false),
            }
        }
    }

    /// En ventanas bajas, abrir un panel cierra el otro.
    fn one_panel(&mut self, ctx: &egui::Context) {
        let pr = &mut self.studio.prefs;
        if pr.color_open && pr.layers_open && ctx.content_rect().height() - 62.0 < BOTH_PANELS {
            if self.last_panel_layers {
                pr.color_open = false;
            } else {
                pr.layers_open = false;
            }
        }
    }

    fn side_column(&mut self, root: &mut Ui) {
        self.one_panel(&root.ctx().clone());
        let drawing = self.studio.editor.as_ref().is_some_and(|e| matches!(e.mode, Mode::Draw | Mode::Text(_)));
        let (color, layers) = (self.studio.prefs.color_open && drawing, self.studio.prefs.layers_open && drawing);
        if !color && !layers {
            return;
        }
        let p = pal(root);
        Panel::right("columna")
            .exact_size(COLUMN)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.panel).inner_margin(Margin::symmetric(12, 8)))
            .show(root, |ui| {
                if color {
                    self.color_panel(ui, layers);
                }
                if color && layers {
                    ui.add_space(4.0);
                    let r = ui.available_rect_before_wrap();
                    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, p.line));
                    ui.add_space(6.0);
                }
                if layers {
                    self.layers_panel(ui);
                }
            });
    }

    // ---- Botones sobre el lienzo ----

    fn title_chip(&mut self, ctx: &egui::Context, rect: Rect) {
        let state = self.studio.save_state();
        // Un fallo al guardar sí se muestra siempre.
        let chip = Rect::from_min_size(rect.min, vec2(290.0, 72.0));
        if state != SaveState::Failed && self.tall_popup.is_some_and(|r| r.intersects(chip)) {
            return;
        }
        let Some(e) = &self.studio.editor else { return };
        let title = e.art.title.clone();
        let (icon, note) = match state {
            SaveState::Saved => (Icon::Check, "Guardado"),
            SaveState::Pending | SaveState::Saving => (Icon::Save, "Guardando…"),
            SaveState::Failed => (Icon::Close, "Sin guardar"),
        };
        let mut retry = false;
        Area::new(Id::unique("titulo")).fade_in(false).order(Order::Middle).fixed_pos(rect.min + vec2(10.0, 10.0)).show(ctx, |ui| {
            let p = pal(ui);
            Frame::new().fill(p.panel).corner_radius(RADIUS).inner_margin(Margin::symmetric(12, 7)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    // Con poco ancho, el aviso y su botón importan más que el nombre.
                    if state != SaveState::Failed || rect.width() > 760.0 {
                        let g = fit_text(ui, &title, bold(14.0), p.ink, 170.0);
                        ui.label(g);
                    }
                    let c = if state == SaveState::Failed { p.danger } else { p.ink2 };
                    let (r, _) = ui.allocate_exact_size(vec2(15.0, 18.0), Sense::hover());
                    icons::paint(ui.painter(), icon, r.center(), 15.0, c);
                    ui.label(egui::RichText::new(note).size(13.0).color(c));
                    if state == SaveState::Failed {
                        retry = action_button(ui, None, "Reintentar", Kind::Normal).clicked();
                    }
                });
            });
        });
        if retry {
            self.studio.save_now();
        }
    }

    fn top_right(&mut self, ctx: &egui::Context, rect: Rect) {
        let e = self.studio.editor.as_ref();
        if !e.is_some_and(|e| matches!(e.mode, Mode::Draw)) {
            return;
        }
        if self.tall_popup.is_some_and(|r| r.top() < rect.top() + 72.0) {
            return;
        }
        let selecting = e.is_some_and(|e| e.doc.selection.is_some());
        let guide = e.is_some_and(|e| e.guide != Guide::None);
        Area::new(Id::unique("arriba")).fade_in(false)
            .order(Order::Middle)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(rect.right_top() + vec2(-10.0, 10.0))
            .show(ctx, |ui| {
                let p = pal(ui);
                Frame::new().fill(p.panel).corner_radius(CornerRadius::same(14)).inner_margin(4).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.horizontal(|ui| {
                        for (icon, label, popup, on) in [
                            (Icon::Select, "Selección", Popup::Selection, selecting),
                            (Icon::Steady, "Pulso", Popup::Steady, false),
                            (Icon::Ruler, "Reglas", Popup::Guides, guide),
                            (Icon::View, "Vista", Popup::View, false),
                            (Icon::Export, "Exportar", Popup::Export, false),
                        ] {
                            let open = self.is_open(popup);
                            if open || on {
                                let at = Rect::from_min_size(ui.cursor().min, vec2(tool_width(ui, label), 52.0));
                                ui.painter().rect_filled(at, RADIUS, p.fill);
                            }
                            let r = tool_button(ui, icon, label, false, 54.0);
                            self.anchors.insert(popup, r.rect);
                            if r.clicked() {
                                self.toggle_popup(popup);
                            }
                        }
                    });
                });
            });
    }

    fn show_ui_button(&mut self, ctx: &egui::Context, rect: Rect) {
        Area::new(Id::unique("mostrar")).fade_in(false)
            .order(Order::Middle)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(rect.right_bottom() - vec2(12.0, 12.0))
            .show(ctx, |ui| {
                let p = pal(ui);
                Frame::new().fill(p.panel).corner_radius(RADIUS).inner_margin(3).show(ui, |ui| {
                    if tool_button(ui, Icon::Show, "Mostrar", false, 54.0).clicked() {
                        self.hidden_ui = false;
                    }
                });
            });
    }

    // ---- Pistas de la primera vez ----

    fn hints(&mut self, ctx: &egui::Context, rect: Rect) {
        const HINTS: [(&str, &str); 3] = [
            ("Aquí eliges con qué dibujar", "«Ajustes» abre los pinceles. «Herramientas» tiene el bote, el lazo, los filtros y todo lo demás."),
            ("Muévete por el lienzo", "Rueda del ratón para acercar. Mantén la barra espaciadora y arrastra para mover."),
            ("No hace falta guardar", "Tu dibujo se guarda solo mientras dibujas. Lo encuentras siempre en la Galería."),
        ];
        let drawing = self.studio.editor.as_ref().is_some_and(|e| matches!(e.mode, Mode::Draw));
        if self.studio.prefs.hints_done || self.popup != Popup::None || self.modal.is_open() || !drawing {
            return;
        }
        let (title, body) = HINTS[self.hint.min(2)];
        Area::new(Id::unique("pistas")).fade_in(false)
            .order(Order::Middle)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(rect.left_bottom() + vec2(12.0, -12.0))
            .show(ctx, |ui| {
                super::floating_frame(ui).show(ui, |ui| {
                    ui.set_width(330.0);
                    ui.label(egui::RichText::new(title).font(bold(16.0)));
                    ui.label(egui::RichText::new(body).color(pal(ui).ink2));
                    ui.horizontal(|ui| {
                        let last = self.hint >= 2;
                        if action_button(ui, None, if last { "Entendido" } else { "Siguiente" }, Kind::Primary).clicked() {
                            self.hint += 1;
                            self.studio.prefs.hints_done = last;
                        }
                        if !last && action_button(ui, None, "Cerrar pistas", Kind::Normal).clicked() {
                            self.studio.prefs.hints_done = true;
                        }
                        ui.label(egui::RichText::new(format!("{} de 3", self.hint.min(2) + 1)).color(pal(ui).ink2));
                    });
                });
            });
    }

    pub fn export_choice(&mut self, f: FileFor) {
        self.popup = Popup::None;
        self.ask_file(f);
    }
}

fn tool_width(ui: &Ui, label: &str) -> f32 {
    (ui.painter().layout_no_wrap(label.into(), text(12.0), Color32::WHITE).size().x + 10.0).max(54.0)
}

fn pt(e: &Editor, c: (f32, f32)) -> Pos2 {
    let s = e.to_screen(c);
    pos2(s.0 / e.viewport.ppp, s.1 / e.viewport.ppp)
}

/// Línea visible sobre cualquier color.
fn two_tone(p: &egui::Painter, pts: Vec<Pos2>, closed: bool) {
    for (w, c) in [(3.2, Color32::from_white_alpha(200)), (1.4, Color32::from_rgb(16, 78, 84))] {
        let s = Stroke::new(w, c);
        p.add(if closed { Shape::closed_line(pts.clone(), s) } else { Shape::line(pts.clone(), s) });
    }
}
fn knob(p: &egui::Painter, c: Pos2, spin: bool) {
    p.circle(c, if spin { 11.0 } else { 7.5 }, Color32::WHITE, Stroke::new(2.0, Color32::from_rgb(16, 78, 84)));
    if spin {
        icons::paint(p, Icon::RotateR, c, 14.0, Color32::from_rgb(16, 78, 84));
    }
}
fn handles(p: &egui::Painter, s: &[Pos2; 4]) {
    for i in 0..4 {
        if s[i].distance(s[(i + 1) % 4]) > 60.0 {
            knob(p, s[i] + (s[(i + 1) % 4] - s[i]) / 2.0, false);
        }
        knob(p, s[i], false);
    }
}

fn guide_overlay(p: &egui::Painter, e: &Editor, editing: bool) {
    let far = (e.size().0 + e.size().1) as f32;
    let ray = |c: (f32, f32), deg: f32, both: bool| {
        let (s, k) = deg.to_radians().sin_cos();
        let a = if both { (c.0 - k * far, c.1 - s * far) } else { c };
        [pt(e, a), pt(e, (c.0 + k * far, c.1 + s * far))]
    };
    let line = |v: [Pos2; 2]| {
        p.line_segment(v, Stroke::new(2.6, Color32::from_white_alpha(110)));
        p.line_segment(v, Stroke::new(1.2, Color32::from_rgba_unmultiplied(0, 110, 120, 190)));
    };
    let mid = (e.size().0 as f32 / 2.0, e.size().1 as f32 / 2.0);
    match e.guide {
        Guide::None => {}
        Guide::Line { angle } => {
            let (s, k) = angle.to_radians().sin_cos();
            let step = e.size().0.min(e.size().1) as f32 / 6.0;
            for i in -6..=6 {
                line(ray((mid.0 - s * step * i as f32, mid.1 + k * step * i as f32), angle, true));
            }
        }
        Guide::Radial { cx, cy } => (0..12).for_each(|i| line(ray((cx, cy), i as f32 * 30.0, false))),
        Guide::Circle { cx, cy } => {
            let step = e.size().0.min(e.size().1) as f32 / 8.0;
            for i in 1..=6 {
                let c = pt(e, (cx, cy));
                let r = step * i as f32 * e.view.scale / e.viewport.ppp;
                p.circle_stroke(c, r, Stroke::new(2.6, Color32::from_white_alpha(110)));
                p.circle_stroke(c, r, Stroke::new(1.2, Color32::from_rgba_unmultiplied(0, 110, 120, 190)));
            }
        }
        Guide::Mirror { cx, cy, angle } => line(ray((cx, cy), angle, true)),
        Guide::Kaleidoscope { cx, cy, n, .. } => {
            (0..n).for_each(|i| line(ray((cx, cy), 360.0 / n as f32 * i as f32 - 90.0, false)));
        }
    }
    if editing && let Some(c) = guide_center(&e.guide) {
        let c = pt(e, c);
        p.circle(c, 13.0, Color32::WHITE, Stroke::new(2.0, Color32::from_rgb(16, 78, 84)));
        icons::paint(p, Icon::Transform, c, 17.0, Color32::from_rgb(16, 78, 84));
    }
}
