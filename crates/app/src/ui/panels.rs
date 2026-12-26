//! Paneles emergentes y barras de los modos con Aceptar y Cancelar.
use crate::app::{App, FileFor};
use crate::icons::{self, Icon};
use crate::model::{
    editor::{FONTS, Mode, Tool},
    studio::Studio,
    transform as tf,
};
use crate::theme::{RADIUS, bold, pal, text};
use crate::ui::{BRUSH_SAMPLE, floating_frame, modals::Modal};
use crate::widgets::*;
use eframe::egui::{
    self, Align, Align2, Area, Color32, Id, Layout, Order, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    pos2, vec2,
};
use trazo_brush::{BrushMode, BrushPreset, Guide};
use trazo_io::ExportFormat;
use trazo_tools::{CanvasOp, Filter, MaskOp, Reference, Shape};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Popup {
    None,
    Tools,
    Settings,
    Filters,
    Canvas,
    Trace,
    Selection,
    Steady,
    Guides,
    View,
    Export,
}

pub fn tool_icon(t: Tool) -> Icon {
    match t {
        Tool::Brush => Icon::Brush,
        Tool::Eraser => Icon::Eraser,
        Tool::Smudge => Icon::Smudge,
        Tool::Blur => Icon::Blur,
        Tool::Transform => Icon::Transform,
        Tool::Wand => Icon::Wand,
        Tool::Lasso => Icon::Lasso,
        Tool::Select => Icon::Select,
        Tool::Bucket => Icon::Bucket,
        Tool::Shape => Icon::Shapes,
        Tool::Gradient => Icon::Gradient,
        Tool::Text => Icon::Text,
        Tool::Picker => Icon::Picker,
    }
}

fn note(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(13.5).color(pal(ui).ink2));
}
fn px(v: f32) -> String {
    format!("{v:.0} px")
}
fn deg(v: f32) -> String {
    format!("{v:.0}°")
}
const fn bar(min: f32, max: f32) -> Bar {
    Bar { min, max, curved: false }
}

impl App {
    pub fn show_popup(&mut self, ctx: &egui::Context) {
        let which = self.popup;
        self.tall_popup = None;
        let Some(anchor) = self.anchors.get(&which).copied() else {
            if which != Popup::None && !matches!(self.studio.editor.as_ref().map(|e| &e.mode), Some(Mode::Draw)) {
                self.popup = Popup::None;
            }
            return;
        };
        let area = self.canvas_rect.shrink(8.0);
        let below = anchor.center().y < area.center().y;
        let brush = self.studio.editor.as_ref().is_some_and(|e| e.tool.brush_mode().is_some());
        let width = match which {
            Popup::Tools => 418.0,
            Popup::Settings if brush => 590.0,
            Popup::Filters => 440.0,
            Popup::Settings => 320.0,
            _ => 300.0,
        };
        let width = f32::min(width, area.width() - 26.0);
        let (top, bottom) = if below { (anchor.bottom() + 10.0, area.bottom()) } else { (area.top(), area.bottom()) };
        let x = (anchor.center().x - (width + 26.0) / 2.0).clamp(area.left(), (area.right() - width - 26.0).max(area.left()));
        let (pivot, y) = if below { (Align2::LEFT_TOP, top) } else { (Align2::LEFT_BOTTOM, bottom) };
        if let Some(e) = self.editor() {
            e.guide_edit = which == Popup::Guides;
        }
        let shown = Area::new(Id::unique(("panel", which))).fade_in(false).order(Order::Foreground).pivot(pivot).fixed_pos(pos2(x, y)).show(ctx, |ui| {
            floating_frame(ui).show(ui, |ui| {
                ui.set_width(width);
                let max = bottom - top - 26.0;
                // Sin esto, egui corta el panel a 400 puntos aunque sobre pantalla.
                ui.set_max_height(max);
                if which == Popup::Settings && brush {
                    return self.brush_panel(ui, max);
                }
                ScrollArea::vertical().max_height(max).show(ui, |ui| {
                    ui.set_width(width);
                    match which {
                        Popup::Tools => self.tools_panel(ui),
                        Popup::Settings => self.tool_settings(ui),
                        Popup::Filters => self.filters_panel(ui),
                        Popup::Canvas => self.canvas_panel(ui),
                        Popup::Trace => self.trace_panel(ui),
                        Popup::Selection => self.selection_panel(ui),
                        Popup::Steady => self.steady_panel(ui),
                        Popup::Guides => self.guides_panel(ui),
                        Popup::View => self.view_panel(ui),
                        Popup::Export => self.export_panel(ui),
                        Popup::None => {}
                    }
                });
            });
        });
        self.tall_popup = (!below).then_some(shown.response.rect);
        if self.popup != Popup::Guides
            && let Some(e) = self.editor()
        {
            e.guide_edit = false;
        }
    }

