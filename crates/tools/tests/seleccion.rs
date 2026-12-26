mod common;
use common::*;
use trazo_core::*;
use trazo_tools::*;

fn area(m: &Mask) -> f64 {
    m.data.iter().map(|v| *v as f64 / 255.0).sum()
}

#[test]
fn lazo_antialias_y_no_cero() {
    let m = lasso_mask(301, 203, &[(10.5, 10.25), (60.5, 10.25), (60.5, 40.25), (10.5, 40.25)]);
    assert!((area(&m) - 1500.0).abs() < 1.0);
    assert_eq!((m.get(10, 20), m.get(30, 10), m.get(30, 40), m.get(30, 20)), (128, 191, 64, 255));
    // Una estrella de un trazo tiene el centro dentro.
    let p: Vec<_> = (0..5).map(|i| (i as f32 * 2.0 * std::f32::consts::TAU / 5.0).sin_cos()).map(|(s, c)| (150.0 + 80.0 * s, 100.0 - 80.0 * c)).collect();
    assert_eq!(lasso_mask(301, 203, &p).get(150, 100), 255);
    // Se sale del lienzo por todos lados.
    let m = lasso_mask(301, 203, &[(-50.0, -50.0), (900.0, -50.0), (900.0, 900.0), (-50.0, 900.0)]);
    assert!(m.data.iter().all(|v| *v == 255));
    assert!(lasso_mask(301, 203, &[]).is_empty());
    assert!(lasso_mask(301, 203, &[(1.0, 1.0), (50.0, f32::NAN)]).is_empty());
}

#[test]
fn rectangulo_y_elipse() {
    let r = IRect::new(-20, 30, 100, 90);
    assert_eq!(rect_mask(301, 203, r, false).bounds(), IRect::new(0, 30, 100, 90));
    let e = rect_mask(301, 203, IRect::new(50, 30, 250, 130), true);
    assert_eq!(e.bounds(), IRect::new(50, 30, 250, 130));
    assert!((area(&e) - std::f64::consts::PI * 100.0 * 50.0).abs() < 10.0);
    assert!(rect_mask(301, 203, IRect::new(400, 0, 500, 9), true).is_empty());
    assert!(rect_mask(301, 203, IRect::EMPTY, true).is_empty());
}

#[test]
fn combinar_e_invertir() {
    let a = rect_mask(301, 203, IRect::new(0, 0, 100, 100), false);
    let b = rect_mask(301, 203, IRect::new(50, 0, 150, 100), false);
    let n = |op| area(&combine(Some(&a), b.clone(), op));
    assert_eq!((n(MaskOp::Replace), n(MaskOp::Add), n(MaskOp::Subtract), n(MaskOp::Intersect)), (10000.0, 15000.0, 5000.0, 5000.0));
    assert_eq!(area(&combine(None, b.clone(), MaskOp::Add)), 10000.0);
    assert_eq!(area(&combine(None, b.clone(), MaskOp::Subtract)), 301.0 * 203.0 - 10000.0);
    assert_eq!(area(&invert_mask(&b)), 301.0 * 203.0 - 10000.0);
    let e = rect_mask(301, 203, IRect::new(9, 9, 90, 70), true);
    assert!(combine(Some(&e), e.clone(), MaskOp::Subtract).is_empty());
}

#[test]
fn crecer_es_euclideo() {
    let mut p = vec![0u8; 301 * 203];
    p[100 * 301 + 150] = 255;
    let m = grow_mask(&Mask::new(301, 203, p), 30.0);
    for y in 0..203 {
        for x in 0..301 {
            let d = ((x - 150) as f32).hypot((y - 100) as f32);
            let v = m.get(x, y);
            assert!(if d <= 30.0 { v == 255 } else if d >= 31.0 { v == 0 } else { (v as f32 / 255.0 - (31.0 - d)).abs() < 0.01 }, "{x},{y} {v}");
        }
    }
    let e = rect_mask(301, 203, IRect::new(50, 30, 250, 180), true);
    for px in [10.0, -10.0, 2.5, -2.5] {
        let g = grow_mask(&e, px);
        // Área de la curva paralela, por la fórmula de Steiner.
        let (a, b) = (100.0f64, 75.0f64);
        let k = ((a - b) / (a + b)).powi(2);
        let per = std::f64::consts::PI * (a + b) * (1.0 + 3.0 * k / (10.0 + (4.0 - 3.0 * k).sqrt()));
        let want = std::f64::consts::PI * (a * b + (px * px) as f64) + per * px as f64;
        assert!((area(&g) - want).abs() < want * 0.004, "{px}: {} vs {want}", area(&g));
    }
    let todo = rect_mask(301, 203, IRect::new(0, 0, 301, 203), false);
    assert_eq!(area(&grow_mask(&todo, -5.0)), area(&todo));
    let r = rect_mask(301, 203, IRect::new(0, 0, 100, 203), false);
    assert_eq!(grow_mask(&r, -5.0).bounds(), IRect::new(0, 0, 95, 203));
    assert!(grow_mask(&r, -200.0).is_empty());
}

#[test]
fn desde_capa_rellenar_y_borrar() {
    let mut d = painted();
    let m = mask_from_layer(&d);
    for (x, y) in [(0, 0), (300, 202), (80, 75), (128, 128)] {
        assert_eq!(m.get(x, y), at(&d, x, y)[3]);
    }
    let antes = d.clone();
    d.selection = Some(rect_mask(301, 203, IRect::new(100, 100, 140, 140), false));
    assert_eq!(fill_selection(&mut d, [1, 2, 3], 1.0), IRect::new(100, 100, 140, 140));
    assert_eq!(clear_selection(&mut d), IRect::new(100, 100, 140, 140));
    assert_eq!(at(&d, 120, 120), [0; 4]);
    assert_eq!(at(&d, 99, 120), at(&antes, 99, 120));
    d.selection = None;
    clear_selection(&mut d);
    assert!(d.active_layer().raster.tile(0, 0).is_none(), "borrar todo suelta los tiles");
}
