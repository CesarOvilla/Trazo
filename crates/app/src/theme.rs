//! Colores, tipografía y medidas.
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, TextStyle, vec2,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub panel: Color32,
    pub raised: Color32,
    pub inset: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub ink2: Color32,
    /// Lo elegido y el botón principal. Siempre con `on_accent` encima.
    pub accent: Color32,
    pub on_accent: Color32,
    /// Parte llena de un deslizador; el texto normal se lee encima.
    pub fill: Color32,
    pub danger: Color32,
    /// Alrededor del lienzo: gris neutro para no engañar al ojo con los colores.
    pub surround: Color32,
    pub dark: bool,
}

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const LIGHT: Palette = Palette {
    panel: c(243, 247, 247),
    raised: c(255, 255, 255),
    inset: c(225, 233, 233),
    hover: c(213, 225, 225),
    line: c(203, 215, 215),
    ink: c(20, 40, 45),
    ink2: c(76, 98, 103),
    accent: c(255, 178, 36),
    on_accent: c(24, 34, 36),
    fill: c(170, 211, 209),
    danger: c(184, 44, 48),
    surround: c(190, 190, 190),
    dark: false,
};
const DARK: Palette = Palette {
    panel: c(22, 34, 38),
    raised: c(33, 49, 54),
    inset: c(13, 23, 26),
    hover: c(44, 64, 70),
    line: c(48, 68, 74),
    ink: c(234, 242, 242),
    ink2: c(163, 184, 187),
    accent: c(255, 184, 56),
    on_accent: c(24, 34, 36),
    fill: c(38, 92, 96),
    danger: c(255, 142, 134),
    surround: c(58, 58, 58),
    dark: true,
};

pub fn palette(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}
pub fn pal(ui: &egui::Ui) -> &'static Palette {
    palette(ui.visuals().dark_mode)
}

/// Lado mínimo de lo que se toca.
pub const HIT: f32 = 44.0;
pub const RADIUS: CornerRadius = CornerRadius::same(10);

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("fuerte".into()))
}
pub fn text(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    for (name, bytes) in [
        ("nunito", &include_bytes!("../assets/fuentes/Nunito-Medium.ttf")[..]),
        ("nunito-fuerte", &include_bytes!("../assets/fuentes/Nunito-ExtraBold.ttf")[..]),
    ] {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    let base = f.families.entry(FontFamily::Proportional).or_default();
    base.insert(0, "nunito".into());
    let mut strong = base.clone();
    strong.insert(0, "nunito-fuerte".into());
    f.families.insert(FontFamily::Name("fuerte".into()), strong);
    ctx.set_fonts(f);
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    let p = palette(dark);
    let theme = if dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(theme);
    ctx.style_mut_of(theme, |s| {
        s.text_styles = [
            (TextStyle::Small, text(12.5)),
            (TextStyle::Body, text(15.0)),
            (TextStyle::Button, text(15.0)),
            (TextStyle::Heading, bold(19.0)),
            (TextStyle::Monospace, FontId::monospace(14.0)),
        ]
        .into();
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 8.0);
        s.spacing.interact_size = vec2(HIT, 40.0);
        s.spacing.window_margin = Margin::same(16);
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.icon_width = 22.0;
        s.spacing.icon_width_inner = 12.0;
        s.spacing.icon_spacing = 8.0;
        s.spacing.combo_height = 420.0;
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        *v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = p.panel;
        v.window_fill = p.panel;
        v.window_stroke = Stroke::new(1.0, p.line);
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(12);
        v.extreme_bg_color = p.inset;
        v.text_edit_bg_color = Some(p.raised);
        v.faint_bg_color = p.raised;
        v.weak_text_color = Some(p.ink2);
        v.selection.bg_fill = p.fill;
        v.selection.stroke = Stroke::new(1.5, p.ink);
        v.hyperlink_color = p.ink;
        v.popup_shadow.color = Color32::from_black_alpha(if dark { 110 } else { 46 });
        v.window_shadow.color = v.popup_shadow.color;
        let w = &mut v.widgets;
        for (x, bg, ink) in [
            (&mut w.noninteractive, p.panel, p.ink),
            (&mut w.inactive, p.raised, p.ink),
            (&mut w.hovered, p.hover, p.ink),
            (&mut w.active, p.fill, p.ink),
            (&mut w.open, p.hover, p.ink),
        ] {
            x.bg_fill = bg;
            x.weak_bg_fill = bg;
            x.fg_stroke = Stroke::new(1.5, ink);
            x.bg_stroke = Stroke::new(1.0, p.line);
            x.corner_radius = RADIUS;
            x.expansion = 0.0;
        }
    });
}