    fn tools_panel(&mut self, ui: &mut Ui) {
        let current = self.studio.editor.as_ref().map(|e| e.tool);
        let w = (ui.available_width() - 4.0 * 4.0) / 5.0;
        enum Item {
            Use(Tool),
            Open(Popup),
        }
        use Item::{Open, Use};
        let items = [
            Use(Tool::Transform), Use(Tool::Wand), Use(Tool::Lasso), Use(Tool::Select), Open(Popup::Filters),
            Use(Tool::Brush), Use(Tool::Eraser), Use(Tool::Smudge), Use(Tool::Blur), Use(Tool::Bucket),
            Use(Tool::Shape), Use(Tool::Gradient), Use(Tool::Text), Use(Tool::Picker), Open(Popup::Canvas),
        ];
        ui.spacing_mut().item_spacing = vec2(4.0, 6.0);
        for row in items.chunks(5) {
            ui.horizontal(|ui| {
                for it in row {
                    let (icon, label, on) = match it {
                        Use(t) => (tool_icon(*t), t.label(), current == Some(*t)),
                        Open(Popup::Filters) => (Icon::Filter, "Filtros", false),
                        Open(_) => (Icon::Canvas, "Lienzo", false),
                    };
                    if tool_button(ui, icon, label, on, w).clicked() {
                        match it {
                            Open(p) => self.popup = *p,
                            Use(t) => {
                                if let Some(e) = self.editor() {
                                    e.set_tool(*t);
                                }
                                // Las que se ajustan antes de usarse muestran sus opciones de una vez.
                                let options = matches!(t, Tool::Shape | Tool::Gradient);
                                self.popup = if options { Popup::Settings } else { Popup::None };
                            }
                        }
                    }
                }
            });
        }
        if row_button(ui, Icon::Gallery, "Calcar una imagen", false).clicked() {
            self.popup = Popup::Trace;
        }
    }

    // ---- Pinceles ----

