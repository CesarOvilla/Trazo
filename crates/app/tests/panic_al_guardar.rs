//! Un panic dentro del guardado no debe colgar la app. Va aparte: instala el gancho global.
use std::sync::{Arc, mpsc};
use std::time::Duration;
use trazo_app::{crash, model::studio::Studio};
use trazo_core::Document;
use trazo_io::Gallery;

#[test]
fn un_panic_dentro_del_guardado_no_cuelga() {
    let dir = std::env::temp_dir().join(format!("trazo-cuelgue-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // SAFETY: es la única prueba del programa y aún no hay otros hilos que lean el entorno.
    unsafe { std::env::set_var("TRAZO_DATOS", dir.join("datos")) };
    let g = Gallery::open(dir.join("galeria")).unwrap();
    let mut s = Studio::new(g, &dir.join("datos"), Arc::new(|| {}));
    s.create("Gato", Document::new(300, 200)).unwrap();
    crash::install();

    // Un documento sin capas hace fallar la composición con el candado del disco tomado.
    let mut broken = Document::new(300, 200);
    broken.layers.clear();
    let art = s.editor.as_ref().unwrap().art.clone();
    s.saver.request(&art, broken);
    let (tx, rx) = mpsc::channel();
    let saver = s.saver.clone();
    std::thread::spawn(move || {
        saver.flush();
        let _ = tx.send(saver.take_error());
    });
    let r = rx.recv_timeout(Duration::from_secs(60)).expect("el guardado se quedó colgado");
    assert!(r.is_some());
    assert_eq!(s.gallery.list().unwrap().len(), 1);
    std::mem::forget(s);
    let _ = std::fs::remove_dir_all(&dir);
}
