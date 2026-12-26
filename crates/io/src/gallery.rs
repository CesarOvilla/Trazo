//! Carpeta de dibujos, papelera y nombres de archivo.
use crate::atomic::{io_msg, rename};
use crate::format::{self, Summary, backup_path, lock, new_id, now_ms};
use crate::{Result, load_document};
use std::fs;
use std::path::{Path, PathBuf};
use trazo_core::Document;

const TRASH: &str = ".papelera";
const TIMELAPSE: &str = ".timelapse";
const TRASH_SECS: u64 = 30 * 24 * 3600;
const UNTITLED: &str = "Sin título";

#[derive(Clone, Debug)]
pub struct Artwork {
    pub id: String,
    pub title: String,
    pub path: PathBuf,
    pub width: i32,
    pub height: i32,
    /// Segundos Unix de la última modificación.
    pub modified: u64,
}

/// Carpeta de dibujos. Cada obra es un `.trazo` con miniatura dentro.
pub struct Gallery {
    pub dir: PathBuf,
}

fn artwork(path: PathBuf, s: Summary) -> Artwork {
    Artwork { id: s.id, title: s.title, path, width: s.width, height: s.height, modified: s.modified_ms / 1000 }
}

/// Rutas principales de los dibujos de `dir`, incluidos los que solo tienen respaldo.
fn drawings(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut v = vec![];
    for e in fs::read_dir(dir)? {
        let Ok(e) = e else { continue };
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.starts_with('.') || !e.path().is_file() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".trazo") {
            v.push(e.path());
        } else if lower.ends_with(".trazo.bak") {
            let main = dir.join(&name[..name.len() - 4]);
            if !main.exists() {
                v.push(main);
            }
        }
    }
    Ok(v)
}

/// Obras legibles de `dir`, de la más reciente a la más antigua.
fn scan(dir: &Path) -> std::io::Result<Vec<Artwork>> {
    let mut v: Vec<(u64, Artwork)> = drawings(dir)?
        .into_iter()
        .filter_map(|p| format::summary_or_backup(&p).map(|s| (s.modified_ms, artwork(p, s))))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
    Ok(v.into_iter().map(|x| x.1).collect())
}

/// Dónde está ahora la obra dentro de `dir`, aunque se haya renombrado.
fn find(dir: &Path, a: &Artwork) -> Option<PathBuf> {
    if a.path.parent() == Some(dir) && format::summary_or_backup(&a.path).is_some_and(|s| s.id == a.id) {
        return Some(a.path.clone());
    }
    scan(dir).ok()?.into_iter().find(|x| x.id == a.id).map(|x| x.path)
}

/// Nombre válido en Windows (y OneDrive), sin extensión.
fn file_stem(title: &str) -> String {
    let clean: String =
        title.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '-' } else { c }).collect();
    // 150 bytes dejan sitio para sufijos en sistemas con nombres de 255 bytes.
    let mut out = String::new();
    for c in clean.trim().trim_start_matches('.').chars() {
        if out.len() + c.len_utf8() > 150 || out.chars().count() >= 80 {
            break;
        }
        out.push(c);
    }
    let out = out.trim_end_matches(['.', ' ']).trim_start().to_string();
    if out.is_empty() {
        return "Dibujo".into();
    }
    let base = out.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let numbered = |p: &str| {
        base.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    };
    let reserved = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered("COM")
        || numbered("LPT")
        || out.starts_with("~$")
        || out.to_ascii_lowercase().contains("_vti_");
    if reserved { format!("_{out}").replace("_vti_", "-vti-") } else { out }
}

/// Primera ruta libre `stem.trazo`, `stem (2).trazo`… sin distinguir mayúsculas.
/// `own` es el archivo que se está renombrando y no cuenta como ocupado.
fn free_path(dir: &Path, prefix: &str, stem: &str, own: Option<&Path>) -> PathBuf {
    let own = own.and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_lowercase());
    let taken: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_lowercase())
        .filter(|n| own.as_deref().is_none_or(|o| n != o && n.strip_suffix(".bak") != Some(o)))
        .collect();
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{prefix}{stem}.trazo") } else { format!("{prefix}{stem} ({n}).trazo") };
        let low = name.to_lowercase();
        if !taken.iter().any(|t| *t == low || t.strip_suffix(".bak") == Some(&low)) {
            return dir.join(name);
        }
        n += 1;
    }
}