    fn brush_panel(&mut self, ui: &mut Ui, max: f32) {
        let ctx = self.ctx.clone();
        let Studio { editor: Some(e), prefs, .. } = &mut self.studio else { return };
        let Some(mode) = e.tool.brush_mode() else { return };
        let groups = prefs.brushes.groups(mode);
        let current = prefs.brushes.current(mode);
        let ink = pal(ui).ink;
        let height = max.min(430.0);
        let mut save = false;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(262.0, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(262.0);
                let arrive = just_changed(ui, "pincel elegido", mode as u64);
                ScrollArea::vertical().id_salt("pinceles").auto_shrink([false, false]).max_height(height).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for (cat, list) in &groups {
                        section(ui, cat);
                        for b in list {
                            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width() - 6.0, 52.0), Sense::click());
                            let on = b.id == current.id;
                            if on && arrive {
                                ui.scroll_to_rect_animation(rect, Some(Align::Center), egui::style::ScrollAnimation::none());
                            }
                            let p = pal(ui);
                            let bg = if on { p.fill } else if r.hovered() { p.hover } else { p.raised };
                            ui.painter().rect_filled(rect, RADIUS, bg);
                            if on {
                                ui.painter().rect_stroke(rect, RADIUS, Stroke::new(2.0, p.ink), StrokeKind::Inside);
                            }
                            if ui.is_rect_visible(rect) {
                                let t = self.tex.brush(&ctx, b, ink);
                                let at = Rect::from_min_size(
                                    pos2(rect.right() - BRUSH_SAMPLE.x - 4.0, rect.center().y - BRUSH_SAMPLE.y / 2.0),
                                    BRUSH_SAMPLE,
                                );
                                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                                ui.painter().image(t.id(), at, uv, Color32::WHITE);
                            }
                            let mut job = egui::text::LayoutJob::simple(b.name.clone(), text(14.0), p.ink, 88.0);
                            job.wrap.max_rows = 2;
                            let g = ui.painter().layout_job(job);
                            ui.painter().galley(pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, p.ink);
                            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &b.name));
                            if r.clicked() {
                                prefs.brushes.select(mode, &b.id);
                            }
                        }
                    }
                });
            });
            ui.add_space(4.0);
            ui.vertical(|ui| {
                let w = ui.available_width();
                ScrollArea::vertical().id_salt("ajustes").auto_shrink([false, false]).max_height(height).show(ui, |ui| {
                    ui.set_width(w - 8.0);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(RichText::new(&current.name).font(bold(17.0)));
                    let mut b = current.clone();
                    brush_settings(ui, &mut b);
                    if b != current {
                        prefs.brushes.edit(mode, |x| *x = b);
                    }
                    ui.add_space(6.0);
                    save = row_button(ui, Icon::Star, "Guardar como pincel mío", false).clicked();
                    ui.add_enabled_ui(prefs.brushes.is_tweaked(mode), |ui| {
                        if row_button(ui, Icon::Restore, "Volver a como venía", false).clicked() {
                            prefs.brushes.reset(mode);
                        }
                    });
                    if prefs.brushes.is_own(&current.id) && row_button(ui, Icon::Trash, "Borrar este pincel", false).clicked() {
                        prefs.brushes.delete_own(&current.id);
                    }
                });
            });
        });
        if save {
            self.modal = Modal::SaveBrush(mode, format!("{} mío", current.name));
        }
    }

    // ---- Ajustes de las demás herramientas ----

    fn tool_settings(&mut self, ui: &mut Ui) {
        let Studio { editor: Some(e), prefs, .. } = &mut self.studio else { return };
        ui.label(RichText::new(e.tool.label()).font(bold(17.0)));
        match e.tool {
            Tool::Bucket | Tool::Wand => {
                let o = &mut prefs.fill;
                percent_slider(ui, "Parecido del color", &mut o.tolerance);
                if e.tool == Tool::Bucket {
                    let s = px(o.expand);
                    bar_slider(ui, "Meterse bajo la línea", &mut o.expand, bar(0.0, 10.0), &s);
                }
                let mut gap = o.gap as f32;
                let s = if o.gap == 0 { "No".into() } else { px(gap) };
                if bar_slider(ui, "Cerrar huecos", &mut gap, bar(0.0, 30.0), &s).changed() {
                    o.gap = gap.round() as u32;
                }
                switch(ui, "Solo la zona que tocas", &mut o.contiguous);
                section(ui, "Se fija en");
                segmented(ui, &mut o.reference, &[(Reference::Canvas, "Todo el dibujo"), (Reference::ActiveLayer, "Esta capa")]);
                if e.tool == Tool::Bucket {
                    note(ui, "Si la línea está en otra capa, rellena en una capa de abajo para no taparla.");
                } else {
                    mask_ops(ui, &mut e.mask_op);
                }
            }
            Tool::Lasso | Tool::Select => {
                if e.tool == Tool::Select {
                    segmented(ui, &mut e.ellipse, &[(false, "Rectángulo"), (true, "Óvalo")]);
                } else {
                    note(ui, "Rodea lo que quieras seleccionar. Un toque quita la selección.");
                }
                mask_ops(ui, &mut e.mask_op);
            }
            Tool::Shape => {
                let sides = match prefs.shape {
                    Shape::Polygon { sides } => sides,
                    Shape::Star { points } => points,
                    _ => 5,
                };
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 16.0) / 5.0;
                    for (icon, name, s) in [
                        (Icon::Line, "Línea", Shape::Line),
                        (Icon::Rect, "Cuadro", Shape::Rect),
                        (Icon::Ellipse, "Óvalo", Shape::Ellipse),
                        (Icon::Polygon, "Polígono", Shape::Polygon { sides }),
                        (Icon::Star, "Estrella", Shape::Star { points: sides }),
                    ] {
                        let on = std::mem::discriminant(&s) == std::mem::discriminant(&prefs.shape);
                        if tool_button(ui, icon, name, on, w).clicked() {
                            prefs.shape = s;
                        }
                    }
                });
                let mut n = sides as f32;
                match &mut prefs.shape {
                    Shape::Polygon { sides } => {
                        let s = format!("{n:.0}");
                        bar_slider(ui, "Lados", &mut n, bar(3.0, 12.0), &s);
                        *sides = n.round() as u8;
                    }
                    Shape::Star { points } => {
                        let s = format!("{n:.0}");
                        bar_slider(ui, "Puntas", &mut n, bar(3.0, 12.0), &s);
                        *points = n.round() as u8;
                    }
                    _ => {}
                }
                if prefs.shape != Shape::Line {
                    segmented(ui, &mut prefs.shape_filled, &[(false, "Contorno"), (true, "Rellena")]);
                }
                note(ui, "Mantén Shift para que salga pareja.");
            }
            Tool::Gradient => {
                segmented(ui, &mut prefs.gradient_radial, &[(false, "Recto"), (true, "Circular")]);
                section(ui, "Del color actual a");
                segmented(ui, &mut prefs.gradient_to_transparent, &[(true, "Transparente"), (false, "Color anterior")]);
                note(ui, "Arrastra en el lienzo: donde empiezas y donde terminas marcan el degradado.");
            }
            Tool::Text => note(ui, "Toca el lienzo donde quieras escribir."),
            Tool::Picker => note(ui, "Toca un color del dibujo para usarlo. También puedes mantener Alt con cualquier herramienta."),
            _ => {}
        }
    }

    fn filters_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Filtros").font(bold(17.0)));
        note(ui, "Cambian la capa en la que estás. Podrás ajustarlos antes de aceptar.");
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        let w = (ui.available_width() - 6.0) / 2.0;
        for row in Filter::defaults().chunks(2) {
            ui.horizontal(|ui| {
                for f in row {
                    let p = pal(ui);
                    let (rect, r) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
                    ui.painter().rect_filled(rect, RADIUS, if r.hovered() { p.hover } else { p.raised });
                    let g = fit_text(ui, f.label(), text(14.0), p.ink, w - 20.0);
                    ui.painter().galley(pos2(rect.left() + 12.0, rect.center().y - g.size().y / 2.0), g, p.ink);
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, f.label()));
                    if r.clicked() {
                        self.popup = Popup::None;
                        if let Some(e) = self.editor() {
                            e.start_filter(f.clone());
                        }
                    }
                }
            });
        }
    }

    fn trace_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Calcar una imagen").font(bold(17.0)));
        let Some(e) = &mut self.studio.editor else { return };
        let Some(i) = e.trace_index() else {
            note(ui, "Queda tenue debajo de tu dibujo para repasarla. Solo la ves tú: no sale al exportar.");
            if action_button(ui, Some(Icon::Import), "Elegir imagen", Kind::Primary).clicked() {
                self.popup = Popup::None;
                self.ask_file(FileFor::Trace);
            }
            return;
        };
        note(ui, "Solo la ves tú: no sale al exportar.");
        let (mut opacity, visible) = (e.doc.layers[i].opacity, e.doc.layers[i].visible);
        let shown = format!("{:.0} %", opacity * 100.0);
        let r = bar_slider(ui, "Qué tanto se ve", &mut opacity, bar(0.05, 1.0), &shown);
        if r.changed() {
            e.apply_live("calcar", |d| (d.layers[i].opacity, d.layers[i].visible) = (opacity, true));
        }
        if r.drag_stopped() || r.clicked() {
            e.end_coalesce();
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut show = visible;
        if switch(ui, "Mostrar la imagen", &mut show).changed() || show != visible {
            e.apply(|d| d.layers[i].visible = show);
        }
        // «Mover» va al final: ahí cae un doble toque en «Calcar una imagen», y no borra nada.
        if row_button(ui, Icon::Import, "Elegir otra imagen", false).clicked() {
            self.popup = Popup::None;
            self.ask_file(FileFor::Trace);
        } else if row_button(ui, Icon::Trash, "Quitar la imagen", false).clicked() {
            e.remove_trace();
            self.popup = Popup::None;
        } else if row_button(ui, Icon::Transform, "Mover o cambiar el tamaño", false).clicked() {
            e.move_trace();
            self.popup = Popup::None;
        }
    }

    fn canvas_panel(&mut self, ui: &mut Ui) {
        let Some(e) = &mut self.studio.editor else { return };
        let (w, h) = e.size();
        ui.label(RichText::new("Lienzo").font(bold(17.0)));
        note(ui, &format!("Mide {w} × {h} px. Estos cambios afectan a todas las capas."));
        let mut close = true;
        if row_button(ui, Icon::Canvas, "Recortar o agrandar los bordes", false).clicked() {
            e.start_crop();
        } else if row_button(ui, Icon::Fit, "Cambiar el tamaño del dibujo", false).clicked() {
            self.modal = Modal::Resize { w: w.to_string(), h: h.to_string(), size: (w, h) };
        } else if row_button(ui, Icon::RotateL, "Girar a la izquierda", false).clicked() {
            e.canvas_op(CanvasOp::RotateCcw);
        } else if row_button(ui, Icon::RotateR, "Girar a la derecha", false).clicked() {
            e.canvas_op(CanvasOp::RotateCw);
        } else if row_button(ui, Icon::FlipH, "Voltear de lado", false).clicked() {
            e.canvas_op(CanvasOp::FlipH);
        } else if row_button(ui, Icon::FlipV, "Voltear de cabeza", false).clicked() {
            e.canvas_op(CanvasOp::FlipV);
        } else if row_button(ui, Icon::Import, "Poner una imagen en otra capa", false).clicked() {
            self.popup = Popup::None;
            return self.ask_file(FileFor::Layer);
        } else {
            close = false;
        }
        if close {
            self.popup = Popup::None;
        }
    }

    fn selection_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Selección").font(bold(17.0)));
        let Studio { editor: Some(e), prefs, clip, .. } = &mut self.studio else { return };
        let has = e.doc.selection.is_some();
        if !has {
            note(ui, "Elige una zona para trabajar solo en ella.");
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let w = (ui.available_width() - 8.0) / 3.0;
            for t in [Tool::Lasso, Tool::Select, Tool::Wand] {
                if tool_button(ui, tool_icon(t), t.label(), e.tool == t, w).clicked() {
                    e.set_tool(t);
                    self.popup = Popup::None;
                }
            }
        });
        ui.spacing_mut().item_spacing.y = 2.0;
        if row_button(ui, Icon::Select, "Seleccionar todo", false).clicked() {
            e.select_all();
        }
        if row_button(ui, Icon::Brush, "Seleccionar lo pintado en la capa", false).clicked() {
            e.select_painted();
        }
        let mut copy = None;
        let mut close = false;
        ui.add_enabled_ui(has, |ui| {
            if row_button(ui, Icon::None, "Quitar la selección", false).clicked() {
                e.select(None);
                close = true;
            }
            if row_button(ui, Icon::Merge, "Invertir", false).clicked() {
                e.invert_selection();
            }
            ui.horizontal(|ui| {
                if action_button(ui, Some(Icon::Plus), "Agrandar", Kind::Normal).clicked() {
                    e.grow_selection(4.0);
                }
                if action_button(ui, Some(Icon::Minus), "Encoger", Kind::Normal).clicked() {
                    e.grow_selection(-4.0);
                }
            });
            ui.add_space(3.0);
            if row_button(ui, Icon::Bucket, "Rellenar con el color actual", false).clicked() {
                e.fill_selected(prefs.color);
            }
            if row_button(ui, Icon::Trash, "Borrar lo seleccionado", false).clicked() {
                e.delete_selected();
            }
        });
        let has_clip = clip.is_some();
        let mut paste = false;
        ui.horizontal(|ui| {
            if action_button(ui, None, "Copiar", Kind::Normal).clicked() {
                copy = Some(false);
            }
            if action_button(ui, None, "Cortar", Kind::Normal).clicked() {
                copy = Some(true);
            }
            paste = ui.add_enabled_ui(has_clip, |ui| action_button(ui, None, "Pegar", Kind::Normal)).inner.clicked();
        });
        if paste {
            self.popup = Popup::None;
            self.paste(None);
        }
        if let Some(cut) = copy {
            self.copy(cut);
        }
        if close {
            self.popup = Popup::None;
        }
    }

    fn steady_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Pulso firme").font(bold(17.0)));
        note(ui, "Suaviza el temblor de la mano. Con más, la línea sale más limpia y te sigue más despacio.");
        let mut v = self.studio.prefs.stabilizer as f32;
        let s = if v < 0.5 { "Apagado".into() } else { format!("{v:.0} de 10") };
        if bar_slider(ui, "Suavizado", &mut v, bar(0.0, 10.0), &s).changed() {
            self.studio.prefs.stabilizer = v.round() as u8;
        }
    }

    fn guides_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Reglas y simetría").font(bold(17.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Close, "Cerrar", false).clicked() {
                    self.popup = Popup::None;
                }
            });
        });
        let Some(e) = &mut self.studio.editor else { return };
        let (w, h) = e.size();
        let (cx, cy) = crate::model::editor::guide_center(&e.guide).unwrap_or((w as f32 / 2.0, h as f32 / 2.0));
        ui.spacing_mut().item_spacing = vec2(4.0, 6.0);
        let bw = (ui.available_width() - 8.0) / 3.0;
        let options = [
            (Icon::None, "Ninguna", Guide::None),
            (Icon::Line, "Rectas", Guide::Line { angle: 0.0 }),
            (Icon::Radial, "A un punto", Guide::Radial { cx, cy }),
            (Icon::Circle, "Círculos", Guide::Circle { cx, cy }),
            (Icon::Mirror, "Espejo", Guide::Mirror { cx, cy, angle: 90.0 }),
            (Icon::Kaleido, "Mandala", Guide::Kaleidoscope { cx, cy, n: 6, mirror: true }),
        ];
        for row in options.chunks(3) {
            ui.horizontal(|ui| {
                for (icon, name, g) in row {
                    let on = std::mem::discriminant(g) == std::mem::discriminant(&e.guide);
                    if tool_button(ui, *icon, name, on, bw).clicked() && !on {
                        e.guide = *g;
                    }
                }
            });
        }
        match &mut e.guide {
            Guide::Line { angle } | Guide::Mirror { angle, .. } => {
                let s = deg(*angle);
                bar_slider(ui, "Ángulo", angle, bar(0.0, 180.0), &s);
                *angle = (*angle / 5.0).round() * 5.0;
            }
            Guide::Kaleidoscope { n, mirror, .. } => {
                let mut v = *n as f32;
                let s = format!("{v:.0}");
                bar_slider(ui, "Repeticiones", &mut v, bar(2.0, 16.0), &s);
                *n = v.round() as u8;
                switch(ui, "Reflejar cada parte", mirror);
            }
            _ => {}
        }
        match e.guide {
            Guide::None => note(ui, "Ayudan a que las líneas salgan rectas, redondas o iguales de los dos lados."),
            Guide::Line { .. } => note(ui, "Tus trazos seguirán esta dirección."),
            _ => {
                note(ui, "Arrastra el círculo del lienzo para mover el centro. Al cerrar este panel queda fijo.");
                if row_button(ui, Icon::Fit, "Centrar en el lienzo", false).clicked() {
                    match &mut e.guide {
                        Guide::Radial { cx, cy }
                        | Guide::Circle { cx, cy }
                        | Guide::Mirror { cx, cy, .. }
                        | Guide::Kaleidoscope { cx, cy, .. } => (*cx, *cy) = (w as f32 / 2.0, h as f32 / 2.0),
                        _ => {}
                    }
                }
            }
        }
    }

    fn view_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Vista").font(bold(17.0)));
        note(ui, "Solo cambia cómo lo ves; el dibujo queda igual.");
        let (theme_icon, theme) = self.theme_icon();
        let Some(e) = &mut self.studio.editor else { return };
        let (vp, c) = (e.viewport, e.viewport.center());
        ui.horizontal(|ui| {
            if icon_button(ui, Icon::Minus, "Alejar", false).clicked() {
                e.view.zoom_around(&vp, c, 0.8);
            }
            let s = format!("{:.0} %", e.view.scale * 100.0);
            let r = ui.allocate_ui_with_layout(vec2(ui.available_width() - 52.0, 44.0), Layout::centered_and_justified(egui::Direction::TopDown), |ui| {
                ui.label(RichText::new(s).font(bold(16.0)));
            });
            let _ = r;
            if icon_button(ui, Icon::Plus, "Acercar", false).clicked() {
                e.view.zoom_around(&vp, c, 1.25);
            }
        });
        ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 8.0) / 3.0;
            if tool_button(ui, Icon::RotateL, "Girar", false, w).clicked() {
                e.view.rotate_around(&vp, c, -15f32.to_radians());
            }
            if tool_button(ui, Icon::Mirror, "Espejo", e.view.flip, w).clicked() {
                e.view.mirror();
            }
            if tool_button(ui, Icon::RotateR, "Girar", false, w).clicked() {
                e.view.rotate_around(&vp, c, 15f32.to_radians());
            }
        });
        let real = row_button(ui, Icon::View, "Tamaño real (100 %)", false).clicked();
        if real {
            let k = 1.0 / e.view.scale;
            e.view.zoom_around(&vp, c, k);
            e.view.scale = 1.0;
        }
        if row_button(ui, Icon::Fit, "Ver el dibujo completo", false).clicked() {
            self.fit();
        }
        let mini = self.studio.prefs.mini_open;
        if row_button(ui, Icon::Gallery, "Vista previa del dibujo", mini).clicked() {
            self.studio.prefs.mini_open = !mini;
        }
        if row_button(ui, theme_icon, theme, false).clicked() {
            self.toggle_theme();
        }
        if row_button(ui, Icon::Keyboard, "Atajos del teclado", false).clicked() {
            self.popup = Popup::None;
            self.modal = Modal::Shortcuts;
        }
    }

    fn export_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Exportar una copia").font(bold(17.0)));
        ui.spacing_mut().item_spacing.y = 2.0;
        for (f, title, sub) in [
            (ExportFormat::Png, "Imagen PNG", "La mejor calidad"),
            (ExportFormat::PngTransparent, "PNG sin fondo", "Para stickers"),
            (ExportFormat::Jpeg, "Imagen JPEG", "Pesa menos, para compartir"),
            (ExportFormat::Psd, "PSD con capas", "Para abrir en otros programas"),
        ] {
            if two_lines(ui, Icon::Gallery, title, sub).clicked() {
                self.export_choice(FileFor::Export(f));
            }
        }
        section(ui, "Video de cómo lo dibujaste");
        let frames = self.studio.timelapse.as_ref().map_or(0, |t| t.frame_count());
        if frames < 2 {
            note(ui, "Aparecerá aquí cuando dibujes un poco más.");
        } else {
            ui.horizontal(|ui| {
                for s in [15, 30, 60] {
                    if action_button(ui, None, &format!("{s} s"), Kind::Normal).clicked() {
                        self.export_choice(FileFor::Video(s));
                    }
                }
            });
        }
    }

    // ---- Modos con Aceptar y Cancelar ----

    pub fn mode_bar(&mut self, ui: &mut Ui) {
        let Some(e) = &mut self.studio.editor else { return };
        let busy = e.busy().is_some_and(|b| b.1 > 0.3);
        let (mut accept, mut cancel) = (false, false);
        ui.horizontal(|ui| {
            ui.set_min_height(52.0);
            cancel = action_button(ui, Some(Icon::Close), "Cancelar", Kind::Normal).clicked();
            ui.add_space(6.0);
            let ends = 130.0;
            match &mut e.mode {
                Mode::Transform(t) => {
                    let mut op: Option<Box<dyn Fn(&tf::Quad, trazo_core::IRect) -> tf::Quad>> = None;
                    let size = (e.doc.width() as f32, e.doc.height() as f32);
                    if tool_button(ui, Icon::Lock, "Parejo", t.proportional && !t.perspective, 54.0)
                        .on_hover_text("Conserva la proporción al cambiar de tamaño")
                        .clicked()
                    {
                        t.proportional = !t.proportional || t.perspective;
                        t.perspective = false;
                    }
                    if tool_button(ui, Icon::Polygon, "Perspectiva", t.perspective, 54.0)
                        .on_hover_text("Mueve cada esquina por su cuenta")
                        .clicked()
                    {
                        t.perspective = !t.perspective;
                    }
                    if tool_button(ui, Icon::FlipH, "De lado", false, 54.0).on_hover_text("Voltear de lado").clicked() {
                        op = Some(Box::new(|q, _| tf::flip(q, true)));
                    }
                    if tool_button(ui, Icon::FlipV, "De cabeza", false, 54.0).on_hover_text("Voltear de cabeza").clicked() {
                        op = Some(Box::new(|q, _| tf::flip(q, false)));
                    }
                    if tool_button(ui, Icon::Fit, "Ajustar", false, 54.0).on_hover_text("Ajustar al lienzo").clicked() {
                        op = Some(Box::new(move |_, b| fit_quad(b, size)));
                    }
                    if tool_button(ui, Icon::Restore, "Reiniciar", false, 54.0).clicked() {
                        op = Some(Box::new(|_, b| tf::rect_quad(b)));
                    }
                    if let Some(op) = op {
                        e.set_quad(|q, b| op(q, b));
                    }
                }
                Mode::Filter(f) => {
                    ui.label(RichText::new(f.filter.label()).font(bold(16.0)));
                    let r = action_button(ui, None, "Ver original", Kind::Normal);
                    f.compare = r.is_pointer_button_down_on();
                }
                Mode::Crop(r) => {
                    let s = format!("Arrastra los bordes. Quedará de {} × {} px.", r.width(), r.height());
                    let g = fit_text(ui, &s, text(15.0), pal(ui).ink, ui.available_width() - ends);
                    ui.label(g);
                }
                Mode::Text(_) => {
                    let s = "Arrastra en el lienzo para mover el texto.";
                    let g = fit_text(ui, s, text(15.0), pal(ui).ink, ui.available_width() - ends);
                    ui.label(g);
                }
                Mode::Draw => {}
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                accept = action_button(ui, Some(Icon::Check), "Aceptar", Kind::Primary).clicked();
                if busy {
                    ui.spinner();
                }
            });
        });
        if cancel {
            e.cancel_mode();
        } else if accept {
            e.accept();
        }
    }

    /// Controles del filtro o del texto, a un lado para no tapar el dibujo.
    pub fn mode_card(&mut self, ctx: &egui::Context, rect: Rect) {
        let Studio { editor: Some(e), prefs, .. } = &mut self.studio else { return };
        let shown = match &e.mode {
            Mode::Filter(f) => !matches!(f.filter, Filter::Grayscale | Filter::Invert),
            Mode::Text(_) => true,
            _ => false,
        };
        if !shown {
            return;
        }
        let mut changed = false;
        Area::new(Id::unique("tarjeta")).fade_in(false)
            .order(Order::Middle)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(rect.right_bottom() - vec2(10.0, 10.0))
            .show(ctx, |ui| {
                floating_frame(ui).show(ui, |ui| {
                    ui.set_width(300.0);
                    ui.spacing_mut().item_spacing.y = 5.0;
                    changed = match &mut e.mode {
                        Mode::Filter(f) => filter_controls(ui, &mut f.filter, prefs.color),
                        Mode::Text(t) => text_controls(ui, t, prefs.color),
                        _ => false,
                    };
                });
            });
        if changed {
            e.refresh_preview();
        }
    }
}

