//! Escritura atómica: temporal en la misma carpeta, `sync_all` y renombrar encima.
use crate::Result;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Mensaje en español para un error de disco.
pub fn io_msg(what: &str, path: &Path, e: &io::Error) -> String {
    let why = match e.kind() {
        io::ErrorKind::NotFound => "no existe".to_string(),
        _ if in_use(e) => "no hay permiso o el archivo está en uso".to_string(),
        io::ErrorKind::StorageFull => "no queda espacio en el disco".to_string(),
        _ => e.to_string(),
    };
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    format!("No se pudo {what} «{name}»: {why}.")
}

/// Otro programa lo tiene abierto en este momento, o no hay permiso.
fn in_use(e: &io::Error) -> bool {
    // Rust no da un `ErrorKind` propio a compartir (32) ni a bloqueo (33).
    e.kind() == io::ErrorKind::PermissionDenied || (cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)))
}

/// El archivo puede estar sano aunque ahora no se deje leer: en uso, o en OneDrive y sin
/// descargar (errores 358 a 404 de Windows).
pub fn unavailable(e: &io::Error) -> bool {
    in_use(e) || (cfg!(windows) && matches!(e.raw_os_error(), Some(358..=404)))
}

pub fn unique_number() -> u64 {
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

/// `path` con `suffix` añadido al nombre completo (`a.trazo` → `a.trazo.bak`).
pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Archivo temporal que se borra solo si no llegó a colocarse en su sitio.
pub struct Temp {
    pub path: PathBuf,
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Temp {
    /// Nombre corto y sin la extensión final, para que nunca se confunda con un dibujo.
    pub fn name_for(dest: &Path) -> Self {
        let dir = dest.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let name = format!(".trazo-{}-{}.tmp", std::process::id(), unique_number());
        Self { path: dir.join(name) }
    }

    /// Escribe y sincroniza un temporal junto a `dest`.
    pub fn write(dest: &Path, f: impl FnOnce(&mut BufWriter<File>) -> Result<()>) -> Result<Self> {
        let tmp = Self::name_for(dest);
        let err = |e: io::Error| io_msg("guardar", dest, &e);
        let file = OpenOptions::new().write(true).create_new(true).open(&tmp.path).map_err(err)?;
        let mut w = BufWriter::new(file);
        f(&mut w)?;
        w.flush().map_err(err)?;
        w.get_ref().sync_all().map_err(err)?;
        Ok(tmp)
    }

    /// Renombra sobre `dest`, reemplazándolo.
    pub fn commit(self, dest: &Path) -> Result<()> {
        rename(&self.path, dest).map_err(|e| io_msg("guardar", dest, &e))?;
        sync_dir(dest);
        Ok(())
    }
}

/// En Windows el antivirus u OneDrive pueden tener el archivo abierto un instante.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut wait = 10;
    loop {
        match fs::rename(from, to) {
            Err(e) if in_use(&e) && wait <= 640 => {
                std::thread::sleep(Duration::from_millis(wait));
                wait *= 2;
            }
            r => return r,
        }
    }
}

fn sync_dir(_dest: &Path) {
    #[cfg(unix)]
    if let Some(d) = _dest.parent().and_then(|p| File::open(p).ok()) {
        let _ = d.sync_all();
    }
}

/// Reemplaza `path` de forma atómica con `bytes`.
pub fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    Temp::write(path, |w| w.write_all(bytes).map_err(|e| io_msg("guardar", path, &e)))?.commit(path)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn un_archivo_compartido_cuenta_como_en_uso() {
        for code in [5, 32, 33] {
            assert!(in_use(&io::Error::from_raw_os_error(code)));
        }
        let cloud = io::Error::from_raw_os_error(362);
        assert!(unavailable(&cloud) && !in_use(&cloud));
        assert!(!unavailable(&io::Error::from_raw_os_error(2)));
    }
}