/// Mueve el dibujo y su respaldo; si el principal falla, el respaldo vuelve.
fn move_drawing(from: &Path, to: &Path) -> Result<()> {
    let (bf, bt) = (backup_path(from), backup_path(to));
    let moved_bak = bf.exists();
    if moved_bak {
        rename(&bf, &bt).map_err(|e| io_msg("mover", from, &e))?;
    }
    if from.exists()
        && let Err(e) = rename(from, to)
    {
        if moved_bak {
            let _ = rename(&bt, &bf);
        }
        return Err(io_msg("mover", from, &e));
    }
    Ok(())
}

/// `1700000000_nombre.trazo` → (segundos en que se tiró, nombre).
fn trash_name(p: &Path) -> Option<(u64, String)> {
    let stem = p.file_stem()?.to_str()?;
    let (secs, rest) = stem.split_once('_')?;
    Some((secs.parse().ok()?, rest.to_string()))
}

fn normalize_title(t: &str) -> &str {
    if t.trim().is_empty() { UNTITLED } else { t }
}

impl Gallery {
    /// `Documentos/Trazo`, creada si falta.
    pub fn open_default() -> Result<Self> {
        let docs = dirs::document_dir()
            .or_else(|| dirs::home_dir().map(|h| h.join("Documents")))
            .ok_or("No se encontró la carpeta Documentos.")?;
        Self::open(docs.join("Trazo"))
    }

