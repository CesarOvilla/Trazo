use trazo_brush::*;
use trazo_core::{Document, IRect, Mask, Px};

const INK: [u8; 3] = [200, 40, 90];

fn doc() -> Document {
    Document::new(400, 300)
}
fn params(b: BrushPreset) -> StrokeParams {
    StrokeParams { brush: b, color: INK, ..Default::default() }
}
fn find(id: &str) -> BrushPreset {
    builtin_presets().into_iter().find(|b| b.id == id).unwrap()
}
/// Redondo, sin presión, a una opacidad y flujo dados.
fn plain(size: f32, opacity: f32, flow: f32) -> BrushPreset {
    BrushPreset { size, opacity, flow, pressure_size: false, ..Default::default() }
}
fn samples(pts: &[(f32, f32)]) -> Vec<PenSample> {
    pts.iter()
        .enumerate()
        .map(|(i, p)| PenSample { x: p.0, y: p.1, pressure: 1.0, time: i as f64 / 300.0, ..Default::default() })
        .collect()
}
/// Curva que se cruza varias veces, con presión cambiante.
fn scribble(n: usize) -> Vec<PenSample> {
    (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            PenSample {
                x: 200.0 + 120.0 * (t * 9.0).sin(),
                y: 150.0 + 80.0 * (t * 13.0).cos(),
                pressure: 0.2 + 0.8 * (t * 20.0).sin().abs(),
                time: t as f64 * 1.5,
                ..Default::default()
            }
        })
        .collect()
}
fn draw(d: &mut Document, p: StrokeParams, s: &[PenSample], chunk: usize) -> IRect {
    let (mut k, mut r) = Stroke::begin(d, p, s[0]);
    for c in s[1..].chunks(chunk) {
        r = r.union(k.push(d, c));
    }
    r.union(k.finish(d))
}
fn px(d: &Document) -> Vec<Px> {
    let r = &d.active_layer().raster;
    r.read_region(r.bounds())
}
fn at(d: &Document, x: i32, y: i32) -> Px {
    d.active_layer().raster.get(x, y)
}
/// Capa con un degradado de alfa y color.
fn painted() -> Document {
    let mut d = doc();
    let v: Vec<Px> = (0..400 * 300)
        .map(|i| {
            let (x, y) = (i % 400, i / 400);
            let a = if x < 150 { 0 } else { (x - 150).min(255) as u8 };
            trazo_core::premul([(y % 256) as u8, 120, 255 - (y % 256) as u8], a)
        })
        .collect();
    d.active_layer_mut().raster = trazo_core::Raster::from_pixels(400, 300, &v);
    d
}
fn every_brush() -> Vec<BrushPreset> {
    builtin_presets()
}

#[test]
fn la_opacidad_es_el_tope_aunque_se_cruce() {
    for flow in [1.0, 0.3] {
        let mut d = doc();
        draw(&mut d, params(plain(40.0, 0.5, flow)), &scribble(400), 3);
        let max = px(&d).iter().map(|p| p[3]).max().unwrap();
        assert!((126..=128).contains(&max), "flujo {flow}: {max}");
    }
}

#[test]
fn con_flujo_uno_el_cruce_no_se_nota() {
    // Recta de ida, vuelta por abajo y cruce en (200, 100).
    let corners = [(100.0, 100.0), (300.0, 100.0), (300.0, 200.0), (200.0, 200.0), (200.0, 30.0f32)];
    let path: Vec<_> = corners
        .windows(2)
        .flat_map(|w| (0..50).map(|i| i as f32 / 50.0).map(|t| (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t)))
        .collect();
    let mut d = doc();
    draw(&mut d, params(plain(20.0, 0.4, 1.0)), &samples(&path), 1);
    assert_eq!(at(&d, 150, 100), at(&d, 200, 100));
}

