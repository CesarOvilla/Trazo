//! Fotogramas reducidos del proceso, en `.timelapse/<id>/` dentro de la galería.
use crate::atomic::{Temp, io_msg};
use crate::{Artwork, Gallery, Result, render, video};
use image::codecs::jpeg::JpegEncoder;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use trazo_core::{Document, flatten};

/// Al pasar de aquí se descarta uno de cada dos fotogramas.
pub const MAX_FRAMES: usize = 1200;
const MAX_SIDE: usize = 1280;
const STRIDE: &str = "paso.txt";
/// El último estado cuando aún no toca guardar un fotograma numerado.
const LAST: &str = "final.jpg";

#[derive(Default)]
struct State {
    pending: Option<Document>,
    busy: bool,
    quit: bool,
    count: usize,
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

/// Fotogramas numerados en orden.
fn numbered(dir: &Path) -> Vec<(u64, PathBuf)> {
    let mut v: Vec<(u64, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let n = p.file_name()?.to_str()?.strip_suffix(".jpg")?.parse().ok()?;
            Some((n, p))
        })
        .collect();
    v.sort();
    v
}

struct Recorder {
    dir: PathBuf,
    frames: Vec<(u64, PathBuf)>,
    stride: u32,
    since: u32,
    last: Vec<u8>,
    max: usize,
}

/// Escritura sin `sync`: perder un fotograma no es grave y así no frena.
fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = Temp::name_for(path);
    fs::write(&tmp.path, bytes)
        .and_then(|()| crate::atomic::rename(&tmp.path, path))
        .map_err(|e| io_msg("guardar el fotograma", path, &e))
}

/// El documento sobre blanco, lado mayor ≤ 1280 y dimensiones pares.
fn frame(doc: &Document) -> Result<Vec<u8>> {
    let (w, h) = (doc.width() as usize, doc.height() as usize);
    let (fw, fh) = render::fit(w, h, MAX_SIDE);
    let even = |v: usize| v.next_multiple_of(2).max(16);
    let (cw, ch) = (even(fw), even(fh));
    let small = render::downscale(&flatten(doc), w, h, fw, fh);
    let small = render::rgb_over(&small, [255; 3]);
    // El relleno para llegar a par repite el borde.
    let mut rgb = Vec::with_capacity(cw * ch * 3);
    for y in 0..ch {
        for x in 0..cw {
            let i = (y.min(fh - 1) * fw + x.min(fw - 1)) * 3;
            rgb.extend_from_slice(&small[i..i + 3]);
        }
    }
    let mut jpg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpg, 88)
        .encode(&rgb, cw as u32, ch as u32, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("No se pudo crear el fotograma: {e}."))?;
    Ok(jpg)
}

impl Recorder {
    fn record(&mut self, doc: &Document) -> Result<()> {
        let jpg = frame(doc)?;
        if jpg == self.last {
            return Ok(());
        }
        fs::create_dir_all(&self.dir).map_err(|e| io_msg("crear la carpeta", &self.dir, &e))?;
        if self.since + 1 < self.stride {
            put(&self.dir.join(LAST), &jpg)?;
            self.since += 1;
        } else {
            let n = self.frames.last().map_or(1, |f| f.0 + 1);
            let path = self.dir.join(format!("{n:08}.jpg"));
            put(&path, &jpg)?;
            self.frames.push((n, path));
            let _ = fs::remove_file(self.dir.join(LAST));
            self.since = 0;
        }
        self.last = jpg;
        if self.frames.len() > self.max {
            self.thin();
        }
        Ok(())
    }

    /// Deja uno de cada dos (y el último) y graba la mitad de seguido en adelante.
    fn thin(&mut self) {
        let end = self.frames.len() - 1;
        let mut i = 0;
        self.frames.retain(|(_, p)| {
            let keep = i % 2 == 0 || i == end;
            i += 1;
            if !keep {
                let _ = fs::remove_file(p);
            }
            keep
        });
        self.stride = self.stride.saturating_mul(2);
        let _ = put(&self.dir.join(STRIDE), self.stride.to_string().as_bytes());
    }
}

fn run(shared: &Shared, mut rec: Recorder) {
    let mut s = shared.lock();
    loop {
        let Some(doc) = s.pending.take() else {
            if s.quit {
                return;
            }
            s = shared.wait(s);
            continue;
        };
        s.busy = true;
        drop(s);
        let result = catch_unwind(AssertUnwindSafe(|| rec.record(&doc)))
            .unwrap_or_else(|_| Err("Error interno al grabar.".into()));
        s = shared.lock();
        s.busy = false;
        s.count = rec.frames.len();
        if let Err(e) = result {
            s.error = Some(e);
        }
        shared.changed.notify_all();
    }
}

/// Grabación del proceso: guarda fotogramas reducidos junto a la obra y los une en MP4.
pub struct Timelapse {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    dir: PathBuf,
}

impl Timelapse {
    /// Abre (o continúa) la grabación de una obra.
    pub fn open(gallery: &Gallery, a: &Artwork) -> Result<Self> {
        Self::open_with_limit(gallery, a, MAX_FRAMES)
    }

    /// Como `open`, con otro tope de fotogramas.
    pub fn open_with_limit(gallery: &Gallery, a: &Artwork, max: usize) -> Result<Self> {
        let dir = gallery.timelapse_dir(&a.id);
        fs::create_dir_all(&dir).map_err(|e| io_msg("crear la carpeta", &dir, &e))?;
        let frames = numbered(&dir);
        let stride = fs::read_to_string(dir.join(STRIDE)).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(1);
        let last = fs::read(dir.join(LAST))
            .ok()
            .or_else(|| frames.last().and_then(|f| fs::read(&f.1).ok()))
            .unwrap_or_default();
        let shared = Arc::new(Shared::default());
        shared.lock().count = frames.len();
        let rec = Recorder { dir: dir.clone(), frames, stride: stride.max(1), since: 0, last, max: max.max(2) };
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("timelapse".into())
            .spawn(move || run(&s, rec))
            .map_err(|e| format!("No se pudo iniciar la grabación: {e}."))?;
        Ok(Self { shared, thread: Some(thread), dir })
    }

    /// Llamar tras cada acción; no bloquea y decide sola qué guardar.
    pub fn capture(&self, doc: Document) {
        self.shared.lock().pending = Some(doc);
        self.shared.changed.notify_all();
    }

    /// Espera a que lo capturado esté en disco.
    pub fn flush(&self) {
        let mut s = self.shared.lock();
        while s.busy || s.pending.is_some() {
            s = self.shared.wait(s);
        }
    }

    /// Último error de grabación sin leer, si hubo.
    pub fn take_error(&self) -> Option<String> {
        self.shared.lock().error.take()
    }

    pub fn frame_count(&self) -> usize {
        self.shared.lock().count
    }

    /// Video H.264 de unos `seconds` segundos. Bloquea: llamar fuera del hilo de la interfaz.
    pub fn export_mp4(&self, path: &Path, seconds: u32) -> Result<()> {
        self.flush();
        let mut frames: Vec<PathBuf> = numbered(&self.dir).into_iter().map(|f| f.1).collect();
        let last = self.dir.join(LAST);
        if last.exists() {
            frames.push(last);
        }
        video::export(&frames, path, seconds)
    }
}

impl Drop for Timelapse {
    fn drop(&mut self) {
        self.shared.lock().quit = true;
        self.shared.changed.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
