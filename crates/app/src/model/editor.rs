//! Un dibujo abierto: documento, historial, vista y la herramienta en uso.
use super::{
    prefs::Prefs,
    transform::{self as tf, Handle, Quad},
    view::{P2, View, Viewport},
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, mpsc};
use std::time::Instant;
use trazo_brush::{BrushMode, Guide, PenSample, Stroke, StrokeParams};
use trazo_core::{Document, History, IRect, MAX_LAYERS, Mask, Px, Raster};
use trazo_input::{PenEvent, PenPhase};
use trazo_io::Artwork;
use trazo_tools::{self as tools, CanvasOp, Filter, Floating, MaskOp, Reference, ShapeStyle, TextStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Tool {
    #[default]
    Brush,
    Eraser,
    Smudge,
    Blur,
    Transform,
    Wand,
    Lasso,
    Select,
    Bucket,
    Shape,
    Gradient,
    Text,
    Picker,
}

impl Tool {
    pub fn brush_mode(self) -> Option<BrushMode> {
        match self {
            Self::Brush => Some(BrushMode::Paint),
            Self::Eraser => Some(BrushMode::Erase),
            Self::Smudge => Some(BrushMode::Smudge),
            Self::Blur => Some(BrushMode::Blur),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Brush => "Pincel",
            Self::Eraser => "Goma",
            Self::Smudge => "Difuminar",
            Self::Blur => "Desenfocar",
            Self::Transform => "Transformar",
            Self::Wand => "Varita",
            Self::Lasso => "Lazo",
            Self::Select => "Rectángulo",
            Self::Bucket => "Bote",
            Self::Shape => "Figuras",
            Self::Gradient => "Degradado",
            Self::Text => "Texto",
            Self::Picker => "Cuentagotas",
        }
    }
    pub fn selects(self) -> bool {
        matches!(self, Self::Wand | Self::Lasso | Self::Select)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Hover,
    Down,
    Move,
    Up,
}

/// Pluma o ratón, en píxeles físicos de la ventana.
#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    pub phase: Phase,
    pub at: P2,
    pub pressure: f32,
    pub tilt: P2,
    pub time: f64,
    pub eraser: bool,
    /// Botón lateral: toma color.
    pub pick: bool,
}

impl Pointer {
    /// Lectura de la pluma; `None` si se alejó de la tableta.
    pub fn from_pen(ev: &PenEvent) -> Option<Self> {
        let phase = match ev.phase {
            PenPhase::Hover => Phase::Hover,
            PenPhase::Down => Phase::Down,
            PenPhase::Move => Phase::Move,
            PenPhase::Up => Phase::Up,
            PenPhase::Leave => return None,
        };
        Some(Self {
            phase,
            at: (ev.x, ev.y),
            pressure: ev.pressure,
            tilt: (ev.tilt_x, ev.tilt_y),
            time: ev.time,
            eraser: ev.eraser,
            pick: ev.barrel,
        })
    }
}

/// Teclas que cambian lo que hace el puntero mientras se mantienen.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held {
    pub shift: bool,
    pub alt: bool,
    pub space: bool,
    pub rotate: bool,
}

pub enum Drag {
    None,
    Pan(P2),
    Spin(P2),
    Stroke { stroke: Box<Stroke>, before: Document, changed: bool },
    Pick,
    Lasso(Vec<P2>),
    /// Rectángulo, figura o degradado entre dos puntos.
    Span { from: P2, to: P2, before: Document, preview: bool },
    Quad { handle: Handle, start: Quad, from: P2 },
    Crop { handle: Handle, start: IRect, from: P2 },
    GuideCenter,
    Text { start: P2, from: P2 },
}

pub struct Transforming {
    pub floating: Arc<Floating>,
    pub quad: Quad,
    pub perspective: bool,
    pub proportional: bool,
}
pub struct Filtering {
    pub filter: Filter,
    /// Con el dedo en «Ver original» se compara contra el dibujo sin filtro.
    pub compare: bool,
}
pub struct Typing {
    pub text: String,
    pub at: P2,
    pub style: TextStyle,
    pub font: usize,
}

/// Lo que ocupa el lienzo hasta aceptar o cancelar.
pub enum Mode {
    Draw,
    Transform(Transforming),
    Filter(Filtering),
    Text(Typing),
    Crop(IRect),
}

pub const FONTS: [(&str, &[u8]); 3] = [
    ("Redonda", include_bytes!("../../assets/fuentes/Nunito-ExtraBold.ttf")),
    ("A mano", include_bytes!("../../assets/fuentes/PatrickHand-Regular.ttf")),
    ("Cómic", include_bytes!("../../assets/fuentes/ComicNeue-Bold.ttf")),
];

type JobResult = Result<(Document, bool), String>;
struct Job {
    rx: mpsc::Receiver<JobResult>,
    label: &'static str,
    started: Instant,
    /// Vista previa de un modo; si no, es una acción que va al historial.
    preview: bool,
}

