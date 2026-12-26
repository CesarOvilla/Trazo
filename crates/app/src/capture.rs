//! Recorrido de capturas para revisar la interfaz: `TRAZO_CAPTURA=carpeta`.
//! Usa una galería propia dentro de esa carpeta y nunca la de Documentos.
use crate::app::App;
use crate::model::{
    editor::{Held, Tool},
    studio::Studio,
};
use crate::theme;
use crate::ui::{modals::{Modal, NewDrawing}, panels::Popup};
use eframe::egui::{self, ViewportCommand, vec2};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use trazo_brush::Guide;
use trazo_core::{Blend, Document};
use trazo_input::{PenEvent, PenPhase};
use trazo_tools::Filter;

type Step = (&'static str, fn(&mut App));

/// Ancho y alto en píxeles, y escala de Windows.
const SCREENS: [(f32, f32, f32); 3] = [(1366.0, 768.0, 1.0), (1366.0, 768.0, 1.5), (1920.0, 1080.0, 1.25)];

pub struct Capture {
    dir: PathBuf,
    screen: usize,
    dark: bool,
    step: usize,
    wait: u32,
    shot: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    asked: bool,
    only: Option<String>,
    since: std::time::Instant,
    /// Segundos de trabajo del cuadro anterior, sin la espera a la pantalla.
    pub cpu: f32,
}

fn pen(phase: PenPhase, x: f32, y: f32, pressure: f32, time: f64) -> PenEvent {
    PenEvent { phase, x, y, pressure, tilt_x: 0.0, tilt_y: 0.0, barrel: false, eraser: false, time }
}

/// Trazo de prueba por puntos del lienzo, con presión que sube y baja.
pub fn stroke(app: &mut App, brush: &str, size: f32, color: [u8; 3], pts: &[(f32, f32)]) {
    let Studio { editor: Some(e), prefs, .. } = &mut app.studio else { return };
    prefs.color = color;
    prefs.brushes.select(trazo_brush::BrushMode::Paint, brush);
    prefs.brushes.edit(trazo_brush::BrushMode::Paint, |b| b.size = size);
    e.set_tool(Tool::Brush);
    let mut evs = vec![];
    let n = 40;
    for i in 0..=n {
        let t = i as f32 / n as f32 * (pts.len() - 1) as f32;
        let k = (t as usize).min(pts.len() - 2);
        let f = t - k as f32;
        let at = |j: isize| pts[(k as isize + j).clamp(0, pts.len() as isize - 1) as usize];
        let (a, b, c, d) = (at(-1), at(0), at(1), at(2));
        let cr = |a: f32, b: f32, c: f32, d: f32| {
            0.5 * (2.0 * b + (c - a) * f + (2.0 * a - 5.0 * b + 4.0 * c - d) * f * f + (3.0 * b - a - 3.0 * c + d) * f * f * f)
        };
        let s = e.to_screen((cr(a.0, b.0, c.0, d.0), cr(a.1, b.1, c.1, d.1)));
        let pressure = 0.35 + 0.65 * (std::f32::consts::PI * i as f32 / n as f32).sin();
        let phase = if i == 0 { PenPhase::Down } else if i == n { PenPhase::Up } else { PenPhase::Move };
        evs.push(pen(phase, s.0, s.1, pressure, i as f64 * 0.008));
    }
    e.replay(&evs, &Held::default(), prefs);
}

/// Un paisaje sencillo con varias capas, pinceles y mezclas.
pub fn sample(app: &mut App) {
    let layer = |app: &mut App, name: &str| {
        if let Some(e) = app.editor() {
            e.add_layer();
            e.apply(|d| d.active_layer_mut().name = name.into());
        }
    };
    if let Some(e) = app.editor() {
        e.apply(|d| {
            d.active_layer_mut().name = "Cielo".into();
            trazo_tools::draw_gradient(d, (0.0, 0.0), (0.0, 1100.0), [92, 150, 196, 255], [250, 214, 170, 255], false);
        });
    }
    layer(app, "Sol");
    stroke(app, "aerografo", 420.0, [255, 240, 190], &[(1000.0, 330.0), (1010.0, 335.0), (1005.0, 340.0)]);
    layer(app, "Cerros");
    for (i, c) in [[112, 140, 160], [78, 116, 122], [44, 84, 82]].into_iter().enumerate() {
        let y = 720.0 + 170.0 * i as f32;
        let pts = [(-60.0, y + 60.0), (300.0, y - 90.0 + 40.0 * i as f32), (700.0, y + 40.0), (1050.0, y - 60.0), (1560.0, y + 50.0)];
        for k in 0..4 {
            let q = pts.map(|p| (p.0, p.1 + 65.0 * k as f32 + 60.0));
            stroke(app, "gouache", 200.0, c, &q);
        }
    }
    layer(app, "Hierba");
    for i in 0..26 {
        let x = 60.0 + 55.0 * i as f32;
        let h = 160.0 + 70.0 * ((i * 7 % 5) as f32);
        let lean = 30.0 * ((i % 3) as f32 - 1.0);
        stroke(app, "pluma-g", 26.0, [24, 52, 50], &[(x, 1500.0), (x + lean * 0.3, 1500.0 - h * 0.5), (x + lean, 1500.0 - h)]);
    }
    layer(app, "Flores");
    for i in 0..7 {
        let x = 130.0 + 200.0 * i as f32;
        let y = 1210.0 + 55.0 * ((i * 3 % 4) as f32);
        stroke(app, "corazones", 60.0, [226, 84, 96], &[(x, y), (x + 40.0, y - 20.0), (x + 80.0, y)]);
    }
    if let Some(e) = app.editor() {
        e.apply(|d| {
            d.layers[1].blend = Blend::Screen;
            d.layers[4].clip = false;
        });
    }
    app.studio.prefs.color = [226, 84, 96];
}

fn reset(app: &mut App) {
    app.popup = Popup::None;
    app.modal = Modal::None;
    app.hidden_ui = false;
    app.toasts.clear();
    app.size_preview = None;
    app.studio.prefs.hints_done = true;
    if let Some(e) = app.editor() {
        e.wait();
        e.cancel_mode();
        e.select(None);
        e.guide = Guide::None;
        e.set_tool(Tool::Brush);
        e.doc.active = e.doc.layers.len() - 1;
    }
    app.fit();
}
fn popup(app: &mut App, p: Popup) {
    reset(app);
    app.popup = p;
}
fn tool(app: &mut App, t: Tool) {
    popup(app, Popup::Settings);
    if let Some(e) = app.editor() {
        e.set_tool(t);
    }
}
fn filter(app: &mut App, f: Filter) {
    reset(app);
    if let Some(e) = app.editor() {
        e.start_filter(f);
        e.wait();
    }
}

const STEPS: &[Step] = &[
    ("galeria", |a| {
        reset(a);
        a.studio.close_blocking();
        a.show_gallery();
    }),
    ("nuevo", |a| a.modal = Modal::New(NewDrawing::default())),
    ("papelera", |a| {
        a.modal = Modal::None;
        a.gallery.trash = true;
        a.refresh_gallery();
    }),
    ("editor", |a| {
        a.gallery.trash = false;
        reopen(a);
        reset(a);
    }),
    ("pistas", |a| {
        reset(a);
        a.studio.prefs.hints_done = false;
    }),
    ("herramientas", |a| popup(a, Popup::Tools)),
    ("pinceles", |a| popup(a, Popup::Settings)),
    ("goma", |a| tool(a, Tool::Eraser)),
    ("bote", |a| tool(a, Tool::Bucket)),
    ("figuras", |a| tool(a, Tool::Shape)),
    ("degradado", |a| tool(a, Tool::Gradient)),
    ("filtros", |a| popup(a, Popup::Filters)),
    ("filtro", |a| filter(a, Filter::DropShadow { dx: 14.0, dy: 14.0, blur: 10.0, opacity: 0.6 })),
    ("calcar", |a| {
        reset(a);
        let photo = a.editor().map(|e| e.doc.clone());
        // En un dibujo aparte, para no cambiar el de muestra.
        a.studio.close_blocking();
        let _ = a.studio.create("Calcado", Document::new(1500, 1500));
        if let (Some(photo), Some(e)) = (photo, a.editor()) {
            e.fit();
            let photo = trazo_core::flatten(&photo);
            let (w, h) = e.size();
            e.place_trace(w, h, photo);
            e.accept();
            e.wait();
            e.accept();
        }
        stroke(a, "pluma", 16.0, [34, 40, 49], &[(0.0, 720.0), (320.0, 610.0), (700.0, 740.0), (1050.0, 640.0), (1500.0, 730.0)]);
        a.popup = Popup::Trace;
    }),
    ("lienzo", |a| popup(a, Popup::Canvas)),
    ("recortar", |a| {
        reset(a);
        if let Some(e) = a.editor() {
            e.start_crop();
            e.mode = crate::model::editor::Mode::Crop(trazo_core::IRect::new(200, 180, 1300, 1200));
        }
    }),
    ("transformar", |a| {
        reset(a);
        if let Some(e) = a.editor() {
            e.start_transform();
            e.set_quad(|q, _| crate::model::transform::rotate(q, -0.18));
            e.wait();
        }
    }),
    ("texto", |a| {
        reset(a);
        let Studio { editor: Some(e), prefs, .. } = &mut a.studio else { return };
        prefs.color = [255, 255, 255];
        e.set_tool(Tool::Text);
        let at = e.to_screen((330.0, 420.0));
        e.replay(&[pen(PenPhase::Down, at.0, at.1, 1.0, 0.0), pen(PenPhase::Up, at.0, at.1, 1.0, 0.1)], &Held::default(), prefs);
        if let crate::model::editor::Mode::Text(t) = &mut e.mode {
            t.text = "¡Qué mañana!".into();
            t.style.size = 170.0;
        }
        e.refresh_preview();
    }),
    ("seleccion", |a| {
        popup(a, Popup::Selection);
        if let Some(e) = a.editor() {
            let (w, h) = e.size();
            e.select(Some(trazo_tools::rect_mask(w, h, trazo_core::IRect::new(300, 300, 1100, 1000), true)));
        }
    }),
    ("pulso", |a| popup(a, Popup::Steady)),
    ("reglas", |a| {
        popup(a, Popup::Guides);
        if let Some(e) = a.editor() {
            e.guide = Guide::Kaleidoscope { cx: 750.0, cy: 750.0, n: 8, mirror: true };
        }
    }),
    ("vista", |a| popup(a, Popup::View)),
    ("exportar", |a| popup(a, Popup::Export)),
    ("atajos", |a| {
        reset(a);
        a.modal = Modal::Shortcuts;
    }),
    ("capas", |a| {
        reset(a);
        a.studio.prefs.layers_open = true;
        a.studio.prefs.color_open = false;
        if let Some(e) = a.editor() {
            e.doc.active = 1;
        }
    }),
    ("sin-guardar", |a| {
        reset(a);
        a.studio.prefs.color_open = true;
        a.studio.save_error = Some("x".into());
        a.modal = Modal::SaveFailed("El disco está lleno.".into());
    }),
    ("aviso", |a| {
        a.modal = Modal::None;
        a.studio.save_error = None;
        a.toast("Esta capa está bloqueada. Quítale el candado en Capas para dibujar en ella.", true);
    }),
    ("oculta", |a| {
        reset(a);
        a.hidden_ui = true;
    }),
    ("acercado", |a| {
        reset(a);
        if let Some(e) = a.editor() {
            let vp = e.viewport;
            e.view.zoom_around(&vp, vp.center(), 14.0);
            e.view.rotate_around(&vp, vp.center(), 0.3);
        }
    }),
];

fn reopen(app: &mut App) {
    match &app.studio.editor {
        Some(e) if e.art.title == "Calcado" => {
            app.studio.close_blocking();
        }
        Some(_) => return,
        None => {}
    }
    let g = app.studio.gallery.clone();
    if let Some(a) = g.list().unwrap_or_default().into_iter().find(|a| a.title == "Mañana en el cerro")
        && let Ok(d) = g.load(&a)
    {
        app.show_document(a, d);
    }
}

impl Capture {
    /// Prepara la captura si se pidió; aísla galería y ajustes en su carpeta.
    pub fn from_env() -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("TRAZO_CAPTURA").filter(|v| !v.is_empty())?);
        let (gallery, data) = (dir.join("galeria"), dir.join("datos"));
        for d in [&gallery, &data] {
            let _ = std::fs::remove_dir_all(d);
            let _ = std::fs::create_dir_all(d);
        }
        // SAFETY: se llama al arrancar, antes de crear otros hilos.
        unsafe {
            std::env::set_var("TRAZO_GALERIA", gallery);
            std::env::set_var("TRAZO_DATOS", data);
        }
        Some(Self {
            dir,
            screen: 0,
            dark: false,
            step: 0,
            wait: 0,
            shot: Default::default(),
            asked: false,
            only: std::env::var("TRAZO_CAPTURA_SOLO").ok(),
            since: std::time::Instant::now(),
            cpu: 0.0,
        })
    }

    fn seed(&self, app: &mut App) {
        for (t, bg) in [("Retrato de Lía", [240, 214, 196]), ("Ideas sueltas", [214, 226, 220])] {
            let mut d = Document::new(1200, 1500);
            d.background = Some(bg);
            if app.studio.create(t, d).is_ok() {
                app.studio.editor.as_mut().map(|e| e.fit());
                stroke(app, "lapiz", 14.0, [50, 60, 70], &[(300.0, 900.0), (420.0, 420.0), (760.0, 400.0), (900.0, 860.0), (600.0, 1150.0), (300.0, 900.0)]);
                stroke(app, "pluma", 30.0, [180, 70, 80], &[(480.0, 900.0), (600.0, 960.0), (720.0, 890.0)]);
                app.studio.close_blocking();
            }
        }
        if app.studio.create("Mañana en el cerro", Document::new(1500, 1500)).is_ok() {
            if let Some(e) = app.editor() {
                e.fit();
            }
            sample(app);
            app.studio.close_blocking();
        }
        app.refresh_gallery();
    }

    /// Con el editor abierto y sin tocar nada, cuenta cuántos cuadros se dibujan en 5 s.
    /// También exporta el dibujo, para comparar sus colores con los de las capturas.
    fn idle(&mut self, app: &mut App, ctx: &egui::Context) -> bool {
        self.wait += 1;
        if self.wait == 3 {
            self.seed(app);
            reopen(app);
            reset(app);
            if let Some(e) = app.editor() {
                println!("exportar: {:?}", trazo_io::export(&e.doc, &self.dir.join("exportado.png"), trazo_io::ExportFormat::Png));
            }
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                for _ in 0..8 {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    ctx.request_repaint();
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
                let n = ctx.cumulative_pass_nr();
                std::thread::sleep(std::time::Duration::from_secs(5));
                println!("cuadros en reposo durante 5 s: {}", ctx.cumulative_pass_nr() - n);
                ctx.send_viewport_cmd(ViewportCommand::Close);
                ctx.request_repaint();
            });
        }
        if self.wait < 3 {
            ctx.request_repaint();
        } else if self.wait == 6
            && let Some(ms) = app.canvas.as_ref().and_then(|c| c.measure(1920, 1080))
        {
            println!("lienzo a 1920x1080 en la GPU: {ms:.2} ms");
        }
        true
    }

    /// Un cuadro del recorrido. `false` al terminar.
    pub fn step(&mut self, app: &mut App, ctx: &egui::Context) -> bool {
        if self.only.as_deref() == Some("reposo") {
            return self.idle(app, ctx);
        }
        ctx.request_repaint();
        let native = ctx.native_pixels_per_point().unwrap_or(1.0);
        let (w, h, scale) = SCREENS[self.screen];
        if self.asked {
            let Some(img) = self.shot.lock().ok().and_then(|mut s| s.take()) else { return true };
            self.asked = false;
            let name = format!("{w}x{h}-{:.0}-{}-{:02}-{}.png", scale * 100.0, if self.dark { "oscuro" } else { "claro" }, self.step, STEPS[self.step].0);
            let px: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            let r = image::save_buffer(self.dir.join(&name), &px, img.width() as u32, img.height() as u32, image::ColorType::Rgba8);
            println!("{name} {}x{} {r:?} {} ms, cuadro {:.1} ms", img.width(), img.height(), self.since.elapsed().as_millis(), self.cpu * 1000.0);
            self.since = std::time::Instant::now();
            self.step += 1;
            self.wait = 0;
        }
        while self.wait == 0 && self.step < STEPS.len() {
            // Sin filtro, el recorrido completo; con él, solo los pasos nombrados.
            let skip = self.only.as_ref().is_some_and(|o| !o.split(',').any(|n| n == STEPS[self.step].0));
            if !skip {
                break;
            }
            self.step += 1;
        }
        if self.step >= STEPS.len() {
            self.step = 0;
            self.wait = 0;
            if self.dark {
                self.screen += 1;
            }
            self.dark = !self.dark;
            return self.screen < SCREENS.len();
        }
        self.wait += 1;
        match self.wait {
            1 => {
                if self.screen == 0 && !self.dark && app.studio.gallery.list().is_ok_and(|l| l.is_empty()) {
                    self.seed(app);
                }
                ctx.set_zoom_factor(scale / native);
                app.studio.prefs.dark = self.dark;
                theme::apply(ctx, self.dark);
                app.tex.brushes.clear();
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(w / scale, h / scale)));
            }
            6 => {
                if STEPS[self.step].0 != "galeria" && self.step > 3 {
                    reopen(app);
                }
            }
            8 => STEPS[self.step].1(app),
            30 => {
                let (slot, ctx2) = (self.shot.clone(), ctx.clone());
                ctx.request_screenshot(move |i| {
                    if let Ok(mut s) = slot.lock() {
                        *s = Some(i);
                    }
                    ctx2.request_repaint();
                });
                self.asked = true;
            }
            _ => {}
        }
        true
    }
}
