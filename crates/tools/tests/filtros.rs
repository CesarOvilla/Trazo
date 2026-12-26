mod common;
use common::*;
use trazo_core::*;
use trazo_tools::*;

#[test]
fn todos_respetan_seleccion_alfa_y_bloqueo() {
    let fs = Filter::defaults();
    assert_eq!(fs.len(), 17);
    for f in &fs {
        assert!(!f.label().is_empty());
        let base = painted();
        let mut d = base.clone();
        let z = apply_filter(&mut d, f);
        check(&d);
        let (a, b) = (all(&base), all(&d));
        assert!(!z.is_empty() && a != b, "{f:?} no hizo nada");
        for (i, (p, q)) in a.iter().zip(&b).enumerate() {
            assert!(p == q || z.contains(i as i32 % 301, i as i32 / 301), "{f:?}: zona incompleta");
        }

        // La cobertura parcial es la mezcla del antes y el después completos.
        let mut s = base.clone();
        let m: Vec<u8> = (0..301 * 203).map(|i| if i % 301 < 100 { 0 } else if i % 301 < 200 { 100 } else { 255 }).collect();
        s.selection = Some(Mask::new(301, 203, m.clone()));
        apply_filter(&mut s, f);
        check(&s);
        for (i, p) in all(&s).iter().enumerate() {
            for c in 0..4 {
                let k = m[i] as f32 / 255.0;
                let want = a[i][c] as f32 * (1.0 - k) + b[i][c] as f32 * k;
                assert!((p[c] as f32 - want).abs() <= 1.6, "{f:?} en {i}: {p:?} {:?} {:?}", a[i], b[i]);
            }
        }

        let mut l = base.clone();
        l.active_layer_mut().alpha_lock = true;
        apply_filter(&mut l, f);
        assert!(all(&l).iter().zip(&a).all(|(p, q)| p[3] == q[3]), "{f:?} cambió el alfa");
        check(&l);

        // Vacía y con valores absurdos no truena.
        assert_eq!(apply_filter(&mut doc(), f), IRect::EMPTY);
    }
    let n = f32::NAN;
    for f in [
        Filter::GaussianBlur { radius: 1e9 }, Filter::GaussianBlur { radius: n }, Filter::MotionBlur { angle: n, distance: 1e9 },
        Filter::Pixelate { size: 0 }, Filter::Pixelate { size: u32::MAX }, Filter::Posterize { levels: 0 },
        Filter::Levels { black: 1.0, white: 0.0, gamma: 0.0 }, Filter::Outline { color: [0; 3], width: 1e9 },
        Filter::DropShadow { dx: 1e9, dy: n, blur: 0.0, opacity: 9.0 }, Filter::Halftone { size: 0.0, angle: n },
        Filter::BrightnessContrast { brightness: 9.0, contrast: 9.0 },
    ] {
        let mut d = painted();
        apply_filter(&mut d, &f);
        check(&d);
    }
}

fn un_color(c: [u8; 3], a: f32, f: Filter) -> Px {
    let mut d = doc();
    draw_shape(&mut d, Shape::Rect, (0.0, 0.0), (301.0, 203.0), &ShapeStyle { opacity: a, ..solid(c) });
    apply_filter(&mut d, &f);
    at(&d, 150, 100)
}

#[test]
fn colores() {
    let red = [255, 0, 0];
    assert_eq!(un_color(red, 1.0, Filter::Invert), [0, 255, 255, 255]);
    assert_eq!(un_color(red, 0.5, Filter::Invert), [0, 128, 128, 128]);
    assert_eq!(un_color(red, 1.0, Filter::HueSatLight { hue: 120.0, saturation: 0.0, lightness: 0.0 }), [0, 255, 0, 255]);
    assert_eq!(un_color(red, 1.0, Filter::HueSatLight { hue: -120.0, saturation: 0.0, lightness: 0.0 }), [0, 0, 255, 255]);
    assert_eq!(un_color(red, 1.0, Filter::HueSatLight { hue: 0.0, saturation: -1.0, lightness: 0.0 }), [128, 128, 128, 255]);
    assert_eq!(un_color([90; 3], 1.0, Filter::HueSatLight { hue: 50.0, saturation: 1.0, lightness: 0.0 }), [90, 90, 90, 255]);
    assert_eq!(un_color(red, 1.0, Filter::HueSatLight { hue: 0.0, saturation: 0.0, lightness: 1.0 }), [255; 4]);
    assert_eq!(un_color(red, 1.0, Filter::Grayscale), [76, 76, 76, 255]);
    assert_eq!(un_color([40, 128, 220], 1.0, Filter::Levels { black: 0.2, white: 0.8, gamma: 1.0 }), [0, 128, 255, 255]);
    assert_eq!(un_color([60, 130, 250], 1.0, Filter::Posterize { levels: 2 }), [0, 255, 255, 255]);
    let neutros = [
        Filter::BrightnessContrast { brightness: 0.0, contrast: 0.0 },
        Filter::HueSatLight { hue: 0.0, saturation: 0.0, lightness: 0.0 },
        Filter::Levels { black: 0.0, white: 1.0, gamma: 1.0 },
        Filter::ColorBalance { r: 0.0, g: 0.0, b: 0.0 },
        Filter::Sharpen { amount: 0.0 }, Filter::Noise { amount: 0.0 }, Filter::GaussianBlur { radius: 0.0 },
        Filter::MotionBlur { angle: 0.0, distance: 0.0 }, Filter::Glow { radius: 9.0, amount: 0.0 },
    ];
    for f in neutros {
        let mut d = painted();
        let a = all(&d);
        assert_eq!(apply_filter(&mut d, &f), IRect::EMPTY, "{f:?}");
        assert!(a == all(&d));
    }
}