#[test]
fn un_toque_deja_un_punto_con_cualquier_pincel() {
    for b in every_brush() {
        if matches!(b.mode, BrushMode::Smudge | BrushMode::Blur) {
            continue;
        }
        let (erase, id) = (b.mode == BrushMode::Erase, b.id.clone());
        let mut d = doc();
        if erase {
            let full = vec![[9, 9, 9, 255]; 400 * 300];
            d.active_layer_mut().raster = trazo_core::Raster::from_pixels(400, 300, &full);
        }
        let before = px(&d);
        let r = draw(&mut d, params(b), &samples(&[(200.0, 150.0)]), 1);
        assert!(!r.is_empty(), "{id}");
        assert_ne!(before, px(&d), "{id}");
    }
}

#[test]
fn el_punto_tiene_el_tamano_del_pincel_y_es_subpixel() {
    let mass = |x: f32| {
        let mut d = doc();
        draw(&mut d, params(BrushPreset { hardness: 1.0, taper_in: 0.5, taper_out: 0.5, ..plain(20.0, 1.0, 1.0) }), &samples(&[(x, 150.0)]), 1);
        let v = px(&d);
        let m: f32 = v.iter().map(|p| p[3] as f32 / 255.0).sum();
        let c: f32 = v.iter().enumerate().map(|(i, p)| ((i % 400) as f32 + 0.5) * p[3] as f32 / 255.0).sum::<f32>() / m;
        (m, c)
    };
    for x in [200.0, 200.25, 200.5, 200.8] {
        let (m, c) = mass(x);
        assert!((m - 314.0).abs() < 6.0, "área {m}");
        assert!((c - x).abs() < 0.03, "centro {c} en vez de {x}");
    }
}

#[test]
fn respeta_la_seleccion_y_su_cobertura_parcial() {
    let sel = |x: i32| if x < 180 { 0 } else if x < 220 { 128 } else { 255 };
    for b in every_brush() {
        let id = b.id.clone();
        let mut d = painted();
        let before = px(&d);
        d.selection = Some(Mask::new(400, 300, (0..400 * 300).map(|i| sel(i % 400)).collect()));
        draw(&mut d, params(b), &scribble(200), 3);
        for (i, (a, b)) in before.iter().zip(px(&d)).enumerate() {
            assert!(sel(i as i32 % 400) > 0 || *a == b, "{id} pintó fuera de la selección");
        }
    }
    let mut d = doc();
    d.selection = Some(Mask::new(400, 300, (0..400 * 300).map(|i| sel(i % 400)).collect()));
    draw(&mut d, params(plain(40.0, 1.0, 1.0)), &samples(&[(100.0, 150.0), (300.0, 150.0)]), 1);
    assert_eq!((at(&d, 170, 150)[3], at(&d, 200, 150)[3], at(&d, 260, 150)[3]), (0, 128, 255));
}

#[test]
fn el_bloqueo_de_alfa_no_cambia_ningun_alfa() {
    for b in every_brush() {
        let id = b.id.clone();
        let mut d = painted();
        d.active_layer_mut().alpha_lock = true;
        let before = px(&d);
        draw(&mut d, params(b), &scribble(200), 3);
        for (a, b) in before.iter().zip(px(&d)) {
            assert_eq!(a[3], b[3], "{id}");
            assert!(b[0] <= b[3] && b[1] <= b[3] && b[2] <= b[3], "{id}: premultiplicado inválido");
        }
    }
    let mut d = painted();
    d.active_layer_mut().alpha_lock = true;
    draw(&mut d, params(plain(40.0, 1.0, 1.0)), &samples(&[(300.0, 100.0), (300.0, 200.0)]), 1);
    assert_eq!(at(&d, 300, 150), trazo_core::premul(INK, 150));
}

#[test]
fn capa_bloqueada_u_oculta_no_hace_nada() {
    for k in 0..2 {
        let mut d = painted();
        if k == 0 { d.active_layer_mut().locked = true } else { d.active_layer_mut().visible = false }
        let before = d.active_layer().raster.clone();
        assert_eq!(draw(&mut d, params(find("pluma")), &scribble(50), 1), IRect::EMPTY);
        assert!(d.active_layer().raster.diff(&before).is_empty());
    }
}