fn mask_ops(ui: &mut Ui, op: &mut MaskOp) {
    section(ui, "Si ya hay algo seleccionado");
    segmented(ui, op, &[(MaskOp::Replace, "Nueva"), (MaskOp::Add, "Sumar"), (MaskOp::Subtract, "Restar"), (MaskOp::Intersect, "Cruce")]);
}

fn two_lines(ui: &mut Ui, icon: Icon, title: &str, sub: &str) -> egui::Response {
    let p = pal(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS, p.hover);
    }
    icons::paint(ui.painter(), icon, pos2(rect.left() + 23.0, rect.center().y), 21.0, p.ink);
    ui.painter().text(rect.min + vec2(46.0, 6.0), Align2::LEFT_TOP, title, text(15.0), p.ink);
    ui.painter().text(rect.min + vec2(46.0, 26.0), Align2::LEFT_TOP, sub, text(13.0), p.ink2);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    r
}

fn fit_quad(b: trazo_core::IRect, size: (f32, f32)) -> tf::Quad {
    let (w, h) = (b.width().max(1) as f32, b.height().max(1) as f32);
    let k = (size.0 / w).min(size.1 / h);
    let (x, y) = ((size.0 - w * k) / 2.0, (size.1 - h * k) / 2.0);
    [(x, y), (x + w * k, y), (x + w * k, y + h * k), (x, y + h * k)]
}

