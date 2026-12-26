use trazo_input::{Backend, PenEvent, PenPhase::*, logica::*};

fn l(x: f32, pressure: f32, time: f64) -> Lectura {
    Lectura {
        x,
        y: 0.0,
        pressure,
        tilt_x: 0.0,
        tilt_y: 0.0,
        contact: pressure > 0.0,
        barrel: false,
        eraser: false,
        time,
    }
}

fn fases(e: &[PenEvent]) -> Vec<trazo_input::PenPhase> {
    e.iter().map(|e| e.phase).collect()
}

#[test]
fn trazo_ink_completo() {
    let mut a = Arbitro::default();
    for (i, p) in [0.0, 0.2, 0.6, 0.0, 0.0].into_iter().enumerate() {
        a.ink(l(i as f32, p, i as f64), i as f64);
    }
    a.ink_salir();
    let e = a.drain(9.0);
    assert_eq!(fases(&e), [Hover, Down, Move, Up, Hover, Leave]);
    assert_eq!(e[2].pressure, 0.6);
    assert_eq!(a.backend(), Backend::Ink);
    assert!(a.drain(9.0).is_empty());
}

#[test]
fn salir_o_cancelar_con_la_punta_apoyada_cierra_el_trazo() {
    let mut a = Arbitro::default();
    a.ink(l(0.0, 0.5, 0.0), 0.0);
    a.ink_levantar();
    a.ink_salir();
    assert_eq!(fases(&a.drain(1.0)), [Down, Up, Leave]);
}

#[test]
fn el_tiempo_no_retrocede() {
    let mut a = Arbitro::default();
    a.ink(l(0.0, 0.5, 2.0), 2.0);
    a.ink(l(1.0, 0.5, 1.5), 2.0);
    let e = a.drain(3.0);
    assert_eq!(e[1].time, 2.0);
}