pub struct Clip {
    pub bounds: IRect,
    pub pixels: Vec<Px>,
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub struct Editor {
    pub art: Artwork,
    pub doc: Document,
    pub history: History,
    pub view: View,
    pub viewport: Viewport,
    pub tool: Tool,
    last_paint: Tool,
    pub mode: Mode,
    /// Documento al entrar al modo; cancelar vuelve a él.
    before_mode: Option<Document>,
    /// Base sobre la que se calcula la vista previa del modo.
    base: Option<Document>,
    pub drag: Drag,
    samples: Vec<PenSample>,
    drag_dirty: bool,
    job: Option<Job>,
    job_stale: bool,
    accept_when_ready: bool,
    pub guide: Guide,
    /// El centro de la regla solo se arrastra con su panel abierto: si no, no se podría
    /// dibujar cerca de él.
    pub guide_edit: bool,
    pub mask_op: MaskOp,
    pub ellipse: bool,
    /// Último punto conocido del puntero sobre el lienzo.
    pub hover: Option<P2>,
    /// Lo que hará la pluma al apoyarse con un botón apretado: borrar, tomar color.
    pub hover_erase: bool,
    pub hover_pick: bool,
    pub picked: Option<[u8; 3]>,
    /// Sube con cada acción terminada; el autoguardado compara contra ella.
    pub revision: u64,
    pub last_change: Instant,
    coalescing: Option<&'static str>,
    /// El tamaño del lienzo cambió: hay que volver a encuadrar.
    pub needs_fit: bool,
    pub notices: Vec<String>,
    pub wake: Wake,
}

/// Tenue, pero con lo necesario para distinguir los contornos.
const TRACE_OPACITY: f32 = 0.3;
const UNDO_LIMIT: usize = 80;
/// Memoria para deshacer. Un cambio a lienzo completo de 4096×4096 ocupa 64 MB por capa:
/// sin tope, 80 pasos llenarían una PC de 8 GB.
const UNDO_BYTES: usize = 1 << 30;

fn sample(p: &Pointer, c: P2) -> PenSample {
    PenSample { x: c.0, y: c.1, pressure: p.pressure, tilt_x: p.tilt.0, tilt_y: p.tilt.1, time: p.time }
}

pub fn same_document(a: &Document, b: &Document) -> bool {
    let same_mask = match (&a.selection, &b.selection) {
        (None, None) => true,
        (Some(x), Some(y)) => Arc::ptr_eq(&x.data, &y.data),
        _ => false,
    };
    same_mask
        && (a.width(), a.height(), a.background, a.layers.len()) == (b.width(), b.height(), b.background, b.layers.len())
        && a.layers.iter().zip(&b.layers).all(|(x, y)| {
            x.id == y.id
                && x.name == y.name
                && (x.visible, x.opacity, x.blend) == (y.visible, y.opacity, y.blend)
                && (x.clip, x.alpha_lock, x.locked, x.trace) == (y.clip, y.alpha_lock, y.locked, y.trace)
                && x.raster.diff(&y.raster).is_empty()
        })
}

impl Editor {
    pub fn new(art: Artwork, doc: Document, tool: Tool, wake: Wake) -> Self {
        let tool = if tool.brush_mode().is_some() { tool } else { Tool::Brush };
        Self {
            art,
            doc,
            history: History::with_budget(UNDO_LIMIT, UNDO_BYTES),
            view: View::default(),
            viewport: Viewport::default(),
            tool,
            last_paint: if tool == Tool::Eraser { Tool::Brush } else { tool },
            mode: Mode::Draw,
            before_mode: None,
            base: None,
            drag: Drag::None,
            samples: vec![],
            drag_dirty: false,
            job: None,
            job_stale: false,
            accept_when_ready: false,
            guide: Guide::None,
            guide_edit: false,
            mask_op: MaskOp::Replace,
            ellipse: false,
            hover: None,
            hover_erase: false,
            hover_pick: false,
            picked: None,
            revision: 0,
            last_change: Instant::now(),
            coalescing: None,
            needs_fit: true,
            notices: vec![],
            wake,
        }
    }

    pub fn size(&self) -> (i32, i32) {
        (self.doc.width(), self.doc.height())
    }
    pub fn to_canvas(&self, p: P2) -> P2 {
        self.view.to_canvas(&self.viewport, self.size(), p)
    }
    pub fn to_screen(&self, p: P2) -> P2 {
        self.view.to_screen(&self.viewport, self.size(), p)
    }
    pub fn fit(&mut self) {
        self.view.fit(&self.viewport, self.size());
    }

    // ---- Historial y cambios ----

    fn touch(&mut self) {
        self.revision += 1;
        self.last_change = Instant::now();
    }
    fn commit(&mut self, before: &Document) {
        self.history.push(before);
        if (before.width(), before.height()) != self.size() {
            self.needs_fit = true;
        }
        self.coalescing = None;
        self.touch();
    }
    /// Cambio inmediato. Si al final nada cambió, no deja rastro en el historial (ni
    /// pierde lo que se podía rehacer).
    pub fn apply(&mut self, f: impl FnOnce(&mut Document)) -> bool {
        if !self.ready() {
            return false;
        }
        let before = self.doc.clone();
        f(&mut self.doc);
        if same_document(&before, &self.doc) {
            return false;
        }
        self.commit(&before);
        true
    }
    /// Como `apply`, pero los cambios seguidos con la misma clave (arrastrar un
    /// deslizador) quedan como un solo paso. `end_coalesce` lo cierra.
    pub fn apply_live(&mut self, key: &'static str, f: impl FnOnce(&mut Document)) {
        if self.coalescing == Some(key) && self.ready() {
            f(&mut self.doc);
            self.touch();
        } else if self.apply(f) {
            self.coalescing = Some(key);
        }
    }
    pub fn end_coalesce(&mut self) {
        self.coalescing = None;
    }
    /// ¿Se puede empezar una acción nueva?
    pub fn ready(&self) -> bool {
        self.job.is_none() && matches!(self.mode, Mode::Draw) && matches!(self.drag, Drag::None)
    }
    pub fn can_undo(&self) -> bool {
        self.ready() && self.history.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        self.ready() && self.history.can_redo()
    }
    pub fn undo(&mut self) {
        if matches!(self.drag, Drag::Stroke { .. }) {
            return self.cancel_drag();
        }
        if !matches!(self.mode, Mode::Draw) {
            return self.cancel_mode();
        }
        self.step(History::undo);
    }
    pub fn redo(&mut self) {
        self.step(History::redo);
    }
    fn step(&mut self, f: fn(&mut History, &mut Document) -> bool) {
        if !self.ready() {
            return;
        }
        let size = self.size();
        if f(&mut self.history, &mut self.doc) {
            self.needs_fit |= size != self.size();
            self.coalescing = None;
            self.touch();
        }
    }
    /// Lo que debe guardarse: nunca una vista previa sin aceptar.
    pub fn saveable(&self) -> &Document {
        if let Some(d) = &self.before_mode {
            return d;
        }
        match &self.drag {
            Drag::Stroke { before, .. } | Drag::Span { before, .. } => before,
            _ => &self.doc,
        }
    }
    pub fn notice(&mut self, s: impl Into<String>) {
        self.notices.push(s.into());
    }