fn brush_settings(ui: &mut Ui, b: &mut BrushPreset) {
    let s = px(b.size);
    let size = Bar { min: crate::model::brushes::MIN_SIZE, max: crate::model::brushes::MAX_SIZE, curved: true };
    if bar_slider(ui, "Grosor", &mut b.size, size, &s).changed() {
        b.size = b.size.round();
    }
    percent_slider(ui, "Opacidad", &mut b.opacity);
    percent_slider(ui, "Borde definido", &mut b.hardness);
    section(ui, "Al apretar la pluma");
    switch(ui, "Cambia el grosor", &mut b.pressure_size);
    switch(ui, "Cambia la opacidad", &mut b.pressure_opacity);
    egui::CollapsingHeader::new(RichText::new("Más ajustes").font(bold(14.0))).show_unindented(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        if b.pressure_size {
            percent_slider(ui, "Grosor sin apretar", &mut b.min_size);
        }
        if b.pressure_opacity {
            percent_slider(ui, "Opacidad sin apretar", &mut b.min_opacity);
        }
        percent_slider(ui, "Punta al empezar", &mut b.taper_in);
        percent_slider(ui, "Punta al terminar", &mut b.taper_out);
        percent_slider(ui, "Cantidad de pintura", &mut b.flow);
        let s = format!("{:.0} %", b.spacing * 100.0);
        bar_slider(ui, "Separación", &mut b.spacing, Bar { min: 0.02, max: 2.0, curved: true }, &s);
        percent_slider(ui, "Textura de papel", &mut b.grain);
        percent_slider(ui, "Dispersión", &mut b.scatter);
        percent_slider(ui, "Tamaño al azar", &mut b.size_jitter);
        percent_slider(ui, "Giro al azar", &mut b.angle_jitter);
        let s = format!("{:.0} %", b.roundness * 100.0);
        bar_slider(ui, "Redondez", &mut b.roundness, bar(0.05, 1.0), &s);
        let s = deg(b.angle);
        bar_slider(ui, "Ángulo", &mut b.angle, bar(-90.0, 90.0), &s);
        switch(ui, "Sigue la dirección", &mut b.follow_direction);
        if b.mode == BrushMode::Paint {
            percent_slider(ui, "Se mezcla con lo pintado", &mut b.wet_mix);
            percent_slider(ui, "Borde de acuarela", &mut b.wet_edge);
        }
    });
}