    pub fn open(dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir).map_err(|e| io_msg("crear la carpeta", &dir, &e))?;
        let g = Self { dir };
        g.purge_temps();
        g.purge_trash();
        Ok(g)
    }

    fn trash_dir(&self) -> PathBuf {
        self.dir.join(TRASH)
    }

    pub(crate) fn timelapse_dir(&self, id: &str) -> PathBuf {
        self.dir.join(TIMELAPSE).join(id)
    }

    fn resolve(&self, a: &Artwork) -> Result<PathBuf> {
        find(&self.dir, a).ok_or_else(|| format!("No se encontró el dibujo «{}».", a.title))
    }

    fn read(path: PathBuf) -> Result<Artwork> {
        let s = format::summary_or_backup(&path).ok_or("No se pudo leer el dibujo recién guardado.")?;
        Ok(artwork(path, s))
    }

    /// De la más reciente a la más antigua. Los archivos dañados se omiten.
    pub fn list(&self) -> Result<Vec<Artwork>> {
        scan(&self.dir).map_err(|e| io_msg("leer la carpeta", &self.dir, &e))
    }

    pub fn create(&self, title: &str, doc: &Document) -> Result<Artwork> {
        let _g = lock();
        let title = normalize_title(title);
        fs::create_dir_all(&self.dir).map_err(|e| io_msg("crear la carpeta", &self.dir, &e))?;
        let path = free_path(&self.dir, "", &file_stem(title), None);
        format::write_file(&path, doc, &new_id(), title)?;
        Self::read(path)
    }

    /// Conserva el título que haya en disco, aunque `a` sea anterior a un renombrado.
    pub fn save(&self, a: &Artwork, doc: &Document) -> Result<()> {
        let _g = lock();
        fs::create_dir_all(&self.dir).map_err(|e| io_msg("crear la carpeta", &self.dir, &e))?;
        // Si se tiró mientras se guardaba, se actualiza la copia de la papelera.
        let found = find(&self.dir, a).or_else(|| find(&self.trash_dir(), a));
        let path = found.unwrap_or_else(|| {
            let damaged = a.path.parent() == Some(&self.dir)
                && a.path.exists()
                && format::summary_or_backup(&a.path).is_none();
            let free = a.path.parent() == Some(&self.dir) && !a.path.exists() && !backup_path(&a.path).exists();
            if damaged || free { a.path.clone() } else { free_path(&self.dir, "", &file_stem(&a.title), None) }
        });
        let title = format::summary_or_backup(&path).map_or_else(|| a.title.clone(), |s| s.title);
        format::write_file(&path, doc, &a.id, &title)
    }

    pub fn load(&self, a: &Artwork) -> Result<Document> {
        load_document(&self.resolve(a)?)
    }

    /// RGBA sin premultiplicar, lado mayor ≤ 512.
    pub fn thumbnail(&self, a: &Artwork) -> Result<(u32, u32, Vec<u8>)> {
        let p = self.resolve(a)?;
        format::read_thumbnail(&p)
            .or_else(|| format::read_thumbnail(&backup_path(&p)))
            .ok_or_else(|| format!("No se pudo leer la miniatura de «{}».", a.title))
    }

    pub fn rename(&self, a: &Artwork, title: &str) -> Result<Artwork> {
        let _g = lock();
        let title = normalize_title(title);
        let path = self.resolve(a)?;
        let src = format::healthy_source(&path)?;
        format::write_retitled(&src, &path, None, title)?;
        let new = free_path(&self.dir, "", &file_stem(title), Some(&path));
        // El título ya está guardado: si el nombre no se puede cambiar, no pasa nada.
        let path = if new != path && move_drawing(&path, &new).is_ok() { new } else { path };
        Self::read(path)
    }

    pub fn duplicate(&self, a: &Artwork) -> Result<Artwork> {
        let _g = lock();
        let path = self.resolve(a)?;
        let src = format::healthy_source(&path)?;
        let old = format::read_summary(&src).ok_or("No se pudo leer el dibujo.")?;
        let title = format!("{} (copia)", old.title);
        let dest = free_path(&self.dir, "", &file_stem(&title), None);
        let id = new_id();
        format::write_retitled(&src, &dest, Some(&id), &title)?;
        // La grabación es un extra: si no se puede copiar, la copia sigue valiendo.
        let from = self.timelapse_dir(&old.id);
        if let Ok(files) = fs::read_dir(&from) {
            let to = self.timelapse_dir(&id);
            if fs::create_dir_all(&to).is_ok() {
                for f in files.flatten() {
                    let _ = fs::copy(f.path(), to.join(f.file_name()));
                }
            }
        }
        Self::read(dest)
    }

    /// Manda a la papelera interna; se puede recuperar durante 30 días.
    pub fn trash(&self, a: &Artwork) -> Result<()> {
        let _g = lock();
        let path = self.resolve(a)?;
        let trash = self.trash_dir();
        fs::create_dir_all(&trash).map_err(|e| io_msg("crear la papelera", &trash, &e))?;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let dest = free_path(&trash, &format!("{}_", now_ms() / 1000), &stem, None);
        move_drawing(&path, &dest)
    }

    pub fn list_trash(&self) -> Result<Vec<Artwork>> {
        self.purge_trash();
        match scan(&self.trash_dir()) {
            Ok(v) => Ok(v),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(io_msg("leer la papelera", &self.trash_dir(), &e)),
        }
    }

    pub fn restore(&self, a: &Artwork) -> Result<()> {
        let _g = lock();
        let path = find(&self.trash_dir(), a)
            .ok_or_else(|| format!("«{}» ya no está en la papelera.", a.title))?;
        let stem = trash_name(&path).map_or_else(|| file_stem(&a.title), |x| x.1);
        move_drawing(&path, &free_path(&self.dir, "", &stem, None))
    }

    /// Temporales que dejó un corte de luz. Solo los viejos: puede haber otra ventana
    /// guardando ahora mismo.
    fn purge_temps(&self) {
        for e in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
            if name.starts_with(".trazo-") && name.ends_with(".tmp") && old.is_some_and(|d| d.as_secs() > 86_400) {
                let _ = fs::remove_file(e.path());
            }
        }
    }

    /// Borra lo que lleva más de 30 días en la papelera.
    fn purge_trash(&self) {
        let _g = lock();
        let now = now_ms() / 1000;
        for p in drawings(&self.trash_dir()).unwrap_or_default() {
            let Some((secs, _)) = trash_name(&p) else { continue };
            if now.saturating_sub(secs) <= TRASH_SECS {
                continue;
            }
            let id = format::summary_or_backup(&p).map(|s| s.id);
            let _ = fs::remove_file(&p);
            let _ = fs::remove_file(backup_path(&p));
            let Some(id) = id else { continue };
            let in_use = [&self.dir, &self.trash_dir()]
                .iter()
                .any(|d| scan(d).map_or(true, |v| v.iter().any(|x| x.id == id)));
            if !in_use {
                let _ = fs::remove_dir_all(self.timelapse_dir(&id));
            }
        }
    }
}
