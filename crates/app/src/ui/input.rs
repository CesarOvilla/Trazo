//! Pluma, ratón y dedos sobre el lienzo.
use crate::app::{App, Grab};
use crate::model::editor::{Held, Phase, Pointer};
use crate::model::studio::Studio;
use crate::ui::panels::Popup;
use eframe::egui::{self, Event, Key, MouseWheelUnit, PointerButton, Pos2, pos2};
use trazo_input::PenPhase;

impl App {
    fn send(&mut self, p: Pointer, h: Held) {
        let Studio { editor: Some(e), prefs, .. } = &mut self.studio else { return };
        e.pointer(&p, &h, prefs);
        // Tomar color deja elegido el pincel, listo para seguir dibujando.
        if p.phase == Phase::Up && e.tool == crate::model::editor::Tool::Picker {
            e.back_to_paint();
        }
    }

    /// Un toque en el lienzo con un panel abierto solo lo cierra.
    fn press_dismisses(&mut self) -> bool {
        let guides = self.popup == Popup::Guides;
        if self.popup == Popup::None || guides {
            return false;
        }
        self.popup = Popup::None;
        true
    }

    pub fn canvas_input(&mut self, ctx: &egui::Context) {
        let blocked = self.modal.is_open() || self.studio.is_closing() || self.busy.is_some();
        let held = ctx.input(|i| Held {
            shift: i.modifiers.shift,
            alt: i.modifiers.alt,
            space: i.key_down(Key::Space),
            rotate: i.key_down(Key::R),
        });
        let held = if ctx.text_edit_focused() { Held::default() } else { held };
        let ppp = ctx.pixels_per_point();

        let events = self.pen.as_mut().map(|p| p.drain()).unwrap_or_default();
        let is_pen = self.pen.as_ref().is_some_and(|p| p.pointer_is_pen());
        if let Some(m) = &mut self.meter {
            m.frame(&events);
        }
        for ev in events {
            let at = pos2(ev.x / ppp, ev.y / ppp);
            let Some(p) = Pointer::from_pen(&ev) else {
                self.pen_near = false;
                if let Some(e) = self.editor() {
                    e.hover = None;
                }
                if self.grab == Grab::Pen
                    && let Some(e) = self.editor()
                {
                    e.finish_drag();
                }
                if matches!(self.grab, Grab::Pen | Grab::Swallow) {
                    self.grab = Grab::None;
                }
                continue;
            };
            self.pen_near = true;
            match ev.phase {
                PenPhase::Hover => {
                    if self.grab == Grab::None {
                        if self.over_canvas(at) {
                            self.send(p, held);
                        } else if let Some(e) = self.editor() {
                            e.hover = None;
                        }
                    }
                }
                PenPhase::Down => {
                    if blocked || !self.over_canvas(at) {
                        continue;
                    }
                    if self.press_dismisses() {
                        self.grab = Grab::Swallow;
                    } else {
                        self.grab = Grab::Pen;
                        self.send(p, held);
                    }
                }
                PenPhase::Move if self.grab == Grab::Pen => self.send(p, held),
                PenPhase::Up => {
                    if self.grab == Grab::Pen {
                        self.send(p, held);
                    }
                    if matches!(self.grab, Grab::Pen | Grab::Swallow) {
                        self.grab = Grab::None;
                    }
                }
                PenPhase::Move | PenPhase::Leave => {}
            }
        }

        // Dos dedos: mover, acercar y girar. Lo que el primero alcanzó a pintar se descarta.
        // La pluma también cuenta como toque: con la mano apoyada, el trazo sigue siendo suyo.
        if let Some(t) = ctx.multi_touch().filter(|_| self.grab != Grab::Pen) {
            if self.grab == Grab::Mouse
                && let Some(e) = self.editor()
            {
                e.cancel_drag();
            }
            self.touching = true;
            self.grab = Grab::None;
            if !blocked && self.canvas_rect.contains(t.center_pos)
                && let Some(e) = self.editor()
            {
                let vp = e.viewport;
                let at = (t.center_pos.x * ppp, t.center_pos.y * ppp);
                e.view.pan(t.translation_delta.x * ppp, t.translation_delta.y * ppp);
                e.view.zoom_around(&vp, at, t.zoom_delta);
                e.view.rotate_around(&vp, at, t.rotation_delta);
            }
            return;
        }
        if self.touching {
            // Hasta levantar todos los dedos no se vuelve a dibujar.
            self.touching = ctx.input(|i| i.any_touches());
            return;
        }

        let dt = ctx.input(|i| i.stable_dt).min(0.05) as f64;
        let evs = ctx.input(|i| i.events.clone());
        let now = trazo_input::now();
        let n = evs.len().max(1) as f64;
        for (i, ev) in evs.into_iter().enumerate() {
            let time = now - dt * (1.0 - (i as f64 + 1.0) / n);
            let p = |phase, at: Pos2, pick| Pointer {
                phase,
                at: (at.x * ppp, at.y * ppp),
                pressure: 1.0,
                tilt: (0.0, 0.0),
                time,
                eraser: false,
                pick,
            };
            match ev {
                Event::PointerButton { pos, button, pressed: true, .. } => {
                    if is_pen || blocked || self.grab != Grab::None || !self.over_canvas(pos) {
                        continue;
                    }
                    let mut h = held;
                    match button {
                        PointerButton::Middle => h.space = true,
                        PointerButton::Primary | PointerButton::Secondary => {}
                        _ => continue,
                    }
                    if self.press_dismisses() {
                        self.grab = Grab::Swallow;
                    } else {
                        self.grab = Grab::Mouse;
                        self.send(p(Phase::Down, pos, button == PointerButton::Secondary), h);
                    }
                }
                Event::PointerButton { pos, pressed: false, .. } => {
                    if self.grab == Grab::Mouse {
                        self.send(p(Phase::Up, pos, false), held);
                    }
                    if self.grab == Grab::Mouse || (self.grab == Grab::Swallow && !is_pen) {
                        self.grab = Grab::None;
                    }
                }
                Event::PointerMoved(pos) if self.grab == Grab::Mouse => self.send(p(Phase::Move, pos, false), held),
                Event::PointerMoved(pos) if !is_pen && self.grab == Grab::None => {
                    if self.over_canvas(pos) {
                        self.send(p(Phase::Hover, pos, false), held);
                    } else if let Some(e) = self.editor() {
                        e.hover = None;
                    }
                }
                Event::PointerGone if self.grab == Grab::None && !self.pen_near => {
                    if let Some(e) = self.editor() {
                        e.hover = None;
                    }
                }
                Event::MouseWheel { unit, delta, modifiers, .. } => {
                    let Some(at) = ctx.pointer_latest_pos().filter(|p| self.over_canvas(*p)) else { continue };
                    if blocked || self.grab != Grab::None {
                        continue;
                    }
                    let steps = (delta.x + delta.y)
                        / match unit {
                            MouseWheelUnit::Line => 1.0,
                            MouseWheelUnit::Point => 40.0,
                            MouseWheelUnit::Page => 0.2,
                        };
                    if let Some(e) = self.editor() {
                        let at = (at.x * ppp, at.y * ppp);
                        let vp = e.viewport;
                        if modifiers.shift {
                            e.view.rotate_around(&vp, vp.center(), steps * 5f32.to_radians());
                        } else {
                            e.view.zoom_around(&vp, at, 1.15f32.powf(steps));
                        }
                    }
                }
                Event::Zoom(k) => {
                    if let (Some(at), Some(e)) = (ctx.pointer_latest_pos(), self.studio.editor.as_mut())
                        && !blocked
                        && self.grab == Grab::None
                    {
                        let vp = e.viewport;
                        e.view.zoom_around(&vp, (at.x * ppp, at.y * ppp), k);
                    }
                }
                Event::WindowFocused(false) => {
                    // Al cambiar de ventana el botón o la punta pueden soltarse sin que nos avisen.
                    if matches!(self.grab, Grab::Mouse | Grab::Pen)
                        && let Some(e) = self.editor()
                    {
                        e.finish_drag();
                        self.grab = Grab::None;
                    }
                }
                _ => {}
            }
        }
        if let Studio { editor: Some(e), prefs, .. } = &mut self.studio {
            e.flush(prefs);
        }
    }
}