    // ---- Trabajos largos ----

    /// Acción que puede tardar: corre en otro hilo sobre una copia.
    pub fn run(&mut self, label: &'static str, f: impl FnOnce(&mut Document) -> Result<(), String> + Send + 'static) {
        if self.ready() {
            self.spawn(label, self.doc.clone(), false, f);
        }
    }
    fn spawn(
        &mut self,
        label: &'static str,
        mut doc: Document,
        preview: bool,
        f: impl FnOnce(&mut Document) -> Result<(), String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let wake = self.wake.clone();
        self.job = Some(Job { rx, label, started: Instant::now(), preview });
        std::thread::spawn(move || {
            let before = doc.clone();
            let r = f(&mut doc).map(|()| {
                let changed = !same_document(&before, &doc);
                (doc, changed)
            });
            let _ = tx.send(r);
            wake();
        });
    }
    /// Etiqueta del trabajo en curso y segundos que lleva.
    pub fn busy(&self) -> Option<(&'static str, f32)> {
        self.job.as_ref().map(|j| (j.label, j.started.elapsed().as_secs_f32()))
    }
    /// Los modos muestran su propio indicador junto a Aceptar.
    pub fn ready_mode(&self) -> bool {
        matches!(self.mode, Mode::Draw)
    }
    /// Recoge trabajos terminados. Se llama en cada cuadro.
    pub fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        let result = match job.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Algo falló y el cambio no se aplicó. Tu dibujo sigue igual.".into()),
            Ok(r) => r,
        };
        self.finish_job(result);
    }
    /// Espera al trabajo en curso (al salir y en las pruebas).
    pub fn wait(&mut self) {
        while let Some(job) = &self.job {
            let r = job.rx.recv().unwrap_or_else(|_| Err("Algo falló y el cambio no se aplicó.".into()));
            self.finish_job(r);
        }
    }
    fn finish_job(&mut self, result: JobResult) {
        let Some(job) = self.job.take() else { return };
        match result {
            Err(e) => {
                self.notice(e);
                if job.preview {
                    self.job_stale = false;
                    self.accept_when_ready = false;
                }
            }
            Ok((doc, _)) if job.preview => {
                if self.job_stale {
                    self.refresh_preview();
                    return;
                }
                self.doc = doc;
                if self.accept_when_ready {
                    self.accept();
                }
            }
            Ok((doc, changed)) => {
                if changed {
                    let before = std::mem::replace(&mut self.doc, doc);
                    self.commit(&before);
                }
            }
        }
    }

    // ---- Modos con Aceptar y Cancelar ----

    fn enter(&mut self, before: Document, mode: Mode) {
        self.base = Some(self.doc.clone());
        self.before_mode = Some(before);
        self.mode = mode;
        self.accept_when_ready = false;
        self.job_stale = false;
    }
    fn leave(&mut self) {
        self.mode = Mode::Draw;
        self.base = None;
        self.before_mode = None;
        self.drag = Drag::None;
        self.job_stale = false;
        self.accept_when_ready = false;
    }
    pub fn cancel_mode(&mut self) {
        if let Some(b) = self.before_mode.take() {
            self.doc = b;
            self.job = None;
        }
        self.leave();
        if self.tool == Tool::Transform {
            self.tool = self.last_paint;
        }
    }
    pub fn accept(&mut self) {
        // Enter con la punta aún apoyada: se cierra el gesto para no dejar la vista rápida.
        self.end_drag();
        if self.job.is_some() {
            self.accept_when_ready = true;
            return;
        }
        let Some(before) = self.before_mode.take() else { return };
        self.settle_trace(&before);
        // La selección marcaba el lugar de origen; tras mover ya no corresponde a nada.
        if matches!(self.mode, Mode::Transform(_)) && !same_document(&before, &self.doc) {
            self.doc.selection = None;
        }
        match std::mem::replace(&mut self.mode, Mode::Draw) {
            Mode::Crop(r) => {
                self.doc = before;
                self.leave();
                if r != self.doc.bounds() {
                    self.run("Recortando…", move |d| {
                        tools::canvas_op(d, CanvasOp::Crop(r));
                        Ok(())
                    });
                }
                return;
            }
            Mode::Text(t) if t.text.trim().is_empty() => self.doc = before,
            _ => {
                if !same_document(&before, &self.doc) {
                    self.commit(&before);
                }
            }
        }
        self.leave();
        if self.tool == Tool::Transform {
            self.tool = self.last_paint;
        }
    }
    /// Al salir: lo que estaba a medias se queda como se ve.
    pub fn settle(&mut self) {
        self.end_drag();
        self.wait();
        if !matches!(self.mode, Mode::Draw | Mode::Filter(_) | Mode::Crop(_)) {
            self.accept();
        } else if !matches!(self.mode, Mode::Draw) {
            self.cancel_mode();
        }
        self.wait();
    }

    /// Recalcula la vista previa del modo con calidad final.
    pub fn refresh_preview(&mut self) {
        if self.job.as_ref().is_some_and(|j| j.preview) {
            self.job_stale = true;
            return;
        }
        self.job_stale = false;
        let Some(base) = self.base.clone() else { return };
        match &self.mode {
            Mode::Filter(f) => {
                let filter = f.filter.clone();
                self.spawn("Aplicando el filtro…", base, true, move |d| {
                    tools::apply_filter(d, &filter);
                    Ok(())
                });
            }
            Mode::Transform(t) => {
                let (fl, q) = (t.floating.clone(), t.quad);
                self.spawn("Transformando…", base, true, move |d| {
                    render_floating(&fl, d, &q, false);
                    Ok(())
                });
            }
            Mode::Text(t) => {
                let mut d = base;
                let r = if t.text.trim().is_empty() {
                    Ok(IRect::EMPTY)
                } else {
                    tools::draw_text(&mut d, &t.text, t.at, &t.style, FONTS[t.font.min(FONTS.len() - 1)].1)
                };
                match r {
                    Ok(_) => self.doc = d,
                    Err(e) => self.notice(e),
                }
            }
            Mode::Draw | Mode::Crop(_) => {}
        }
    }
    /// Vista previa rápida mientras se arrastra.
    fn fast_transform(&mut self) {
        // Un cálculo de calidad ya no sirve: la posición cambió.
        if self.job.as_ref().is_some_and(|j| j.preview) {
            self.job = None;
            self.job_stale = false;
        }
        if let (Mode::Transform(t), Some(base)) = (&self.mode, &self.base) {
            let mut d = base.clone();
            render_floating(&t.floating, &mut d, &t.quad, true);
            self.doc = d;
        }
    }

    fn why_not_paint(&self) -> Option<&'static str> {
        let l = self.doc.active_layer();
        if l.trace {
            Some("Esta es la imagen para calcar. Elige otra capa en Capas para dibujar.")
        } else if l.locked {
            Some("Esta capa está bloqueada. Quítale el candado en Capas para dibujar en ella.")
        } else if !l.visible {
            Some("Esta capa está oculta. Toca el ojo en Capas para verla y dibujar.")
        } else {
            None
        }
    }
    fn can_paint(&mut self) -> bool {
        match self.why_not_paint() {
            Some(m) => {
                self.notice(m);
                false
            }
            None => true,
        }
    }

    pub fn start_transform(&mut self) {
        if !self.ready() || !self.can_paint() {
            return;
        }
        let before = self.doc.clone();
        match Floating::lift(&mut self.doc) {
            None => {
                self.doc = before;
                self.notice("No hay nada que mover en esta capa.");
            }
            Some(f) => self.enter_transform(before, f),
        }
    }
    fn enter_transform(&mut self, before: Document, f: Floating) {
        let quad = tf::rect_quad(f.bounds);
        if self.tool.brush_mode().is_some() {
            self.last_paint = self.tool;
        }
        self.tool = Tool::Transform;
        let t = Transforming { floating: Arc::new(f), quad, perspective: false, proportional: true };
        self.enter(before, Mode::Transform(t));
    }
    pub fn set_quad(&mut self, f: impl FnOnce(&Quad, IRect) -> Quad) {
        if let Mode::Transform(t) = &mut self.mode {
            t.quad = f(&t.quad, t.floating.bounds);
            self.refresh_preview();
        }
    }
    /// Coloca una imagen en una capa nueva, lista para moverla.
    pub fn place_image(&mut self, name: &str, w: i32, h: i32, pixels: Vec<Px>, at: Option<IRect>) {
        if !self.ready() {
            return;
        }
        let before = self.doc.clone();
        if !self.doc.add_layer() {
            self.notice(format!("Ya tienes {MAX_LAYERS} capas. Funde o borra alguna para agregar otra."));
            return;
        }
        self.doc.active_layer_mut().name = name.into();
        let mut f = Floating::from_image(&self.doc, w, h, pixels);
        if let Some(r) = at {
            f.bounds = r;
        }
        let b = f.bounds;
        self.enter_transform(before, f);
        // Más grande que el lienzo: se ajusta para que se vean los tiradores.
        let (dw, dh) = (self.doc.width() as f32, self.doc.height() as f32);
        let k = (dw / b.width().max(1) as f32).min(dh / b.height().max(1) as f32);
        if k < 1.0 {
            let (cw, ch) = (b.width() as f32 * k / 2.0, b.height() as f32 * k / 2.0);
            let (x, y) = (dw / 2.0, dh / 2.0);
            self.set_quad(|_, _| [(x - cw, y - ch), (x + cw, y - ch), (x + cw, y + ch), (x - cw, y + ch)]);
        } else {
            self.refresh_preview();
        }
    }

    pub fn trace_index(&self) -> Option<usize> {
        self.doc.layers.iter().position(|l| l.trace)
    }
    /// Pone una imagen tenue para calcar, lista para acomodarla. Reemplaza a la anterior.
    pub fn place_trace(&mut self, w: i32, h: i32, pixels: Vec<Px>) {
        if !self.ready() || w <= 0 || h <= 0 {
            return;
        }
        let before = self.doc.clone();
        let d = &mut self.doc;
        let old = d.layers.iter().find(|l| l.trace).map(|l| l.opacity);
        remove_trace(d);
        let blank = Raster::new(d.width(), d.height());
        let l = d.active_layer();
        let empty = !l.clip && !l.locked && l.visible && l.raster.diff(&blank).is_empty();
        if d.layers.len() + 1 + usize::from(!empty) > MAX_LAYERS {
            self.doc = before;
            self.notice(format!("Ya tienes {MAX_LAYERS} capas. Funde o borra alguna para agregar otra."));
            return;
        }
        let at = if empty {
            d.active
        } else {
            // Encima de lo que recorta a la capa activa, para no separarlas.
            let mut at = d.active + 1;
            while d.layers.get(at).is_some_and(|l| l.clip) {
                at += 1;
            }
            d.active = at - 1;
            d.add_layer();
            at
        };
        // La hoja para dibujar quedó en `at`; la imagen entra justo debajo.
        d.insert_raster(blank, Some("Para calcar".into()));
        let photo = d.active;
        d.move_layer(photo, at);
        let l = d.active_layer_mut();
        l.trace = true;
        l.opacity = old.unwrap_or(TRACE_OPACITY);
        d.selection = None;
        let f = Floating::from_image(d, w, h, pixels);
        self.enter_transform(before, f);
        let (dw, dh) = (self.doc.width() as f32, self.doc.height() as f32);
        let k = (dw / w as f32).min(dh / h as f32) / 2.0;
        let (x, y, cw, ch) = (dw / 2.0, dh / 2.0, w as f32 * k, h as f32 * k);
        self.set_quad(|_, _| [(x - cw, y - ch), (x + cw, y - ch), (x + cw, y + ch), (x - cw, y + ch)]);
    }
    /// Vuelve a mover la imagen para calcar sin salirse de la capa en que se dibuja.
    pub fn move_trace(&mut self) {
        let Some(i) = self.trace_index().filter(|_| self.ready()) else { return };
        let before = self.doc.clone();
        self.doc.active = i;
        self.doc.selection = None;
        let l = self.doc.active_layer_mut();
        (l.locked, l.visible) = (false, true);
        match Floating::lift(&mut self.doc) {
            None => {
                self.doc = before;
                self.notice("La imagen para calcar está vacía. Elige otra.");
            }
            Some(f) => {
                self.enter_transform(before, f);
                self.refresh_preview();
            }
        }
    }
    pub fn remove_trace(&mut self) {
        self.apply(remove_trace);
    }
    /// Al aceptar: la imagen queda fija y se vuelve a la capa de dibujo.
    fn settle_trace(&mut self, before: &Document) {
        let Some(i) = self.trace_index().filter(|&i| !self.doc.layers[i].locked) else { return };
        self.doc.layers[i].locked = true;
        let moved = before.layers.iter().any(|l| l.id == self.doc.layers[i].id);
        self.doc.active = if moved && before.active != i { before.active } else { (i + 1).min(self.doc.layers.len() - 1) };
    }

    pub fn start_filter(&mut self, filter: Filter) {
        if !self.ready() || !self.can_paint() {
            return;
        }
        let before = self.doc.clone();
        self.enter(before, Mode::Filter(Filtering { filter, compare: false }));
        self.refresh_preview();
    }
    pub fn start_crop(&mut self) {
        if self.ready() {
            let before = self.doc.clone();
            let r = self.doc.selection.as_ref().map(Mask::bounds).filter(|r| !r.is_empty());
            let r = r.unwrap_or(self.doc.bounds());
            self.enter(before, Mode::Crop(r));
        }
    }
    fn start_text(&mut self, at: P2, prefs: &Prefs) {
        let before = self.doc.clone();
        if !self.doc.add_layer() && !self.can_paint() {
            return;
        }
        if self.doc.layers.len() > before.layers.len() {
            self.doc.active_layer_mut().name = "Texto".into();
        }
        let size = (self.size().0.min(self.size().1) as f32 / 12.0).round().max(12.0);
        let style = TextStyle { color: prefs.color, size, outline: None, align: 0 };
        self.enter(before, Mode::Text(Typing { text: String::new(), at, style, font: 0 }));
    }
    /// Lo que debe verse: con «Ver original», el dibujo sin el filtro.
    pub fn shown(&self) -> &Document {
        match (&self.mode, &self.before_mode) {
            (Mode::Filter(f), Some(b)) if f.compare => b,
            _ => &self.doc,
        }
    }

    // ---- Herramientas ----

    pub fn set_tool(&mut self, t: Tool) {
        if !matches!(self.mode, Mode::Draw) || !matches!(self.drag, Drag::None) {
            return;
        }
        if t == Tool::Transform {
            return self.start_transform();
        }
        if matches!(t, Tool::Brush | Tool::Smudge | Tool::Blur) {
            self.last_paint = t;
        }
        self.tool = t;
    }
    /// Tras tomar un color, sigue con lo último que se usó para pintar.
    pub fn back_to_paint(&mut self) {
        if self.ready() {
            self.tool = self.last_paint;
        }
    }
    /// Botón de la barra: del pincel a la goma y de vuelta.
    pub fn toggle_eraser(&mut self) {
        let t = match self.tool {
            Tool::Brush => Tool::Eraser,
            _ => Tool::Brush,
        };
        self.set_tool(t);
    }
    pub fn select(&mut self, m: Option<Mask>) {
        let m = m.filter(|m| !m.is_empty());
        self.apply(|d| {
            if m.is_some() || d.selection.is_some() {
                d.selection = m;
            }
        });
    }
    pub fn select_all(&mut self) {
        let (w, h) = self.size();
        self.select(Some(Mask::new(w, h, vec![255; (w * h) as usize])));
    }
    pub fn invert_selection(&mut self) {
        match &self.doc.selection {
            Some(m) => {
                let m = tools::invert_mask(m);
                self.select(Some(m));
            }
            None => self.select_all(),
        }
    }
    pub fn grow_selection(&mut self, px: f32) {
        self.run("Ajustando la selección…", move |d| {
            d.selection = d.selection.as_ref().map(|m| tools::grow_mask(m, px)).filter(|m| !m.is_empty());
            Ok(())
        });
    }
    pub fn select_painted(&mut self) {
        let m = tools::mask_from_layer(&self.doc);
        if m.is_empty() {
            self.notice("Esta capa está vacía.");
        } else {
            self.select(Some(m));
        }
    }
    pub fn delete_selected(&mut self) {
        if self.ready() && self.can_paint() {
            self.apply(|d| {
                tools::clear_selection(d);
            });
        }
    }
    pub fn fill_selected(&mut self, color: [u8; 3]) {
        if self.ready() && self.can_paint() {
            self.apply(|d| {
                tools::fill_selection(d, color, 1.0);
            });
        }
    }
    pub fn copy(&mut self) -> Option<Clip> {
        if !self.ready() {
            return None;
        }
        let mut d = self.doc.clone();
        d.active_layer_mut().locked = false;
        d.active_layer_mut().visible = true;
        let f = Floating::lift(&mut d);
        if f.is_none() {
            self.notice("No hay nada que copiar en esta capa.");
        }
        f.map(|f| Clip { bounds: f.bounds, pixels: f.pixels })
    }
    pub fn canvas_op(&mut self, op: CanvasOp) {
        self.run("Cambiando el lienzo…", move |d| {
            tools::canvas_op(d, op);
            Ok(())
        });
    }
    pub fn add_layer(&mut self) {
        if self.doc.layers.len() >= MAX_LAYERS {
            self.notice(format!("Ya tienes {MAX_LAYERS} capas. Funde o borra alguna para agregar otra."));
        } else {
            self.apply(|d| {
                d.add_layer();
            });
        }
    }
    pub fn duplicate_layer(&mut self) {
        if self.doc.active_layer().trace {
            self.notice("Solo puede haber una imagen para calcar.");
        } else if self.doc.layers.len() >= MAX_LAYERS {
            self.notice(format!("Ya tienes {MAX_LAYERS} capas. Funde o borra alguna para agregar otra."));
        } else {
            self.apply(|d| {
                d.duplicate_layer();
            });
        }
    }
    pub fn merge_down(&mut self) {
        if self.doc.active == 0 {
            self.notice("Debajo de esta capa no hay otra con la cual fundirla.");
        } else if self.doc.active_layer().trace || self.doc.layers[self.doc.active - 1].trace {
            self.notice("La imagen para calcar no se funde con el dibujo.");
        } else if self.doc.active_layer().locked || self.doc.layers[self.doc.active - 1].locked {
            self.notice("Una de las dos capas está bloqueada. Quítale el candado para fundirlas.");
        } else {
            self.apply(|d| {
                d.merge_down();
            });
        }
    }
    pub fn remove_layer(&mut self) {
        if self.doc.active_layer().trace {
            self.remove_trace();
        } else if self.doc.active_layer().locked {
            self.notice("Esta capa está bloqueada. Quítale el candado para borrarla.");
        } else {
            self.apply(Document::remove_layer);
        }
    }

    // ---- Puntero ----

    /// Procesa pluma o ratón. Al terminar los eventos de un cuadro, llamar a `flush`.
    pub fn pointer(&mut self, p: &Pointer, k: &Held, prefs: &mut Prefs) {
        self.hover = Some(p.at);
        (self.hover_erase, self.hover_pick) = (p.eraser, p.pick);
        match p.phase {
            Phase::Hover => {}
            Phase::Down => {
                if !matches!(self.drag, Drag::None) {
                    self.cancel_drag();
                }
                self.begin(p, k, prefs);
            }
            Phase::Move => self.moved(p, k, prefs),
            Phase::Up => {
                self.moved(p, k, prefs);
                self.flush(prefs);
                self.end_drag();
            }
        }
    }

    /// Reproduce una secuencia de la pluma como si llegara en un solo cuadro.
    pub fn replay(&mut self, events: &[PenEvent], k: &Held, prefs: &mut Prefs) {
        for ev in events {
            match Pointer::from_pen(ev) {
                Some(p) => self.pointer(&p, k, prefs),
                None => self.hover = None,
            }
        }
        self.flush(prefs);
    }

    fn begin(&mut self, p: &Pointer, k: &Held, prefs: &mut Prefs) {
        self.end_coalesce();
        if k.space {
            self.drag = Drag::Pan(p.at);
            return;
        }
        if k.rotate {
            self.drag = Drag::Spin(p.at);
            return;
        }
        let c = self.to_canvas(p.at);
        match &self.mode {
            Mode::Transform(t) => {
                if let Some(h) = self.hit_quad(&t.quad, p.at, true) {
                    self.drag = Drag::Quad { handle: h, start: t.quad, from: c };
                }
                return;
            }
            Mode::Crop(r) => {
                if let Some(h) = self.hit_quad(&tf::rect_quad(*r), p.at, false) {
                    self.drag = Drag::Crop { handle: h, start: *r, from: c };
                }
                return;
            }
            Mode::Text(t) => {
                self.drag = Drag::Text { start: t.at, from: c };
                return;
            }
            Mode::Filter(_) => return,
            Mode::Draw => {}
        }
        if self.job.is_some() {
            return;
        }
        if self.guide_edit
            && let Some(g) = guide_center(&self.guide)
            && tf::dist(self.to_screen(g), p.at) < 26.0 * self.viewport.ppp
        {
            self.drag = Drag::GuideCenter;
            return;
        }
        if k.alt || p.pick || self.tool == Tool::Picker {
            self.drag = Drag::Pick;
            self.pick_at(c, prefs);
            return;
        }
        let mode = if p.eraser { Some(BrushMode::Erase) } else { self.tool.brush_mode() };
        if let Some(mode) = mode {
            if !self.can_paint() {
                return;
            }
            if mode == BrushMode::Erase && self.doc.active_layer().alpha_lock {
                self.notice("La forma de esta capa está fija y la goma no puede borrarla. Quita «Fijar forma» en Capas.");
                return;
            }
            let mut brush = prefs.brushes.current(mode);
            brush.mode = mode;
            let params = StrokeParams { brush, color: prefs.color, stabilizer: prefs.stabilizer, guide: self.guide, scale: self.view.scale };
            let before = self.doc.clone();
            let (stroke, r) = Stroke::begin(&mut self.doc, params, sample(p, c));
            self.drag = Drag::Stroke { stroke: Box::new(stroke), before, changed: !r.is_empty() };
            if mode == BrushMode::Paint {
                prefs.use_color();
            }
            return;
        }
        match self.tool {
            Tool::Lasso => self.drag = Drag::Lasso(vec![c]),
            Tool::Select => self.span(c, false),
            Tool::Shape | Tool::Gradient => {
                if self.can_paint() {
                    if self.tool == Tool::Shape {
                        prefs.use_color();
                    }
                    self.span(c, true);
                }
            }
            Tool::Text => self.start_text(c, prefs),
            Tool::Bucket => {
                if self.can_paint() && self.inside(c) {
                    let (o, color, a) = (prefs.fill, prefs.color, prefs.fill_opacity);
                    prefs.use_color();
                    self.run("Rellenando…", move |d| {
                        tools::bucket_fill(d, c.0.floor() as i32, c.1.floor() as i32, color, a, &o);
                        Ok(())
                    });
                }
            }
            Tool::Wand => {
                if self.inside(c) {
                    let (o, op) = (prefs.fill, self.mask_op);
                    // El margen del bote mete el relleno bajo la línea; al seleccionar estorba.
                    let o = tools::FillOptions { expand: 0.0, ..o };
                    self.run("Seleccionando…", move |d| {
                        let m = tools::magic_wand(d, c.0.floor() as i32, c.1.floor() as i32, &o);
                        let m = tools::combine(d.selection.as_ref(), m, op);
                        d.selection = Some(m).filter(|m| !m.is_empty());
                        Ok(())
                    });
                }
            }
            _ => {}
        }
    }
    fn span(&mut self, c: P2, preview: bool) {
        self.drag = Drag::Span { from: c, to: c, before: self.doc.clone(), preview };
    }
    fn inside(&self, c: P2) -> bool {
        self.doc.bounds().contains(c.0.floor() as i32, c.1.floor() as i32)
    }
    fn pick_at(&mut self, c: P2, prefs: &mut Prefs) {
        self.picked = tools::pick_color(&self.doc, c.0.floor() as i32, c.1.floor() as i32, Reference::Canvas);
        if let Some(c) = self.picked {
            prefs.color = c;
        }
    }

    fn moved(&mut self, p: &Pointer, k: &Held, prefs: &mut Prefs) {
        let c = self.to_canvas(p.at);
        match &mut self.drag {
            Drag::None => {}
            Drag::Pan(last) => {
                let d = tf::sub(p.at, *last);
                *last = p.at;
                self.view.pan(d.0, d.1);
            }
            Drag::Spin(last) => {
                let o = self.viewport.center();
                let (a, b) = (tf::sub(*last, o), tf::sub(p.at, o));
                *last = p.at;
                if a.0.hypot(a.1) > 4.0 && b.0.hypot(b.1) > 4.0 {
                    let da = b.1.atan2(b.0) - a.1.atan2(a.0);
                    self.view.rotate_around(&self.viewport, o, da);
                }
            }
            Drag::Stroke { .. } => self.samples.push(sample(p, c)),
            Drag::Pick => self.pick_at(c, prefs),
            Drag::Lasso(v) => {
                if v.last().is_none_or(|l| tf::dist(*l, c) * self.view.scale > 1.5) {
                    v.push(c);
                }
            }
            Drag::Span { from, to, .. } => {
                *to = if k.shift { constrain(*from, c, prefs, self.tool) } else { c };
                self.drag_dirty = true;
            }
            Drag::Quad { handle, start, from } => {
                if let Mode::Transform(t) = &mut self.mode {
                    let o = tf::DragOptions {
                        perspective: t.perspective,
                        proportional: t.proportional != k.shift,
                        snap: k.shift,
                    };
                    t.quad = tf::drag(start, *handle, *from, c, o);
                    self.drag_dirty = true;
                }
            }
            Drag::Crop { handle, start, from } => {
                let d = tf::sub(c, *from);
                self.mode = Mode::Crop(tf::drag_rect(*start, *handle, (d.0.round() as i32, d.1.round() as i32)));
            }
            Drag::GuideCenter => move_guide(&mut self.guide, c),
            Drag::Text { start, from } => {
                let at = tf::add(*start, tf::sub(c, *from));
                if let Mode::Text(t) = &mut self.mode {
                    t.at = at;
                    self.drag_dirty = true;
                }
            }
        }
    }

    /// Aplica de una vez todo lo acumulado en el cuadro.
    pub fn flush(&mut self, prefs: &Prefs) {
        if let Drag::Stroke { stroke, changed, .. } = &mut self.drag
            && !self.samples.is_empty()
        {
            let r = stroke.push(&mut self.doc, &self.samples);
            *changed |= !r.is_empty();
            self.samples.clear();
        }
        if !std::mem::take(&mut self.drag_dirty) {
            return;
        }
        match &self.drag {
            Drag::Span { from, to, before, preview: true } => {
                let mut d = before.clone();
                draw_span(&mut d, self.tool, *from, *to, prefs);
                self.doc = d;
            }
            Drag::Quad { .. } => self.fast_transform(),
            Drag::Text { .. } => self.refresh_preview(),
            _ => {}
        }
    }

    /// Cierra el gesto donde quedó (la ventana perdió el foco).
    pub fn finish_drag(&mut self) {
        self.end_drag();
    }
    /// Termina lo que se estaba arrastrando.
    fn end_drag(&mut self) {
        let samples = std::mem::take(&mut self.samples);
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Stroke { mut stroke, before, mut changed } => {
                if !samples.is_empty() {
                    changed |= !stroke.push(&mut self.doc, &samples).is_empty();
                }
                changed |= !stroke.finish(&mut self.doc).is_empty();
                if changed && !same_document(&before, &self.doc) {
                    self.commit(&before);
                }
            }
            Drag::Lasso(v) => {
                let (w, h) = self.size();
                if v.len() > 2 {
                    let m = tools::lasso_mask(w, h, &v);
                    self.combine(m);
                } else if self.mask_op == MaskOp::Replace {
                    self.select(None);
                }
            }
            Drag::Span { from, to, before, preview } => {
                if preview {
                    if !same_document(&before, &self.doc) {
                        self.commit(&before);
                    }
                } else {
                    let (w, h) = self.size();
                    let r = IRect::new(
                        from.0.min(to.0).round() as i32,
                        from.1.min(to.1).round() as i32,
                        from.0.max(to.0).round() as i32,
                        from.1.max(to.1).round() as i32,
                    );
                    if r.width() > 1 && r.height() > 1 {
                        let m = tools::rect_mask(w, h, r, self.ellipse);
                        self.combine(m);
                    } else if self.mask_op == MaskOp::Replace {
                        self.select(None);
                    }
                }
            }
            Drag::Quad { .. } => self.refresh_preview(),
            _ => {}
        }
        self.drag_dirty = false;
    }
    fn combine(&mut self, m: Mask) {
        let m = tools::combine(self.doc.selection.as_ref(), m, self.mask_op);
        self.select(Some(m));
    }
    /// Abandona el gesto sin dejar cambios (llegó un segundo dedo o la pluma).
    pub fn cancel_drag(&mut self) {
        self.samples.clear();
        self.drag_dirty = false;
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Stroke { before, .. } | Drag::Span { before, .. } => self.doc = before,
            Drag::Quad { start, .. } => self.set_quad(|_, _| start),
            _ => {}
        }
    }

    /// Tirador bajo un punto de la pantalla.
    pub fn hit_quad(&self, q: &Quad, at: P2, rotate: bool) -> Option<Handle> {
        let s = q.map(|p| self.to_screen(p));
        let short = (0..4).map(|i| tf::dist(s[i], s[(i + 1) % 4])).fold(f32::MAX, f32::min);
        let mut near = 24.0 * self.viewport.ppp;
        // En algo chico los tiradores taparían el centro y no habría por dónde moverlo.
        if tf::inside(&s, at) {
            near = near.min(short * 0.25);
        }
        let mut best: Option<(f32, Handle)> = None;
        let mut test = |p: P2, h: Handle| {
            let d = tf::dist(p, at);
            if d < near && best.is_none_or(|b| d < b.0) {
                best = Some((d, h));
            }
        };
        for i in 0..4 {
            test(s[i], Handle::Corner(i));
        }
        // En figuras chicas los lados quedarían encima de las esquinas.
        for i in 0..4 {
            if tf::dist(s[i], s[(i + 1) % 4]) > 60.0 * self.viewport.ppp {
                test(tf::mid(s[i], s[(i + 1) % 4]), Handle::Edge(i));
            }
        }
        if rotate {
            test(rotate_handle(&s, self.viewport.ppp), Handle::Rotate);
        }
        best.map(|b| b.1).or_else(|| tf::inside(&s, at).then_some(Handle::Inside))
    }
}

