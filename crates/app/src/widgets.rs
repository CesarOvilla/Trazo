//! Controles propios: grandes, con texto, y pensados para la pluma.
use crate::icons::{self, Icon};
use crate::theme::{HIT, RADIUS, bold, pal, text};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, Role, pos2, vec2,
};

fn info(r: &Response, label: &str) {
    r.widget_info(|| WidgetInfo::labeled(Role::Button, r.enabled(), label));
}

/// Texto en una línea, cortado con «…» si no cabe.
pub fn fit_text(ui: &Ui, s: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(s.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

fn button_colors(ui: &Ui, r: &Response, selected: bool, idle: Color32) -> (Color32, Color32) {
    let p = pal(ui);
    if !ui.is_enabled() {
        (Color32::TRANSPARENT, p.ink2.gamma_multiply(0.55))
    } else if selected {
        (p.accent, p.on_accent)
    } else if r.is_pointer_button_down_on() {
        (p.fill, p.ink)
    } else if r.hovered() {
        (p.hover, p.ink)
    } else {
        (idle, p.ink)
    }
}

/// Ícono con su nombre debajo.
pub fn tool_button(ui: &mut Ui, icon: Icon, label: &str, selected: bool, min_width: f32) -> Response {
    let font = text(12.0);
    let w = ui.painter().layout_no_wrap(label.into(), font.clone(), Color32::WHITE).size().x;
    let (rect, r) = ui.allocate_exact_size(vec2((w + 10.0).max(min_width), 52.0), Sense::click());
    let (bg, fg) = button_colors(ui, &r, selected, Color32::TRANSPARENT);
    ui.painter().rect_filled(rect, RADIUS, bg);
    icons::paint(ui.painter(), icon, pos2(rect.center().x, rect.top() + 19.0), 23.0, fg);
    ui.painter().text(pos2(rect.center().x, rect.bottom() - 5.0), Align2::CENTER_BOTTOM, label, font, fg);
    info(&r, label);
    r
}

/// Solo ícono, para acciones que se entienden sin texto; el nombre sale al pasar encima.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str, selected: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(HIT), Sense::click());
    let (bg, fg) = button_colors(ui, &r, selected, Color32::TRANSPARENT);
    ui.painter().rect_filled(rect.shrink(1.0), RADIUS, bg);
    icons::paint(ui.painter(), icon, rect.center(), 22.0, fg);
    info(&r, name);
    r.on_hover_text(name)
}

/// Fila de menú: ícono y texto a todo el ancho.
pub fn row_button(ui: &mut Ui, icon: Icon, label: &str, selected: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), HIT), Sense::click());
    let (bg, fg) = button_colors(ui, &r, selected, Color32::TRANSPARENT);
    ui.painter().rect_filled(rect, RADIUS, bg);
    icons::paint(ui.painter(), icon, pos2(rect.left() + 23.0, rect.center().y), 21.0, fg);
    let g = fit_text(ui, label, text(15.0), fg, rect.width() - 54.0);
    ui.painter().galley(pos2(rect.left() + 46.0, rect.center().y - g.size().y / 2.0), g, fg);
    info(&r, label);
    r
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Normal,
    Danger,
}

pub fn action_button(ui: &mut Ui, icon: Option<Icon>, label: &str, kind: Kind) -> Response {
    let p = pal(ui);
    let font = if kind == Kind::Primary { bold(15.0) } else { text(15.0) };
    let g = ui.painter().layout_no_wrap(label.into(), font, Color32::PLACEHOLDER);
    let lead = if icon.is_some() { 28.0 } else { 0.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + lead + 30.0, HIT), Sense::click());
    let (mut bg, mut fg) = button_colors(ui, &r, kind == Kind::Primary, p.raised);
    if ui.is_enabled() {
        if kind == Kind::Primary && r.hovered() {
            bg = egui::ecolor::tint_color_towards(bg, Color32::WHITE);
            bg = egui::lerp(egui::Rgba::from(p.accent)..=egui::Rgba::from(bg), 0.4).into();
        } else if kind == Kind::Danger {
            fg = p.danger;
        }
    }
    ui.painter().rect(rect, RADIUS, bg, Stroke::new(1.0, if kind == Kind::Primary { bg } else { p.line }), StrokeKind::Inside);
    let x = rect.center().x - (g.size().x + lead) / 2.0;
    if let Some(i) = icon {
        icons::paint(ui.painter(), i, pos2(x + 10.0, rect.center().y), 20.0, fg);
    }
    ui.painter().galley_with_override_text_color(pos2(x + lead, rect.center().y - g.size().y / 2.0), g, fg);
    info(&r, label);
    r
}

