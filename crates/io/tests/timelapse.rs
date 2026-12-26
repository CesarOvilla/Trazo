mod common;
use common::*;
use trazo_core::Document;
use trazo_io::*;

/// Un cuadrado que avanza `i` pasos.
fn step(w: i32, h: i32, i: i32) -> Document {
    let mut d = Document::new(w, h);
    for y in 0..h / 3 {
        for x in i * 7..i * 7 + 40 {
            d.active_layer_mut().raster.set(x % w, y + h / 3, [220, 30, 40, 255]);
        }
    }
    d
}

fn frames(path: &std::path::Path) -> (usize, u32, u32, f64) {
    let f = std::fs::File::open(path).unwrap();
    let size = f.metadata().unwrap().len();
    let r = mp4::Mp4Reader::read_header(std::io::BufReader::new(f), size).unwrap();
    let t = r.tracks().values().next().unwrap();
    (t.sample_count() as usize, t.width() as u32, t.height() as u32, t.duration().as_secs_f64())
}

#[test]
fn graba_continua_y_exporta() {
    let dir = Dir::new("video");
    let g = Gallery::open(dir.0.clone()).unwrap();
    let a = g.create("obra", &step(401, 303, 0)).unwrap();
    let t = Timelapse::open(&g, &a).unwrap();
    assert!(t.export_mp4(&dir.join("vacio.mp4"), 2).is_err());
    for i in 0..5 {
        t.capture(step(401, 303, i));
        t.flush();
        t.capture(step(401, 303, i)); // sin cambios
        t.flush();
    }
    assert_eq!(t.frame_count(), 5);
    drop(t);

    // Continúa al reabrir, también tras renombrar; el lienzo cambia de tamaño.
    let a = g.rename(&a, "otra").unwrap();
    let t = Timelapse::open(&g, &a).unwrap();
    assert_eq!(t.frame_count(), 5);
    t.capture(step(401, 303, 4));
    t.flush();
    assert_eq!(t.frame_count(), 5);
    t.capture(step(200, 320, 5));
    t.flush();
    assert_eq!((t.frame_count(), t.take_error()), (6, None));

    let p = dir.join("v.mp4");
    t.export_mp4(&p, 3).unwrap();
    let (n, w, h, secs) = frames(&p);
    assert_eq!((n, w, h), (3 * 30 + 30, 200, 320));
    assert!((secs - 4.0).abs() < 0.05, "{secs}");

    let copy = g.duplicate(&a).unwrap();
    assert_eq!(Timelapse::open(&g, &copy).unwrap().frame_count(), 6);
    g.trash(&a).unwrap();
    g.restore(&g.list_trash().unwrap()[0]).unwrap();
    assert_eq!(Timelapse::open(&g, &a).unwrap().frame_count(), 6);
}

#[test]
fn ralea_al_crecer() {
    let dir = Dir::new("ralea");
    let g = Gallery::open(dir.0.clone()).unwrap();
    let a = g.create("obra", &step(256, 96, 0)).unwrap();
    let t = Timelapse::open_with_limit(&g, &a, 8).unwrap();
    for i in 0..60 {
        t.capture(step(256, 96, i));
        t.flush();
        assert!(t.frame_count() <= 8);
    }
    assert!(t.frame_count() >= 4);
    // Más fotogramas que los de un segundo y menos: ambos repartos.
    let p = dir.join("v.mp4");
    t.export_mp4(&p, 1).unwrap();
    assert_eq!(frames(&p).0, 60);
}