fn filter_controls(ui: &mut Ui, f: &mut Filter, color: [u8; 3]) -> bool {
    let before = f.clone();
    let signed = |ui: &mut Ui, l: &str, v: &mut f32| {
        let s = format!("{:+.0}", *v * 100.0);
        bar_slider(ui, l, v, bar(-1.0, 1.0), &s);
    };
    let pixels = |ui: &mut Ui, l: &str, v: &mut f32, min: f32, max: f32| {
        let s = if *v < 10.0 { format!("{v:.1} px") } else { px(*v) };
        bar_slider(ui, l, v, Bar { min, max, curved: min >= 0.0 }, &s);
    };
    match f {
        Filter::BrightnessContrast { brightness, contrast } => {
            signed(ui, "Brillo", brightness);
            signed(ui, "Contraste", contrast);
        }
        Filter::HueSatLight { hue, saturation, lightness } => {
            let s = format!("{hue:+.0}°");
            bar_slider(ui, "Tono", hue, bar(-180.0, 180.0), &s);
            signed(ui, "Saturación", saturation);
            signed(ui, "Luminosidad", lightness);
        }
        Filter::Levels { black, white, gamma } => {
            percent_slider(ui, "Sombras", black);
            percent_slider(ui, "Luces", white);
            let s = format!("{gamma:.2}");
            bar_slider(ui, "Medios tonos", gamma, Bar { min: 0.1, max: 5.0, curved: true }, &s);
            *white = white.max(*black + 0.01);
        }
        Filter::ColorBalance { r, g, b } => {
            signed(ui, "Rojo", r);
            signed(ui, "Verde", g);
            signed(ui, "Azul", b);
        }
        Filter::Grayscale | Filter::Invert => {}
        Filter::Posterize { levels } => {
            let mut v = *levels as f32;
            let s = format!("{v:.0}");
            bar_slider(ui, "Tonos por color", &mut v, bar(2.0, 16.0), &s);
            *levels = v.round() as u8;
        }
        Filter::LineArt { black, white } => {
            percent_slider(ui, "Fuerza de la línea", black);
            percent_slider(ui, "Limpiar el papel", white);
            *white = white.max(*black + 0.01);
        }
        Filter::GaussianBlur { radius } => pixels(ui, "Cantidad", radius, 0.0, 120.0),
        Filter::MotionBlur { angle, distance } => {
            pixels(ui, "Distancia", distance, 0.0, 300.0);
            let s = deg(*angle);
            bar_slider(ui, "Dirección", angle, bar(-90.0, 90.0), &s);
        }
        Filter::Sharpen { amount } | Filter::Noise { amount } => {
            percent_slider(ui, "Cantidad", amount);
        }
        Filter::Pixelate { size } => {
            let mut v = *size as f32;
            let s = px(v);
            bar_slider(ui, "Tamaño", &mut v, Bar { min: 2.0, max: 128.0, curved: true }, &s);
            *size = v.round() as u32;
        }
        Filter::Glow { radius, amount } => {
            pixels(ui, "Tamaño", radius, 0.0, 120.0);
            percent_slider(ui, "Intensidad", amount);
        }
        Filter::Outline { color: c, width } => {
            pixels(ui, "Grosor", width, 0.5, 60.0);
            color_row(ui, "Color", c, color);
        }
        Filter::DropShadow { dx, dy, blur, opacity } => {
            pixels(ui, "A los lados", dx, -100.0, 100.0);
            pixels(ui, "Hacia abajo", dy, -100.0, 100.0);
            pixels(ui, "Suavidad", blur, 0.0, 80.0);
            percent_slider(ui, "Opacidad", opacity);
        }
        Filter::Halftone { size, angle } => {
            pixels(ui, "Tamaño del punto", size, 2.0, 60.0);
            let s = deg(*angle);
            bar_slider(ui, "Giro", angle, bar(0.0, 90.0), &s);
        }
    }
    *f != before
}