#[test]
fn cancelar_restaura_exacto() {
    for b in every_brush() {
        let id = b.id.clone();
        let mut d = painted();
        let before = d.active_layer().raster.clone();
        let s = scribble(200);
        let (mut k, _) = Stroke::begin(&mut d, params(b), s[0]);
        k.push(&mut d, &s[1..]);
        k.cancel(&mut d);
        // `diff` compara punteros: ni siquiera quedan tiles duplicados.
        assert!(d.active_layer().raster.diff(&before).is_empty(), "{id}");
    }
}

#[test]
fn agrupar_las_muestras_de_otra_forma_da_lo_mismo() {
    let s = scribble(300);
    for (i, b) in every_brush().into_iter().enumerate() {
        let id = b.id.clone();
        let p = StrokeParams { stabilizer: (i % 3 * 4) as u8, ..params(b) };
        let (mut a, mut b, mut c) = (painted(), painted(), painted());
        draw(&mut a, p.clone(), &s, 1);
        draw(&mut b, p.clone(), &s, 7);
        draw(&mut c, p, &s, 1000);
        assert!(px(&a) == px(&b), "{id}: de 1 en 1 contra de 7 en 7");
        assert!(px(&a) == px(&c), "{id}: de 1 en 1 contra todo junto");
    }
}

#[test]
fn la_zona_devuelta_contiene_todos_los_cambios_en_cada_paso() {
    for (i, b) in every_brush().into_iter().enumerate() {
        let id = b.id.clone();
        let mut d = painted();
        let guide = if i % 2 == 0 { Guide::None } else { Guide::Mirror { cx: 210.0, cy: 150.0, angle: 70.0 } };
        let s = scribble(60);
        let mut prev = px(&d);
        let mut check = |d: &Document, r: IRect, step: &str| {
            let now = px(d);
            for (i, (a, b)) in prev.iter().zip(&now).enumerate() {
                assert!(a == b || r.contains(i as i32 % 400, i as i32 / 400), "{id}: cambio fuera en {step}");
            }
            prev = now;
        };
        let (mut k, r) = Stroke::begin(&mut d, StrokeParams { guide, ..params(b) }, s[0]);
        check(&d, r, "begin");
        for c in s[1..].chunks(9) {
            let r = k.push(&mut d, c);
            check(&d, r, "push");
        }
        let r = k.finish(&mut d);
        check(&d, r, "finish");
    }
}

#[test]
fn el_espejo_es_simetrico() {
    for id in ["pluma", "marcador", "aerografo", "oleo", "hojas", "corazones", "brillos"] {
        let mut b = find(id);
        b.grain = 0.0;
        if b.tip == Tip::Bristle {
            b.tip = Tip::Flat; // las cerdas llevan textura anclada al lienzo
        }
        let mut d = doc();
        let g = Guide::Mirror { cx: 200.0, cy: 150.0, angle: 90.0 };
        draw(&mut d, StrokeParams { guide: g, ..params(b) }, &scribble(120), 3);
        for y in 0..300 {
            for x in 0..200 {
                let (l, r) = (at(&d, x, y), at(&d, 399 - x, y));
                assert!((0..4).all(|i| l[i].abs_diff(r[i]) <= 2), "{id} ({x},{y}) {l:?} {r:?}");
            }
        }
    }
}

#[test]
fn sobre_el_eje_la_simetria_no_oscurece() {
    let line = samples(&[(200.0, 40.0), (200.0, 150.0), (200.0, 260.0)]);
    let (mut one, mut two) = (doc(), doc());
    draw(&mut one, params(find("aerografo")), &line, 1);
    let g = Guide::Mirror { cx: 200.0, cy: 0.0, angle: 90.0 };
    draw(&mut two, StrokeParams { guide: g, ..params(find("aerografo")) }, &line, 1);
    for (a, b) in px(&one).iter().zip(px(&two)) {
        assert!(a[3].abs_diff(b[3]) <= 1);
    }
}

