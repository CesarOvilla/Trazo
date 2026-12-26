mod common;
use common::*;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};
use trazo_core::Document;
use trazo_io::*;

fn solid(n: u8) -> Document {
    let mut d = Document::new(64, 48);
    d.active_layer_mut().raster.set(1, 1, [n, n, n, 255]);
    d
}
fn value(d: &Document) -> u8 {
    d.active_layer().raster.get(1, 1)[0]
}

#[test]
fn titulos_raros() {
    let dir = Dir::new("titulos");
    let g = Gallery::open(dir.0.clone()).unwrap();
    let long = "a".repeat(400);
    let emojis = "🌸".repeat(100);
    let titles = [
        "CON", "con.txt", "LPT1", "a/b\\c:d*e?f\"g<h>i|j", "final con espacios   ", "punto...", "..", "",
        "Gato 🐈‍⬛", "Gato 🐈‍⬛", "gato 🐈‍⬛", &long, &emojis, "~$x", "tab\there",
    ];
    for (i, t) in titles.iter().enumerate() {
        let a = g.create(t, &solid(i as u8)).unwrap();
        let expected: String = if t.is_empty() { "Sin título".into() } else { t.chars().take(300).collect() };
        assert_eq!(a.title, expected);
        let name = a.path.file_name().unwrap().to_str().unwrap();
        let stem = name.strip_suffix(".trazo").unwrap();
        assert!(!stem.contains(|c: char| c.is_control() || "<>:\"/\\|?*".contains(c)), "{name}");
        assert!(!stem.ends_with(['.', ' ']) && !stem.starts_with(['.', ' ', '~']), "{name}");
        let base = stem.split('.').next().unwrap().trim().to_uppercase();
        assert!(!["CON", "LPT1"].contains(&base.as_str()), "{name}");
        assert!(name.len() <= 170, "{name}");
        assert_eq!(a.path.parent(), Some(dir.0.as_path()));
    }
    let list = g.list().unwrap();
    assert_eq!(list.len(), titles.len());
    let mut names: Vec<_> = list.iter().map(|a| a.path.file_name().unwrap().to_string_lossy().to_lowercase()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), titles.len(), "nombres distintos incluso sin mayúsculas");
}

#[test]
fn lista_omite_danados_y_recupera_respaldos() {
    let dir = Dir::new("lista");
    let g = Gallery::open(dir.0.clone()).unwrap();
    let a = g.create("uno", &solid(1)).unwrap();
    g.save(&a, &solid(2)).unwrap();
    fs::write(dir.join("roto.trazo"), b"no soy un zip").unwrap();
    fs::write(dir.join("otro.txt"), b"x").unwrap();
    assert_eq!(g.list().unwrap().len(), 1);
    fs::remove_file(&a.path).unwrap();
    let l = g.list().unwrap();
    assert_eq!((l.len(), l[0].id.as_str()), (1, a.id.as_str()));
    assert_eq!(value(&g.load(&l[0]).unwrap()), 1);
    let (w, h, px) = g.thumbnail(&l[0]).unwrap();
    assert_eq!((w, h, px.len()), (64, 48, 64 * 48 * 4));
}

#[test]
fn renombrar_y_guardar_con_obra_antigua() {
    let dir = Dir::new("renombrar");
    let g = Gallery::open(dir.0.clone()).unwrap();
    let old = g.create("viejo", &solid(1)).unwrap();
    let new = g.rename(&old, "Nuevo ✨").unwrap();
    assert_eq!((new.id.as_str(), new.title.as_str()), (old.id.as_str(), "Nuevo ✨"));
    assert!(!old.path.exists() && new.path.exists());
    // Otra obra ocupa el nombre viejo: el guardado atrasado no debe tocarla.
    let other = g.create("viejo", &solid(9)).unwrap();
    assert_eq!(other.path, old.path);
    g.save(&old, &solid(2)).unwrap();
    assert_eq!(value(&g.load(&other).unwrap()), 9);
    assert_eq!(value(&g.load(&old).unwrap()), 2);
    let l = g.list().unwrap();
    assert_eq!(l.len(), 2);
    assert_eq!(l.iter().find(|a| a.id == old.id).unwrap().title, "Nuevo ✨");
    // Solo cambiar mayúsculas.
    let up = g.rename(&new, "NUEVO ✨").unwrap();
    assert_eq!(up.path.file_name().unwrap().to_str().unwrap(), "NUEVO ✨.trazo");
    assert_eq!(value(&g.load(&up).unwrap()), 2);
}

