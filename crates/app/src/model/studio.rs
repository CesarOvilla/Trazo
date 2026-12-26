//! Galería, dibujo abierto y guardado: lo que garantiza que no se pierda nada.
use super::{
    editor::{Clip, Editor, Tool, Wake},
    prefs::Prefs,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use trazo_core::Document;
use trazo_io::{Artwork, AutoSaver, Gallery, Timelapse};

/// Pausa tras la última acción antes de guardar.
pub const SAVE_PAUSE: Duration = Duration::from_millis(1200);
/// Dibujando sin pausas se guarda igualmente cada tanto.
const MAX_UNSAVED: Duration = Duration::from_secs(30);
/// Lo que el gancho de panic espera al disco.
const RESCUE_WAIT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    Pending,
    Saving,
    Failed,
}

/// Cómo terminó de cerrarse un dibujo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Closed {
    Done,
    /// No se pudo guardar: el dibujo sigue abierto.
    Failed(String),
}

/// Última versión buena del dibujo abierto, por si la app se cae.
static RESCUE: Mutex<Option<(PathBuf, Artwork, Document)>> = Mutex::new(None);

/// Guarda el dibujo abierto desde el gancho de panic. No debe volver a fallar.
pub fn rescue() -> Option<Result<(), String>> {
    // `try_lock`: si el panic ocurrió con el candado tomado, esperar colgaría la app.
    let taken = RESCUE.try_lock().ok()?.take();
    let (dir, art, doc) = taken?;
    // En otro hilo: si el que falló estaba guardando, tiene tomado el candado del disco y
    // no lo suelta hasta salir de aquí.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(Gallery::open(dir).and_then(|g| g.save(&art, &doc)));
    });
    Some(rx.recv_timeout(RESCUE_WAIT).unwrap_or_else(|_| Err("El disco no respondió a tiempo.".into())))
}

/// Windows se apaga o cierra la sesión: guarda el dibujo abierto y espera al disco.
pub fn save_open(saver: &AutoSaver) {
    let open = RESCUE.lock().ok().and_then(|r| r.clone());
    if let Some((_, art, doc)) = open {
        saver.request(&art, doc);
        saver.flush();
    }
}

pub struct Studio {
    pub gallery: Arc<Gallery>,
    pub saver: Arc<AutoSaver>,
    pub prefs: Prefs,
    prefs_path: PathBuf,
    saved_prefs: String,
    pub editor: Option<Editor>,
    pub timelapse: Option<Arc<Timelapse>>,
    pub clip: Option<Clip>,
    /// Última revisión entregada al guardado y a la grabación.
    sent: u64,
    captured: u64,
    /// Desde cuándo hay cambios sin entregar al guardado.
    unsaved_since: Option<Instant>,
    pub save_error: Option<String>,
    closing: Option<mpsc::Receiver<Option<String>>>,
    wake: Wake,
}

impl Studio {
    pub fn new(gallery: Gallery, data: &Path, wake: Wake) -> Self {
        let prefs_path = data.join("ajustes.json");
        let prefs = Prefs::load(&prefs_path);
        Self {
            saver: Arc::new(AutoSaver::new(gallery.dir.clone())),
            gallery: Arc::new(gallery),
            saved_prefs: serde_json::to_string(&prefs).unwrap_or_default(),
            prefs,
            prefs_path,
            editor: None,
            timelapse: None,
            clip: None,
            sent: 0,
            captured: 0,
            unsaved_since: None,
            save_error: None,
            closing: None,
            wake,
        }
    }

    pub fn create(&mut self, title: &str, doc: Document) -> Result<(), String> {
        let art = self.gallery.create(title, &doc)?;
        self.open(art, doc);
        Ok(())
    }

    /// Abre un dibujo ya cargado (la carga va en otro hilo). El anterior debe estar cerrado.
    pub fn open(&mut self, art: Artwork, doc: Document) {
        debug_assert!(self.editor.is_none());
        self.closing = None;
        self.timelapse = Timelapse::open(&self.gallery, &art).ok().map(Arc::new);
        if let Ok(mut r) = RESCUE.lock() {
            *r = Some((self.gallery.dir.clone(), art.clone(), doc.clone()));
        }
        self.editor = Some(Editor::new(art, doc, self.prefs.tool, self.wake.clone()));
        self.sent = 0;
        self.captured = 0;
        self.unsaved_since = None;
        self.save_error = None;
    }