#[derive(Clone, Copy)]
pub struct Bar {
    pub min: f32,
    pub max: f32,
    /// Recorrido no lineal: más precisión en los valores chicos.
    pub curved: bool,
}

/// Deslizador con el nombre y el valor adentro: se arrastra desde cualquier punto.
pub fn bar_slider(ui: &mut Ui, label: &str, value: &mut f32, b: Bar, shown: &str) -> Response {
    let p = pal(ui);
    let (rect, mut r) = ui.allocate_exact_size(vec2(ui.available_width(), HIT), Sense::click_and_drag());
    let r2 = rect.shrink2(vec2(0.0, 3.0));
    let power = if b.curved { 2.6 } else { 1.0 };
    if let Some(at) = r.interact_pointer_pos()
        && (r.dragged() || r.clicked() || r.is_pointer_button_down_on())
    {
        let t = ((at.x - r2.left() - 6.0) / (r2.width() - 12.0)).clamp(0.0, 1.0);
        let v = b.min + (b.max - b.min) * t.powf(power);
        if v != *value {
            *value = v;
            r.mark_changed();
        }
    }
    let t = ((*value - b.min) / (b.max - b.min)).clamp(0.0, 1.0).powf(1.0 / power);
    let x = r2.left() + 6.0 + (r2.width() - 12.0) * t;
    let ink = if ui.is_enabled() { p.ink } else { p.ink2.gamma_multiply(0.6) };
    ui.painter().rect_filled(r2, RADIUS, p.inset);
    if ui.is_enabled() {
        let clip = Rect::from_min_max(r2.min, pos2(x, r2.bottom()));
        ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).rect_filled(r2, RADIUS, p.fill);
        // Dos marcas en los bordes: una línea entera tacharía el nombre o el valor.
        let w = if r.hovered() || r.dragged() { 6.0 } else { 4.0 };
        for y in [r2.top() + 3.5, r2.bottom() - 3.5] {
            ui.painter().rect_filled(Rect::from_center_size(pos2(x, y), vec2(w, 7.0)), CornerRadius::same(2), p.ink);
        }
    }
    let v = ui.painter().layout_no_wrap(shown.into(), bold(13.5), ink);
    let l = fit_text(ui, label, text(14.0), ink, r2.width() - v.size().x - 32.0);
    ui.painter().galley(pos2(r2.left() + 12.0, r2.center().y - l.size().y / 2.0), l, ink);
    ui.painter().galley(pos2(r2.right() - 12.0 - v.size().x, r2.center().y - v.size().y / 2.0), v, ink);
    r.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *value as f64, label));
    r.on_hover_cursor(CursorIcon::ResizeHorizontal)
}

pub fn percent_slider(ui: &mut Ui, label: &str, value: &mut f32) -> Response {
    let s = format!("{:.0} %", *value * 100.0);
    bar_slider(ui, label, value, Bar { min: 0.0, max: 1.0, curved: false }, &s)
}

