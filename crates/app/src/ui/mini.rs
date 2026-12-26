//! Vista previa: el dibujo completo en una ventanita, para dibujar de cerca sin perder el
//! conjunto. Tocarla lleva la vista a ese punto.
use crate::app::App;
use crate::icons::Icon;
use crate::model::{editor::Mode, view::{View, Viewport}};
use crate::theme::{RADIUS, bold, pal};
use crate::widgets::*;
use eframe::egui::{self, Area, Color32, CursorIcon, Frame, Id, Order, Rect, Sense, Shape, Stroke, pos2, vec2};

const HEADER: f32 = 44.0;
const PAD: f32 = 5.0;

impl App {
    pub fn mini_view(&mut self, ctx: &egui::Context, rect: Rect) {
        let Some(e) = &self.studio.editor else { return };
        // Al recortar, los tiradores necesitan todo el espacio.
        if !self.studio.prefs.mini_open || matches!(e.mode, Mode::Crop(_)) {
            return;
        }
        let doc = (e.shown().width(), e.shown().height());
        // En pantallas chicas se encoge para no tapar el dibujo.
        let (side, share) = if self.studio.prefs.mini_big { (330.0, 0.4) } else { (210.0_f32, 0.26) };
        let side = side.min(rect.width() * share).max(150.0);
        // Ni un lienzo muy alto ni uno muy ancho se salen de la caja.
        let k = (side / doc.0 as f32).min(side.min(rect.height() * 0.5) / doc.1 as f32);
        let art = vec2(doc.0 as f32 * k, doc.1 as f32 * k).max(vec2(1.0, 1.0));
        let size = vec2(side + 2.0 * PAD, art.y + HEADER + 2.0 * PAD);
        // La posición va desde la esquina de arriba a la derecha: los paneles la empujan.
        let (dx, dy) = self.studio.prefs.mini_at;
        let place = |dx: f32, dy: f32| {
            let x = (rect.right() - dx - size.x).clamp(rect.left(), (rect.right() - size.x).max(rect.left()));
            let y = (rect.top() + dy).clamp(rect.top(), (rect.bottom() - size.y).max(rect.top()));
            pos2(x, y)
        };
        let at = place(dx, dy);

        Area::new(Id::unique("vista previa")).fade_in(false).order(Order::Middle).constrain(false).fixed_pos(at).show(ctx, |ui| {
            let p = pal(ui);
            Frame::new().fill(p.panel).corner_radius(RADIUS).inner_margin(PAD).stroke(Stroke::new(1.0, p.line)).show(ui, |ui| {
                ui.set_width(side);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui.horizontal(|ui| {
                    let (r, grip) = ui.allocate_exact_size(vec2(side - 2.0 * HEADER, HEADER), Sense::drag());
                    let title = if side < 190.0 { "Previa" } else { "Vista previa" };
                    let g = fit_text(ui, title, bold(13.0), p.ink, r.width() - 10.0);
                    ui.painter().galley(pos2(r.left() + 7.0, r.center().y - g.size().y / 2.0), g, p.ink);
                    let grip = grip.on_hover_cursor(CursorIcon::Grab);
                    if grip.dragged() {
                        // Se guarda lo que se ve, para que no se quede pegada al borde.
                        let q = at + grip.drag_delta();
                        let q = place(rect.right() - q.x - size.x, q.y - rect.top());
                        self.studio.prefs.mini_at = (rect.right() - q.x - size.x, q.y - rect.top());
                    }
                    let big = self.studio.prefs.mini_big;
                    let (icon, name) = if big { (Icon::Minus, "Más chica") } else { (Icon::Plus, "Más grande") };
                    if icon_button(ui, icon, name, false).clicked() {
                        self.studio.prefs.mini_big = !big;
                    }
                    if icon_button(ui, Icon::Close, "Cerrar (vuelve en Vista)", false).clicked() {
                        self.studio.prefs.mini_open = false;
                    }
                });
                let (row, r) = ui.allocate_exact_size(vec2(side, art.y), Sense::click_and_drag());
                let ppp = ctx.pixels_per_point();
                // Al píxel: así los bordes del dibujo quedan nítidos.
                let snap = |v: f32| (v * ppp).round() / ppp;
                let img = Rect::from_min_size(pos2(snap(row.center().x - art.x / 2.0), snap(row.top())), art);
                let vp = Viewport { x: img.left() * ppp, y: img.top() * ppp, w: art.x * ppp, h: art.y * ppp, ppp };
                let whole = View { scale: k * ppp, ..View::default() };
                if let Some(c) = &mut self.canvas {
                    c.paint_mini(ui.painter(), img, &whole, &vp, p.panel);
                }
                let Some(e) = &mut self.studio.editor else { return };
                if let Some(q) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() || r.clicked()) {
                    let q = q.clamp(img.min, img.max);
                    let c = whole.to_canvas(&vp, doc, (q.x * ppp, q.y * ppp));
                    let main = e.viewport;
                    e.view.center_on(&main, doc, c);
                }
                // Lo que se ve ahora en grande. Si se ve todo, el marco sobra.
                if let Some(q) = e.view.visible_quad(&e.viewport, doc) {
                    let pts = q.map(|c| whole.to_screen(&vp, doc, c)).map(|s| pos2(s.0 / ppp, s.1 / ppp)).to_vec();
                    let clip = ui.painter().with_clip_rect(img.intersect(ui.clip_rect()));
                    clip.add(Shape::closed_line(pts.clone(), Stroke::new(4.0, Color32::from_white_alpha(220))));
                    clip.add(Shape::closed_line(pts, Stroke::new(2.0, p.danger)));
                }
                ui.painter().rect_stroke(img, 0, Stroke::new(1.0, p.line), egui::StrokeKind::Outside);
                r.on_hover_cursor(CursorIcon::PointingHand);
            });
        });
    }
}