#[test]
fn el_caleidoscopio_repite_n_veces() {
    let mass = |g: Guide| {
        let mut d = doc();
        draw(&mut d, StrokeParams { guide: g, ..params(plain(8.0, 1.0, 1.0)) }, &samples(&[(260.0, 160.0), (290.0, 170.0)]), 1);
        px(&d).iter().map(|p| p[3] as f64).sum::<f64>()
    };
    let one = mass(Guide::None);
    for (n, mirror, k) in [(5, false, 5.0), (4, true, 8.0)] {
        let m = mass(Guide::Kaleidoscope { cx: 200.0, cy: 150.0, n, mirror });
        assert!((m / one - k).abs() < 0.05, "{n} {mirror}: {}", m / one);
    }
}

/// Píxeles con pintura.
fn inked(d: &Document) -> Vec<(f32, f32)> {
    px(d).iter().enumerate().filter(|(_, p)| p[3] > 127).map(|(i, _)| ((i % 400) as f32 + 0.5, (i / 400) as f32 + 0.5)).collect()
}

#[test]
fn las_reglas_ajustan_la_posicion() {
    let wobble: Vec<_> = (0..80).map(|i| (120.0 + i as f32 * 2.0, 100.0 + i as f32 + 12.0 * (i as f32 * 0.5).sin())).collect();
    for stabilizer in [0, 5] {
        let run = |g: Guide| {
            let mut d = doc();
            draw(&mut d, StrokeParams { guide: g, stabilizer, ..params(plain(4.0, 1.0, 1.0)) }, &samples(&wobble), 1);
            let v = inked(&d);
            assert!(v.len() > 200);
            v
        };
        let (s, c) = 25f32.to_radians().sin_cos();
        for (x, y) in run(Guide::Line { angle: 25.0 }) {
            assert!((-(x - 120.0) * s + (y - 100.0) * c).abs() < 2.8);
        }
        let (dx, dy) = (120.0 - 300.0f32, 100.0 - 220.0f32);
        let l = dx.hypot(dy);
        for (x, y) in run(Guide::Radial { cx: 300.0, cy: 220.0 }) {
            assert!(((x - 300.0) * dy / l - (y - 220.0) * dx / l).abs() < 2.8);
        }
        let r = (120.0f32 - 200.0).hypot(100.0 - 150.0);
        for (x, y) in run(Guide::Circle { cx: 200.0, cy: 150.0 }) {
            assert!(((x - 200.0).hypot(y - 150.0) - r).abs() < 2.8);
        }
    }
}

#[test]
fn el_estabilizador_alcanza_el_final_y_quita_temblor() {
    let pts: Vec<_> = (0..300).map(|i| (50.0 + i as f32, 150.0 + 4.0 * (i as f32 * 0.8).sin())).collect();
    let mut last_spread = f32::MAX;
    for level in [0, 3, 10] {
        let mut d = doc();
        draw(&mut d, StrokeParams { stabilizer: level, ..params(plain(4.0, 1.0, 1.0)) }, &samples(&pts), 2);
        let (ex, ey) = *pts.last().unwrap();
        assert!(at(&d, ex as i32, ey as i32)[3] > 200, "nivel {level} no llegó al final");
        let mid: Vec<f32> = inked(&d).iter().filter(|p| p.0 > 120.0 && p.0 < 250.0).map(|p| p.1).collect();
        let spread = mid.iter().fold(0f32, |m, y| m.max((y - 150.0).abs()));
        assert!(spread <= last_spread, "nivel {level}: {spread}");
        last_spread = spread;
    }
    assert!(last_spread < 2.8, "{last_spread}");
}

#[test]
fn el_estabilizador_no_depende_de_la_frecuencia_de_lecturas() {
    let run = |n: usize| {
        let pts: Vec<_> = (0..n).map(|i| i as f32 / (n - 1) as f32).map(|t| (60.0 + 280.0 * t, 150.0 + 80.0 * (t * 6.0).sin())).collect();
        let mut d = doc();
        draw(&mut d, StrokeParams { stabilizer: 8, ..params(plain(20.0, 1.0, 1.0)) }, &samples(&pts), 4);
        px(&d)
    };
    let (slow, fast) = (run(100), run(900));
    let diff: f32 = slow.iter().zip(&fast).map(|(a, b)| a[3].abs_diff(b[3]) as f32 / 255.0).sum();
    let total: f32 = slow.iter().map(|p| p[3] as f32 / 255.0).sum();
    assert!(diff / total < 0.03, "{}", diff / total);
}

