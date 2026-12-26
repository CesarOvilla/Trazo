//! La ventana: une el estado con los paneles, la pluma y los trabajos de fondo.
use crate::canvas::{Canvas, MAX_TEXTURE};
use crate::capture::Capture;
use crate::icons::Icon;
use crate::model::{
    MAX_SIDE,
    brushes::{MAX_SIZE, MIN_SIZE},
    editor::{Editor, Mode, Tool},
    shortcuts::{Action, action_for},
    studio::{Closed, Studio},
    view::View,
};
use crate::ui::{Textures, gallery::GalleryUi, panels::Popup, modals::Modal};
use crate::update::{self, Ready};
use crate::{crash, theme};
use eframe::egui::{self, ColorImage, Key, Pos2, Rect, ViewportCommand};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use trazo_core::{Document, Px, Raster};
use trazo_input::PenInput;
use trazo_io::{Artwork, ExportFormat, Gallery};
use trazo_tools::CanvasOp;

/// Qué se hará con el archivo que ella elija.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFor {
    /// Dibujo nuevo a partir de una imagen o PSD.
    NewDrawing,
    /// Imagen en una capa del dibujo abierto.
    Layer,
    /// Imagen tenue para calcar.
    Trace,
    Export(ExportFormat),
    Video(u32),
}

pub enum Msg {
    Listed { trash: bool, items: Result<Vec<Artwork>, String> },
    Thumb { id: String, modified: u64, image: Option<ColorImage> },
    Opened(Result<(Artwork, Document), String>),
    Placed { trace: bool, image: Result<(String, i32, i32, Vec<Px>), String> },
    File(FileFor, Option<PathBuf>),
    Exported(Result<PathBuf, String>),
    Update(Option<Ready>),
}

pub struct Toast {
    pub text: String,
    pub until: Instant,
    pub error: bool,
}

/// Quién tiene tomado el lienzo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    None,
    Pen,
    Mouse,
    /// El toque solo cerró un panel: se ignora hasta levantar.
    Swallow,
}

