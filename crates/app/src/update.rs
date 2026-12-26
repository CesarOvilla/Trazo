//! Actualizaciones: al abrir se busca en GitHub la última versión, se descarga en segundo
//! plano y se instala al cerrar la app o cuando se toca «Actualizar».
//!
//! Solo se ejecuta un instalador firmado con la clave de `herramientas/publicar.sh`. GitHub
//! es nada más el lugar de descarga: quien entrara a la cuenta no podría instalar nada.
use crate::crash;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub const PUBLIC_KEY: &str = "0fb8804e1870a9834bc4a56cdcae523300a8f70b3660837f8783e9f8e9de790c";
const REPO: &str = "https://github.com/CesarOvilla/Trazo/releases";
const MAX_INSTALLER: u64 = 200 << 20;
/// Instalaciones al cerrar que se intentan por versión. Si algo la bloquea en esa PC, no
/// conviene repetirla cada vez; queda el botón.
const MAX_TRIES: u32 = 2;

/// `version.json`, el archivo que acompaña a cada versión publicada.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub size: u64,
    pub sha256: String,
    pub signature: String,
}

impl Release {
    /// Lo que se firma. Incluye la versión para que nadie presente una vieja como nueva.
    pub fn message(&self) -> String {
        format!("trazo\n{}\n{}\n{}", self.version, self.size, self.sha256)
    }
    pub fn file_name(&self) -> String {
        format!("Instalar-Trazo-{}.exe", self.version)
    }
    pub fn check(&self, key: &str) -> Result<(), String> {
        let bad = || "la firma de la actualización no es válida".to_string();
        parse_version(&self.version).ok_or("la versión no es válida")?;
        let key = VerifyingKey::from_bytes(&unhex(key).ok_or_else(bad)?).map_err(|_| bad())?;
        let signature = Signature::from_bytes(&unhex(&self.signature).ok_or_else(bad)?);
        key.verify_strict(self.message().as_bytes(), &signature).map_err(|_| bad())
    }
    pub fn matches(&self, data: &[u8]) -> bool {
        data.len() as u64 == self.size && hex(&Sha256::digest(data)) == self.sha256
    }
    pub fn newer_than(&self, version: &str) -> bool {
        parse_version(&self.version) > parse_version(version)
    }
}

/// Tres números y nada más: la versión también forma parte de rutas y direcciones.
fn parse_version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.').map(|p| {
        let digits = (1..=6).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| p.parse().ok()).flatten()
    });
    let v = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(v)
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let s = s.trim().as_bytes();
    let mut out = [0; N];
    if s.len() != N * 2 {
        return None;
    }
    for (o, c) in out.iter_mut().zip(s.chunks(2)) {
        let d = |c: u8| (c as char).to_digit(16);
        *o = (d(c[0])? * 16 + d(c[1])?) as u8;
    }
    Some(out)
}

/// Versión descargada y comprobada, lista para instalar.
#[derive(Clone, Debug)]
pub struct Ready {
    pub release: Release,
    pub path: PathBuf,
}

/// Solo la copia instalada se actualiza; una compilada para desarrollar, no.
pub fn enabled() -> bool {
    cfg!(windows)
        && std::env::var_os("TRAZO_SIN_ACTUALIZAR").is_none()
        && std::env::current_exe().is_ok_and(|e| e.with_file_name("unins000.exe").exists())
}

/// Busca y descarga. Sin internet no pasa nada: se intentará la próxima vez que se abra.
pub fn find(dir: &Path) -> Option<Ready> {
    let release: Release = match get(&format!("{REPO}/latest/download/version.json"), 64 << 10, 30) {
        Ok(b) => serde_json::from_slice(&b).ok()?,
        Err(_) => return None,
    };
    if !release.newer_than(CURRENT) {
        let _ = std::fs::remove_dir_all(dir);
        return None;
    }
    let r = release.check(PUBLIC_KEY).and_then(|()| download(&release, dir));
    match r {
        Ok(path) => Some(Ready { release, path }),
        Err(e) => {
            crash::log(&format!("Actualización a {}: {e}", release.version));
            None
        }
    }
}

fn download(release: &Release, dir: &Path) -> Result<PathBuf, String> {
    let name = release.file_name();
    let path = dir.join(&name);
    if std::fs::read(&path).is_ok_and(|b| release.matches(&b)) {
        return Ok(path);
    }
    // Lo que quede de otra versión o de una descarga a medias.
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if f.path().extension().is_some_and(|e| e == "exe" || e == "tmp") {
            let _ = std::fs::remove_file(f.path());
        }
    }
    if release.size > MAX_INSTALLER {
        return Err("el instalador es demasiado grande".into());
    }
    let data = get(&format!("{REPO}/download/v{}/{name}", release.version), release.size, 1800)?;
    if !release.matches(&data) {
        return Err("la descarga no coincide con la versión publicada".into());
    }
    let tmp = path.with_extension("tmp");
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&tmp, &data))
        .and_then(|()| std::fs::rename(&tmp, &path))
        .map_err(|e| e.to_string())?;
    Ok(path)
}

fn get(url: &str, limit: u64, secs: u64) -> Result<Vec<u8>, String> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .tls_config(tls)
        .user_agent(format!("Trazo/{CURRENT}"))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(secs)))
        .build()
        .into();
    let mut r = agent.get(url).call().map_err(|e| e.to_string())?;
    // `limit` falla al alcanzarlo, no al pasarlo.
    r.body_mut().with_config().limit(limit + 1).read_to_vec().map_err(|e| e.to_string())
}

/// Intentos ya hechos de instalar esta versión al cerrar.
fn tries(ready: &Ready) -> u32 {
    let text = std::fs::read_to_string(ready.path.with_file_name("intentos.txt")).unwrap_or_default();
    match text.split_once(' ') {
        Some((v, n)) if v == ready.release.version => n.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

static PENDING: Mutex<Option<(Ready, bool)>> = Mutex::new(None);

/// Deja la instalación para cuando la app termine de cerrarse. `reopen`: la pidió ella.
pub fn schedule(ready: &Ready, reopen: bool) {
    if reopen || tries(ready) < MAX_TRIES {
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((ready.clone(), reopen));
    }
}

/// Lo último que hace `main`, ya sin ventana ni candado. El error es para mostrarlo.
pub fn install_pending() -> Result<(), String> {
    let Some((ready, reopen)) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take() else { return Ok(()) };
    let run = || -> Result<(), String> {
        // Se comprueba otra vez: pudo pasar mucho tiempo desde la descarga.
        ready.release.check(PUBLIC_KEY)?;
        let data = std::fs::read(&ready.path).map_err(|e| e.to_string())?;
        if !ready.release.matches(&data) {
            let _ = std::fs::remove_file(&ready.path);
            return Err("el instalador descargado está dañado".into());
        }
        let _ = std::fs::write(
            ready.path.with_file_name("intentos.txt"),
            format!("{} {}", ready.release.version, tries(&ready) + 1),
        );
        let mut c = std::process::Command::new(&ready.path);
        c.args(["/SUPPRESSMSGBOXES", "/NORESTART", "/NOCANCEL"]);
        c.args(if reopen { ["/SILENT", "/ABRIR=1"] } else { ["/VERYSILENT", "/ABRIR=0"] });
        c.spawn().map(drop).map_err(|e| e.to_string())
    };
    run().or_else(|e| {
        crash::log(&format!("No se pudo instalar la {}: {e}", ready.release.version));
        if reopen { Err(e) } else { Ok(()) }
    })
}