#[test]
fn el_afinado_solo_cambia_la_cola() {
    let mut d = doc();
    let b = BrushPreset { taper_in: 0.3, taper_out: 0.3, ..plain(12.0, 1.0, 1.0) };
    let s = samples(&(0..150).map(|i| (30.0 + i as f32 * 2.2, 150.0)).collect::<Vec<_>>());
    let (mut k, _) = Stroke::begin(&mut d, params(b), s[0]);
    k.push(&mut d, &s[1..]);
    let live = px(&d);
    k.finish(&mut d);
    let done = px(&d);
    let width = |v: &[Px], x: usize| (0..300).map(|y| v[y * 400 + x][3] as f32 / 255.0).sum::<f32>();
    assert!((width(&done, 200) - 12.0).abs() < 0.6);
    assert!(width(&done, 33) < 7.0 && width(&done, 353) < 7.0);
    let same = (0..300).all(|y| live[y * 400..y * 400 + 290] == done[y * 400..y * 400 + 290]);
    assert!(same, "terminar tocó algo más que la cola");
}

#[test]
fn borrar_y_soltar_tiles_vacios() {
    let mut d = doc();
    draw(&mut d, params(plain(20.0, 1.0, 1.0)), &samples(&[(60.0, 60.0), (70.0, 60.0)]), 1);
    assert!(d.active_layer().raster.tile(0, 0).is_some());
    let e = BrushPreset { mode: BrushMode::Erase, ..plain(80.0, 1.0, 1.0) };
    draw(&mut d, params(e), &samples(&[(60.0, 60.0), (70.0, 60.0)]), 1);
    assert!(d.active_layer().raster.tile(0, 0).is_none());
}

#[test]
fn difuminar_arrastra_color_sin_ensuciar() {
    let mut d = doc();
    // Rojo puro a la izquierda, nada a la derecha.
    let v: Vec<Px> = (0..400 * 300).map(|i| if i % 400 < 200 { [255, 0, 0, 255] } else { [0; 4] }).collect();
    d.active_layer_mut().raster = trazo_core::Raster::from_pixels(400, 300, &v);
    draw(&mut d, params(find("difuminador")), &samples(&(0..60).map(|i| (150.0 + i as f32 * 2.0, 150.0)).collect::<Vec<_>>()), 2);
    let (near, far) = (at(&d, 215, 150)[3], at(&d, 262, 150)[3]);
    assert!(near > 120 && far < near, "{near} {far}");
    for p in px(&d) {
        assert!(p[0].abs_diff(p[3]) <= 1 && p[1] == 0 && p[2] == 0, "color sucio {p:?}");
    }
}

#[test]
fn desenfocar_suaviza_un_borde_y_deja_lo_liso_igual() {
    let mut d = doc();
    let v: Vec<Px> = (0..400 * 300).map(|i| if i % 400 < 200 { [0, 0, 0, 255] } else { [255; 4] }).collect();
    d.active_layer_mut().raster = trazo_core::Raster::from_pixels(400, 300, &v);
    draw(&mut d, params(find("desenfoque")), &samples(&[(120.0, 150.0), (200.0, 150.0), (280.0, 150.0)]), 1);
    let step = (150..250).map(|x| at(&d, x, 150)[0].abs_diff(at(&d, x + 1, 150)[0])).max().unwrap();
    assert!(step < 90, "{step}");
    assert_eq!(at(&d, 130, 150), [0, 0, 0, 255]);
    assert_eq!(at(&d, 270, 150), [255; 4]);
}