/// Opciones que se excluyen, una junto a otra.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let p = pal(ui);
    let mut changed = false;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HIT), Sense::hover());
    ui.painter().rect_filled(rect.shrink2(vec2(0.0, 2.0)), RADIUS, p.inset);
    let w = rect.width() / options.len() as f32;
    for (i, (v, label)) in options.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(rect.left() + w * i as f32, rect.top()), vec2(w, rect.height()));
        let r = ui.interact(cell, ui.scope_id().with(("seg", options[0].1, i)), Sense::click());
        let on = *value == *v;
        let (bg, fg) = button_colors(ui, &r, on, Color32::TRANSPARENT);
        ui.painter().rect_filled(cell.shrink2(vec2(3.0, 5.0)), CornerRadius::same(8), bg);
        let g = fit_text(ui, label, text(14.0), fg, w - 10.0);
        ui.painter().galley(cell.center() - g.size() / 2.0, g, fg);
        info(&r, label);
        if r.clicked() && !on {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// Interruptor con su explicación a la izquierda.
pub fn switch(ui: &mut Ui, label: &str, on: &mut bool) -> Response {
    let p = pal(ui);
    let (rect, mut r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let k = ui.ctx().animate_bool_responsive(r.id, *on);
    let g = fit_text(ui, label, text(14.5), p.ink, rect.width() - 60.0);
    ui.painter().galley(pos2(rect.left() + 2.0, rect.center().y - g.size().y / 2.0), g, p.ink);
    let track = Rect::from_center_size(pos2(rect.right() - 24.0, rect.center().y), vec2(42.0, 24.0));
    ui.painter().rect(
        track,
        CornerRadius::same(12),
        if *on { p.accent } else { p.inset },
        Stroke::new(1.0, if *on { p.accent } else { p.ink2 }),
        StrokeKind::Inside,
    );
    let x = egui::lerp(track.left() + 12.0..=track.right() - 12.0, k);
    ui.painter().circle_filled(pos2(x, track.center().y), 7.5, if *on { p.on_accent } else { p.ink2 });
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *on, label));
    r
}

pub fn swatch(ui: &mut Ui, c: [u8; 3], selected: bool, size: f32) -> Response {
    let p = pal(ui);
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let fill = Color32::from_rgb(c[0], c[1], c[2]);
    ui.painter().rect(rect.shrink(1.0), CornerRadius::same(8), fill, Stroke::new(1.0, p.line), StrokeKind::Inside);
    if selected {
        ui.painter().rect_stroke(rect, CornerRadius::same(9), Stroke::new(2.5, p.ink), StrokeKind::Inside);
        ui.painter().rect_stroke(rect.shrink(2.5), CornerRadius::same(7), Stroke::new(1.5, p.raised), StrokeKind::Inside);
    }
    info(&r, "Color");
    r
}

/// `true` en el primer cuadro en que algo aparece, o cuando cambia `key`.
/// Sirve para desplazar una lista hasta lo elegido sin pelear con quien la mueve.
pub fn just_changed(ui: &Ui, id: &str, key: u64) -> bool {
    let (id, now) = (egui::Id::unique(id), ui.ctx().cumulative_pass_nr());
    let old: Option<(u64, u64)> = ui.data(|d| d.get_temp(id));
    ui.data_mut(|d| d.insert_temp(id, (key, now)));
    old.is_none_or(|(k, pass)| k != key || pass + 1 < now)
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(2.0);
    ui.label(egui::RichText::new(title).font(bold(13.0)).color(pal(ui).ink2));
}

/// Tablero claro y oscuro bajo lo transparente.
pub fn checker(painter: &egui::Painter, rect: Rect, cell: f32) {
    let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    p.rect_filled(rect, 0, Color32::from_gray(237));
    let (nx, ny) = ((rect.width() / cell).ceil() as i32, (rect.height() / cell).ceil() as i32);
    for y in 0..ny {
        for x in (y % 2..nx).step_by(2) {
            let min = rect.min + vec2(x as f32 * cell, y as f32 * cell);
            p.rect_filled(Rect::from_min_size(min, Vec2::splat(cell)), 0, Color32::from_gray(204));
        }
    }
}