    /// Avanza lo que no depende de la entrada: trabajos, grabación y guardado.
    /// Devuelve en cuánto tiempo conviene volver a llamar.
    pub fn tick(&mut self, now: Instant) -> Option<Duration> {
        if self.closing.is_some() {
            return None;
        }
        if let Some(e) = self.saver.take_error() {
            self.save_error = Some(e);
            // Se reintenta tras la próxima pausa.
            self.sent = u64::MAX;
        }
        let e = self.editor.as_mut()?;
        e.poll();
        if e.tool != Tool::Transform {
            self.prefs.tool = e.tool;
        }
        if e.revision != self.captured {
            self.captured = e.revision;
            if let Some(t) = &self.timelapse {
                t.capture(e.saveable().clone());
            }
            if let Ok(mut r) = RESCUE.lock() {
                *r = Some((self.gallery.dir.clone(), e.art.clone(), e.saveable().clone()));
            }
        }
        if e.revision == self.sent {
            return self.saver.is_busy().then_some(Duration::from_millis(200));
        }
        let since = *self.unsaved_since.get_or_insert(now);
        let overdue = now.saturating_duration_since(since) >= MAX_UNSAVED;
        if self.sent == u64::MAX {
            let wait = Duration::from_secs(5).saturating_sub(now.saturating_duration_since(e.last_change));
            if !wait.is_zero() && !overdue {
                return Some(wait);
            }
        }
        let quiet = now.saturating_duration_since(e.last_change);
        if quiet < SAVE_PAUSE && !overdue {
            return Some(SAVE_PAUSE - quiet);
        }
        self.save_now();
        Some(Duration::from_millis(200))
    }

    /// Entrega el dibujo al guardado sin esperar la pausa.
    pub fn save_now(&mut self) {
        if let Some(e) = &mut self.editor {
            self.saver.request(&e.art, e.saveable().clone());
            self.sent = e.revision;
            self.unsaved_since = None;
            e.last_change = Instant::now();
            self.save_error = None;
        }
    }

    pub fn save_state(&self) -> SaveState {
        match &self.editor {
            _ if self.save_error.is_some() => SaveState::Failed,
            Some(e) if e.revision != self.sent => SaveState::Pending,
            _ if self.saver.is_busy() => SaveState::Saving,
            _ => SaveState::Saved,
        }
    }

    /// Empieza a cerrar: guarda lo pendiente y espera al disco en otro hilo. El dibujo
    /// sigue en memoria hasta que `poll_close` confirme que quedó guardado.
    pub fn begin_close(&mut self) {
        if self.closing.is_some() {
            return;
        }
        if let Some(e) = &mut self.editor {
            e.settle();
            if e.revision != self.sent {
                self.save_now();
            }
        }
        self.save_prefs();
        let (tx, rx) = mpsc::channel();
        let (saver, film, wake) = (self.saver.clone(), self.timelapse.take(), self.wake.clone());
        std::thread::spawn(move || {
            saver.flush();
            let _ = tx.send(saver.take_error());
            wake();
            // Soltar la grabación espera a su hilo; que no sea el de la interfaz.
            drop(film);
        });
        self.closing = Some(rx);
    }
    pub fn is_closing(&self) -> bool {
        self.closing.is_some()
    }
    pub fn poll_close(&mut self) -> Option<Closed> {
        match self.closing.as_ref()?.try_recv() {
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.end_close(Some("No se pudo confirmar que el dibujo quedó guardado.".into()))
            }
            Ok(e) => self.end_close(e),
        }
    }
    /// Cierra esperando aquí mismo.
    pub fn close_blocking(&mut self) -> Closed {
        loop {
            self.begin_close();
            let r = self.closing.as_ref().and_then(|rx| rx.recv().ok()).flatten();
            if let Some(r) = self.end_close(r) {
                return r;
            }
        }
    }
    /// `None` si algo cambió mientras se guardaba y hay que guardar otra vez.
    fn end_close(&mut self, error: Option<String>) -> Option<Closed> {
        self.closing = None;
        if let Some(e) = error {
            self.sent = u64::MAX;
            self.save_error = Some(e.clone());
            if let Some(ed) = &self.editor {
                self.timelapse = Timelapse::open(&self.gallery, &ed.art).ok().map(Arc::new);
            }
            return Some(Closed::Failed(e));
        }
        if let Some(e) = &mut self.editor {
            e.settle();
            if e.revision != self.sent {
                self.begin_close();
                return None;
            }
        }
        self.discard();
        Some(Closed::Done)
    }
    /// Suelta el dibujo sin guardar: solo tras confirmarlo ella o si ya está en disco.
    pub fn discard(&mut self) {
        self.editor = None;
        self.timelapse = None;
        self.save_error = None;
        if let Ok(mut r) = RESCUE.lock() {
            *r = None;
        }
    }

    pub fn save_prefs(&mut self) {
        let now = serde_json::to_string(&self.prefs).unwrap_or_default();
        if now != self.saved_prefs && self.prefs.save(&self.prefs_path).is_ok() {
            self.saved_prefs = now;
        }
    }
}
