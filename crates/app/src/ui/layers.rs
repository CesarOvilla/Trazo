//! Panel de capas.
use crate::app::App;
use crate::icons::{self, Icon};
use crate::theme::{RADIUS, bold, pal, text};
use crate::ui::modals::Modal;
use crate::widgets::*;
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Id, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2, pos2, vec2,
};
use trazo_core::Blend;

const ROW: f32 = 54.0;

impl App {
    pub fn layers_panel(&mut self, ui: &mut Ui) {
        let ctx = self.ctx.clone();
        let Some(e) = &mut self.studio.editor else { return };
        ui.spacing_mut().item_spacing = vec2(4.0, 5.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let w = (ui.available_width() - 6.0) / 4.0;
            if tool_button(ui, Icon::Plus, "Nueva", false, w).clicked() {
                e.add_layer();
            }
            if tool_button(ui, Icon::Copy, "Duplicar", false, w).clicked() {
                e.duplicate_layer();
            }
            if tool_button(ui, Icon::Merge, "Fundir", false, w)
                .on_hover_text("La une con la capa de abajo")
                .clicked()
            {
                e.merge_down();
            }
            if tool_button(ui, Icon::Trash, "Borrar", false, w).clicked() {
                e.remove_layer();
            }
        });

        let n = e.doc.layers.len();
        // Reserva fija para lo de abajo: opacidad, mezcla, interruptores y fondo.
        let list = (ui.available_height() - 210.0).max(ROW * 1.5);
        let still = e.ready();
        let mut change: Option<Box<dyn FnOnce(&mut trazo_core::Document)>> = None;
        let mut rename = None;
        ScrollArea::vertical().id_salt("capas").max_height(list).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), (ROW + 3.0) * n as f32), Sense::hover());
            let p = pal(ui);
            let slot = |i: usize| {
                let y = area.top() + (n - 1 - i) as f32 * (ROW + 3.0);
                Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), ROW))
            };
            if just_changed(ui, "capa activa", e.doc.active_layer().id as u64) {
                ui.scroll_to_rect_animation(slot(e.doc.active), None, egui::style::ScrollAnimation::none());
            }
            for i in 0..n {
                let l = &e.doc.layers[i];
                let base = slot(i);
                let id = Id::unique(("capa", l.id));
                let dragging = self.layer_drag.is_some_and(|d| d.0 == i);
                let active = i == e.doc.active;
                let r = ui.interact(base, id, Sense::click());
                let bg = if active { p.fill } else if r.hovered() || dragging { p.hover } else { p.raised };
                ui.painter().rect_filled(base, RADIUS, bg);
                if active {
                    ui.painter().rect_stroke(base, RADIUS, Stroke::new(2.0, p.ink), StrokeKind::Inside);
                }
                // Las recortadas van sangradas hacia la capa que las recorta.
                let inset = if l.clip { 14.0 } else { 0.0 };
                if l.clip {
                    icons::paint(ui.painter(), Icon::Clip, pos2(base.left() + 13.0, base.center().y), 16.0, p.ink2);
                }
                let child = ui.new_child(UiBuilder::new().max_rect(base).id_salt(id));
                let eye = Rect::from_center_size(pos2(base.left() + 22.0 + inset, base.center().y), Vec2::splat(44.0));
                let re = child.interact(eye, id.with("ojo"), Sense::click());
                eye_icon(child.painter(), eye.center(), l.visible, p.ink, p.ink2);
                re.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Mostrar u ocultar"));
                if re.on_hover_text(if l.visible { "Ocultar" } else { "Mostrar" }).clicked() {
                    change = Some(Box::new(move |d| d.layers[i].visible = !d.layers[i].visible));
                }
                let t = self.tex.layer(&ctx, l.id, &l.raster, still);
                let frame = Rect::from_center_size(pos2(base.left() + 66.0 + inset, base.center().y), Vec2::splat(44.0));
                let s = t.resolution_vec2();
                let fit = Rect::from_center_size(frame.center(), s * (44.0 / s.x.max(s.y)));
                checker(child.painter(), fit, 6.0);
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                child.painter().image(t.id(), fit, uv, Color32::WHITE);
                child.painter().rect_stroke(fit, 0, Stroke::new(1.0, p.ink2), StrokeKind::Outside);

                let x = base.left() + 96.0 + inset;
                let w = base.right() - 38.0 - x;
                let g = fit_text(&child, &l.name, if active { bold(14.0) } else { text(14.0) }, p.ink, w);
                let mut sub = format!("{:.0} %", l.opacity * 100.0);
                if l.blend != Blend::Normal {
                    sub = format!("{} · {sub}", l.blend.label());
                }
                if l.trace {
                    sub = "No se exporta".into();
                }
                let g2 = fit_text(&child, &sub, text(12.0), if active { p.ink } else { p.ink2 }, w - 18.0);
                child.painter().galley(pos2(x, base.top() + 8.0), g, p.ink);
                child.painter().galley(pos2(x, base.top() + 29.0), g2.clone(), p.ink);
                if l.locked || l.alpha_lock {
                    let icon = if l.locked { Icon::Lock } else { Icon::Alpha };
                    icons::paint(child.painter(), icon, pos2(x + g2.size().x + 12.0, base.top() + 37.0), 13.0, p.ink);
                }
                let grip = Rect::from_center_size(pos2(base.right() - 20.0, base.center().y), vec2(40.0, ROW));
                let rg = child.interact(grip, id.with("mover"), Sense::drag()).on_hover_cursor(CursorIcon::Grab);
                icons::paint(child.painter(), Icon::Grip, grip.center(), 18.0, p.ink2);
                if (rg.dragged() || rg.drag_started())
                    && let Some(at) = rg.interact_pointer_pos()
                {
                    let k = ((at.y - area.top()) / (ROW + 3.0)).clamp(0.0, n as f32 - 0.01) as usize;
                    self.layer_drag = Some((i, n - 1 - k));
                }
                if rg.drag_stopped()
                    && let Some((from, to)) = self.layer_drag.take()
                {
                    change = Some(Box::new(move |d| d.move_layer(from, to)));
                }
                if r.double_clicked() {
                    rename = Some((i, l.name.clone()));
                } else if r.clicked() && still {
                    e.doc.active = i;
                }
            }
            if let Some((from, to)) = self.layer_drag
                && from != to
            {
                let t = slot(to);
                let y = if to > from { t.top() - 1.5 } else { t.bottom() + 1.5 };
                ui.painter().hline(t.x_range(), y, Stroke::new(4.0, p.accent));
            }
        });
        if let Some(f) = change {
            e.apply(f);
        }

        let active = e.doc.active;
        let l = e.doc.active_layer();
        let (mut opacity, blend, clip, alpha, locked, trace) = (l.opacity, l.blend, l.clip, l.alpha_lock, l.locked, l.trace);
        let r = percent_slider(ui, "Opacidad de la capa", &mut opacity);
        if r.changed() {
            e.apply_live("opacidad", |d| d.layers[active].opacity = opacity);
        }
        if r.drag_stopped() || r.clicked() {
            e.end_coalesce();
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Mezcla").size(14.0));
            let mut b = blend;
            ui.spacing_mut().interact_size.y = 42.0;
            egui::ComboBox::from_id_salt("mezcla")
                .width(ui.available_width() - 8.0)
                .height(360.0)
                .selected_text(b.label())
                .show_ui(ui, |ui| {
                    for o in Blend::ALL {
                        ui.selectable_value(&mut b, o, o.label());
                    }
                });
            if b != blend {
                e.apply(|d| d.layers[active].blend = b);
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let w = (ui.available_width() - 6.0) / 4.0;
            if tool_button(ui, Icon::Clip, "Recortar", clip, w)
                .on_hover_text("Solo se ve dentro de lo pintado en la capa de abajo")
                .clicked()
            {
                e.apply(|d| d.layers[active].clip = !clip);
            }
            if tool_button(ui, Icon::Alpha, "Fijar forma", alpha, w)
                .on_hover_text("Pinta solo sobre lo que ya está pintado")
                .clicked()
            {
                e.apply(|d| d.layers[active].alpha_lock = !alpha);
            }
            if tool_button(ui, Icon::Lock, "Bloquear", locked, w)
                .on_hover_text("Nada la cambia hasta que la desbloquees")
                .clicked()
            {
                if trace {
                    e.notice("La imagen para calcar siempre va bloqueada. Muévela en Herramientas → Calcar una imagen.");
                } else {
                    e.apply(|d| d.layers[active].locked = !locked);
                }
            }
            let more = tool_button(ui, Icon::More, "Más", false, w);
            egui::Popup::menu(&more).show(|ui| {
                ui.set_width(250.0);
                if row_button(ui, Icon::Rename, "Cambiar el nombre", false).clicked() {
                    rename = Some((active, e.doc.active_layer().name.clone()));
                    ui.close();
                }
                if row_button(ui, Icon::Select, "Seleccionar lo pintado", false).clicked() {
                    e.select_painted();
                    ui.close();
                }
                ui.add_enabled_ui(!locked, |ui| {
                    if row_button(ui, Icon::FlipH, "Voltear de lado", false).clicked() {
                        e.apply(|d| {
                            trazo_tools::flip_layer(d, true);
                        });
                        ui.close();
                    }
                    if row_button(ui, Icon::FlipV, "Voltear de cabeza", false).clicked() {
                        e.apply(|d| {
                            trazo_tools::flip_layer(d, false);
                        });
                        ui.close();
                    }
                    if row_button(ui, Icon::Eraser, "Vaciar la capa", false).clicked() {
                        e.apply(|d| d.active_layer_mut().raster.clear());
                        ui.close();
                    }
                });
            });
        });
        let color = self.studio.prefs.color;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Fondo").size(14.0));
            let bg = e.doc.background;
            let mut set = None;
            for c in [[255; 3], color] {
                if swatch(ui, c, bg == Some(c), 40.0).on_hover_text("Fondo de este color").clicked() {
                    set = Some(Some(c));
                }
                if color == [255; 3] {
                    break;
                }
            }
            if let Some(c) = bg.filter(|c| *c != [255; 3] && *c != color) {
                swatch(ui, c, true, 40.0).on_hover_text("Fondo actual");
            }
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
            checker(ui.painter(), rect.shrink(1.0), 8.0);
            let p = pal(ui);
            let st = if bg.is_none() { Stroke::new(2.5, p.ink) } else { Stroke::new(1.0, p.line) };
            ui.painter().rect_stroke(rect, CornerRadius::same(3), st, StrokeKind::Inside);
            if r.on_hover_text("Sin fondo (transparente)").clicked() {
                set = Some(None);
            }
            if let Some(b) = set {
                e.apply(|d| d.background = b);
            }
        });
        if let Some((i, name)) = rename {
            self.modal = Modal::RenameLayer(i, name);
        }
    }
}

fn eye_icon(p: &egui::Painter, c: egui::Pos2, open: bool, ink: Color32, faint: Color32) {
    let color = if open { ink } else { faint };
    let at = |x: f32, y: f32| c + vec2(x, y);
    let curve = |up: f32| -> Vec<egui::Pos2> {
        (0..=12).map(|i| {
            let t = i as f32 / 12.0;
            at(-9.5 + 19.0 * t, up * 6.4 * (std::f32::consts::PI * t).sin())
        }).collect()
    };
    p.line(curve(1.0), Stroke::new(1.7, color));
    if open {
        p.line(curve(-1.0), Stroke::new(1.7, color));
        p.circle_filled(c, 3.1, color);
    } else {
        for x in [-6.0, 0.0, 6.0] {
            let y = 6.4 * (std::f32::consts::PI * ((x + 9.5) / 19.0)).sin();
            p.line_segment([at(x, y), at(x * 1.35, y + 4.0)], Stroke::new(1.7, color));
        }
    }
}