#[test]
fn linea_desde_escaneo() {
    let f = || Filter::LineArt { black: 0.2, white: 0.8 };
    assert_eq!(un_color([255; 3], 1.0, f()), [0; 4]);
    assert_eq!(un_color([20; 3], 1.0, f()), [0, 0, 0, 255]);
    assert!((126..=129).contains(&un_color([128; 3], 1.0, f())[3]));
}

#[test]
fn desenfoque() {
    // El borde del lienzo no se aclara y el color no se oscurece junto a lo vacío.
    assert_eq!(un_color([10, 200, 30], 1.0, Filter::GaussianBlur { radius: 50.0 }), [10, 200, 30, 255]);
    let mut d = doc();
    draw_shape(&mut d, Shape::Rect, (0.0, 0.0), (150.0, 203.0), &solid([240, 120, 0]));
    apply_filter(&mut d, &Filter::GaussianBlur { radius: 20.0 });
    assert_eq!((at(&d, 0, 0), at(&d, 0, 202)), ([240, 120, 0, 255], [240, 120, 0, 255]));
    let (l, r) = (at(&d, 149, 100)[3] as i32, at(&d, 150, 100)[3] as i32);
    assert!((l + r - 255).abs() <= 2);
    // A una desviación típica (radio/2) queda el 16 %.
    assert!((at(&d, 159, 100)[3] as f32 / 255.0 - 0.171).abs() < 0.02);
    for x in 120..185 {
        let p = at(&d, x, 100);
        if p[3] > 60 {
            assert!((unpremul(p)[0] as i32 - 240).abs() <= 3);
        }
    }
    let mut d = doc();
    draw_shape(&mut d, Shape::Rect, (150.0, 100.0), (151.0, 101.0), &solid([0; 3]));
    apply_filter(&mut d, &Filter::MotionBlur { angle: 0.0, distance: 20.0 });
    let z = mask_from_layer(&d).bounds();
    assert!(z.height() == 1 && (19..=23).contains(&z.width()), "{z:?}");
}

#[test]
fn contorno_sombra_pixelar_trama() {
    let base = || {
        let mut d = doc();
        draw_shape(&mut d, Shape::Rect, (100.0, 60.0), (180.0, 140.0), &solid([255, 0, 0]));
        d
    };
    let mut d = base();
    apply_filter(&mut d, &Filter::Outline { color: [0, 0, 255], width: 5.0 });
    assert_eq!((at(&d, 95, 100), at(&d, 94, 100), at(&d, 100, 100)), ([0, 0, 255, 255], [0; 4], [255, 0, 0, 255]));
    assert_eq!(at(&d, 95, 55), [0; 4], "esquina redonda");
    let mut d = base();
    apply_filter(&mut d, &Filter::DropShadow { dx: 10.0, dy: 7.0, blur: 0.0, opacity: 0.5 });
    assert_eq!((at(&d, 189, 146), at(&d, 190, 146), at(&d, 105, 142), at(&d, 150, 100)), ([0, 0, 0, 128], [0; 4], [0; 4], [255, 0, 0, 255]));
    let mut d = painted();
    apply_filter(&mut d, &Filter::Pixelate { size: 16 });
    let una = all(&d);
    assert_eq!(at(&d, 32, 32), at(&d, 47, 47));
    apply_filter(&mut d, &Filter::Pixelate { size: 16 });
    assert!(una == all(&d));
    // La trama conserva el tono medio.
    for g in [30u8, 90, 128, 200, 240] {
        let mut d = doc();
        fill_selection(&mut d, [g; 3], 1.0);
        apply_filter(&mut d, &Filter::Halftone { size: 10.0, angle: 45.0 });
        let v = all(&d);
        let t = v.iter().map(|p| p[3] as f32).sum::<f32>() / v.len() as f32;
        assert!((t - (255 - g) as f32).abs() < 6.0, "{g}: {t}");
    }
}
