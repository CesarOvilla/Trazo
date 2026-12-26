//! El formato `.trazo`: un ZIP con `document.json`, los tiles de cada capa (LZ4) y
//! `thumb.png`. Todo lo que se lee se trata como no confiable.
use crate::atomic::{Temp, io_msg, rename, unavailable, unique_number, with_suffix};
use crate::{Result, render};
use image::ImageEncoder;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};
use trazo_core::{Blend, Document, Layer, MAX_LAYERS, Raster, TILE, Tile};
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const FORMAT_VERSION: u32 = 1;
/// Lado máximo de un lienzo, en píxeles.
pub const MAX_SIDE: i32 = 16_384;
/// Área máxima de un lienzo, en píxeles.
pub const MAX_PIXELS: i64 = 100_000_000;

const MAX_JSON: u64 = 1 << 20;
const MAX_THUMB: u64 = 8 << 20;
/// Presupuesto de píxeles por documento: 2 GiB sin contar tiles vacíos. Vale al
/// cargar y al guardar, para no escribir nunca algo que luego no abra.
const MAX_TILES: usize = (2 << 30) / TILE_BYTES;
const TILE_BYTES: usize = (TILE * TILE) as usize * 4;

pub fn check_size(w: i64, h: i64) -> Result<()> {
    if w < 1 || h < 1 || w > MAX_SIDE as i64 || h > MAX_SIDE as i64 || w * h > MAX_PIXELS {
        return Err(format!("Tamaño de imagen no admitido: {w}×{h} píxeles."));
    }
    Ok(())
}

/// Serializa los cambios en disco (autoguardado frente a renombrar, tirar, etc.).
pub fn lock() -> MutexGuard<'static, ()> {
    static L: Mutex<()> = Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn new_id() -> String {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{n:x}-{:x}-{:x}", std::process::id(), unique_number())
}

/// El `id` acaba en nombres de carpeta: solo se aceptan caracteres inofensivos.
fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn backup_path(path: &Path) -> PathBuf {
    with_suffix(path, ".bak")
}

#[derive(Serialize, Deserialize)]
struct LayerMeta {
    id: u64,
    name: String,
    visible: bool,
    opacity: f32,
    blend: Blend,
    clip: bool,
    alpha_lock: bool,
    locked: bool,
    /// No estaba en los primeros archivos.
    #[serde(default)]
    trace: bool,
}

#[derive(Serialize, Deserialize)]
struct Meta {
    version: u32,
    id: String,
    title: String,
    modified_ms: u64,
    width: i32,
    height: i32,
    dpi: u32,
    background: Option<[u8; 3]>,
    active: usize,
    layers: Vec<LayerMeta>,
}

/// Lo necesario para listar; se lee también de versiones futuras.
#[derive(Deserialize)]
pub struct Summary {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub modified_ms: u64,
    pub width: i32,
    pub height: i32,
}

pub enum ReadError {
    /// Hecho con una versión más nueva: no se toca ni se sustituye por el respaldo.
    Future(String),
    /// No se deja leer ahora mismo, pero puede estar sano: tampoco se sustituye.
    Busy(String),
    Bad(String),
}

impl ReadError {
    pub fn message(self) -> String {
        match self {
            Self::Future(m) | Self::Busy(m) | Self::Bad(m) => m,
        }
    }
}

type Zip = ZipArchive<BufReader<File>>;
type ReadResult<T> = std::result::Result<T, ReadError>;

const TOO_BIG: &str = "El dibujo ocupa demasiada memoria (más de 2 GiB en sus capas).";

fn is_blank(t: &Tile) -> bool {
    t.pixels().as_flattened().iter().all(|&b| b == 0)
}

fn damaged(path: &Path) -> ReadError {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    ReadError::Bad(format!("El archivo «{name}» está dañado."))
}

fn open_zip(path: &Path) -> ReadResult<Zip> {
    let fail = |e: io::Error| {
        let m = io_msg("abrir", path, &e);
        if unavailable(&e) { ReadError::Busy(m) } else { ReadError::Bad(m) }
    };
    let f = File::open(path).map_err(fail)?;
    ZipArchive::new(BufReader::new(f)).map_err(|e| match e {
        ZipError::Io(e) if unavailable(&e) => fail(e),
        _ => damaged(path),
    })
}

/// Lee una entrada entera (con comprobación CRC) sin pasar de `max` bytes.
fn entry(zip: &mut Zip, name: &str, max: u64) -> Option<Vec<u8>> {
    let f = zip.by_name(name).ok()?;
    if f.size() > max {
        return None;
    }
    let mut out = Vec::new();
    f.take(max + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= max).then_some(out)
}

