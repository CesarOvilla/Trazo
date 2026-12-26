mod common;
use common::*;
use trazo_core::*;
use trazo_tools::*;

const ID: Affine = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
fn quad(r: IRect) -> [(f32, f32); 4] {
    let (a, b, c, d) = (r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32);
    [(a, b), (c, b), (c, d), (a, d)]
}
fn tinta(d: &Document) -> f64 {
    all(d).iter().map(|p| p[3] as f64).sum()
}

#[test]
fn identidad_devuelve_la_capa() {
    let sels = [None, Some(rect_mask(301, 203, IRect::new(-10, 30, 220, 300), true)), Some(rect_mask(301, 203, IRect::new(30, 30, 200, 150), false))];
    for sel in sels {
        for lock in [false, true] {
            let mut d = painted();
            d.selection = sel.clone();
            d.active_layer_mut().alpha_lock = lock;
            let antes = all(&d);
            let f = Floating::lift(&mut d).unwrap();
            assert!(all(&d) == antes, "levantar no cambia la capa");
            f.render(&mut d, &[0.8, 0.3, -0.3, 0.8, 40.0, -9.0], false);
            assert!(all(&d) != antes);
            for fast in [true, false] {
                f.render(&mut d, &ID, fast);
                assert!(all(&d) == antes);
                f.render_quad(&mut d, &quad(f.bounds), fast);
                assert!(all(&d) == antes);
            }
        }
    }
}

#[test]
fn mover_no_pierde_ni_duplica() {
    let mut d = doc();
    draw_shape(&mut d, Shape::Ellipse, (20.0, 20.0), (101.5, 90.0), &solid([200, 30, 90]));
    d.selection = Some(rect_mask(301, 203, IRect::new(40, 10, 90, 70), true));
    let antes = tinta(&d);
    let f = Floating::lift(&mut d).unwrap();
    for fast in [true, false] {
        f.render(&mut d, &[1.0, 0.0, 0.0, 1.0, 130.0, 60.0], fast);
        assert!((tinta(&d) - antes).abs() < 1.0, "se mueve fuera de la selección");
        assert_eq!(at(&d, 195, 100), [200, 30, 90, 255]);
        assert_eq!(at(&d, 65, 40), [0; 4]);
        check(&d);
    }
    // Fuera del lienzo por completo, y de vuelta.
    f.render(&mut d, &[1.0, 0.0, 0.0, 1.0, 5000.0, 0.0], false);
    f.render(&mut d, &ID, false);
    assert!((tinta(&d) - antes).abs() < 1.0);
}

#[test]
fn escalar_girar_sin_bordes_oscuros() {
    let mut d = doc();
    draw_shape(&mut d, Shape::Rect, (100.0, 60.0), (180.0, 140.0), &solid([255; 3]));
    let f = Floating::lift(&mut d).unwrap();
    assert_eq!(f.bounds, IRect::new(100, 60, 180, 140));
    let around = |a: f32, s: f32| {
        let (n, c) = (a.to_radians().sin() * s, a.to_radians().cos() * s);
        [c, n, -n, c, 140.0 - 140.0 * c + 100.0 * n, 100.0 - 140.0 * n - 100.0 * c]
    };
    for (a, s) in [(30.0, 1.0), (0.0, 0.31), (45.0, 0.5), (10.0, 1.4)] {
        f.render(&mut d, &around(a, s), false);
        check(&d);
        assert!(all(&d).iter().all(|p| p[0] == p[3]), "blanco sigue blanco con {a} {s}");
        let want = 6400.0 * (s * s) as f64 * 255.0;
        assert!((tinta(&d) - want).abs() < want * 0.02, "área {a} {s}: {} {want}", tinta(&d));
    }
    // Un tablero de 1 px reducido a la mitad queda gris parejo.
    let px: Vec<Px> = (0..100 * 100).map(|i| if (i % 100 + i / 100) % 2 == 0 { [0, 0, 0, 255] } else { [255; 4] }).collect();
    let mut d = doc();
    let f = Floating::from_image(&d, 100, 100, px);
    f.render(&mut d, &[0.25, 0.0, 0.0, 0.25, 0.0, 0.0], false);
    let c = at(&d, 37, 25);
    assert!((120..=135).contains(&c[0]) && c[3] == 255, "{c:?}");
    // Matriz sin inversa: solo queda la base.
    f.render(&mut d, &[0.0; 6], false);
    assert_eq!(tinta(&d), 0.0);
}

#[test]
fn perspectiva() {
    // Franjas verticales iguales: con perspectiva se juntan hacia el lado angosto.
    let px: Vec<Px> = (0..200 * 100).map(|i| if i % 200 < 100 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
    let mut d = doc();
    let f = Floating::from_image(&d, 200, 100, px);
    let q = [(50.0, 20.0), (250.0, 70.0), (250.0, 130.0), (50.0, 180.0)];
    for fast in [true, false] {
        f.render_quad(&mut d, &q, fast);
        check(&d);
        assert_eq!((at(&d, 60, 40), at(&d, 60, 20)), ([255, 0, 0, 255], [0; 4]));
        // El centro está en el cruce de diagonales, más allá de la mitad.
        let mid = (50..250).find(|&x| at(&d, x, 100)[2] > 128).unwrap();
        let want = 50.0 + 200.0 * 160.0 / 220.0;
        assert!((mid as f32 - want).abs() <= 1.0, "{mid} {want}");
    }
    // Cóncavo y cruzado: no truena ni desaparece ni se sale de la caja.
    for q in [
        [(50.0, 20.0), (120.0, 90.0), (250.0, 180.0), (60.0, 180.0)],
        [(50.0, 20.0), (250.0, 20.0), (130.0, 60.0), (50.0, 180.0)],
        [(50.0, 20.0), (250.0, 20.0), (50.0, 180.0), (250.0, 180.0)],
        [(50.0, 20.0); 4],
    ] {
        f.render_quad(&mut d, &q, false);
        check(&d);
        let t = tinta(&d) / 255.0;
        assert!(if q[0] == q[1] { t < 5.0 } else { t > 2000.0 && t < 33000.0 }, "{q:?} {t}");
    }
    f.render_quad(&mut d, &[(f32::NAN, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)], false);
}

#[test]
fn levantar_vacio_e_imagen_con_alfa_bloqueado() {
    let mut d = doc();
    assert!(Floating::lift(&mut d).is_none());
    draw_shape(&mut d, Shape::Rect, (100.0, 50.0), (200.0, 150.0), &solid([9, 9, 9]));
    d.selection = Some(rect_mask(301, 203, IRect::new(0, 0, 50, 50), false));
    assert!(Floating::lift(&mut d).is_none());
    d.active_layer_mut().alpha_lock = true;
    let f = Floating::from_image(&d, 400, 20, vec![[0, 255, 0, 255]; 8000]);
    f.render(&mut d, &ID, false);
    assert_eq!((at(&d, 150, 100), at(&d, 20, 100), at(&d, 150, 60)), ([0, 255, 0, 255], [0; 4], [9, 9, 9, 255]));
}