/// Posición en pantalla del tirador de giro: fuera del lado de arriba.
pub fn rotate_handle(s: &Quad, ppp: f32) -> P2 {
    let m = tf::mid(s[0], s[1]);
    let e = tf::sub(s[1], s[0]);
    let len = e.0.hypot(e.1).max(1.0);
    let mut n = (e.1 / len, -e.0 / len);
    let c = tf::sub(m, tf::center(s));
    if n.0 * c.0 + n.1 * c.1 < 0.0 {
        n = (-n.0, -n.1);
    }
    tf::add(m, (n.0 * 44.0 * ppp, n.1 * 44.0 * ppp))
}

/// Quita la imagen para calcar. Nunca deja el dibujo sin capas.
fn remove_trace(d: &mut Document) {
    let Some(i) = d.layers.iter().position(|l| l.trace) else { return };
    if d.layers.len() == 1 {
        d.add_layer();
    }
    if d.active == i {
        d.active = if i + 1 < d.layers.len() { i + 1 } else { i - 1 };
    }
    let id = d.active_layer().id;
    d.layers.remove(i);
    d.active = d.layers.iter().position(|l| l.id == id).unwrap_or(0);
}

fn render_floating(f: &Floating, d: &mut Document, q: &Quad, fast: bool) {
    if tf::is_parallelogram(q) {
        f.render(d, &tf::affine_from(f.bounds, q), fast);
    } else {
        f.render_quad(d, q, fast);
    }
}