fn json(zip: &mut Zip, path: &Path) -> ReadResult<Vec<u8>> {
    entry(zip, "document.json", MAX_JSON).ok_or_else(|| damaged(path))
}

/// Solo `document.json`; no toca los píxeles.
pub fn read_summary(path: &Path) -> Option<Summary> {
    let mut zip = open_zip(path).ok()?;
    let bytes = entry(&mut zip, "document.json", MAX_JSON)?;
    let mut s: Summary = serde_json::from_slice(&bytes).ok()?;
    check_size(s.width as i64, s.height as i64).ok()?;
    if !safe_id(&s.id) {
        s.id = fallback_id(path);
    }
    Some(s)
}

/// Id derivado del nombre para archivos cuyo `id` no es utilizable.
fn fallback_id(path: &Path) -> String {
    let h = path.file_name().unwrap_or_default().to_string_lossy().bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    });
    format!("archivo-{h:016x}")
}

/// El resumen del principal o, si está dañado, del respaldo.
pub fn summary_or_backup(path: &Path) -> Option<Summary> {
    read_summary(path).or_else(|| {
        let mut s = read_summary(&backup_path(path))?;
        if s.id.starts_with("archivo-") {
            s.id = fallback_id(path);
        }
        Some(s)
    })
}

fn read_meta(zip: &mut Zip, path: &Path) -> ReadResult<Meta> {
    #[derive(Deserialize)]
    struct Version {
        version: u32,
    }
    let bytes = json(zip, path)?;
    let v: Version = serde_json::from_slice(&bytes).map_err(|_| damaged(path))?;
    if v.version > FORMAT_VERSION {
        return Err(ReadError::Future(
            "Este dibujo se creó con una versión más nueva de Trazo. Actualiza el programa para abrirlo.".into(),
        ));
    }
    let mut m: Meta = serde_json::from_slice(&bytes).map_err(|_| damaged(path))?;
    check_size(m.width as i64, m.height as i64).map_err(ReadError::Bad)?;
    if m.layers.is_empty() || m.layers.len() > MAX_LAYERS {
        return Err(damaged(path));
    }
    if !safe_id(&m.id) {
        m.id = fallback_id(path);
    }
    Ok(m)
}

pub fn read_file(path: &Path) -> ReadResult<Document> {
    let mut zip = open_zip(path)?;
    let m = read_meta(&mut zip, path)?;
    let (w, h) = (m.width, m.height);
    let grid = Raster::new(w, h);
    let max_tiles = (grid.tiles_x() * grid.tiles_y()) as usize;
    let record = 12 + lz4_flex::block::get_maximum_output_size(TILE_BYTES);
    let mut total = 0;
    let mut ids = HashSet::new();
    let mut layers = Vec::with_capacity(m.layers.len());
    for (i, l) in m.layers.into_iter().enumerate() {
        let data = entry(&mut zip, &format!("layers/{i}.tiles"), (max_tiles * record) as u64)
            .ok_or_else(|| damaged(path))?;
        let mut raster = Raster::new(w, h);
        let mut rest = &data[..];
        while !rest.is_empty() {
            let (head, tail) = rest.split_at_checked(12).ok_or_else(|| damaged(path))?;
            let word = |k: usize| u32::from_le_bytes([head[k], head[k + 1], head[k + 2], head[k + 3]]);
            let (tx, ty, len) = (word(0), word(4), word(8) as usize);
            if tx >= raster.tiles_x() as u32 || ty >= raster.tiles_y() as u32 {
                return Err(damaged(path));
            }
            let (tx, ty) = (tx as i32, ty as i32);
            let (packed, tail) = tail.split_at_checked(len).ok_or_else(|| damaged(path))?;
            rest = tail;
            if raster.tile(tx, ty).is_some() {
                return Err(damaged(path));
            }
            let mut tile = Tile::empty();
            let out = tile.pixels_mut().as_flattened_mut();
            if lz4_flex::block::decompress_into(packed, out).ok() != Some(TILE_BYTES) {
                return Err(damaged(path));
            }
            // Fuera de la imagen todo debe ser transparente.
            let r = raster.tile_rect(tx, ty);
            if r.width() < TILE || r.height() < TILE {
                for (k, p) in tile.pixels_mut().iter_mut().enumerate() {
                    if k as i32 % TILE >= r.width() || k as i32 / TILE >= r.height() {
                        *p = [0; 4];
                    }
                }
            }
            if !is_blank(&tile) {
                total += 1;
                if total > MAX_TILES {
                    return Err(ReadError::Bad(TOO_BIG.into()));
                }
                raster.set_tile(tx, ty, Some(Arc::new(tile)));
            }
        }
        let mut id = l.id;
        if id > u32::MAX as u64 || !ids.insert(id) {
            id = (1..).find(|n| ids.insert(*n)).unwrap_or(1);
        }
        layers.push(Layer {
            id,
            name: l.name,
            visible: l.visible,
            opacity: l.opacity.clamp(0.0, 1.0),
            blend: l.blend,
            clip: l.clip,
            alpha_lock: l.alpha_lock,
            locked: l.locked || l.trace,
            trace: l.trace,
            raster,
        });
    }
    let mut doc = Document::from_layers(w, h, layers, m.active);
    doc.background = m.background;
    doc.dpi = m.dpi.clamp(1, 10_000);
    Ok(doc)
}

