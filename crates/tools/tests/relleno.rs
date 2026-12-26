mod common;
use common::*;
use trazo_core::*;
use trazo_tools::*;

const RED: [u8; 3] = [255, 0, 0];

#[test]
fn llena_hasta_la_linea_sin_halo_ni_adelgazarla() {
    let mut d = doc();
    draw_shape(&mut d, Shape::Ellipse, (50.0, 40.0), (200.0, 160.0), &BLACK);
    let antes = d.clone();
    let z = bucket_fill(&mut d, 120, 100, RED, 1.0, &FillOptions::default());
    check(&d);
    assert_eq!(at(&d, 120, 100), [255, 0, 0, 255]);
    assert_eq!(at(&d, 5, 5), [0; 4]);
    assert!(z.x0 >= 48 && z.x1 <= 203 && z.y0 >= 38 && z.y1 <= 163);
    let (a, b) = (flatten(&antes), flatten(&d));
    for y in 0..203 {
        for x in 0..301 {
            let i = (y * 301 + x) as usize;
            let r = (((x as f32 + 0.5 - 125.0) / 75.0).powi(2) + ((y as f32 + 0.5 - 100.0) / 60.0).powi(2)).sqrt();
            if r < 1.0 {
                // Dentro ya solo hay mezcla de rojo y negro: nada de blanco.
                assert!(b[i][1] <= 12, "halo en {x},{y}: {:?}", b[i]);
            }
            if a[i][0] < 5 {
                assert!(b[i][0] < 12, "línea comida en {x},{y}: {:?}", b[i]);
            }
        }
    }
    // Volver a llenar con otro color tampoco deja restos del anterior.
    bucket_fill(&mut d, 120, 100, [0, 0, 255], 1.0, &FillOptions::default());
    assert!(flatten(&d).iter().all(|p| p[0] < 40 || p[1] > 0 || p[2] > 200), "queda rojo");
}

#[test]
fn en_capa_aparte_se_mete_bajo_la_linea() {
    let mut d = doc();
    d.add_layer();
    draw_shape(&mut d, Shape::Rect, (50.0, 40.0), (200.0, 160.0), &BLACK);
    d.active = 0;
    bucket_fill(&mut d, 100, 100, RED, 1.0, &FillOptions { expand: 2.0, ..Default::default() });
    // La línea ocupa 48..52: el relleno termina en 50.
    assert_eq!(at(&d, 50, 100), [255, 0, 0, 255]);
    assert_eq!(at(&d, 49, 100), [0; 4]);
    let capa = FillOptions { reference: Reference::ActiveLayer, ..Default::default() };
    bucket_fill(&mut d, 5, 5, [0, 255, 0], 1.0, &capa);
    assert_eq!(at(&d, 0, 202), [0, 255, 0, 255]);
    assert_eq!(at(&d, 100, 100), [255, 0, 0, 255]);
}

fn caja_abierta(hueco: i32) -> Document {
    let mut d = doc();
    let r = &mut d.active_layer_mut().raster;
    for i in 40..=160 {
        for (x, y) in [(i, 40), (i, 160), (40, i), (160, i)] {
            if !(x == 160 && (100..100 + hueco).contains(&y)) {
                r.set(x, y, [0, 0, 0, 255]);
            }
        }
    }
    d
}

#[test]
fn cierra_huecos_y_llega_a_la_linea() {
    let o = |gap| FillOptions { gap, expand: 0.0, ..Default::default() };
    for hueco in [1, 2, 5, 8, 15] {
        let mut d = caja_abierta(hueco);
        assert_eq!(magic_wand(&d, 100, 100, &o(0)).get(250, 100), 255, "sin cerrar se escapa");
        bucket_fill(&mut d, 100, 100, RED, 1.0, &o(hueco as u32));
        assert_eq!(at(&d, 250, 100), [0; 4], "se escapó por {hueco}");
        for y in 41..160 {
            for x in 41..160 {
                assert_eq!(at(&d, x, y), [255, 0, 0, 255], "falta {x},{y} con hueco {hueco}");
            }
        }
        // Junto a la línea, incluso frente al hueco.
        bucket_fill(&mut d, 155, 100 + hueco / 2, [0, 0, 255], 1.0, &o(hueco as u32));
        assert_eq!(at(&d, 45, 45), [0, 0, 255, 255]);
        assert_eq!(at(&d, 250, 100), [0; 4]);
    }
    let d = caja_abierta(20);
    assert_eq!(magic_wand(&d, 100, 100, &o(10)).get(250, 100), 255, "un hueco mayor sí deja pasar");
    // Zona más angosta que el hueco pedido.
    let m = magic_wand(&caja_abierta(0), 100, 100, &o(200));
    assert_eq!((m.get(41, 41), m.get(159, 159), m.get(30, 30)), (255, 255, 0));
}

#[test]
fn hueco_diagonal() {
    let mut d = doc();
    let st = ShapeStyle { stroke: Some(3.0), ..BLACK };
    for (a, b) in [((150.0, 20.0), (230.0, 100.0)), ((230.0, 100.0), (150.0, 180.0)), ((150.0, 180.0), (70.0, 100.0)), ((70.0, 100.0), (105.0, 65.0)), ((112.0, 58.0), (150.0, 20.0))] {
        draw_shape(&mut d, Shape::Line, a, b, &st);
    }
    let o = |gap| FillOptions { gap, ..Default::default() };
    assert_eq!(magic_wand(&d, 150, 100, &o(0)).get(5, 5), 255);
    let m = magic_wand(&d, 150, 100, &o(10));
    assert_eq!((m.get(5, 5), m.get(150, 24), m.get(75, 100), m.get(226, 100)), (0, 255, 255, 255));
}

