//! El rescate usa estado global: va en su propio programa de prueba.
use std::sync::Arc;
use trazo_app::{app::import, crash, model::studio::Studio};
use trazo_core::Document;
use trazo_io::{ExportFormat, Gallery};

#[test]
fn un_panic_guarda_el_dibujo_abierto_y_deja_registro() {
    let dir = std::env::temp_dir().join(format!("trazo-rescate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let data = dir.join("datos");
    // SAFETY: es la única prueba del programa y aún no hay otros hilos que lean el entorno.
    unsafe { std::env::set_var("TRAZO_DATOS", &data) };
    let g = || Gallery::open(dir.join("galeria")).unwrap();
    let mut s = Studio::new(g(), &data, Arc::new(|| {}));
    s.create("Rescatado", Document::new(300, 200)).unwrap();
    let e = s.editor.as_mut().unwrap();
    e.apply(|d| d.active_layer_mut().raster.tile_mut(1, 0).pixels_mut().fill([200, 0, 0, 255]));
    s.tick(std::time::Instant::now());

    crash::install();
    assert!(std::panic::catch_unwind(|| panic!("fallo a propósito")).is_err());

    let art = g().list().unwrap().remove(0);
    let doc = g().load(&art).unwrap();
    assert_eq!(doc.layers[0].raster.get(140, 10), [200, 0, 0, 255], "lo último pintado quedó en disco");
    let log = std::fs::read_to_string(data.join("registro.txt")).unwrap();
    assert!(log.contains("fallo a propósito") && log.contains("quedó guardado"));

    // Lo exportado vuelve a entrar por «Importar».
    for (f, ext) in [(ExportFormat::PngTransparent, "png"), (ExportFormat::Psd, "psd")] {
        let p = dir.join(format!("copia.{ext}"));
        trazo_io::export(&doc, &p, f).unwrap();
        let d = import(&p).unwrap();
        assert_eq!((d.width(), d.height()), (300, 200));
        assert!(d.layers.iter().any(|l| l.raster.get(140, 10) == [200, 0, 0, 255]), "{ext}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