/// ¿Todas las entradas se leen y pasan el CRC?
fn verify(path: &Path) -> ReadResult<()> {
    let mut zip = open_zip(path)?;
    let m = read_meta(&mut zip, path)?;
    for i in 0..m.layers.len() {
        zip.index_for_name(&format!("layers/{i}.tiles")).ok_or_else(|| damaged(path))?;
    }
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|_| damaged(path))?;
        io::copy(&mut f, &mut io::sink()).map_err(|_| damaged(path))?;
    }
    Ok(())
}

/// El archivo utilizable: el principal si está sano; si no, el respaldo.
pub fn healthy_source(path: &Path) -> Result<PathBuf> {
    match verify(path) {
        Ok(()) => Ok(path.to_path_buf()),
        Err(ReadError::Future(m) | ReadError::Busy(m)) => Err(m),
        Err(ReadError::Bad(m)) => {
            let bak = backup_path(path);
            if verify(&bak).is_ok() { Ok(bak) } else { Err(m) }
        }
    }
}

pub fn load_document(path: &Path) -> Result<Document> {
    match read_file(path) {
        Ok(d) => Ok(d),
        Err(ReadError::Future(m) | ReadError::Busy(m)) => Err(m),
        Err(ReadError::Bad(m)) => read_file(&backup_path(path)).map_err(|_| m),
    }
}

/// Coloca `tmp` en `path`. El contenido anterior pasa a `.bak` si está sano; si está
/// dañado se aparta como `.danado` para no pisar un respaldo bueno.
fn replace(tmp: Temp, path: &Path) -> Result<()> {
    if path.exists() {
        match verify(path) {
            Ok(()) => {
                // Enlace o copia: el principal nunca deja de existir. Es un extra, si
                // falla se guarda igualmente.
                let link = Temp::name_for(path);
                if fs::hard_link(path, &link.path).or_else(|_| fs::copy(path, &link.path).map(drop)).is_ok() {
                    let _ = rename(&link.path, &backup_path(path));
                }
            }
            Err(ReadError::Future(m) | ReadError::Busy(m)) => return Err(m),
            Err(ReadError::Bad(_)) => {
                let aside = with_suffix(path, &format!(".{}.danado", now_ms()));
                rename(path, &aside).map_err(|e| io_msg("apartar", path, &e))?;
            }
        }
    }
    tmp.commit(path)
}

fn options() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
}

fn zerr<E: std::fmt::Display>(path: &Path) -> impl Fn(E) -> String + '_ {
    move |e| format!("No se pudo guardar «{}»: {e}.", path.file_name().unwrap_or_default().to_string_lossy())
}

fn write_entry<W: Write + Seek>(zip: &mut ZipWriter<W>, name: &str, data: &[u8], path: &Path) -> Result<()> {
    zip.start_file(name, options().large_file(data.len() as u64 >= u32::MAX as u64)).map_err(zerr(path))?;
    zip.write_all(data).map_err(zerr(path))
}