pub struct App {
    pub studio: Studio,
    pub canvas: Option<Canvas>,
    pub pen: Option<PenInput>,
    pub gallery: GalleryUi,
    pub popup: Popup,
    pub modal: Modal,
    pub toasts: Vec<Toast>,
    pub hidden_ui: bool,
    pub grab: Grab,
    pub pen_near: bool,
    /// Solo con `TRAZO_MEDIR`.
    pub meter: Option<crate::meter::Meter>,
    pub touching: bool,
    pub tex: Textures,
    pub hint: usize,
    pub busy: Option<&'static str>,
    pub hsv: [f32; 3],
    pub hex: String,
    /// Botones de la barra, para colgar de ellos los paneles.
    pub anchors: std::collections::HashMap<Popup, Rect>,
    pub fitted: Option<View>,
    /// Panel abierto desde abajo; si llega hasta arriba, los botones de esa zona se apartan.
    pub tall_popup: Option<Rect>,
    pub last_viewport: Option<crate::model::view::Viewport>,
    pub last_panel_layers: bool,
    pub size_preview: Option<Instant>,
    pub layer_drag: Option<(usize, usize)>,
    pub canvas_rect: Rect,
    pub canvas_layer: egui::LayerId,
    /// Después de cerrar el dibujo: salir de la app o volver a la galería.
    pub quitting: bool,
    /// Versión nueva ya descargada.
    pub update: Option<Ready>,
    may_quit: bool,
    tab: bool,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    pub ctx: egui::Context,
    capture: Option<Capture>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, gallery: Gallery, data: &Path, capture: Option<Capture>) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::install_fonts(&ctx);
        // Ctrl y +, - o 0 son del lienzo; egui además agrandaría toda la interfaz.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let wake = {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        let studio = Studio::new(gallery, data, Arc::new(wake.clone()));
        theme::apply(&ctx, studio.prefs.dark);
        if capture.is_some()
            && let Some(rs) = &cc.wgpu_render_state
        {
            let i = rs.adapter.get_info();
            println!("GPU: {} ({:?}, {:?})", i.name, i.device_type, i.backend);
        }
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            studio,
            canvas: cc.wgpu_render_state.clone().map(Canvas::new),
            pen: capture.is_none().then(|| PenInput::install(cc, Box::new(wake))),
            gallery: GalleryUi::default(),
            popup: Popup::None,
            modal: Modal::None,
            toasts: vec![],
            hidden_ui: false,
            grab: Grab::None,
            pen_near: false,
            meter: std::env::var_os("TRAZO_MEDIR").map(|_| Default::default()),
            touching: false,
            tex: Textures::default(),
            hint: 0,
            busy: None,
            hsv: [0.0; 3],
            hex: String::new(),
            anchors: Default::default(),
            fitted: None,
            tall_popup: None,
            last_viewport: None,
            last_panel_layers: false,
            size_preview: None,
            layer_drag: None,
            canvas_rect: Rect::NOTHING,
            canvas_layer: egui::LayerId::background(),
            quitting: false,
            update: None,
            may_quit: false,
            tab: false,
            tx,
            rx,
            ctx,
            capture,
        };
        if let Some(p) = &mut app.pen {
            let saver = app.studio.saver.clone();
            p.on_session_end(Box::new(move || crate::model::studio::save_open(&saver)));
        }
        app.refresh_gallery();
        if app.capture.is_none() {
            app.look_for_update(data.join("actualizacion"));
        }
        app
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        self.toasts.retain(|t| t.text != text);
        let secs = if error { 8 } else { 4 };
        self.toasts.push(Toast { text, until: Instant::now() + Duration::from_secs(secs), error });
    }
    pub fn error(&mut self, text: impl Into<String>) {
        let text = text.into();
        crash::log(&text);
        self.toast(text, true);
    }

    /// Corre algo fuera del hilo de la interfaz y entrega su mensaje.
    pub fn background(&self, f: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }

    // ---- Actualizaciones ----

    fn look_for_update(&mut self, dir: PathBuf) {
        let before = std::mem::replace(&mut self.studio.prefs.version, update::CURRENT.into());
        if !before.is_empty() && before != update::CURRENT {
            self.toast(format!("Trazo se actualizó a la versión {}.", update::CURRENT), false);
        }
        if update::enabled() {
            self.background(move || Msg::Update(update::find(&dir)));
        }
    }
    /// Cierra, instala y vuelve a abrir.
    pub fn update_now(&mut self) {
        if let Some(r) = &self.update {
            update::schedule(r, true);
            self.studio.save_prefs();
            self.quit();
        }
    }

    // ---- Galería ----

    pub fn refresh_gallery(&mut self) {
        let g = self.studio.gallery.clone();
        let trash = self.gallery.trash;
        self.background(move || Msg::Listed { trash, items: if trash { g.list_trash() } else { g.list() } });
    }
    pub fn request_thumb(&self, a: &Artwork) {
        let (g, a) = (self.studio.gallery.clone(), a.clone());
        self.background(move || {
            let image = g
                .thumbnail(&a)
                .ok()
                .filter(|(w, h, px)| px.len() == (w * h * 4) as usize)
                .map(|(w, h, px)| ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px));
            Msg::Thumb { id: a.id, modified: a.modified, image }
        });
    }
    pub fn open_artwork(&mut self, a: &Artwork) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some("Abriendo…");
        let (g, a) = (self.studio.gallery.clone(), a.clone());
        self.background(move || {
            Msg::Opened(g.load(&a).and_then(|d| {
                if d.width().max(d.height()) > MAX_TEXTURE {
                    return Err(format!("«{}» es demasiado grande para abrirlo aquí.", a.title));
                }
                Ok((a, d))
            }))
        });
    }
    pub fn new_drawing(&mut self, w: i32, h: i32, transparent: bool) {
        let mut d = Document::new(w.clamp(1, MAX_SIDE), h.clamp(1, MAX_SIDE));
        if transparent {
            d.background = None;
        }
        self.create("Dibujo", d);
    }
    fn create(&mut self, title: &str, d: Document) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some("Preparando el lienzo…");
        let (g, title) = (self.studio.gallery.clone(), title.to_string());
        self.background(move || Msg::Opened(g.create(&title, &d).map(|a| (a, d))));
    }
    /// Vuelve a la galería (o sale) cuando el disco confirme que todo quedó guardado.
    pub fn leave_editor(&mut self, quitting: bool) {
        self.quitting = quitting;
        self.popup = Popup::None;
        self.studio.begin_close();
    }
    fn after_close(&mut self, r: Closed) {
        match r {
            Closed::Failed(e) => self.modal = Modal::SaveFailed(e),
            Closed::Done if self.quitting => self.quit(),
            Closed::Done => self.show_gallery(),
        }
    }
    pub fn show_gallery(&mut self) {
        if let Some(c) = &mut self.canvas {
            c.clear();
        }
        self.tex.layers.clear();
        self.hidden_ui = false;
        self.grab = Grab::None;
        self.gallery.trash = false;
        self.refresh_gallery();
    }
    pub fn quit(&mut self) {
        self.may_quit = true;
        self.ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    // ---- Archivos ----

    pub fn ask_file(&mut self, what: FileFor) {
        let name = self.studio.editor.as_ref().map_or("Dibujo".into(), |e| safe_name(&e.art.title));
        let ask = move || {
            let d = rfd::FileDialog::new();
            let save = |filter: &str, ext: &str| {
                let p = d.clone().add_filter(filter, &[ext]).set_file_name(format!("{name}.{ext}")).save_file();
                p.map(|p| if p.extension().is_some() { p } else { p.with_extension(ext) })
            };
            let images = ["png", "jpg", "jpeg", "bmp", "webp"];
            match what {
                FileFor::NewDrawing => {
                    let all: Vec<&str> = images.iter().copied().chain(["psd"]).collect();
                    d.add_filter("Imágenes y PSD", &all).pick_file()
                }
                FileFor::Layer | FileFor::Trace => d.add_filter("Imágenes", &images).pick_file(),
                FileFor::Export(ExportFormat::Png | ExportFormat::PngTransparent) => save("Imagen PNG", "png"),
                FileFor::Export(ExportFormat::Jpeg) => save("Imagen JPEG", "jpg"),
                FileFor::Export(ExportFormat::Psd) => save("PSD con capas", "psd"),
                FileFor::Video(_) => save("Video MP4", "mp4"),
            }
        };
        if cfg!(target_os = "macos") {
            // macOS solo permite diálogos desde el hilo principal.
            let p = ask();
            let _ = self.tx.send(Msg::File(what, p));
            self.ctx.request_repaint();
        } else {
            self.background(move || Msg::File(what, ask()));
        }
    }

    pub fn file_chosen(&mut self, what: FileFor, path: PathBuf) {
        let title = path.file_stem().map_or("Imagen".into(), |s| s.to_string_lossy().into_owned());
        match what {
            FileFor::NewDrawing => {
                if self.studio.editor.is_some() || self.busy.is_some() {
                    return;
                }
                self.busy = Some("Importando…");
                let g = self.studio.gallery.clone();
                self.background(move || Msg::Opened(import(&path).and_then(|d| Ok((g.create(&title, &d)?, d)))));
            }
            FileFor::Layer | FileFor::Trace => {
                self.busy = Some("Importando…");
                self.background(move || {
                    let image = trazo_io::import_image(&path).map(|(w, h, px)| {
                        let (w, h, px) = shrink(w, h, px);
                        (title, w, h, px)
                    });
                    Msg::Placed { trace: what == FileFor::Trace, image }
                });
            }
            FileFor::Export(f) => {
                let Some(e) = &self.studio.editor else { return };
                self.busy = Some("Exportando…");
                let d = e.saveable().clone();
                self.background(move || Msg::Exported(trazo_io::export(&d, &path, f).map(|()| path)));
            }
            FileFor::Video(secs) => {
                let Some(t) = self.studio.timelapse.clone() else {
                    return self.error("Este dibujo no tiene grabación del proceso.");
                };
                self.busy = Some("Preparando el video… puede tardar un poco");
                self.background(move || {
                    t.flush();
                    Msg::Exported(t.export_mp4(&path, secs).map(|()| path))
                });
            }
        }
    }

    fn receive(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Listed { trash, items } if trash == self.gallery.trash => match items {
                    Ok(v) => self.gallery.items = Some(v),
                    Err(e) => {
                        self.gallery.items.get_or_insert_default();
                        self.error(e);
                    }
                },
                Msg::Listed { .. } => {}
                Msg::Thumb { id, modified, image } => {
                    let t = image.map(|i| self.ctx.load_texture(format!("mini-{id}"), i, Default::default()));
                    self.gallery.thumbs.insert(id, (modified, t));
                }
                Msg::Opened(r) => {
                    self.busy = None;
                    match r {
                        Ok((a, d)) => self.show_document(a, d),
                        Err(e) => self.error(e),
                    }
                }
                Msg::Placed { trace, image } => {
                    self.busy = None;
                    match (image, &mut self.studio.editor) {
                        (Ok((_, w, h, px)), Some(e)) if trace => e.place_trace(w, h, px),
                        (Ok((name, w, h, px)), Some(e)) => e.place_image(&name, w, h, px, None),
                        (Err(e), _) => self.error(e),
                        _ => {}
                    }
                }
                Msg::File(what, Some(p)) => self.file_chosen(what, p),
                Msg::File(_, None) => {}
                Msg::Update(r) => {
                    // Se instala al cerrar, para no interrumpirla.
                    if let Some(r) = &r {
                        update::schedule(r, false);
                    }
                    self.update = r;
                }
                Msg::Exported(r) => {
                    self.busy = None;
                    match r {
                        Ok(p) => {
                            let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                            self.toast(format!("Listo: se guardó «{n}»."), false);
                        }
                        Err(e) => self.error(e),
                    }
                }
            }
        }
    }

    pub fn show_document(&mut self, a: Artwork, d: Document) {
        self.studio.open(a, d);
        self.popup = Popup::None;
        self.modal = Modal::None;
        self.fitted = None;
        self.hint = 0;
    }

    // ---- Acciones ----

    pub fn act(&mut self, a: Action) {
        // Mover la vista o cambiar de herramienta con la punta apoyada haría saltar la línea.
        let moves_view = matches!(
            a,
            Action::ToggleUi | Action::MirrorView | Action::Fit | Action::ZoomIn | Action::ZoomOut | Action::Tool(_)
        );
        if moves_view && matches!(self.grab, Grab::Pen | Grab::Mouse) {
            return;
        }
        if a == Action::ToggleUi {
            self.hidden_ui = !self.hidden_ui;
            self.popup = Popup::None;
            return;
        }
        if a == Action::ToggleMini {
            self.studio.prefs.mini_open = !self.studio.prefs.mini_open;
            return;
        }
        if a == Action::Cancel && self.popup != Popup::None {
            self.popup = Popup::None;
            return;
        }
        if a == Action::Save {
            self.studio.save_now();
            return;
        }
        let Studio { editor: Some(e), prefs, .. } = &mut self.studio else { return };
        let center = e.viewport.center();
        let drawing = matches!(e.mode, Mode::Draw);
        match a {
            Action::Undo => e.undo(),
            Action::Redo => e.redo(),
            Action::Tool(Tool::Eraser) if e.tool == Tool::Eraser => e.toggle_eraser(),
            Action::Tool(t) => e.set_tool(t),
            Action::Smaller | Action::Bigger => {
                let up = a == Action::Bigger;
                let step = |v: f32| {
                    let n = if up { (v * 1.12).max(v + 1.0) } else { (v / 1.12).min(v - 1.0) };
                    n.round().clamp(MIN_SIZE, MAX_SIZE)
                };
                if let Some(m) = e.tool.brush_mode() {
                    prefs.brushes.edit(m, |b| b.size = step(b.size));
                } else if e.tool == Tool::Shape {
                    prefs.shape_width = step(prefs.shape_width);
                }
                self.size_preview = Some(Instant::now());
            }
            Action::Fit => self.fit(),
            Action::ZoomIn => e.view.zoom_around(&e.viewport, center, 1.25),
            Action::ZoomOut => e.view.zoom_around(&e.viewport, center, 0.8),
            Action::MirrorView => e.view.mirror(),
            Action::SelectAll => e.select_all(),
            Action::Deselect => e.select(None),
            Action::Delete if drawing => e.delete_selected(),
            Action::Accept if !drawing && !matches!(e.mode, Mode::Text(_)) => e.accept(),
            Action::Cancel if !drawing => e.cancel_mode(),
            Action::Cancel => e.cancel_drag(),
            Action::Delete | Action::Accept | Action::Save | Action::ToggleUi | Action::ToggleMini => {}
        }
    }

    pub fn fit(&mut self) {
        if let Some(e) = &mut self.studio.editor {
            e.fit();
            self.fitted = Some(e.view);
        }
    }

    pub fn copy(&mut self, cut: bool) {
        let Some(e) = &mut self.studio.editor else { return };
        let Some(c) = e.copy() else { return };
        if cut {
            e.delete_selected();
        }
        let size = [c.bounds.width() as usize, c.bounds.height() as usize];
        self.ctx.copy_image(ColorImage::from_rgba_premultiplied(size, c.pixels.as_flattened()));
        self.studio.clip = Some(c);
        self.toast(if cut { "Cortado. Pégalo con Ctrl + V." } else { "Copiado. Pégalo con Ctrl + V." }, false);
    }
    /// Pega la imagen del sistema, o lo copiado aquí mismo en su lugar de origen.
    pub fn paste(&mut self, image: Option<&ColorImage>) {
        let Studio { editor: Some(e), clip, .. } = &mut self.studio else { return };
        let ours = clip.as_ref().filter(|c| {
            image.is_none_or(|i| i.resolution() == [c.bounds.width() as usize, c.bounds.height() as usize])
        });
        match (ours, image) {
            (Some(c), _) => {
                e.place_image("Pegado", c.bounds.width(), c.bounds.height(), c.pixels.clone(), Some(c.bounds));
            }
            (None, Some(i)) => {
                let px = i.pixels().iter().map(|c| c.to_array()).collect();
                let (w, h, px) = shrink(i.width() as i32, i.height() as i32, px);
                e.place_image("Pegado", w, h, px, None);
            }
            (None, None) => self.toast("Todavía no has copiado nada.", false),
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        let tab = std::mem::take(&mut self.tab);
        if self.studio.editor.is_none() || self.studio.is_closing() || self.modal.is_open() || self.busy.is_some() {
            return;
        }
        if ctx.text_edit_focused() {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.act(Action::Cancel);
            }
            return;
        }
        if tab {
            self.act(Action::ToggleUi);
        }
        for ev in ctx.input(|i| i.events.clone()) {
            match ev {
                egui::Event::Key { key, pressed: true, modifiers, repeat, .. } => {
                    let Some(a) = action_for(key, modifiers) else { continue };
                    let repeats = matches!(
                        a,
                        Action::Undo | Action::Redo | Action::Smaller | Action::Bigger | Action::ZoomIn | Action::ZoomOut
                    );
                    if !repeat || repeats {
                        self.act(a);
                    }
                }
                egui::Event::Copy => self.copy(false),
                egui::Event::Cut => self.copy(true),
                egui::Event::Paste(_) => self.paste(None),
                egui::Event::PasteImage(i) => self.paste(Some(&i)),
                _ => {}
            }
        }
    }

    /// Entradas de `Popup` que cambian de estado con el mismo botón.
    pub fn toggle_popup(&mut self, p: Popup) {
        self.popup = if self.popup == p { Popup::None } else { p };
    }
    pub fn is_open(&self, p: Popup) -> bool {
        self.popup == p
    }
    pub fn editor(&mut self) -> Option<&mut Editor> {
        self.studio.editor.as_mut()
    }
    pub fn toggle_theme(&mut self) {
        self.studio.prefs.dark = !self.studio.prefs.dark;
        theme::apply(&self.ctx, self.studio.prefs.dark);
        self.tex.brushes.clear();
    }
    pub fn over_canvas(&self, p: Pos2) -> bool {
        self.canvas_rect.contains(p) && self.ctx.layer_id_at(p).is_none_or(|l| l == self.canvas_layer)
    }
    pub fn theme_icon(&self) -> (Icon, &'static str) {
        if self.studio.prefs.dark { (Icon::Sun, "Tema claro") } else { (Icon::Moon, "Tema oscuro") }
    }
}