fn draw_span(d: &mut Document, tool: Tool, a: P2, b: P2, prefs: &Prefs) {
    if tf::dist(a, b) < 1.0 {
        return;
    }
    if tool == Tool::Gradient {
        let c = prefs.color;
        let alpha = (prefs.gradient_opacity * 255.0).round() as u8;
        let to = if prefs.gradient_to_transparent {
            [c[0], c[1], c[2], 0]
        } else {
            let s = prefs.recent.iter().find(|r| **r != c).copied().unwrap_or([255; 3]);
            [s[0], s[1], s[2], alpha]
        };
        tools::draw_gradient(d, a, b, [c[0], c[1], c[2], alpha], to, prefs.gradient_radial);
    } else {
        let line = prefs.shape == tools::Shape::Line;
        let stroke = (line || !prefs.shape_filled).then_some(prefs.shape_width);
        let st = ShapeStyle { color: prefs.color, opacity: prefs.shape_opacity, stroke };
        tools::draw_shape(d, prefs.shape, a, b, &st);
    }
}

/// Con Shift: figuras parejas y líneas de 45 en 45 grados.
fn constrain(a: P2, b: P2, prefs: &Prefs, tool: Tool) -> P2 {
    let d = tf::sub(b, a);
    if tool == Tool::Gradient || (tool == Tool::Shape && prefs.shape == tools::Shape::Line) {
        let step = std::f32::consts::FRAC_PI_4;
        let t = (d.1.atan2(d.0) / step).round() * step;
        let l = d.0.hypot(d.1);
        return tf::add(a, (l * t.cos(), l * t.sin()));
    }
    let m = d.0.abs().max(d.1.abs());
    tf::add(a, (m.copysign(d.0), m.copysign(d.1)))
}

pub fn guide_center(g: &Guide) -> Option<P2> {
    match *g {
        Guide::Radial { cx, cy }
        | Guide::Circle { cx, cy }
        | Guide::Mirror { cx, cy, .. }
        | Guide::Kaleidoscope { cx, cy, .. } => Some((cx, cy)),
        Guide::None | Guide::Line { .. } => None,
    }
}
fn move_guide(g: &mut Guide, c: P2) {
    match g {
        Guide::Radial { cx, cy }
        | Guide::Circle { cx, cy }
        | Guide::Mirror { cx, cy, .. }
        | Guide::Kaleidoscope { cx, cy, .. } => (*cx, *cy) = c,
        Guide::None | Guide::Line { .. } => {}
    }
}
