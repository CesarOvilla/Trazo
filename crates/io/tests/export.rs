mod common;
use common::*;
use std::fs;
use trazo_core::*;
use trazo_io::*;

#[test]
fn png_y_jpeg() {
    let dir = Dir::new("png");
    let d = sample_doc();
    let p = dir.join("a.png");
    export(&d, &p, ExportFormat::Png).unwrap();
    let (w, h, px) = import_image(&p).unwrap();
    assert_eq!((w, h), (300, 200));
    assert_eq!(px, flatten(&d));
    export(&d, &p, ExportFormat::PngTransparent).unwrap();
    let t = import_image(&p).unwrap().2;
    assert_eq!(t[199 * 300 + 298], [0; 4]);
    let j = dir.join("a.jpg");
    let mut blank = Document::new(20, 10);
    blank.background = None;
    export(&blank, &j, ExportFormat::Jpeg).unwrap();
    assert!(import_image(&j).unwrap().2.iter().all(|&p| p == [255; 4]));
    fs::write(&j, b"nada").unwrap();
    assert!(import_image(&j).is_err());
}

#[test]
fn imagen_con_orientacion_exif() {
    let dir = Dir::new("exif");
    let mut jpg = vec![];
    image::codecs::jpeg::JpegEncoder::new(&mut jpg)
        .encode(&[128; 16 * 8 * 3], 16, 8, image::ExtendedColorType::Rgb8)
        .unwrap();
    // APP1 con un TIFF mínimo: orientación 6 (girar 90°).
    let exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    let mut out = jpg[..2].to_vec();
    out.extend_from_slice(&[0xff, 0xe1]);
    out.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(exif);
    out.extend_from_slice(&jpg[2..]);
    let p = dir.join("foto.jpg");
    fs::write(&p, out).unwrap();
    let (w, h, _) = import_image(&p).unwrap();
    assert_eq!((w, h), (8, 16));
}

#[test]
fn psd_ida_y_vuelta() {
    let dir = Dir::new("psd");
    let p = dir.join("a.psd");
    let mut d = sample_doc();
    for bg in [Some([10, 200, 30]), None] {
        d.background = bg;
        export(&d, &p, ExportFormat::Psd).unwrap();
        let r = import_psd(&p).unwrap();
        assert_eq!((r.width(), r.height(), r.dpi, r.background), (300, 200, 144, bg));
        assert_eq!(r.layers.len(), d.layers.len());
        for (x, y) in d.layers.iter().zip(&r.layers) {
            assert_eq!(x.name, y.name);
            assert_eq!((x.visible, x.blend, x.clip, x.alpha_lock, x.locked), (y.visible, y.blend, y.clip, y.alpha_lock, y.locked));
            assert!((x.opacity - y.opacity).abs() < 0.003);
            assert!(x.raster.read_region(x.raster.bounds()) == y.raster.read_region(y.raster.bounds()), "{}", x.name);
        }
        assert_eq!(flatten(&d), flatten(&r));
    }
}

#[test]
fn psd_con_todas_las_mezclas() {
    let dir = Dir::new("mezclas");
    let p = dir.join("a.psd");
    let mut d = Document::new(8, 8);
    for (i, m) in Blend::ALL.into_iter().enumerate() {
        if i > 0 {
            d.add_layer();
        }
        d.active_layer_mut().blend = m;
    }
    export(&d, &p, ExportFormat::Psd).unwrap();
    let r = import_psd(&p).unwrap();
    assert!(r.layers.iter().map(|l| l.blend).eq(Blend::ALL));
}

#[test]
fn psd_roto_sin_panico() {
    let dir = Dir::new("psdroto");
    let p = dir.join("a.psd");
    export(&sample_doc(), &p, ExportFormat::Psd).unwrap();
    let good = read(&p);
    let q = dir.join("b.psd");
    for n in (0..2000).chain((2000..good.len()).step_by(211)).filter(|&n| n < good.len()) {
        fs::write(&q, &good[..n]).unwrap();
        let _ = import_psd(&q);
        let mut flip = good.clone();
        flip[n] ^= 0xff;
        fs::write(&q, &flip).unwrap();
        let _ = import_psd(&q);
    }
}
