use crate::{Artwork, Gallery};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use trazo_core::Document;

#[derive(Default)]
struct State {
    pending: Vec<(Artwork, Document)>,
    /// Lo que falló, para reintentarlo en `flush` y al cerrar.
    failed: Vec<(Artwork, Document)>,
    busy: bool,
    quit: bool,
    error: Option<String>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn wait<'a>(&self, g: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed.wait(g).unwrap_or_else(|e| e.into_inner())
    }
}

/// ¿Son pedidos de la misma obra? Dos copias del mismo archivo hechas desde fuera
/// comparten `id` y se guardan las dos.
fn same_work(x: &Artwork, y: &Artwork) -> bool {
    x.id == y.id && (x.path == y.path || !(x.path.exists() && y.path.exists()))
}

fn run(shared: &Shared, gallery: Gallery) {
    let mut s = shared.lock();
    loop {
        if s.pending.is_empty() {
            if s.quit {
                if s.failed.is_empty() {
                    return;
                }
                // Último intento antes de cerrar.
                for (a, d) in std::mem::take(&mut s.failed) {
                    let _ = catch_unwind(AssertUnwindSafe(|| gallery.save(&a, &d)));
                }
                return;
            }
            s = shared.wait(s);
            continue;
        }
        let (a, doc) = s.pending.remove(0);
        s.busy = true;
        drop(s);
        let result = catch_unwind(AssertUnwindSafe(|| gallery.save(&a, &doc)))
            .unwrap_or_else(|_| Err("Error interno al guardar.".into()));
        s = shared.lock();
        s.busy = false;
        s.failed.retain(|(f, _)| !same_work(f, &a));
        if let Err(e) = result {
            s.error = Some(format!("No se pudo guardar «{}». {e}", a.title));
            if !s.pending.iter().any(|(p, _)| same_work(p, &a)) {
                s.failed.push((a, doc));
            }
        }
        shared.changed.notify_all();
    }
}

/// Guardado en otro hilo: clonar el documento es barato. Si llegan varios pedidos
/// seguidos de una obra solo se escribe el último. `Drop` espera a que termine.
pub struct AutoSaver {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl AutoSaver {
    pub fn new(dir: PathBuf) -> Self {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("autoguardado".into())
            .spawn(move || run(&s, Gallery { dir }))
            .ok();
        Self { shared, thread }
    }

    pub fn request(&self, a: &Artwork, doc: Document) {
        let mut s = self.shared.lock();
        if self.thread.is_none() {
            s.error = Some("El autoguardado no pudo arrancar.".into());
            return;
        }
        s.failed.retain(|(f, _)| !same_work(f, a));
        match s.pending.iter_mut().find(|(p, _)| same_work(p, a)) {
            Some(slot) => *slot = (a.clone(), doc),
            None => s.pending.push((a.clone(), doc)),
        }
        self.shared.changed.notify_all();
    }

    /// Último error sin leer, si hubo.
    pub fn take_error(&self) -> Option<String> {
        self.shared.lock().error.take()
    }

    pub fn is_busy(&self) -> bool {
        let s = self.shared.lock();
        s.busy || !s.pending.is_empty()
    }

    /// Espera a que todo lo pedido esté en disco. Reintenta una vez lo que falló; si
    /// sigue fallando, queda en `take_error`.
    pub fn flush(&self) {
        let mut s = self.shared.lock();
        if self.thread.is_none() {
            return;
        }
        let retry = std::mem::take(&mut s.failed);
        s.pending.extend(retry);
        self.shared.changed.notify_all();
        while s.busy || !s.pending.is_empty() {
            s = self.shared.wait(s);
        }
    }
}

impl Drop for AutoSaver {
    fn drop(&mut self) {
        self.shared.lock().quit = true;
        self.shared.changed.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
