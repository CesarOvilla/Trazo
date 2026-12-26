//! Si algo falla: registro en disco y rescate del dibujo abierto.
use crate::model::{prefs::data_dir, studio};
use std::io::Write;

pub fn log(text: &str) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("registro.txt");
    // Que no crezca para siempre.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 512 * 1024) {
        let _ = std::fs::rename(&path, dir.join("registro-anterior.txt"));
    }
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{when}] {text}");
    }
}

pub fn install() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log(&format!("Fallo: {info}\n{}", std::backtrace::Backtrace::force_capture()));
        match studio::rescue() {
            Some(Ok(())) => log("El dibujo abierto quedó guardado."),
            Some(Err(e)) => log(&format!("No se pudo guardar el dibujo abierto: {e}")),
            None => {}
        }
        before(info);
    }));
}
