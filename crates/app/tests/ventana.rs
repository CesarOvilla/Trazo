//! La app completa sin ventana: eventos de egui que llegan al lienzo.
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, TouchDeviceId, TouchId, TouchPhase, pos2, vec2};
use eframe::{App as _, CreationContext, Frame};
use std::path::PathBuf;
use trazo_app::app::{App, Grab};
use trazo_app::model::editor::{Drag, Held, Phase, Pointer};
use trazo_app::model::studio::Studio;
use trazo_core::Document;
use trazo_io::Gallery;

struct Window {
    ctx: egui::Context,
    app: App,
    time: f64,
    dir: PathBuf,
}
impl Drop for Window {
    fn drop(&mut self) {
        self.app.studio.close_blocking();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Window {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("trazo-ventana-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let g = Gallery::open(dir.join("galeria")).unwrap();
        let mut app = App::new(&CreationContext::_new_kittest(ctx.clone()), g, &dir.join("datos"), None);
        app.studio.prefs.hints_done = true;
        app.studio.create("Prueba", Document::new(400, 300)).unwrap();
        let mut w = Self { ctx, app, time: 0.0, dir };
        (0..3).for_each(|_| w.frame(vec![]));
        w
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.016;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 760.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        self.ctx.run_ui(raw, |ui| app.ui(ui, &mut Frame::_new_kittest())).textures_delta.clear();
    }
    fn center(&self) -> Pos2 {
        self.app.canvas_rect.center()
    }
    /// La pluma empieza un trazo; en las pruebas no hay tableta que mande los eventos.
    fn pen(&mut self, phase: Phase, at: Pos2) {
        let Studio { editor: Some(e), prefs, .. } = &mut self.app.studio else { panic!() };
        let p = Pointer { phase, at: (at.x, at.y), pressure: 0.8, tilt: (0.0, 0.0), time: self.time, eraser: false, pick: false };
        e.pointer(&p, &Held::default(), prefs);
        e.flush(prefs);
        self.app.grab = if phase == Phase::Up { Grab::None } else { Grab::Pen };
    }
    fn revision(&self) -> u64 {
        self.app.studio.editor.as_ref().unwrap().revision
    }
    fn idle(&self) -> bool {
        matches!(self.app.studio.editor.as_ref().unwrap().drag, Drag::None)
    }
}

fn touch(id: u64, phase: TouchPhase, pos: Pos2) -> Event {
    Event::Touch { device_id: TouchDeviceId(0), id: TouchId(id), phase, pos, force: None }
}

#[test]
fn apoyar_la_mano_no_corta_el_trazo_de_la_pluma() {
    let mut w = Window::new("mano");
    let c = w.center();
    w.pen(Phase::Down, c);
    w.pen(Phase::Move, c + vec2(40.0, 0.0));
    // Windows también entrega la pluma como un toque; la palma es el segundo.
    w.frame(vec![Event::PointerMoved(c), touch(1, TouchPhase::Start, c), touch(2, TouchPhase::Start, c + vec2(90.0, 90.0))]);
    w.frame(vec![touch(2, TouchPhase::Move, c + vec2(95.0, 90.0))]);
    assert_eq!(w.app.grab, Grab::Pen, "el trazo sigue siendo de la pluma");
    w.pen(Phase::Up, c + vec2(80.0, 0.0));
    assert_eq!(w.revision(), 1);
}

#[test]
fn perder_el_foco_cierra_el_trazo_de_la_pluma() {
    let mut w = Window::new("foco");
    let c = w.center();
    w.pen(Phase::Down, c);
    w.pen(Phase::Move, c + vec2(40.0, 0.0));
    w.frame(vec![Event::WindowFocused(false)]);
    assert!(w.idle() && w.app.grab == Grab::None);
    assert_eq!(w.revision(), 1, "lo dibujado se queda");
}

#[test]
fn ctrl_mas_acerca_el_lienzo_sin_agrandar_los_botones() {
    let mut w = Window::new("zoom");
    let before = w.app.studio.editor.as_ref().unwrap().view.scale;
    let key = Event::Key { key: Key::Plus, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
    w.frame(vec![Event::ModifiersChanged(Modifiers::COMMAND), key]);
    (0..3).for_each(|_| w.frame(vec![]));
    assert_eq!(w.ctx.zoom_factor(), 1.0);
    assert!(w.app.studio.editor.as_ref().unwrap().view.scale > before);
}

#[test]
fn el_raton_dibuja_y_no_deja_nada_tomado() {
    let mut w = Window::new("raton");
    let c = w.center();
    let b = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    w.frame(vec![Event::PointerMoved(c)]);
    w.frame(vec![b(c, true)]);
    w.frame(vec![Event::PointerMoved(pos2(c.x + 50.0, c.y))]);
    w.frame(vec![b(pos2(c.x + 60.0, c.y), false)]);
    assert!(w.idle() && w.app.grab == Grab::None);
    assert_eq!(w.revision(), 1);
}
