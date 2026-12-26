use trazo_core::*;

#[test]
fn deshacer_y_rehacer_comparten_tiles() {
    let mut d = Document::new(300, 200);
    let mut h = History::new(10);
    h.push(&d);
    d.active_layer_mut().raster.set(299, 199, [255, 0, 0, 255]);
    let after = d.clone();
    assert!(h.undo(&mut d));
    assert_eq!(d.active_layer().raster.get(299, 199), [0; 4]);
    assert_eq!(d.active_layer().raster.diff(&after.active_layer().raster), IRect::new(256, 128, 300, 200));
    assert!(h.redo(&mut d));
    assert_eq!(d.active_layer().raster.get(299, 199), [255, 0, 0, 255]);
}

#[test]
fn recorte_y_mezcla() {
    let mut d = Document::new(10, 10);
    d.background = None;
    d.active_layer_mut().raster.set(1, 1, [100, 100, 100, 255]);
    d.add_layer();
    d.active_layer_mut().clip = true;
    d.active_layer_mut().raster.set(1, 1, [255, 0, 0, 255]);
    d.active_layer_mut().raster.set(2, 2, [255, 0, 0, 255]);
    let f = flatten(&d);
    assert_eq!(f[11], [255, 0, 0, 255]);
    assert_eq!(f[22], [0; 4]);
    d.active_layer_mut().blend = Blend::Multiply;
    assert_eq!(flatten(&d)[11], [100, 0, 0, 255]);
    let antes = flatten(&d);
    assert!(d.merge_down());
    assert_eq!(flatten(&d), antes);
}

#[test]
fn mezclas_validas_en_todos_los_modos() {
    for m in Blend::ALL {
        for b in [[0, 0, 0, 0], [10, 200, 90, 255], [20, 60, 5, 80], [255; 4]] {
            for s in [[0, 0, 0, 0], [255, 0, 128, 255], [3, 40, 40, 41], [255; 4]] {
                let o = blend_px(m, b, s);
                assert!(o[0] <= o[3] && o[1] <= o[3] && o[2] <= o[3], "{m:?} {b:?} {s:?} {o:?}");
                if s[3] == 0 {
                    assert_eq!(o, b);
                }
            }
        }
    }
}

#[test]
fn regiones_ida_y_vuelta() {
    let mut r = Raster::new(300, 300);
    let z = IRect::new(100, 100, 290, 270);
    let v: Vec<Px> = (0..z.width() * z.height()).map(|i| [(i % 200) as u8, 0, 0, 255]).collect();
    r.write_region(z, &v);
    assert_eq!(r.read_region(z), v);
    assert_eq!(r.read_region(IRect::new(-5, -5, 0, 0)), vec![[0; 4]; 25]);
}

#[test]
fn fundir_sobre_una_capa_traslucida_no_cambia_lo_que_se_ve() {
    for clip in [false, true] {
        let mut d = Document::new(200, 10);
        d.active_layer_mut().raster.set(1, 1, [200, 0, 0, 255]);
        d.active_layer_mut().raster.set(2, 2, [200, 0, 0, 255]);
        d.active_layer_mut().opacity = 0.4;
        d.add_layer();
        d.active_layer_mut().clip = clip;
        d.active_layer_mut().raster.set(1, 1, [0, 0, 200, 255]);
        d.active_layer_mut().raster.set(150, 3, [0, 0, 200, 255]);
        let before = flatten(&d);
        assert!(d.merge_down());
        let near = flatten(&d).iter().zip(&before).all(|(a, b)| (0..4).all(|i| a[i].abs_diff(b[i]) <= 1));
        assert!(near, "recorte: {clip}");
    }
}

#[test]
fn el_historial_respeta_su_limite_de_memoria() {
    const T: usize = (TILE * TILE * 4) as usize;
    let mut d = Document::new(TILE * 4, TILE);
    let mut h = History::with_budget(100, 10 * T);
    for i in 0..20 {
        h.push(&d);
        // Cada paso cambia un solo tile; los otros tres se comparten.
        d.active_layer_mut().raster.set(i % 4 * TILE, 0, [i as u8, 0, 0, 255]);
    }
    let mut n = 0;
    while h.undo(&mut d) {
        n += 1;
    }
    assert!((9..=12).contains(&n), "{n}");
    let mut m = 0;
    while h.redo(&mut d) {
        m += 1;
    }
    assert_eq!(n, m, "rehacer no pierde pasos");
    assert_eq!(d.active_layer().raster.get(3 * TILE, 0)[0], 19);
    // Un paso que por sí solo no cabe aun así se puede deshacer.
    let mut h = History::with_budget(100, 1);
    h.push(&d);
    d.active_layer_mut().raster.clear();
    assert!(h.can_undo());
}