/// Color de algo que no es el pincel: blanco, negro o el color elegido.
fn color_row(ui: &mut Ui, label: &str, c: &mut [u8; 3], current: [u8; 3]) {
    ui.horizontal(|ui| {
        ui.label(label);
        for o in [[255; 3], [0; 3], current] {
            if swatch(ui, o, *c == o, 40.0).clicked() {
                *c = o;
            }
        }
    });
}

fn text_controls(ui: &mut Ui, t: &mut crate::model::editor::Typing, color: [u8; 3]) -> bool {
    let before = (t.text.clone(), t.style.clone(), t.font);
    let edit = egui::TextEdit::multiline(&mut t.text)
        .desired_rows(2)
        .desired_width(f32::INFINITY)
        .font(text(17.0))
        .hint_text("Escribe aquí");
    let r = ui.add(edit);
    if t.text.is_empty() && !r.has_focus() && ui.ctx().memory(|m| m.focused().is_none()) {
        r.request_focus();
    }
    let fonts: Vec<(usize, &str)> = FONTS.iter().enumerate().map(|(i, f)| (i, f.0)).collect();
    segmented(ui, &mut t.font, &fonts);
    let s = px(t.style.size);
    bar_slider(ui, "Tamaño", &mut t.style.size, Bar { min: 8.0, max: 800.0, curved: true }, &s);
    segmented(ui, &mut t.style.align, &[(0, "Izquierda"), (1, "Centro"), (2, "Derecha")]);
    // El color sigue al que se elija en el panel de color.
    t.style.color = color;
    let mut on = t.style.outline.is_some();
    if switch(ui, "Contorno", &mut on).changed() {
        let auto = if color.iter().map(|c| *c as u32).sum::<u32>() > 380 { [0; 3] } else { [255; 3] };
        t.style.outline = on.then_some((auto, (t.style.size / 14.0).max(1.0)));
    }
    if let Some((c, w)) = &mut t.style.outline {
        let s = px(*w);
        bar_slider(ui, "Grosor del contorno", w, Bar { min: 1.0, max: 60.0, curved: true }, &s);
        color_row(ui, "Color del contorno", c, color);
    }
    before != (t.text.clone(), t.style.clone(), t.font)
}