/// Guarda `doc` en `path` con ese `id` y título. El llamante tiene [`lock`].
pub fn write_file(path: &Path, doc: &Document, id: &str, title: &str) -> Result<()> {
    check_size(doc.width() as i64, doc.height() as i64)?;
    let used: usize = doc
        .layers
        .iter()
        .map(|l| {
            let r = &l.raster;
            (0..r.tiles_y())
                .flat_map(|ty| (0..r.tiles_x()).filter_map(move |tx| r.tile(tx, ty)))
                .filter(|t| !is_blank(t))
                .count()
        })
        .sum();
    if used > MAX_TILES {
        return Err(format!("No se guardó: {TOO_BIG} Une o borra algunas capas."));
    }
    let meta = Meta {
        version: FORMAT_VERSION,
        id: id.to_string(),
        title: title.chars().take(300).collect(),
        modified_ms: now_ms(),
        width: doc.width(),
        height: doc.height(),
        dpi: doc.dpi,
        background: doc.background,
        active: doc.active,
        layers: doc
            .layers
            .iter()
            .map(|l| LayerMeta {
                id: l.id,
                name: l.name.chars().take(300).collect(),
                visible: l.visible,
                // NaN se escribiría como `null` y el archivo no abriría.
                opacity: if l.opacity.is_finite() { l.opacity.clamp(0.0, 1.0) } else { 1.0 },
                blend: l.blend,
                clip: l.clip,
                alpha_lock: l.alpha_lock,
                locked: l.locked,
                trace: l.trace,
            })
            .collect(),
    };
    let meta = serde_json::to_vec(&meta).map_err(zerr(path))?;
    let (tw, th, px) = render::thumbnail(doc);
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&render::straight_rgba(&px), tw as u32, th as u32, image::ExtendedColorType::Rgba8)
        .map_err(zerr(path))?;

    let tmp = Temp::write(path, |w: &mut BufWriter<File>| {
        let mut zip = ZipWriter::new(w);
        write_entry(&mut zip, "document.json", &meta, path)?;
        write_entry(&mut zip, "thumb.png", &png, path)?;
        for (i, l) in doc.layers.iter().enumerate() {
            let mut data = Vec::new();
            for ty in 0..l.raster.tiles_y() {
                for tx in 0..l.raster.tiles_x() {
                    let Some(t) = l.raster.tile(tx, ty) else { continue };
                    let packed = lz4_flex::block::compress(t.pixels().as_flattened());
                    for v in [tx as u32, ty as u32, packed.len() as u32] {
                        data.extend_from_slice(&v.to_le_bytes());
                    }
                    data.extend_from_slice(&packed);
                }
            }
            write_entry(&mut zip, &format!("layers/{i}.tiles"), &data, path)?;
        }
        zip.finish().map_err(zerr(path))?;
        Ok(())
    })?;
    replace(tmp, path)
}

/// Escribe en `dest` una copia de `src` cambiando solo `id` y título.
pub fn write_retitled(src: &Path, dest: &Path, id: Option<&str>, title: &str) -> Result<()> {
    let mut zip = open_zip(src).map_err(ReadError::message)?;
    let mut m = read_meta(&mut zip, src).map_err(ReadError::message)?;
    if let Some(id) = id {
        m.id = id.to_string();
        m.modified_ms = now_ms();
    }
    m.title = title.chars().take(300).collect();
    let meta = serde_json::to_vec(&m).map_err(zerr(dest))?;
    let tmp = Temp::write(dest, |w| {
        let mut out = ZipWriter::new(w);
        write_entry(&mut out, "document.json", &meta, dest)?;
        for i in 0..zip.len() {
            let f = zip.by_index_raw(i).map_err(zerr(dest))?;
            if f.name().map_err(zerr(dest))? != "document.json" {
                out.raw_copy_file(f).map_err(zerr(dest))?;
            }
        }
        out.finish().map_err(zerr(dest))?;
        Ok(())
    })?;
    drop(zip); // Windows no deja reemplazar un archivo abierto.
    replace(tmp, dest)
}

pub fn read_thumbnail(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let mut zip = open_zip(path).ok()?;
    let png = entry(&mut zip, "thumb.png", MAX_THUMB)?;
    let mut r = image::ImageReader::with_format(io::Cursor::new(png), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(512);
    limits.max_image_height = Some(512);
    r.limits(limits);
    let img = r.decode().ok()?.into_rgba8();
    Some((img.width(), img.height(), img.into_raw()))
}

/// Guarda de forma atómica (archivo temporal + renombrar): un corte de luz no debe
/// arruinar el dibujo anterior.
pub fn save_document(doc: &Document, path: &Path) -> Result<()> {
    let _g = lock();
    let (id, title) = match summary_or_backup(path) {
        Some(s) => (s.id, s.title),
        None => (new_id(), path.file_stem().unwrap_or_default().to_string_lossy().into_owned()),
    };
    write_file(path, doc, &id, &title)
}
