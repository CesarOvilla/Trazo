//! El estado de la app: historial, vista, atajos, pluma y que nunca se pierda un cambio.
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use trazo_app::canvas::dirty_tiles;
use trazo_app::model::{
    brushes::BrushStore,
    editor::{Drag, Editor, Held, Mode, Phase, Pointer, Tool, same_document},
    prefs::Prefs,
    shortcuts::{Action, action_for},
    studio::{Closed, SaveState, Studio},
    transform::{self as tf, DragOptions, Handle},
    view::{View, Viewport},
};
use trazo_brush::{BrushMode, Guide};
use trazo_core::{Document, IRect, flatten};
use trazo_input::{PenEvent, PenPhase};
use trazo_io::{Artwork, Gallery};
use trazo_tools::{CanvasOp, Filter, rect_mask};

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("trazo-app-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn studio(t: &Temp) -> Studio {
    let g = Gallery::open(t.0.join("galeria")).unwrap();
    Studio::new(g, &t.0.join("datos"), Arc::new(|| {}))
}
fn editor(w: i32, h: i32) -> Editor {
    let art = Artwork { id: "x".into(), title: "x".into(), path: "x".into(), width: w, height: h, modified: 0 };
    let mut e = Editor::new(art, Document::new(w, h), Tool::Brush, Arc::new(|| {}));
    e.viewport = Viewport { x: 0.0, y: 0.0, w: 600.0, h: 500.0, ppp: 1.0 };
    e.fit();
    e
}
fn ev(phase: PenPhase, at: (f32, f32), time: f64) -> PenEvent {
    PenEvent { phase, x: at.0, y: at.1, pressure: 0.8, tilt_x: 0.0, tilt_y: 0.0, barrel: false, eraser: false, time }
}
/// Trazo recto entre dos puntos del lienzo.
fn line(e: &Editor, a: (f32, f32), b: (f32, f32)) -> Vec<PenEvent> {
    (0..=20)
        .map(|i| {
            let t = i as f32 / 20.0;
            let p = e.to_screen((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            let phase = [PenPhase::Down, PenPhase::Move, PenPhase::Up][usize::from(i > 0) + usize::from(i == 20)];
            ev(phase, p, i as f64 * 0.008)
        })
        .collect()
}
fn draw(e: &mut Editor, p: &mut Prefs, a: (f32, f32), b: (f32, f32)) {
    let evs = line(e, a, b);
    e.replay(&evs, &Held::default(), p);
}
fn painted(e: &Editor) -> usize {
    let r = &e.doc.active_layer().raster;
    r.read_region(r.bounds()).iter().filter(|p| p[3] > 0).count()
}
fn near(a: (f32, f32), b: (f32, f32), eps: f32) -> bool {
    tf::dist(a, b) < eps
}

#[test]
fn la_vista_va_y_vuelve() {
    let vp = Viewport { x: 30.0, y: 12.0, w: 900.0, h: 700.0, ppp: 1.5 };
    for flip in [false, true] {
        let v = View { offset: (40.0, -25.0), scale: 2.3, angle: 0.7, flip };
        for p in [(0.0, 0.0), (513.0, 20.5), (-40.0, 900.0)] {
            let q = v.to_canvas(&vp, (800, 600), v.to_screen(&vp, (800, 600), p));
            assert!(near(p, q, 0.01), "{p:?} {q:?}");
        }
    }
}

#[test]
fn zoom_y_giro_no_mueven_el_punto_bajo_el_puntero() {
    let vp = Viewport { w: 900.0, h: 700.0, ..Default::default() };
    let mut v = View { offset: (10.0, 5.0), scale: 0.8, angle: -0.4, flip: true };
    let at = (222.0, 333.0);
    let c = v.to_canvas(&vp, (800, 600), at);
    v.zoom_around(&vp, at, 1.7);
    v.rotate_around(&vp, at, 0.9);
    assert!(near(v.to_screen(&vp, (800, 600), c), at, 0.02));
}

#[test]
fn el_espejo_refleja_la_pantalla_y_encuadrar_muestra_todo() {
    let vp = Viewport { w: 900.0, h: 700.0, ..Default::default() };
    let doc = (800, 600);
    let mut v = View { offset: (60.0, 5.0), scale: 0.8, angle: 0.5, flip: false };
    let a = v.to_screen(&vp, doc, (100.0, 50.0));
    v.mirror();
    let b = v.to_screen(&vp, doc, (100.0, 50.0));
    assert!(near((900.0 - a.0, a.1), b, 0.02));
    v.fit(&vp, doc);
    for c in [(0.0, 0.0), (800.0, 0.0), (800.0, 600.0), (0.0, 600.0)] {
        assert!(vp.contains(v.to_screen(&vp, doc, c)));
    }
}

#[test]
fn la_pluma_pinta_y_se_deshace_en_un_paso() {
    let (mut e, mut p) = (editor(400, 300), Prefs::default());
    let blank = e.doc.clone();
    draw(&mut e, &mut p, (50.0, 50.0), (300.0, 200.0));
    assert!(painted(&e) > 200);
    assert_eq!(e.revision, 1);
    e.undo();
    assert!(same_document(&blank, &e.doc) && !e.can_undo());
    e.redo();
    assert!(painted(&e) > 200);
}

#[test]
fn el_trazo_cae_donde_apunta_la_pluma_con_la_vista_girada() {
    let (mut e, mut p) = (editor(400, 300), Prefs::default());
    e.view.mirror();
    let vp = e.viewport;
    e.view.rotate_around(&vp, (100.0, 100.0), 1.1);
    draw(&mut e, &mut p, (100.0, 100.0), (200.0, 100.0));
    assert!(e.doc.active_layer().raster.get(150, 100)[3] > 200);
    assert_eq!(e.doc.active_layer().raster.get(150, 160)[3], 0);
}

#[test]
fn una_accion_sin_efecto_no_gasta_deshacer_ni_pierde_rehacer() {
    let (mut e, mut p) = (editor(400, 300), Prefs::default());
    draw(&mut e, &mut p, (50.0, 50.0), (300.0, 200.0));
    e.undo();
    assert!(!e.apply(|d| d.layers[0].opacity = 1.0));
    draw(&mut e, &mut p, (-900.0, -900.0), (-800.0, -900.0));
    assert!(e.can_redo() && !e.can_undo());
}

#[test]
fn capa_bloqueada_oculta_o_con_forma_fija_avisa() {
    let (mut e, mut p) = (editor(200, 200), Prefs::default());
    let set: [fn(&mut Document); 3] =
        [|d| d.layers[0].locked = true, |d| d.layers[0].visible = false, |d| d.layers[0].alpha_lock = true];
    for (i, f) in set.into_iter().enumerate() {
        let before = e.doc.clone();
        e.apply(f);
        e.set_tool(if i == 2 { Tool::Eraser } else { Tool::Brush });
        draw(&mut e, &mut p, (20.0, 20.0), (150.0, 150.0));
        assert_eq!(e.notices.drain(..).count(), 1, "caso {i}");
        assert_eq!(painted(&e), 0);
        e.doc = before;
    }
}

#[test]
fn el_extremo_de_goma_borra_y_el_boton_lateral_toma_color() {
    let (mut e, mut p) = (editor(200, 200), Prefs::default());
    p.color = [200, 10, 20];
    p.brushes.edit(BrushMode::Paint, |b| b.size = 60.0);
    draw(&mut e, &mut p, (20.0, 100.0), (180.0, 100.0));
    let n = painted(&e);
    let mut evs = line(&e, (20.0, 100.0), (180.0, 100.0));
    evs.iter_mut().for_each(|v| v.eraser = true);
    e.replay(&evs, &Held::default(), &mut p);
    assert!(painted(&e) < n);
    e.undo();
    p.color = [0, 0, 0];
    let at = e.to_screen((100.0, 100.0));
    let mut evs = [ev(PenPhase::Down, at, 0.0), ev(PenPhase::Up, at, 0.1)];
    evs.iter_mut().for_each(|v| v.barrel = true);
    let rev = e.revision;
    e.replay(&evs, &Held::default(), &mut p);
    assert_eq!((p.color, e.revision), ([200, 10, 20], rev));
}

#[test]
fn un_segundo_contacto_descarta_el_trazo_empezado() {
    let (mut e, mut p) = (editor(200, 200), Prefs::default());
    let blank = e.doc.clone();
    let evs = line(&e, (20.0, 100.0), (180.0, 100.0));
    e.replay(&evs[..15], &Held::default(), &mut p);
    assert!(matches!(e.drag, Drag::Stroke { .. }));
    assert!(same_document(e.saveable(), &blank), "a medio trazo se guarda lo anterior");
    e.cancel_drag();
    assert!(same_document(&blank, &e.doc) && !e.can_undo());
}

#[test]
fn espacio_mueve_la_vista_sin_pintar() {
    let (mut e, mut p) = (editor(200, 200), Prefs::default());
    let o = e.view.offset;
    let ptr = |phase, at| Pointer { phase, at, pressure: 1.0, tilt: (0.0, 0.0), time: 0.0, eraser: false, pick: false };
    let k = Held { space: true, ..Default::default() };
    e.pointer(&ptr(Phase::Down, (100.0, 100.0)), &k, &mut p);
    // Aunque suelte la barra a medio camino, el gesto sigue siendo mover.
    e.pointer(&ptr(Phase::Move, (130.0, 90.0)), &Held::default(), &mut p);
    e.pointer(&ptr(Phase::Up, (130.0, 90.0)), &Held::default(), &mut p);
    assert!(near(e.view.offset, (o.0 + 30.0, o.1 - 10.0), 0.01));
    assert_eq!((painted(&e), e.revision), (0, 0));
}

#[test]
fn bote_varita_y_lazo() {
    let (mut e, mut p) = (editor(200, 200), Prefs::default());
    p.color = [10, 200, 30];
    e.select(Some(rect_mask(200, 200, IRect::new(50, 50, 100, 100), false)));
    let tap = |e: &mut Editor, p: &mut Prefs, c| {
        let at = e.to_screen(c);
        e.replay(&[ev(PenPhase::Down, at, 0.0), ev(PenPhase::Up, at, 0.05)], &Held::default(), p);
        e.wait();
    };
    e.set_tool(Tool::Bucket);
    tap(&mut e, &mut p, (75.0, 75.0));
    assert_eq!(e.doc.active_layer().raster.get(75, 75), [10, 200, 30, 255]);
    assert_eq!(e.doc.active_layer().raster.get(150, 150)[3], 0);
    e.set_tool(Tool::Wand);
    tap(&mut e, &mut p, (75.0, 75.0));
    let m = e.doc.selection.clone().expect("selecciona");
    assert!(m.get(75, 75) > 200 && m.get(150, 150) == 0);
    // Un toque con el lazo la quita; rodear la crea.
    e.set_tool(Tool::Lasso);
    tap(&mut e, &mut p, (10.0, 10.0));
    assert!(e.doc.selection.is_none());
    let pts = [(20.0, 20.0), (120.0, 20.0), (120.0, 120.0), (20.0, 120.0)];
    let evs: Vec<_> = pts.iter().enumerate().map(|(i, c)| {
        let phase = [PenPhase::Down, PenPhase::Move, PenPhase::Move, PenPhase::Up][i];
        ev(phase, e.to_screen(*c), i as f64)
    }).collect();
    e.replay(&evs, &Held::default(), &mut p);
    assert!(e.doc.selection.as_ref().is_some_and(|m| m.get(70, 70) == 255));
}

#[test]
fn transformar_se_acepta_en_un_paso_o_se_cancela_sin_rastro() {
    let (mut e, mut p) = (editor(300, 300), Prefs::default());
    draw(&mut e, &mut p, (50.0, 50.0), (100.0, 50.0));
    let before = e.doc.clone();
    e.set_tool(Tool::Transform);
    assert!(matches!(e.mode, Mode::Transform(_)));
    let evs = line(&e, (75.0, 50.0), (175.0, 150.0));
    e.replay(&evs, &Held::default(), &mut p);
    e.wait();
    assert!(e.doc.active_layer().raster.get(175, 150)[3] > 100);
    assert_eq!(e.doc.active_layer().raster.get(75, 50)[3], 0);
    e.cancel_mode();
    assert!(same_document(&before, &e.doc));
    assert_eq!(e.tool, Tool::Brush);

    let rev = e.revision;
    e.set_tool(Tool::Transform);
    let evs = line(&e, (75.0, 50.0), (175.0, 150.0));
    e.replay(&evs, &Held::default(), &mut p);
    e.accept();
    e.wait();
    assert!(matches!(e.mode, Mode::Draw));
    assert_eq!(e.revision, rev + 1);
    assert!(e.doc.active_layer().raster.get(175, 150)[3] > 100);
    e.undo();
    assert!(same_document(&before, &e.doc));
}

#[test]
fn transformar_sin_mover_deja_los_pixeles_igual() {
    let (mut e, mut p) = (editor(300, 300), Prefs::default());
    draw(&mut e, &mut p, (50.0, 50.0), (200.0, 120.0));
    let before = flatten(&e.doc);
    e.set_tool(Tool::Transform);
    e.refresh_preview();
    e.accept();
    e.wait();
    assert_eq!(before, flatten(&e.doc));
}

#[test]
fn filtro_en_vivo_aplica_el_ultimo_valor() {
    let (mut e, mut p) = (editor(300, 300), Prefs::default());
    p.color = [255; 3];
    draw(&mut e, &mut p, (50.0, 50.0), (200.0, 120.0));
    let before = e.doc.clone();
    e.start_filter(Filter::Posterize { levels: 3 });
    // Llega otro valor mientras el primero aún se calcula y acepta enseguida.
    if let Mode::Filter(f) = &mut e.mode {
        f.filter = Filter::Invert;
    }
    e.refresh_preview();
    e.accept();
    assert!(same_document(e.saveable(), &before), "no se guarda una vista previa");
    e.wait();
    assert!(matches!(e.mode, Mode::Draw));
    assert_eq!(e.doc.active_layer().raster.get(125, 85)[0], 0);
    e.undo();
    assert!(same_document(&before, &e.doc));
}

#[test]
fn arrastrar_la_opacidad_es_un_solo_paso() {
    let mut e = editor(100, 100);
    for i in 1..20 {
        e.apply_live("opacidad", |d| d.layers[0].opacity = 1.0 - i as f32 / 40.0);
    }
    e.end_coalesce();
    e.apply_live("opacidad", |d| d.layers[0].opacity = 0.1);
    e.undo();
    assert!((e.doc.layers[0].opacity - 0.525).abs() < 1e-4);
    e.undo();
    assert_eq!(e.doc.layers[0].opacity, 1.0);
}

#[test]
fn cambiar_el_lienzo_vuelve_a_encuadrar_y_se_deshace() {
    let mut e = editor(200, 100);
    e.needs_fit = false;
    e.canvas_op(CanvasOp::RotateCw);
    e.wait();
    assert_eq!((e.size(), e.needs_fit), ((100, 200), true));
    e.undo();
    assert_eq!(e.size(), (200, 100));
}

#[test]
fn pegar_una_imagen_grande_queda_a_la_vista_en_capa_nueva() {
    let mut e = editor(100, 100);
    e.place_image("Foto", 400, 200, vec![[9, 9, 9, 255]; 80_000], None);
    let Mode::Transform(t) = &e.mode else { panic!("debe poder moverse") };
    assert!(t.quad.iter().all(|p| (-0.1..=100.1).contains(&p.0) && (-0.1..=100.1).contains(&p.1)));
    e.accept();
    e.wait();
    assert_eq!(e.doc.layers.len(), 2);
    assert!(e.doc.active_layer().raster.get(50, 50)[3] == 255 && e.doc.active_layer().raster.get(50, 5)[3] == 0);
    e.undo();
    assert_eq!(e.doc.layers.len(), 1);
}

#[test]
fn tiradores() {
    let q = tf::rect_quad(IRect::new(0, 0, 100, 50));
    let o = DragOptions { proportional: true, ..Default::default() };
    let n = tf::drag(&q, Handle::Corner(2), (100.0, 50.0), (200.0, 100.0), o);
    assert!(near(n[0], (0.0, 0.0), 0.01) && near(n[2], (200.0, 100.0), 0.01));
    let n = tf::drag(&q, Handle::Edge(1), (100.0, 25.0), (150.0, 90.0), DragOptions::default());
    assert!(near(n[1], (150.0, 0.0), 0.01) && near(n[2], (150.0, 50.0), 0.01));
    let n = tf::drag(&q, Handle::Rotate, (50.0, -20.0), (95.0, 25.0), DragOptions { snap: true, ..o });
    assert!(near(n[0], (75.0, -25.0), 0.05), "{n:?}");
    // Escalar algo ya girado conserva la esquina opuesta.
    let r = tf::rotate(&q, 0.6);
    let n = tf::drag(&r, Handle::Corner(0), r[0], (r[0].0 - 30.0, r[0].1 - 5.0), DragOptions::default());
    assert!(near(n[2], r[2], 0.01) && tf::is_parallelogram(&n));
    // La perspectiva nunca se cruza sobre sí misma.
    let p = DragOptions { perspective: true, ..Default::default() };
    assert_eq!(tf::drag(&q, Handle::Corner(0), (0.0, 0.0), (300.0, 300.0), p), q);
    assert_eq!(tf::drag_rect(IRect::new(0, 0, 10, 10), Handle::Edge(3), (50, 0)), IRect::new(9, 0, 10, 10));
}

#[test]
fn atajos() {
    use eframe::egui::{Key, Modifiers};
    let c = Modifiers::COMMAND;
    assert_eq!(action_for(Key::Z, c), Some(Action::Undo));
    assert_eq!(action_for(Key::Z, c | Modifiers::SHIFT), Some(Action::Redo));
    assert_eq!(action_for(Key::Y, c), Some(Action::Redo));
    assert_eq!(action_for(Key::Num0, c), Some(Action::Fit));
    assert_eq!(action_for(Key::D, c), Some(Action::Deselect));
    for (k, t) in [(Key::B, Tool::Brush), (Key::E, Tool::Eraser), (Key::G, Tool::Bucket), (Key::L, Tool::Lasso), (Key::V, Tool::Transform), (Key::I, Tool::Picker)] {
        assert_eq!(action_for(k, Modifiers::NONE), Some(Action::Tool(t)));
        assert_ne!(action_for(k, c), Some(Action::Tool(t)));
    }
    assert_eq!(action_for(Key::OpenCurlyBracket, Modifiers::NONE), Some(Action::Smaller));
    assert_eq!(action_for(Key::B, Modifiers::ALT), None);
}

#[test]
fn volver_a_la_galeria_no_pierde_lo_ultimo() {
    let t = Temp::new("volver");
    let mut s = studio(&t);
    s.create("Gato", Document::new(300, 200)).unwrap();
    let Studio { editor: Some(e), prefs, .. } = &mut s else { unreachable!() };
    e.viewport = Viewport { w: 600.0, h: 500.0, ..Default::default() };
    e.fit();
    draw(e, prefs, (30.0, 30.0), (250.0, 150.0));
    // Sale a medio mover, sin aceptar y sin esperar al autoguardado.
    e.set_tool(Tool::Transform);
    let evs = line(e, (140.0, 90.0), (150.0, 100.0));
    e.replay(&evs, &Held::default(), prefs);
    assert_eq!(s.save_state(), SaveState::Pending);
    assert_eq!(s.close_blocking(), Closed::Done);
    assert!(s.editor.is_none());

    let a = s.gallery.list().unwrap().remove(0);
    let d = s.gallery.load(&a).unwrap();
    assert!(d.layers[0].raster.get(150, 100)[3] > 100);
    assert_eq!(d.layers[0].raster.get(31, 31)[3], 0, "quedó movido, como se veía");
}

#[test]
fn autoguarda_tras_la_pausa_y_no_antes() {
    let t = Temp::new("pausa");
    let mut s = studio(&t);
    s.create("Gato", Document::new(300, 200)).unwrap();
    let e = s.editor.as_mut().unwrap();
    e.apply(|d| d.background = Some([1, 2, 3]));
    let t0 = e.last_change;
    assert!(s.tick(t0 + Duration::from_millis(300)).is_some());
    assert_eq!(s.save_state(), SaveState::Pending);
    s.tick(t0 + Duration::from_secs(2));
    assert_ne!(s.save_state(), SaveState::Pending);
    s.saver.flush();
    let a = s.gallery.list().unwrap().remove(0);
    assert_eq!(s.gallery.load(&a).unwrap().background, Some([1, 2, 3]));
    assert_eq!(s.tick(Instant::now()), None, "en reposo no pide volver a llamar");
}

#[test]
fn si_el_disco_falla_el_dibujo_sigue_abierto() {
    let t = Temp::new("falla");
    let mut s = studio(&t);
    s.create("Gato", Document::new(300, 200)).unwrap();
    s.editor.as_mut().unwrap().apply(|d| d.background = Some([1, 2, 3]));
    let g = t.0.join("galeria");
    std::fs::remove_dir_all(&g).unwrap();
    std::fs::write(&g, b"no soy una carpeta").unwrap();
    assert!(matches!(s.close_blocking(), Closed::Failed(_)));
    assert_eq!(s.save_state(), SaveState::Failed);
    assert_eq!(s.editor.as_ref().unwrap().doc.background, Some([1, 2, 3]));
    std::fs::remove_file(&g).unwrap();
    std::fs::create_dir_all(&g).unwrap();
    assert_eq!(s.close_blocking(), Closed::Done);
    assert_eq!(s.gallery.list().unwrap().len(), 1);
}

#[test]
fn pinceles_propios_y_valores_de_fabrica_se_recuerdan() {
    let t = Temp::new("prefs");
    let path = t.0.join("ajustes.json");
    let mut p = Prefs::default();
    let factory = p.brushes.current(BrushMode::Paint);
    p.brushes.edit(BrushMode::Paint, |b| b.size = 77.0);
    p.brushes.save_as(BrushMode::Paint, "Mi favorito");
    p.color = [1, 2, 3];
    p.add_to_palette();
    p.save(&path).unwrap();
    let mut p = Prefs::load(&path);
    let b = p.brushes.current(BrushMode::Paint);
    assert_eq!((b.name.as_str(), b.size, p.color), ("Mi favorito", 77.0, [1, 2, 3]));
    assert!(p.palette.contains(&[1, 2, 3]) && p.brushes.is_own(&b.id));
    p.brushes.select(BrushMode::Paint, &factory.id);
    assert!(p.brushes.is_tweaked(BrushMode::Paint));
    p.brushes.reset(BrushMode::Paint);
    assert_eq!(p.brushes.current(BrushMode::Paint), factory);
    // Un archivo dañado no impide abrir.
    std::fs::write(&path, "{roto").unwrap();
    assert_eq!(Prefs::load(&path).color, Prefs::default().color);
    for m in [BrushMode::Erase, BrushMode::Smudge, BrushMode::Blur] {
        assert_eq!(BrushStore::default().current(m).mode, m);
    }
}

#[test]
fn solo_se_suben_los_tiles_que_cambiaron() {
    let (mut e, mut p) = (editor(1024, 1024), Prefs::default());
    let before = e.doc.clone();
    assert_eq!(dirty_tiles(None, &before).len(), 64);
    assert!(dirty_tiles(Some(&before), &e.doc).is_empty());
    draw(&mut e, &mut p, (20.0, 20.0), (100.0, 60.0));
    assert_eq!(dirty_tiles(Some(&before), &e.doc), vec![(0, 0)]);
    let before = e.doc.clone();
    e.apply(|d| d.layers[0].opacity = 0.5);
    assert_eq!(dirty_tiles(Some(&before), &e.doc).len(), 64);
}

#[test]
fn el_centro_de_la_simetria_solo_se_mueve_con_su_panel_abierto() {
    let (mut e, mut p) = (editor(200, 200), Prefs::default());
    e.guide = Guide::Mirror { cx: 100.0, cy: 100.0, angle: 90.0 };
    draw(&mut e, &mut p, (90.0, 100.0), (40.0, 60.0));
    let r = &e.doc.active_layer().raster;
    assert!(r.get(65, 80)[3] > 100 && r.get(134, 80)[3] > 100, "pinta de los dos lados");
    e.guide_edit = true;
    draw(&mut e, &mut p, (100.0, 100.0), (50.0, 60.0));
    assert!(matches!(e.guide, Guide::Mirror { cx, .. } if (cx - 50.0).abs() < 0.1));
}

#[test]
fn lo_que_cambia_mientras_se_cierra_tambien_se_guarda() {
    let t = Temp::new("cerrando");
    let mut s = studio(&t);
    s.create("Gato", Document::new(300, 200)).unwrap();
    s.editor.as_mut().unwrap().apply(|d| d.background = Some([1, 2, 3]));
    s.begin_close();
    // Los botones de los paneles siguen a la vista mientras dice «Guardando…».
    s.editor.as_mut().unwrap().apply(|d| d.background = Some([7, 8, 9]));
    let r = loop {
        if let Some(r) = s.poll_close() {
            break r;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(r, Closed::Done);
    let a = s.gallery.list().unwrap().remove(0);
    assert_eq!(s.gallery.load(&a).unwrap().background, Some([7, 8, 9]));
}

#[test]
fn dibujar_sin_pausas_tambien_se_guarda() {
    let t = Temp::new("sinpausa");
    let mut s = studio(&t);
    s.create("Gato", Document::new(300, 200)).unwrap();
    let t0 = Instant::now();
    // Un minuto de rayas rápidas: siempre hay un cambio más reciente que la pausa.
    let mut saved = false;
    for i in 1..=120u64 {
        let now = t0 + Duration::from_millis(500 * i);
        let e = s.editor.as_mut().unwrap();
        e.apply(|d| d.background = Some([i as u8, 0, 0]));
        e.last_change = now;
        s.tick(now);
        saved |= s.save_state() != SaveState::Pending;
    }
    assert!(saved);
}

#[test]
fn aceptar_con_la_punta_apoyada_deja_calidad_final() {
    let run = |early: bool| {
        let (mut e, mut p) = (editor(300, 300), Prefs::default());
        draw(&mut e, &mut p, (50.0, 50.0), (120.0, 90.0));
        e.set_tool(Tool::Transform);
        let Mode::Transform(t) = &e.mode else { panic!() };
        let evs = line(&e, t.quad[2], (t.quad[2].0 + 71.0, t.quad[2].1 + 53.0));
        if early {
            e.replay(&evs[..20], &Held::default(), &mut p);
            e.accept();
            e.wait();
        } else {
            let mut evs = evs[..20].to_vec();
            evs.push(PenEvent { phase: PenPhase::Up, ..evs[19] });
            e.replay(&evs, &Held::default(), &mut p);
            e.accept();
            e.wait();
        }
        assert!(matches!(e.mode, Mode::Draw) && matches!(e.drag, Drag::None));
        flatten(&e.doc)
    };
    assert!(run(true) == run(false));
}

#[test]
fn deshacer_no_se_come_la_memoria_con_lienzos_grandes() {
    let mut e = editor(4096, 4096);
    for i in 0..40u8 {
        // Un bote de pintura a lienzo completo: 64 MB nuevos cada vez.
        e.apply(|d| {
            for (x, y) in d.layers[0].raster.tiles_in(d.bounds()) {
                d.layers[0].raster.set_tile(x, y, Some(Arc::new(trazo_core::Tile::empty())));
            }
            d.background = Some([i, 0, 0]);
        });
    }
    let mut steps = 0;
    while e.can_undo() {
        e.undo();
        steps += 1;
    }
    assert!((5..=18).contains(&steps), "{steps} pasos de 64 MB");
}

#[test]
fn la_vista_previa_ubica_y_mueve_la_vista() {
    use trazo_app::model::view::{View, Viewport};
    let doc = (2000, 1000);
    let vp = Viewport { x: 30.0, y: 20.0, w: 800.0, h: 600.0, ppp: 1.5 };
    let mut v = View::default();
    v.fit(&vp, doc);
    assert!(v.visible_quad(&vp, doc).is_none(), "si se ve todo no hay marco");
    v.scale = 4.0;
    v.angle = 0.7;
    v.flip = true;
    v.center_on(&vp, doc, (1500.0, 250.0));
    let c = v.to_canvas(&vp, doc, vp.center());
    assert!((c.0 - 1500.0).abs() < 0.1 && (c.1 - 250.0).abs() < 0.1, "{c:?}");
    let q = v.visible_quad(&vp, doc).expect("de cerca sí hay marco");
    let mid = q.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 / 4.0, a.1 + p.1 / 4.0));
    assert!((mid.0 - 1500.0).abs() < 0.5 && (mid.1 - 250.0).abs() < 0.5, "{mid:?}");
}

#[test]
fn calcar_una_imagen() {
    let mut e = editor(100, 100);
    let hoja = e.doc.active_layer().id;
    let limpio = flatten(&e.doc);
    e.place_trace(50, 25, vec![[200, 0, 0, 255]; 1250]);
    e.accept();
    e.wait();
    // Con la hoja vacía se dibuja en ella misma; la foto entra debajo, tenue y ajustada.
    assert_eq!((e.doc.layers.len(), e.doc.active_layer().id), (2, hoja));
    let l = &e.doc.layers[0];
    assert!(l.trace && l.locked && l.opacity < 0.5);
    assert!(l.raster.get(2, 50)[3] == 255 && l.raster.get(50, 5)[3] == 0);
    // Se ve en pantalla, pero no es parte del dibujo.
    let visto = trazo_core::composite_region(&e.doc, IRect::new(50, 50, 51, 51));
    assert_ne!(visto[0].1[(50 * trazo_core::TILE + 50) as usize], [255; 4]);
    assert_eq!(flatten(&e.doc), limpio);
    assert_eq!(trazo_tools::pick_color(&e.doc, 50, 50, trazo_tools::Reference::Canvas), Some([200, 0, 0]));
    let mut d = e.doc.clone();
    trazo_tools::bucket_fill(&mut d, 50, 50, [0, 0, 255], 1.0, &Default::default());
    assert_eq!(d.active_layer().raster.get(50, 2)[3], 255, "el bote no se detiene en la foto");

    // Moverla no cambia en qué capa se dibuja y se deshace en un paso.
    let antes = e.doc.clone();
    e.move_trace();
    e.set_quad(|_, _| tf::rect_quad(IRect::new(0, 0, 20, 10)));
    e.accept();
    e.wait();
    assert!(e.doc.active_layer().id == hoja && e.doc.layers[0].locked && e.doc.layers[0].raster.get(50, 50)[3] == 0);
    e.undo();
    assert!(same_document(&e.doc, &antes));
    // Cancelar al moverla tampoco deja rastro.
    e.move_trace();
    e.cancel_mode();
    assert!(same_document(&e.doc, &antes) && e.doc.active == antes.active);

    // Otra imagen reemplaza a la primera.
    e.place_trace(10, 10, vec![[0, 9, 0, 255]; 100]);
    e.accept();
    e.wait();
    assert_eq!(e.doc.layers.iter().filter(|l| l.trace).count(), 1);
    e.merge_down();
    assert_eq!(e.doc.layers.len(), 2, "no se funde con el dibujo");
    e.remove_trace();
    assert_eq!((e.doc.layers.len(), e.doc.active_layer().id), (1, hoja));
}

#[test]
fn calcar_sobre_un_dibujo_empezado() {
    let mut e = editor(100, 100);
    e.doc.active_layer_mut().raster.set(5, 5, [9, 9, 9, 255]);
    e.doc.add_layer();
    e.doc.active_layer_mut().clip = true;
    e.doc.active = 0;
    let antes = e.doc.clone();
    e.place_trace(10, 10, vec![[0, 9, 0, 255]; 100]);
    e.cancel_mode();
    assert!(same_document(&e.doc, &antes));
    e.place_trace(10, 10, vec![[0, 9, 0, 255]; 100]);
    e.accept();
    e.wait();
    // Dibujo, su recorte, la foto y una hoja nueva encima.
    let v: Vec<_> = e.doc.layers.iter().map(|l| (l.clip, l.trace)).collect();
    assert_eq!(v, [(false, false), (true, false), (false, true), (false, false)]);
    assert_eq!(e.doc.active, 3);
}