#[test]
fn duplicar_tirar_y_restaurar() {
    let dir = Dir::new("papelera");
    let g = Gallery::open(dir.0.clone()).unwrap();
    let a = g.create("obra", &solid(1)).unwrap();
    g.save(&a, &solid(2)).unwrap();
    let copy = g.duplicate(&a).unwrap();
    assert_ne!(copy.id, a.id);
    assert_eq!(copy.title, "obra (copia)");

    g.trash(&a).unwrap();
    assert_eq!(g.list().unwrap().len(), 1);
    let t = g.list_trash().unwrap();
    assert_eq!((t.len(), t[0].id.as_str()), (1, a.id.as_str()));
    // Guardado atrasado: va a la copia de la papelera, no resucita la obra.
    g.save(&a, &solid(3)).unwrap();
    assert_eq!(g.list().unwrap().len(), 1);

    let newer = g.create("obra", &solid(7)).unwrap();
    g.restore(&t[0]).unwrap();
    assert!(g.list_trash().unwrap().is_empty());
    let l = g.list().unwrap();
    assert_eq!(l.len(), 3);
    assert_eq!(value(&g.load(&newer).unwrap()), 7, "restaurar no pisa");
    let back = l.iter().find(|x| x.id == a.id).unwrap();
    assert_eq!(value(&g.load(back).unwrap()), 3);
    assert_ne!(back.path, newer.path);
}

#[test]
fn papelera_caduca_a_los_30_dias() {
    let dir = Dir::new("caduca");
    let g = Gallery::open(dir.0.clone()).unwrap();
    let mut moves = vec![];
    for (name, days) in [("vieja", 31), ("reciente", 29)] {
        let a = g.create(name, &solid(1)).unwrap();
        Timelapse::open(&g, &a).unwrap().capture(solid(1));
        g.trash(&a).unwrap();
        let t = g.list_trash().unwrap().into_iter().find(|x| x.id == a.id).unwrap();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let aged = t.path.with_file_name(format!("{}_{name}.trazo", now - days * 86_400));
        moves.push((t.path, aged));
    }
    for (from, to) in moves {
        fs::rename(from, to).unwrap();
    }
    assert_eq!(fs::read_dir(dir.join(".timelapse")).unwrap().count(), 2);
    let g = Gallery::open(dir.0.clone()).unwrap();
    let t = g.list_trash().unwrap();
    assert_eq!((t.len(), t[0].title.as_str()), (1, "reciente"));
    assert_eq!(fs::read_dir(dir.join(".timelapse")).unwrap().count(), 1);
}

#[test]
fn autoguardado_de_dos_obras() {
    let dir = Dir::new("auto");
    let g = Gallery::open(dir.0.clone()).unwrap();
    let a = g.create("a", &solid(0)).unwrap();
    let b = g.create("b", &solid(0)).unwrap();
    let saver = AutoSaver::new(dir.0.clone());
    for i in 1..=40 {
        saver.request(&a, solid(i));
        saver.request(&b, solid(i + 100));
    }
    saver.flush();
    assert!(!saver.is_busy());
    assert_eq!(saver.take_error(), None);
    assert_eq!((value(&g.load(&a).unwrap()), value(&g.load(&b).unwrap())), (40, 140));

    // Drop espera.
    saver.request(&a, solid(50));
    saver.request(&b, solid(51));
    drop(saver);
    assert_eq!((value(&g.load(&a).unwrap()), value(&g.load(&b).unwrap())), (50, 51));
}

#[test]
fn autoguardado_concurrente_con_renombrado() {
    let dir = Dir::new("carrera");
    let g = Gallery::open(dir.0.clone()).unwrap();
    let a = g.create("inicio", &solid(0)).unwrap();
    let saver = AutoSaver::new(dir.0.clone());
    let mut current = a.clone();
    for i in 1..=30 {
        saver.request(&a, solid(i)); // siempre con la obra tal como se abrió
        current = g.rename(&current, &format!("titulo {i}")).unwrap();
    }
    saver.flush();
    assert_eq!(saver.take_error(), None);
    let l = g.list().unwrap();
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].title, "titulo 30");
    assert_eq!(value(&g.load(&l[0]).unwrap()), 30);
}

#[test]
fn autoguardado_informa_errores_y_reintenta() {
    let dir = Dir::new("error");
    let file = dir.join("ocupado");
    fs::write(&file, b"un archivo donde va la carpeta").unwrap();
    let a = Artwork {
        id: "x1".into(),
        title: "t".into(),
        path: file.join("t.trazo"),
        width: 64,
        height: 48,
        modified: 0,
    };
    let saver = AutoSaver::new(file.clone());
    saver.request(&a, solid(5));
    saver.flush();
    assert!(saver.take_error().unwrap().contains("«t»"));
    fs::remove_file(&file).unwrap();
    saver.flush();
    assert_eq!(saver.take_error(), None);
    assert_eq!(value(&load_document(&a.path).unwrap()), 5);
}

#[cfg(unix)]
#[test]
fn un_archivo_ocupado_no_se_cambia_por_su_respaldo_viejo() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new("ocupado");
    let g = Gallery::open(dir.0.clone()).unwrap();
    let a = g.create("obra", &solid(1)).unwrap();
    g.save(&a, &solid(2)).unwrap();
    // Como cuando OneDrive o el antivirus lo tienen tomado: no se puede leer, pero está sano.
    let mode = |m| fs::set_permissions(&a.path, fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    let (opened, saved, copied) = (g.load(&a), g.save(&a, &solid(3)), g.duplicate(&a));
    mode(0o644);
    assert!(opened.is_err(), "abrió el respaldo viejo sin avisar");
    assert!(saved.is_err() && copied.is_err());
    assert_eq!(value(&g.load(&a).unwrap()), 2);
    assert!(!fs::read_dir(&dir.0).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".danado")));
}