#[test]
fn wintab_sin_ink_entrega_el_primer_trazo_entero() {
    let mut a = Arbitro::default();
    a.wintab(l(0.0, 0.0, 0.0), true, 0.0);
    a.wintab(l(1.0, 0.1, 0.01), true, 0.01);
    a.wintab(l(2.0, 0.2, 0.02), true, 0.02);
    assert_eq!(a.backend(), Backend::None);
    assert!(a.puntero_es_pluma(0.02), "la app no debe dibujar con el ratón mientras se decide");
    assert!(a.drain(0.03).is_empty());
    a.wintab(l(3.0, 0.3, 0.07), true, 0.07);
    a.wintab(l(4.0, 0.0, 0.08), true, 0.08);
    let e = a.drain(0.08);
    assert_eq!(fases(&e), [Down, Move, Move, Up]);
    assert_eq!(e.iter().map(|e| e.x).collect::<Vec<_>>(), [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(a.backend(), Backend::Wintab);
}

#[test]
fn un_toque_wintab_breve_no_se_pierde() {
    let mut a = Arbitro::default();
    a.wintab(l(1.0, 0.4, 0.0), true, 0.0);
    a.wintab(l(1.0, 0.0, 0.01), true, 0.01);
    a.wintab_salir(0.02);
    assert!(a.esperando());
    assert_eq!(fases(&a.drain(0.1)), [Down, Up]);
}

#[test]
fn si_la_pluma_se_va_durante_la_espera_el_trazo_se_cierra() {
    let mut a = Arbitro::default();
    a.wintab(l(1.0, 0.4, 0.0), true, 0.0);
    a.wintab_salir(0.02);
    assert_eq!(fases(&a.drain(0.1)), [Down, Up]);
}

#[test]
fn con_las_dos_vias_solo_sale_ink() {
    // Wintab llega antes que Ink en cada paso: el peor orden.
    let mut a = Arbitro::default();
    for i in 0..400 {
        let t = i as f64 * 0.005;
        let p = if i % 100 < 10 { 0.0 } else { 0.5 };
        a.wintab(l(1000.0 + i as f32, p, t), true, t);
        a.ink(l(i as f32, p, t), t + 0.001);
    }
    let e = a.drain(2.0);
    assert_eq!(e.len(), 400);
    assert!(e.iter().all(|e| e.x < 1000.0));
}

#[test]
fn ink_corta_un_trazo_wintab_en_curso() {
    let mut a = Arbitro::default();
    a.wintab(l(1.0, 0.4, 0.0), true, 0.0);
    a.wintab(l(2.0, 0.4, 0.1), true, 0.1);
    a.ink(l(3.0, 0.5, 0.11), 0.11);
    a.wintab(l(4.0, 0.4, 0.12), true, 0.12);
    assert_eq!(fases(&a.drain(0.2)), [Down, Move, Up, Leave, Down]);
    assert_eq!(a.backend(), Backend::Ink);
}

#[test]
fn wintab_releva_a_ink_solo_tras_silencio() {
    let mut a = Arbitro::default();
    a.ink(l(0.0, 0.0, 0.0), 0.0);
    a.ink_salir();
    a.drain(0.0);
    a.wintab(l(1.0, 0.4, 0.5), true, 0.5);
    a.wintab(l(1.0, 0.4, 1.4), true, 1.4);
    a.wintab(l(1.0, 0.0, 1.5), true, 1.5);
    assert!(a.drain(1.5).is_empty(), "un trazo que empezó con Ink reciente no cuenta");
    a.wintab(l(1.0, 0.4, 5.0), true, 5.0);
    a.wintab(l(2.0, 0.4, 5.31), true, 5.31);
    assert_eq!(fases(&a.drain(5.4)), [Down, Move]);
    assert_eq!(a.backend(), Backend::Wintab);
}

#[test]
fn wintab_fuera_de_la_ventana_no_dibuja() {
    let mut a = Arbitro::default();
    a.wintab(l(1.0, 0.4, 0.0), false, 0.0);
    a.wintab(l(2.0, 0.4, 0.2), true, 0.2);
    a.wintab(l(2.0, 0.0, 0.3), true, 0.3);
    assert!(a.drain(1.0).is_empty());
    // Empezar dentro y salir sigue siendo el mismo trazo.
    a.wintab(l(3.0, 0.4, 1.0), true, 1.0);
    a.wintab(l(4.0, 0.4, 1.1), false, 1.1);
    a.wintab(l(5.0, 0.0, 1.2), false, 1.2);
    assert_eq!(fases(&a.drain(1.3)), [Down, Move, Up, Leave]);
}

#[test]
fn distingue_el_raton_de_la_pluma() {
    let mut a = Arbitro::default();
    a.boton_raton(0.0);
    assert!(!a.puntero_es_pluma(0.0), "sin tableta es el ratón");

    // Pluma Wintab: el clic puede llegar un poco antes que la presión.
    a.wintab(l(0.0, 0.0, 1.0), true, 1.0);
    a.boton_raton(1.01);
    assert!(a.puntero_es_pluma(1.02));
    a.wintab(l(0.0, 0.5, 1.03), true, 1.03);
    assert!(a.puntero_es_pluma(1.5));

    // Pluma olvidada sobre la tableta y clic del ratón: nunca llega presión.
    let mut a = Arbitro::default();
    a.wintab(l(0.0, 0.0, 1.0), true, 1.0);
    a.boton_raton(1.01);
    assert!(!a.puntero_es_pluma(1.3));

    // Con Ink todo clic de ratón es del ratón.
    a.ink(l(0.0, 0.5, 2.0), 2.0);
    assert!(a.puntero_es_pluma(2.0));
    a.boton_raton(2.1);
    assert!(!a.puntero_es_pluma(2.1));
}

#[test]
fn presion_normalizada() {
    assert_eq!(presion_ink(0), 0.0);
    assert_eq!(presion_ink(512), 0.5);
    assert_eq!(presion_ink(4000), 1.0);
    assert_eq!(presion_wintab(8191, 0, 8191), 1.0);
    assert!((presion_wintab(4096, 0, 8191) - 0.5).abs() < 1e-3);
    assert_eq!(presion_wintab(100, 100, 1123), 0.0);
    assert_eq!(presion_wintab(5, 0, 0), 0.0);
    // Los 8192 niveles se conservan.
    assert!(presion_wintab(4001, 0, 8191) > presion_wintab(4000, 0, 8191));
}

#[test]
fn himetrico_conserva_decimales_en_el_segundo_monitor() {
    let disp = Rect { x: 0.0, y: 0.0, w: 10600.0, h: 6600.0 };
    let pant = Rect { x: -1920.0, y: 200.0, w: 1920.0, h: 1080.0 };
    let (x, y) = himetrico_a_pantalla((5303, 3301), (-960, 740), disp, pant);
    assert!((x - (-1920.0 + 5303.0 * 1920.0 / 10600.0)).abs() < 1e-9 && x.fract() != 0.0);
    assert!((y - (200.0 + 3301.0 * 1080.0 / 6600.0)).abs() < 1e-9);
    // Si no concuerda con el píxel de Windows, manda el píxel.
    assert_eq!(himetrico_a_pantalla((5303, 3301), (100, 100), disp, pant), (100.0, 100.0));
    let vacio = Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
    assert_eq!(himetrico_a_pantalla((1, 1), (7, 8), vacio, pant), (7.0, 8.0));
}

const PRINCIPAL: Rect = Rect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 };
const SEGUNDO: Rect = Rect { x: 1920.0, y: 0.0, w: 2560.0, h: 1440.0 };

#[test]
fn wintab_invierte_y_conserva_decimales() {
    let m = Mapa::new((21200, 13200), vec![PRINCIPAL]);
    let (x, y) = m.pantalla(0, 13199, (0, 0));
    assert_eq!((x, y), (0.0, 0.0));
    let (x, y) = m.pantalla(10601, 0, (0, 0));
    assert!((x - 960.0906).abs() < 1e-3 && y > 1079.0 && y < 1080.0);
}

#[test]
fn wintab_corrige_el_monitor_siguiendo_al_cursor() {
    let mut m = Mapa::new((21200, 13200), vec![PRINCIPAL, SEGUNDO]);
    let real = Mapa::new((21200, 13200), vec![SEGUNDO]);
    for i in 0..10 {
        let (x, y) = (5000 + i * 100, 6000);
        let p = real.pantalla(x, y, (0, 0));
        m.observar(x, y, (p.0 as i32, p.1 as i32));
    }
    assert_eq!(m.pantalla(9000, 9000, (0, 0)), real.pantalla(9000, 9000, (0, 0)));
}

#[test]
fn wintab_con_area_desconocida_usa_el_cursor() {
    let mut m = Mapa::new((21200, 13200), vec![PRINCIPAL, SEGUNDO]);
    for i in 0..10 {
        m.observar(100 + i, 100, (1500, 100));
    }
    assert_eq!(m.pantalla(100, 100, (1500, 100)), (1500.0, 100.0));
}

#[test]
fn un_retraso_normal_del_cursor_no_cambia_el_mapa() {
    let mut m = Mapa::new((21200, 13200), vec![PRINCIPAL, SEGUNDO]);
    let antes = m.pantalla(9000, 9000, (0, 0));
    for i in 0..30 {
        let p = Mapa::new((21200, 13200), vec![PRINCIPAL]).pantalla(i * 400, 6000, (0, 0));
        m.observar(i * 400, 6000, (p.0 as i32 - 40, p.1 as i32));
    }
    assert_eq!(m.pantalla(9000, 9000, (0, 0)), antes);
}

#[test]
fn reloj_wintab_en_la_base_de_now() {
    let mut r = RelojPaquetes::default();
    assert_eq!(r.convertir(5000, 1.0), 1.0);
    // Un paquete que se atendió tarde conserva su separación real.
    assert!((r.convertir(5005, 1.04) - 1.005).abs() < 1e-9);
    assert!((r.convertir(5010, 1.04) - 1.010).abs() < 1e-9);
    // Reloj reiniciado: nunca queda en el futuro ni muy atrás.
    assert!((r.convertir(3, 2.0) - 2.0).abs() < 1e-9);
    assert!((r.convertir(9000, 2.5) - 2.5).abs() < 1e-9);
}

/// Lecturas de Ink cada 5 ms: (contacto, presión) y cuántas seguidas.
fn ink(tramos: &[(bool, f32, usize)]) -> Vec<PenEvent> {
    let (mut a, mut t) = (Arbitro::default(), 0.0);
    for &(contact, p, n) in tramos {
        for _ in 0..n {
            a.ink(Lectura { contact, ..l(0.0, p, t) }, t);
            t += 0.005;
        }
    }
    a.drain(t)
}

fn cuenta(e: &[PenEvent], f: trazo_input::PenPhase) -> usize {
    e.iter().filter(|e| e.phase == f).count()
}

#[test]
fn el_boton_de_arriba_no_pinta_en_el_aire() {
    let e = ink(&[(false, 0.0, 5), (true, 0.0, 60), (false, 0.0, 5)]);
    assert!(e.iter().all(|e| e.phase == Hover));
    assert!(e[40].eraser, "se avisa de la goma antes de apoyar");
    assert!(!e.last().unwrap().eraser);
}

#[test]
fn con_el_boton_de_arriba_la_punta_borra_y_deja_de_borrar_al_levantarla() {
    let e = ink(&[(true, 0.0, 40), (true, 0.4, 30), (true, 0.0, 40), (true, 0.4, 10), (false, 0.0, 1), (true, 0.4, 10)]);
    let bajadas: Vec<_> = e.iter().filter(|e| e.phase == Down).map(|e| e.eraser).collect();
    assert_eq!(bajadas, [true, true, false], "al soltar el botón vuelve a pintar");
    assert_eq!(cuenta(&e, Up), 2);
}

#[test]
fn apretarlo_a_medio_trazo_no_sigue_pintando_al_levantar() {
    let e = ink(&[(true, 0.4, 20), (true, 0.0, 100), (false, 0.0, 2)]);
    assert_eq!((cuenta(&e, Down), cuenta(&e, Up)), (1, 1));
    assert!(cuenta(&e, Move) < 35);
}

#[test]
fn un_trazo_suave_con_lecturas_en_cero_sigue_siendo_un_trazo() {
    let e = ink(&[(false, 0.0, 3), (true, 0.0, 3), (true, 0.01, 20), (true, 0.0, 5), (true, 0.01, 20), (false, 0.0, 1)]);
    assert_eq!((cuenta(&e, Down), cuenta(&e, Up)), (1, 1));
    assert!(e.iter().all(|e| !e.eraser));
}
