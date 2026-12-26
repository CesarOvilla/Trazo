//! Usa el estado global del rescate: va en su propio programa de prueba.
use std::sync::Arc;
use trazo_app::model::studio::{Studio, save_open};
use trazo_core::Document;
use trazo_io::Gallery;

#[test]
fn al_apagarse_windows_se_guarda_lo_ultimo() {
    let dir = std::env::temp_dir().join(format!("trazo-sesion-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let g = Gallery::open(dir.join("galeria")).unwrap();
    let mut s = Studio::new(g, &dir.join("datos"), Arc::new(|| {}));
    s.create("Gato", Document::new(300, 200)).unwrap();
    s.editor.as_mut().unwrap().apply(|d| d.background = Some([4, 5, 6]));
    s.tick(std::time::Instant::now());
    let art = s.editor.as_ref().unwrap().art.clone();
    assert_ne!(s.gallery.load(&art).unwrap().background, Some([4, 5, 6]), "aún no toca autoguardar");
    save_open(&s.saver);
    assert_eq!(s.gallery.load(&art).unwrap().background, Some([4, 5, 6]));
    s.close_blocking();
    let _ = std::fs::remove_dir_all(&dir);
}