/// Nombre de archivo sin caracteres que Windows rechaza.
pub fn safe_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    match s.trim().trim_end_matches('.') {
        "" => "Dibujo".into(),
        s => s.into(),
    }
}

/// Reduce una imagen que no cabe en el tamaño máximo de lienzo.
fn shrink(w: i32, h: i32, px: Vec<Px>) -> (i32, i32, Vec<Px>) {
    if w.max(h) <= MAX_SIDE {
        return (w, h, px);
    }
    let mut d = image_document(w, h, &px);
    limit_size(&mut d);
    let r = &d.layers[0].raster;
    (d.width(), d.height(), r.read_region(r.bounds()))
}
fn image_document(w: i32, h: i32, px: &[Px]) -> Document {
    let mut d = Document::new(w, h);
    d.layers[0].raster = Raster::from_pixels(w, h, px);
    d
}
fn limit_size(d: &mut Document) {
    let (w, h) = (d.width(), d.height());
    if w.max(h) > MAX_SIDE {
        let k = MAX_SIDE as f32 / w.max(h) as f32;
        let f = |v: i32| ((v as f32 * k).round() as i32).clamp(1, MAX_SIDE);
        trazo_tools::canvas_op(d, CanvasOp::Resize { w: f(w), h: f(h) });
    }
}
/// Imagen o PSD como dibujo nuevo, dentro del tamaño máximo.
pub fn import(path: &Path) -> Result<Document, String> {
    let psd = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("psd"));
    let mut d = if psd {
        trazo_io::import_psd(path)?
    } else {
        let (w, h, px) = trazo_io::import_image(path)?;
        let mut d = image_document(w, h, &px);
        d.layers[0].name = "Imagen".into();
        d
    };
    limit_size(&mut d);
    Ok(d)
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // egui usa Tab para saltar entre botones; aquí oculta la interfaz.
        if self.studio.editor.is_some() && !self.modal.is_open() && !ctx.text_edit_focused() {
            let tab = &mut self.tab;
            raw.events.retain(|e| match e {
                egui::Event::Key { key: Key::Tab, pressed, modifiers, .. } if modifiers.is_none() => {
                    *tab |= pressed;
                    false
                }
                _ => true,
            });
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = self.ctx.clone();
        self.receive();
        if let Some(r) = self.studio.poll_close() {
            self.after_close(r);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.may_quit {
            if self.studio.editor.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.leave_editor(true);
            } else {
                self.studio.save_prefs();
            }
        }
        if let Some(d) = self.studio.tick(Instant::now()) {
            ctx.request_repaint_after(d);
        }
        self.keyboard(&ctx);
        if self.studio.editor.is_some() {
            self.editor_screen(root);
        } else {
            if let Some(p) = &mut self.pen {
                p.drain();
            }
            self.gallery_screen(root);
        }
        self.show_modal(&ctx);
        self.show_toasts(&ctx);
        self.show_busy(&ctx);
        if let Some(mut c) = self.capture.take() {
            c.cpu = frame.info().cpu_usage.unwrap_or(0.0);
            if c.step(self, &ctx) {
                self.capture = Some(c);
            } else {
                self.studio.close_blocking();
                self.quit();
            }
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        theme::palette(self.studio.prefs.dark).panel.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        if self.studio.editor.is_some()
            && let Closed::Failed(e) = self.studio.close_blocking()
        {
            crash::log(&format!("Al salir no se pudo guardar: {e}"));
        }
        self.studio.save_prefs();
    }
}