#[test]
fn dibujar_fuera_del_lienzo_y_lecturas_raras_no_rompen() {
    for b in every_brush() {
        let mut d = doc();
        let mut s = samples(&[(-50.0, -50.0), (500.0, 100.0), (f32::NAN, 3.0), (200.0, 900.0), (1e9, -1e9), (200.0, 150.0)]);
        s[2].pressure = f32::NAN;
        let r = draw(&mut d, StrokeParams { guide: Guide::Kaleidoscope { cx: 0.0, cy: 0.0, n: 0, mirror: true }, ..params(b) }, &s, 2);
        assert_eq!(r, r.intersect(d.bounds()));
    }
}

#[test]
fn el_mismo_trazo_sale_igual() {
    let (mut a, mut b) = (doc(), doc());
    draw(&mut a, params(find("brillos")), &scribble(100), 3);
    draw(&mut b, params(find("brillos")), &scribble(100), 3);
    assert!(px(&a) == px(&b));
}

#[test]
fn pinceles_de_fabrica_y_vistas_previas() {
    let v = builtin_presets();
    let mut ids: Vec<_> = v.iter().map(|b| b.id.clone()).collect();
    assert_eq!(ids[0], "pluma");
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), v.len());
    let cats: Vec<_> = v.chunk_by(|a, b| a.category == b.category).map(|c| &c[0].category).collect();
    assert_eq!(cats.len(), 5, "categorías partidas: {cats:?}");
    for b in &v {
        for (w, h) in [(160, 48), (1, 1), (40, 90)] {
            let p = preview(b, INK, w, h);
            assert_eq!(p.len(), (w * h) as usize);
            assert!(w == 1 || p.iter().any(|p| p[3] > 60), "{} no se ve en {w}×{h}", b.id);
        }
    }
}

#[test]
fn el_estabilizador_se_siente_igual_con_cualquier_zoom() {
    // Mismo gesto en pantalla; devuelve cuánto temblor queda, en píxeles de pantalla.
    let wobble = |zoom: f32, scale: f32| {
        let (w, h) = ((700.0 / zoom) as i32, (120.0 / zoom) as i32);
        let mut d = Document::new(w, h);
        let pts: Vec<_> = (0..600)
            .map(|i| (50.0 + i as f32, 60.0 + 8.0 * (i as f32 * 0.16).sin()))
            .map(|(x, y)| (x / zoom, y / zoom))
            .collect();
        draw(&mut d, StrokeParams { stabilizer: 4, scale, ..params(plain(12.0 / zoom, 1.0, 1.0)) }, &samples(&pts), 3);
        let center = |x: i32| {
            let (m, s) = (0..h).fold((0.0, 0.0), |(m, s), y| {
                let a = at(&d, x, y)[3] as f32;
                (m + a, s + a * (y as f32 + 0.5))
            });
            s / m * zoom
        };
        let mid = (200.0 / zoom) as i32..(500.0 / zoom) as i32;
        let (lo, hi) = mid.map(center).fold((f32::MAX, f32::MIN), |(l, h), c| (l.min(c), h.max(c)));
        hi - lo
    };
    let (half, one, four) = (wobble(0.5, 0.5), wobble(1.0, 1.0), wobble(4.0, 4.0));
    assert!(one > 0.5 && one < 12.0, "{one}");
    // El margen es del filtro anticuantización de la curva, que mide en píxeles del lienzo.
    assert!((half / one - 1.0).abs() < 0.15 && (four / one - 1.0).abs() < 0.15, "{half} {one} {four}");
    // Sin pasar el zoom sí se nota la diferencia: la prueba distingue.
    assert!((wobble(4.0, 1.0) / one - 1.0).abs() > 0.3);
}

#[test]
fn un_zoom_invalido_cuenta_como_uno() {
    let run = |scale: f32| {
        let mut d = doc();
        draw(&mut d, StrokeParams { stabilizer: 6, scale, ..params(find("pluma")) }, &scribble(150), 3);
        px(&d)
    };
    let one = run(1.0);
    assert!(one != run(4.0));
    for bad in [0.0, -2.0, f32::NAN, f32::INFINITY] {
        assert!(one == run(bad), "{bad}");
    }
}
