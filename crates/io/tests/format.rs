mod common;
use common::*;
use std::fs;
use std::io::{Read, Write};
use trazo_core::{Document, flatten};
use trazo_io::*;
use zip::write::SimpleFileOptions;

fn solid(n: u8) -> Document {
    let mut d = Document::new(64, 64);
    d.active_layer_mut().raster.set(1, 1, [n, n, n, 255]);
    d
}
fn value(d: &Document) -> u8 {
    d.active_layer().raster.get(1, 1)[0]
}

/// Reescribe `document.json` (o cualquier entrada) de un `.trazo`.
fn patch(path: &std::path::Path, entry: &str, f: impl Fn(Vec<u8>) -> Vec<u8>) {
    let mut zin = zip::ZipArchive::new(std::io::Cursor::new(read(path))).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zin.len() {
        let mut e = zin.by_index(i).unwrap();
        let name = e.name().unwrap().into_owned();
        let mut data = vec![];
        e.read_to_end(&mut data).unwrap();
        if name == entry {
            data = f(data);
        }
        out.start_file(name, SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        out.write_all(&data).unwrap();
    }
    fs::write(path, out.finish().unwrap().into_inner()).unwrap();
}
fn replace_text(path: &std::path::Path, from: &str, to: &str) {
    patch(path, "document.json", |d| {
        let s = String::from_utf8(d).unwrap();
        assert!(s.contains(from), "{s}");
        s.replace(from, to).into_bytes()
    });
}

#[test]
fn ida_y_vuelta_exacta() {
    let dir = Dir::new("ida");
    let p = dir.join("a.trazo");
    let mut d = sample_doc();
    // Color mayor que alfa: raro, pero debe volver igual.
    d.layers[0].raster.set(0, 0, [200, 0, 0, 1]);
    save_document(&d, &p).unwrap();
    assert_same(&d, &load_document(&p).unwrap());
    d.background = None;
    save_document(&d, &p).unwrap();
    assert_same(&d, &load_document(&p).unwrap());
}

#[test]
fn respaldo_cuando_el_principal_se_dania() {
    let dir = Dir::new("bak");
    let p = dir.join("a.trazo");
    save_document(&solid(10), &p).unwrap();
    save_document(&solid(20), &p).unwrap();
    assert_eq!(value(&load_document(&p).unwrap()), 20);
    let good = read(&p);

    // Truncado.
    fs::write(&p, &good[..good.len() / 2]).unwrap();
    assert_eq!(value(&load_document(&p).unwrap()), 10);
    // Borrado.
    fs::remove_file(&p).unwrap();
    assert_eq!(value(&load_document(&p).unwrap()), 10);
    // Un byte cambiado en los píxeles: lo caza el CRC.
    let mut bad = good.clone();
    let at = bad.windows(13).position(|w| w == b"layers/0.tile").unwrap() + 30;
    bad[at] ^= 0x55;
    fs::write(&p, &bad).unwrap();
    assert_eq!(value(&load_document(&p).unwrap()), 10);

    // Guardar encima de un principal dañado no pisa el respaldo bueno ni tira el dañado.
    save_document(&solid(30), &p).unwrap();
    assert_eq!(value(&load_document(&p).unwrap()), 30);
    assert_eq!(value(&load_document(&dir.join("a.trazo.bak")).unwrap()), 10);
    let aside = fs::read_dir(&dir.0).unwrap().flatten().find(|e| e.file_name().to_string_lossy().ends_with(".danado"));
    assert_eq!(read(&aside.unwrap().path()), bad);
    // No quedan temporales.
    assert!(!fs::read_dir(&dir.0).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp")));
}

#[test]
fn basura_y_recortes_sin_panico() {
    let dir = Dir::new("basura");
    let p = dir.join("a.trazo");
    save_document(&sample_doc(), &p).unwrap();
    let good = read(&p);
    let q = dir.join("b.trazo");
    for n in (0..good.len()).step_by(good.len() / 97 + 1) {
        fs::write(&q, &good[..n]).unwrap();
        assert!(load_document(&q).is_err());
        let mut flip = good.clone();
        flip[n] ^= 0xff;
        fs::write(&q, &flip).unwrap();
        let _ = load_document(&q);
    }
}

#[test]
fn valores_hostiles_se_rechazan() {
    let dir = Dir::new("hostil");
    let p = dir.join("a.trazo");
    let fresh = || {
        let _ = fs::remove_file(&p);
        let _ = fs::remove_file(dir.join("a.trazo.bak"));
        save_document(&solid(1), &p).unwrap();
    };
    fresh();
    replace_text(&p, "\"width\":64", "\"width\":2000000000");
    assert!(load_document(&p).is_err());
    fresh();
    patch(&p, "layers/0.tiles", |mut d| {
        d[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
        d
    });
    assert!(load_document(&p).is_err());
    fresh();
    patch(&p, "layers/0.tiles", |mut d| {
        d[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        d
    });
    assert!(load_document(&p).is_err());
    fresh();
    patch(&p, "layers/0.tiles", |d| [d.clone(), d].concat()); // tile repetido
    assert!(load_document(&p).is_err());
}

#[test]
fn version_futura_ni_se_abre_ni_se_pisa() {
    let dir = Dir::new("futuro");
    let p = dir.join("a.trazo");
    save_document(&solid(1), &p).unwrap();
    save_document(&solid(2), &p).unwrap(); // deja respaldo de la versión 1
    replace_text(&p, "\"version\":1", "\"version\":99");
    let before = read(&p);
    assert!(load_document(&p).err().unwrap().contains("versión más nueva"));
    assert!(save_document(&solid(3), &p).unwrap_err().contains("versión más nueva"));
    assert_eq!(read(&p), before);
}

#[test]
fn presupuesto_de_memoria_al_guardar_y_cargar() {
    let dir = Dir::new("presupuesto");
    let p = dir.join("a.trazo");
    // 4096 tiles por capa, todos el mismo en memoria: 9 capas pasan de 2 GiB.
    let mut full = trazo_core::Tile::empty();
    full.pixels_mut().fill([9, 9, 9, 255]);
    let full = std::sync::Arc::new(full);
    let mut d = Document::new(8192, 8192);
    for ty in 0..64 {
        for tx in 0..64 {
            d.active_layer_mut().raster.set_tile(tx, ty, Some(full.clone()));
        }
    }
    save_document(&d, &p).unwrap();
    let before = read(&p);
    for _ in 0..8 {
        assert!(d.duplicate_layer());
    }
    assert!(save_document(&d, &p).err().unwrap().contains("demasiada memoria"));
    assert_eq!(read(&p), before);
    assert!(!dir.join("a.trazo.bak").exists());

    // El mismo exceso, fabricado a mano.
    let mut zin = zip::ZipArchive::new(std::io::Cursor::new(before)).unwrap();
    let mut entry = |name: &str| {
        let mut v = vec![];
        zin.by_name(name).unwrap().read_to_end(&mut v).unwrap();
        v
    };
    let (json, tiles) = (String::from_utf8(entry("document.json")).unwrap(), entry("layers/0.tiles"));
    let start = json.find("\"layers\":[").unwrap() + 10;
    let end = json.rfind(']').unwrap();
    let layers = [&json[start..end]; 9].join(",");
    let json = format!("{}{layers}{}", &json[..start], &json[end..]);
    let mut out = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    out.start_file("document.json", opts).unwrap();
    out.write_all(json.as_bytes()).unwrap();
    for i in 0..9 {
        out.start_file(format!("layers/{i}.tiles"), opts).unwrap();
        out.write_all(&tiles).unwrap();
    }
    out.finish().unwrap();
    assert!(load_document(&p).err().unwrap().contains("demasiada memoria"));
}

#[test]
fn la_imagen_para_calcar_se_guarda_pero_no_se_exporta() {
    let dir = Dir::new("calcar");
    let mut d = sample_doc();
    let limpio = flatten(&d);
    d.active = d.layers.len() - 1;
    d.add_layer();
    let l = d.active_layer_mut();
    (l.trace, l.locked, l.opacity) = (true, true, 0.3);
    l.raster.set(200, 20, [250, 0, 0, 255]);
    let p = dir.join("a.trazo");
    save_document(&d, &p).unwrap();
    assert_same(&d, &load_document(&p).unwrap());
    let png = dir.join("a.png");
    export(&d, &png, ExportFormat::Png).unwrap();
    assert_eq!(import_image(&png).unwrap().2, limpio);
    // En el PSD va como capa apagada.
    let psd = dir.join("a.psd");
    export(&d, &psd, ExportFormat::Psd).unwrap();
    let r = import_psd(&psd).unwrap();
    assert!(!r.layers.last().unwrap().visible);
    assert_eq!(flatten(&r), limpio);
    // Los dibujos de antes no traen el dato.
    replace_text(&p, ",\"trace\":true", "");
    replace_text(&p, ",\"trace\":false", "");
    assert!(load_document(&p).unwrap().layers.iter().all(|l| !l.trace));
}