#[test]
fn seleccion_alfa_y_bloqueo() {
    let mut d = doc();
    let mut m = vec![0u8; 301 * 203];
    for y in 50..100 {
        for x in 50..100 {
            m[y * 301 + x] = if x < 75 { 255 } else { 128 };
        }
    }
    d.selection = Some(Mask::new(301, 203, m));
    let o = FillOptions::default();
    assert_eq!(bucket_fill(&mut d, 5, 5, RED, 1.0, &o), IRect::EMPTY);
    assert_eq!(bucket_fill(&mut d, 60, 60, RED, 1.0, &o), IRect::new(50, 50, 100, 100));
    assert_eq!((at(&d, 60, 60), at(&d, 80, 60), at(&d, 49, 60)), ([255, 0, 0, 255], [128, 0, 0, 128], [0; 4]));
    d.selection = None;
    d.active_layer_mut().alpha_lock = true;
    fill_selection(&mut d, [0, 0, 255], 1.0);
    assert_eq!((at(&d, 60, 60), at(&d, 80, 60), at(&d, 5, 5)), ([0, 0, 255, 255], [0, 0, 128, 128], [0; 4]));
    assert_eq!(clear_selection(&mut d), IRect::EMPTY);
    d.active_layer_mut().locked = true;
    assert_eq!(bucket_fill(&mut d, 60, 60, RED, 1.0, &o), IRect::EMPTY);
    assert_eq!(fill_selection(&mut d, RED, 1.0), IRect::EMPTY);
    assert!(Floating::lift(&mut d).is_none());
    d.active_layer_mut().locked = false;
    d.active_layer_mut().visible = false;
    assert_eq!(apply_filter(&mut d, &Filter::Invert), IRect::EMPTY);
}

#[test]
fn tolerancia_opacidad_y_no_contiguo() {
    let mut d = doc();
    draw_shape(&mut d, Shape::Rect, (0.0, 0.0), (100.0, 203.0), &solid([200, 200, 200]));
    draw_shape(&mut d, Shape::Rect, (200.0, 0.0), (301.0, 203.0), &solid([205, 200, 200]));
    let o = FillOptions { expand: 0.0, tolerance: 0.05, ..Default::default() };
    let m = magic_wand(&d, 10, 10, &o);
    assert_eq!((m.get(99, 202), m.get(100, 100), m.get(250, 100)), (255, 0, 0));
    let m = magic_wand(&d, 10, 10, &FillOptions { contiguous: false, ..o });
    assert_eq!((m.get(150, 100), m.get(300, 202)), (0, 255));
    let m = magic_wand(&d, 10, 10, &FillOptions { contiguous: false, tolerance: 0.0, ..o });
    assert_eq!(m.get(250, 100), 0);
    assert!(magic_wand(&d, 10, 10, &FillOptions { tolerance: 1.0, ..o }).data.iter().all(|v| *v == 255));
    assert!(magic_wand(&d, -1, 10, &o).is_empty());
    assert_eq!(bucket_fill(&mut d, 301, 0, RED, 1.0, &o), IRect::EMPTY);
    bucket_fill(&mut d, 150, 100, RED, 0.5, &o);
    assert_eq!(at(&d, 150, 100), [128, 0, 0, 128]);
    // Lo transparente no es blanco ni negro.
    let mut d = doc();
    draw_shape(&mut d, Shape::Rect, (0.0, 0.0), (100.0, 203.0), &solid([255; 3]));
    let m = magic_wand(&d, 200, 100, &FillOptions { reference: Reference::ActiveLayer, ..o });
    assert_eq!((m.get(50, 50), m.get(150, 50)), (0, 255));
}

#[test]
fn cuentagotas() {
    let mut d = doc();
    draw_shape(&mut d, Shape::Rect, (0.0, 0.0), (100.0, 203.0), &ShapeStyle { opacity: 0.5, ..solid([255, 0, 0]) });
    assert_eq!(pick_color(&d, 10, 10, Reference::ActiveLayer), Some([255, 0, 0]));
    assert_eq!(pick_color(&d, 10, 10, Reference::Canvas), Some([255, 127, 127]));
    assert_eq!(pick_color(&d, 300, 202, Reference::Canvas), Some([255; 3]));
    assert_eq!(pick_color(&d, 300, 202, Reference::ActiveLayer), None);
    assert_eq!(pick_color(&d, 301, 202, Reference::Canvas), None);
}

#[test]
fn no_cruza_una_linea_fina() {
    let mut d = doc();
    d.add_layer();
    draw_shape(&mut d, Shape::Line, (100.0, 0.0), (120.0, 203.0), &ShapeStyle { stroke: Some(1.5), ..BLACK });
    d.active = 0;
    bucket_fill(&mut d, 10, 100, RED, 1.0, &FillOptions { expand: 6.0, ..Default::default() });
    for (i, p) in flatten(&d).iter().enumerate() {
        let (x, y) = (i as i32 % 301, i as i32 / 301);
        let dx = x as f32 + 0.5 - (100.0 + 20.0 * (y as f32 + 0.5) / 203.0);
        assert!(if dx > 1.6 { *p == [255; 4] } else { dx > -1.0 || p[1] < 40 }, "{x},{y} {p:?}");
    }
}
