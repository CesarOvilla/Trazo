//! Comprueba la entrada de pluma en una ventana eframe real de Windows.
//!
//!   sonda ink      inyecta trazos con una pluma sintética de Windows y los compara
//!   sonda wintab   lo mismo con `wintab_falso.dll` (compilar antes con --examples)
//!   sonda libre    ventana para probar a mano con la tableta; resumen al cerrar
//!
//! Imprime una línea por comprobación y sale con 1 si alguna falla.

#[cfg(not(windows))]
fn main() {
    eprintln!("La sonda solo funciona en Windows.");
}

#[cfg(windows)]
fn main() {
    windows::main()
}

#[cfg(windows)]
mod windows {
    use eframe::egui;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{
        path::PathBuf,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::SeqCst},
        },
        thread::sleep,
        time::Duration,
    };
    use trazo_input::{Backend, PenEvent, PenInput, PenPhase, now};
    use windows_sys::Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::ClientToScreen,
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::{
            Controls::*,
            Input::{KeyboardAndMouse::*, Pointer::*},
            WindowsAndMessaging::*,
        },
    };
    use windows_sys::core::{s, w};

    #[derive(Default)]
    struct Registro {
        eventos: Vec<PenEvent>,
        /// Posición (píxeles del área cliente) de cada pulsación que vio egui en el lienzo.
        pulsaciones: Vec<(f32, f32)>,
        /// `pointer_is_pen()` en el cuadro de cada pulsación.
        pluma: Vec<bool>,
        clics_boton: u32,
        secundarios: u32,
        backend: Option<Backend>,
        es_pluma: bool,
        lienzo: [f32; 4],
        boton: [f32; 4],
        cuadros: u32,
        hwnd: usize,
    }

    #[derive(Default)]
    struct Comun {
        r: Mutex<Registro>,
        /// Milisegundos que se bloquea cada cuadro, para forzar a Windows a agrupar lecturas.
        lento: AtomicU32,
        despertares: AtomicUsize,
        terminado: AtomicBool,
        fallas: AtomicU32,
    }

    impl Comun {
        fn comprobar(&self, nombre: &str, bien: bool, detalle: String) {
            println!("{} {nombre}: {detalle}", if bien { "BIEN " } else { "FALLA" });
            if !bien {
                self.fallas.fetch_add(1, SeqCst);
            }
        }
        fn tomar(&self) -> Vec<PenEvent> {
            sleep(Duration::from_millis(250));
            std::mem::take(&mut self.r.lock().unwrap().eventos)
        }
    }

    struct App {
        pen: Option<PenInput>,
        c: Arc<Comun>,
        trazo: Vec<egui::Shape>,
        previo: Option<PenEvent>,
        libre: bool,
        pen_primero: bool,
    }

    pub fn main() {
        let modo = std::env::args().nth(1).unwrap_or_else(|| "libre".into());
        // Como la app: con Vulkan la ventana puede salir en blanco.
        if std::env::var_os("WGPU_BACKEND").is_none() {
            // SAFETY: todavía no hay más hilos.
            unsafe { std::env::set_var("WGPU_BACKEND", "dx12") };
        }
        let c = Arc::new(Comun::default());
        let libre = modo == "libre";
        let mut vista = egui::ViewportBuilder::default().with_position([40.0, 20.0]);
        vista = if libre {
            vista.with_inner_size([1000.0, 700.0])
        } else {
            vista.with_inner_size([520.0, 340.0]).with_always_on_top()
        };
        let opciones = eframe::NativeOptions { viewport: vista, ..Default::default() };
        let cc = c.clone();
        let modo2 = modo.clone();
        let r = eframe::run_native(
            "Sonda de pluma",
            opciones,
            Box::new(move |ctx| {
                let egui_ctx = ctx.egui_ctx.clone();
                let despertar = cc.clone();
                let wake = Box::new(move || {
                    despertar.despertares.fetch_add(1, SeqCst);
                    egui_ctx.request_repaint();
                });
                let dll = (modo2 == "wintab").then(ruta_falsa);
                let pen_primero = modo2 == "ink";
                let pen = PenInput::install_con_wintab(ctx, wake, dll.as_deref());
                if let Ok(RawWindowHandle::Win32(h)) = ctx.window_handle().map(|h| h.as_raw()) {
                    cc.r.lock().unwrap().hwnd = h.hwnd.get() as usize;
                }
                if !libre {
                    let (c, ctx) = (cc.clone(), ctx.egui_ctx.clone());
                    std::thread::spawn(move || {
                        let bien = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            if modo2 == "wintab" { probar_wintab(&c) } else { probar_ink(&c) }
                        }));
                        c.comprobar("guion", bien.is_ok(), "terminó".into());
                        c.terminado.store(true, SeqCst);
                        ctx.request_repaint();
                    });
                }
                Ok(Box::new(App { pen: Some(pen), c: cc, trazo: vec![], previo: None, libre, pen_primero }))
            }),
        );
        c.comprobar("cierre", r.is_ok(), format!("{r:?}"));
        if modo == "wintab" {
            let e = Falsa::cargar().estado();
            c.comprobar("contexto Wintab cerrado", e & 1 == 0, format!("estado {e:#x}"));
        }
        std::process::exit((c.fallas.load(SeqCst) > 0) as i32);
    }

    impl eframe::App for App {
        fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
            let Some(pen) = &mut self.pen else { return };
            let ctx = ui.ctx().clone();
            let eventos = pen.drain();
            let es_pluma = pen.pointer_is_pen();
            let ppp = ctx.pixels_per_point();
            let boton = ui.button("Botón de egui");
            let resp = ui.allocate_response(ui.available_size(), egui::Sense::click_and_drag());
            for e in &eventos {
                if let (Some(a), PenPhase::Move) = (self.previo, e.phase) {
                    let color = if e.eraser { egui::Color32::RED } else { egui::Color32::LIGHT_BLUE };
                    self.trazo.push(egui::Shape::line_segment(
                        [egui::pos2(a.x / ppp, a.y / ppp), egui::pos2(e.x / ppp, e.y / ppp)],
                        (0.5 + e.pressure * 12.0, color),
                    ));
                }
                self.previo = Some(*e);
            }
            ui.painter().extend(self.trazo.iter().cloned());
            if self.libre {
                let u = self.previo;
                let texto = format!(
                    "{:?} · {:.4} · barril {} · goma {}",
                    pen.backend(),
                    u.map_or(0.0, |e| e.pressure),
                    u.is_some_and(|e| e.barrel),
                    u.is_some_and(|e| e.eraser)
                );
                ui.painter().text(resp.rect.left_top(), egui::Align2::LEFT_TOP, texto, egui::FontId::proportional(18.0), egui::Color32::WHITE);
            }
            {
                let mut r = self.c.r.lock().unwrap();
                r.eventos.extend(eventos);
                let px = |r: egui::Rect| [r.left() * ppp, r.top() * ppp, r.width() * ppp, r.height() * ppp];
                (r.boton, r.lienzo) = (px(boton.rect), px(resp.rect));
                r.clics_boton += boton.clicked() as u32;
                r.backend = Some(pen.backend());
                r.es_pluma = es_pluma;
                r.cuadros += 1;
                ctx.input(|i| {
                    for e in &i.events {
                        if let egui::Event::PointerButton { pos, button, pressed: true, .. } = e {
                            if *button == egui::PointerButton::Primary {
                                r.pulsaciones.push((pos.x * ppp, pos.y * ppp));
                                r.pluma.push(es_pluma);
                            } else {
                                r.secundarios += 1;
                            }
                        }
                    }
                });
            }
            if self.libre && ctx.input(|i| i.viewport().close_requested()) {
                self.resumen(pen_backend(&self.c));
            }
            let lento = self.c.lento.load(SeqCst);
            if lento > 0 {
                sleep(Duration::from_millis(lento as u64));
            }
            if self.c.terminado.load(SeqCst) {
                // Los dos órdenes de cierre: la pluma antes que la ventana, y con ella.
                if self.pen_primero {
                    self.pen = None;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn pen_backend(c: &Comun) -> Backend {
        c.r.lock().unwrap().backend.unwrap_or(Backend::None)
    }

    impl App {
        fn resumen(&self, backend: Backend) {
            let r = self.c.r.lock().unwrap();
            let apoyados: Vec<_> =
                r.eventos.iter().filter(|e| matches!(e.phase, PenPhase::Down | PenPhase::Move)).collect();
            let max = apoyados.iter().map(|e| e.pressure).fold(0.0, f32::max);
            let min = apoyados.iter().map(|e| e.pressure).fold(1.0, f32::min);
            let mut niveles: Vec<_> = apoyados.iter().map(|e| e.pressure.to_bits()).collect();
            niveles.sort_unstable();
            niveles.dedup();
            let mut dt: Vec<f64> = r.eventos.windows(2).map(|p| p[1].time - p[0].time).collect();
            dt.sort_by(f64::total_cmp);
            println!("vía: {backend:?} · eventos: {} · con la punta apoyada: {}", r.eventos.len(), apoyados.len());
            println!("presión: {min:.4} a {max:.4} · niveles distintos: {}", niveles.len());
            println!("con decimales: {}", r.eventos.iter().filter(|e| e.x.fract() != 0.0).count());
            println!("separación mediana: {:.2} ms", dt.get(dt.len() / 2).unwrap_or(&0.0) * 1e3);
            println!("botón lateral: {} · goma: {}", r.eventos.iter().any(|e| e.barrel), r.eventos.iter().any(|e| e.eraser));
            for f in [PenPhase::Down, PenPhase::Up, PenPhase::Leave] {
                println!("{f:?}: {}", r.eventos.iter().filter(|e| e.phase == f).count());
            }
            println!("clics en el botón de egui: {} · secundarios: {}", r.clics_boton, r.secundarios);
        }
    }

    // ---- Guiones ----

    #[derive(Clone, Copy)]
    struct Zona {
        origen: (i32, i32),
        lienzo: [f32; 4],
        boton: [f32; 4],
        hwnd: usize,
    }

    fn esperar_ventana(c: &Comun) -> Zona {
        for _ in 0..100 {
            sleep(Duration::from_millis(100));
            let r = c.r.lock().unwrap();
            if r.cuadros > 3 && r.lienzo[3] > 50.0 {
                break;
            }
        }
        sleep(Duration::from_millis(700));
        let r = c.r.lock().unwrap();
        let mut p = POINT::default();
        unsafe {
            SetForegroundWindow(r.hwnd as HWND);
            ClientToScreen(r.hwnd as HWND, &mut p);
        }
        println!("ventana: origen {},{} · lienzo {:?} · botón {:?}", p.x, p.y, r.lienzo, r.boton);
        Zona { origen: (p.x, p.y), lienzo: r.lienzo, boton: r.boton, hwnd: r.hwnd }
    }

    impl Zona {
        /// Punto de pantalla a una fracción del lienzo.
        fn en(&self, fx: f32, fy: f32) -> (i32, i32) {
            let l = self.lienzo;
            (self.origen.0 + (l[0] + l[2] * fx) as i32, self.origen.1 + (l[1] + l[3] * fy) as i32)
        }
        fn centro_boton(&self) -> (i32, i32) {
            let b = self.boton;
            (self.origen.0 + (b[0] + b[2] / 2.0) as i32, self.origen.1 + (b[1] + b[3] / 2.0) as i32)
        }
    }

    struct PlumaSintetica(HSYNTHETICPOINTERDEVICE);

    impl PlumaSintetica {
        fn new() -> Self {
            let d = unsafe { CreateSyntheticPointerDevice(PT_PEN, 1, POINTER_FEEDBACK_DEFAULT) };
            assert!(!d.is_null(), "CreateSyntheticPointerDevice falló");
            Self(d)
        }
        fn poner(&self, (x, y): (i32, i32), flags: u32, presion: u32, pen_flags: u32) -> bool {
            let mut i = POINTER_TYPE_INFO { r#type: PT_PEN, ..Default::default() };
            let mut p = POINTER_PEN_INFO::default();
            p.pointerInfo.pointerType = PT_PEN;
            p.pointerInfo.pointerFlags = flags;
            p.pointerInfo.ptPixelLocation = POINT { x, y };
            p.penMask = 1;
            p.pressure = presion;
            p.penFlags = pen_flags;
            i.Anonymous.penInfo = p;
            unsafe { InjectSyntheticPointerInput(self.0, &i, 1) != 0 }
        }
        fn aire(&self, p: (i32, i32), pf: u32) -> bool {
            self.poner(p, POINTER_FLAG_INRANGE | POINTER_FLAG_UPDATE, 0, pf)
        }
        fn bajar(&self, p: (i32, i32), pr: u32, pf: u32) -> bool {
            self.poner(p, POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT | POINTER_FLAG_DOWN, pr, pf)
        }
        fn mover(&self, p: (i32, i32), pr: u32, pf: u32) -> bool {
            self.poner(p, POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT | POINTER_FLAG_UPDATE, pr, pf)
        }
        fn subir(&self, p: (i32, i32), pf: u32) -> bool {
            self.poner(p, POINTER_FLAG_INRANGE | POINTER_FLAG_UP, 0, pf)
        }
        fn irse(&self, p: (i32, i32)) -> bool {
            self.poner(p, POINTER_FLAG_UPDATE, 0, 0)
        }
        /// Trazo diagonal de `n` lecturas; devuelve lo inyectado con la punta apoyada.
        fn trazo(&self, z: &Zona, n: u32, pausa: Duration, pf: u32) -> Vec<((i32, i32), u32)> {
            let punto = |i: u32| z.en(0.1 + 0.8 * i as f32 / n as f32, 0.2 + 0.6 * i as f32 / n as f32);
            // Una pluma real invertida solo activa ERASER (4) al tocar; en el aire es INVERTED (2).
            let en_aire = pf & !4;
            let mut v = vec![];
            for _ in 0..5 {
                assert!(self.aire(punto(0), en_aire), "no se pudo inyectar");
                sleep(Duration::from_millis(5));
            }
            for i in 0..n {
                let pr = 1 + (i * 1023 / n.max(1));
                let ok = if i == 0 { self.bajar(punto(i), pr, pf) } else { self.mover(punto(i), pr, pf) };
                if ok {
                    v.push((punto(i), pr));
                }
                if !pausa.is_zero() {
                    sleep(pausa);
                }
            }
            self.subir(punto(n), en_aire);
            sleep(Duration::from_millis(5));
            self.aire(punto(n), en_aire);
            sleep(Duration::from_millis(5));
            self.irse(punto(n));
            v
        }
    }

    impl Drop for PlumaSintetica {
        fn drop(&mut self) {
            unsafe { DestroySyntheticPointerDevice(self.0) };
        }
    }

    fn bien_formado(e: &[PenEvent]) -> bool {
        let mut apoyada = false;
        e.iter().all(|e| {
            let ok = matches!(
                (e.phase, apoyada),
                (PenPhase::Down | PenPhase::Hover | PenPhase::Leave, false) | (PenPhase::Move | PenPhase::Up, true)
            );
            apoyada = matches!(e.phase, PenPhase::Down | PenPhase::Move);
            ok
        }) && !apoyada
    }

    fn cuenta(e: &[PenEvent], f: PenPhase) -> usize {
        e.iter().filter(|e| e.phase == f).count()
    }

    fn apoyados(e: &[PenEvent]) -> Vec<PenEvent> {
        e.iter().filter(|e| matches!(e.phase, PenPhase::Down | PenPhase::Move)).copied().collect()
    }

    fn comparar(c: &Comun, nombre: &str, z: &Zona, dado: &[((i32, i32), u32)], e: &[PenEvent]) {
        let a = apoyados(e);
        let esperado: Vec<u32> = dado.iter().map(|d| d.1).collect();
        let recibido: Vec<u32> = a.iter().map(|e| (e.pressure * 1024.0).round() as u32).collect();
        c.comprobar(
            &format!("{nombre}: sin pérdidas, en orden y con su presión"),
            esperado == recibido && !esperado.is_empty(),
            format!("{} inyectadas, {} recibidas", esperado.len(), recibido.len()),
        );
        let error = a
            .iter()
            .zip(dado)
            .map(|(e, d)| {
                let (x, y) = ((d.0.0 - z.origen.0) as f32, (d.0.1 - z.origen.1) as f32);
                (e.x - x).abs().max((e.y - y).abs())
            })
            .fold(0.0, f32::max);
        c.comprobar(&format!("{nombre}: posición"), error <= 1.0, format!("error máximo {error:.3} px"));
        c.comprobar(
            &format!("{nombre}: fases"),
            bien_formado(e) && cuenta(e, PenPhase::Down) == 1 && cuenta(e, PenPhase::Up) == 1 && cuenta(e, PenPhase::Leave) == 1,
            format!(
                "Down {} Up {} Leave {} Hover {}",
                cuenta(e, PenPhase::Down),
                cuenta(e, PenPhase::Up),
                cuenta(e, PenPhase::Leave),
                cuenta(e, PenPhase::Hover)
            ),
        );
        let ordenado = e.windows(2).all(|p| p[0].time <= p[1].time);
        let dur = a.last().zip(a.first()).map_or(0.0, |(u, p)| u.time - p.time);
        c.comprobar(
            &format!("{nombre}: tiempos"),
            ordenado && e.iter().all(|e| e.time > 0.0 && e.time <= now()),
            format!("trazo de {:.1} ms", dur * 1e3),
        );
    }

    fn probar_ink(c: &Comun) {
        let z = esperar_ventana(c);
        let hwnd = z.hwnd as HWND;
        let gestos = unsafe { SendMessageW(hwnd, 0x02CC, 0, 0) };
        let prop = unsafe { GetPropW(hwnd, w!("MicrosoftTabletPenServiceProperty")) } as usize;
        c.comprobar("gestos desactivados", gestos & 0x10001 == 0x10001 && prop == gestos as usize, format!("{gestos:#x}"));
        let apagados = (2..=6).all(|f| {
            let (mut v, mut n) = (1i32, 4u32);
            unsafe { GetWindowFeedbackSetting(hwnd, f, 0, &mut n, (&raw mut v).cast()) != 0 && v == 0 }
        });
        c.comprobar("efectos visuales desactivados", apagados, "pluma".into());

        let pluma = PlumaSintetica::new();
        let dado = pluma.trazo(&z, 200, Duration::from_millis(4), 0);
        let e = c.tomar();
        comparar(c, "trazo normal", &z, &dado, &e);
        let b = pen_backend(c);
        c.comprobar("vía", b == Backend::Ink, format!("{b:?}"));

        c.lento.store(60, SeqCst);
        let antes = c.r.lock().unwrap().cuadros;
        let dado = pluma.trazo(&z, 400, Duration::from_millis(1), 0);
        let e = c.tomar();
        let cuadros = c.r.lock().unwrap().cuadros - antes;
        c.lento.store(0, SeqCst);
        comparar(c, "interfaz bloqueada 60 ms por cuadro", &z, &dado, &e);
        println!("      {cuadros} cuadros para {} lecturas", dado.len());

        let dado = pluma.trazo(&z, 30, Duration::from_millis(4), 1);
        let e = c.tomar();
        comparar(c, "botón lateral", &z, &dado, &e);
        c.comprobar("botón lateral visto", apoyados(&e).iter().all(|e| e.barrel && !e.eraser), "todas las lecturas".into());

        let dado = pluma.trazo(&z, 30, Duration::from_millis(4), 2 | 4);
        let e = c.tomar();
        comparar(c, "goma", &z, &dado, &e);
        let a = apoyados(&e);
        c.comprobar(
            "goma vista",
            a.iter().all(|e| e.eraser && !e.barrel),
            format!("goma {} · barril {} · de {}", a.iter().filter(|e| e.eraser).count(), a.iter().filter(|e| e.barrel).count(), a.len()),
        );

        // Pulsar y mantener: ni clic secundario ni trazo cortado.
        let sec = c.r.lock().unwrap().secundarios;
        let p = z.en(0.5, 0.5);
        pluma.aire(p, 0);
        pluma.bajar(p, 500, 0);
        for _ in 0..60 {
            sleep(Duration::from_millis(30));
            pluma.mover(p, 500, 0);
        }
        pluma.subir(p, 0);
        pluma.irse(p);
        let e = c.tomar();
        let sec = c.r.lock().unwrap().secundarios - sec;
        c.comprobar("pulsar y mantener", sec == 0 && cuenta(&e, PenPhase::Down) == 1 && bien_formado(&e), format!("{sec} clics secundarios"));

        // Clic con la pluma en un botón de egui.
        let clics = c.r.lock().unwrap().clics_boton;
        let p = z.centro_boton();
        for _ in 0..3 {
            for _ in 0..4 {
                pluma.aire(p, 0);
                sleep(Duration::from_millis(15));
            }
            pluma.bajar(p, 400, 0);
            for _ in 0..4 {
                sleep(Duration::from_millis(15));
                pluma.mover(p, 400, 0);
            }
            pluma.subir(p, 0);
            sleep(Duration::from_millis(15));
            pluma.irse(p);
            sleep(Duration::from_millis(400));
        }
        let e = c.tomar();
        let clics = c.r.lock().unwrap().clics_boton - clics;
        c.comprobar("egui recibe el clic de la pluma", clics == 3 && cuenta(&e, PenPhase::Down) == 3, format!("{clics} clics de 3"));

        // La pluma sale de la ventana sin alejarse de la tableta.
        pluma.aire(z.en(0.5, 0.5), 0);
        sleep(Duration::from_millis(30));
        pluma.aire((z.origen.0 + 560, z.origen.1 + 100), 0);
        sleep(Duration::from_millis(30));
        pluma.irse((z.origen.0 + 560, z.origen.1 + 100));
        let e = c.tomar();
        c.comprobar("salir de la ventana", e.last().is_some_and(|e| e.phase == PenPhase::Leave), format!("{} Leave", cuenta(&e, PenPhase::Leave)));

        raton_real(c, &z);
        println!("      avisos de `wake`: {}", c.despertares.load(SeqCst));
    }

    fn raton(p: (i32, i32), flags: u32) {
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let mut i = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
        i.Anonymous.mi = MOUSEINPUT {
            dx: (p.0 * 65536 + 32768) / w,
            dy: (p.1 * 65536 + 32768) / h,
            dwFlags: MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_MOVE | flags,
            ..Default::default()
        };
        unsafe { SendInput(1, &i, size_of::<INPUT>() as i32) };
    }

    fn raton_real(c: &Comun, z: &Zona) {
        sleep(Duration::from_millis(400));
        c.tomar();
        let antes = c.r.lock().unwrap().pulsaciones.len();
        raton(z.en(0.3, 0.3), 0);
        sleep(Duration::from_millis(50));
        raton(z.en(0.3, 0.3), MOUSEEVENTF_LEFTDOWN);
        sleep(Duration::from_millis(80));
        raton(z.en(0.4, 0.3), 0);
        sleep(Duration::from_millis(50));
        raton(z.en(0.4, 0.3), MOUSEEVENTF_LEFTUP);
        let e = c.tomar();
        let r = c.r.lock().unwrap();
        c.comprobar(
            "el ratón real no se confunde con la pluma",
            r.pulsaciones.len() == antes + 1 && r.pluma.last() == Some(&false) && e.is_empty(),
            format!("{} pulsaciones, {} eventos de pluma", r.pulsaciones.len() - antes, e.len()),
        );
    }

    // ---- Wintab con la biblioteca falsa ----

    fn ruta_falsa() -> PathBuf {
        std::env::current_exe().unwrap().with_file_name("wintab_falso.dll")
    }

    struct Falsa {
        paquete: unsafe extern "system" fn(i32, i32, u32, u32, u32),
        proximidad: unsafe extern "system" fn(i32),
        estado: unsafe extern "system" fn() -> u32,
    }

    #[allow(clippy::missing_transmute_annotations)]
    impl Falsa {
        fn cargar() -> Self {
            let ruta: Vec<u16> = ruta_falsa().to_string_lossy().encode_utf16().chain([0]).collect();
            unsafe {
                let l = LoadLibraryW(ruta.as_ptr());
                assert!(!l.is_null(), "falta wintab_falso.dll: cargo build -p trazo-input --examples");
                Self {
                    paquete: std::mem::transmute(GetProcAddress(l, s!("falso_paquete")).unwrap()),
                    proximidad: std::mem::transmute(GetProcAddress(l, s!("falso_proximidad")).unwrap()),
                    estado: std::mem::transmute(GetProcAddress(l, s!("falso_estado")).unwrap()),
                }
            }
        }
        fn estado(&self) -> u32 {
            unsafe { (self.estado)() }
        }
    }

    /// Cuentas de la tableta para un punto de pantalla, con decimales de píxel.
    fn cuentas((x, y): (f64, f64)) -> (i32, i32) {
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN) as f64, GetSystemMetrics(SM_CYSCREEN) as f64) };
        ((x / w * 21200.0).round() as i32, 13199 - (y / h * 13200.0).round() as i32)
    }

    /// Como un driver Wintab: cada lectura es un paquete y además mueve el ratón del sistema.
    fn trazo_wintab(f: &Falsa, z: &Zona, n: u32, cursor: u32) -> Vec<((f64, f64), u32)> {
        let punto = |i: u32| {
            let t = i as f64 / n as f64;
            let (a, b) = (z.en(0.1, 0.2), z.en(0.9, 0.8));
            (a.0 as f64 + (b.0 - a.0) as f64 * t, a.1 as f64 + (b.1 - a.1) as f64 * t)
        };
        let entero = |p: (f64, f64)| (p.0 as i32, p.1 as i32);
        let mut v = vec![];
        unsafe {
            (f.proximidad)(1);
            for _ in 0..10 {
                let (x, y) = cuentas(punto(0));
                raton(entero(punto(0)), 0);
                (f.paquete)(x, y, 0, 0, cursor);
                sleep(Duration::from_millis(5));
            }
            for i in 0..n {
                let (x, y) = cuentas(punto(i));
                let pr = 1 + i * 8190 / n;
                raton(entero(punto(i)), if i == 0 { MOUSEEVENTF_LEFTDOWN } else { 0 });
                (f.paquete)(x, y, pr, 1, cursor);
                v.push((punto(i), pr));
                sleep(Duration::from_millis(3));
            }
            let (x, y) = cuentas(punto(n));
            raton(entero(punto(n)), MOUSEEVENTF_LEFTUP);
            (f.paquete)(x, y, 0, 0, cursor);
            sleep(Duration::from_millis(10));
            (f.proximidad)(0);
        }
        v
    }

    fn comparar_wintab(c: &Comun, nombre: &str, z: &Zona, dado: &[((f64, f64), u32)], e: &[PenEvent]) {
        let a = apoyados(e);
        let iguales = a.len() == dado.len()
            && a.iter().zip(dado).all(|(e, d)| (e.pressure * 8191.0).round() as u32 == d.1);
        c.comprobar(&format!("{nombre}: sin pérdidas y con 8192 niveles"), iguales, format!("{} enviadas, {} recibidas", dado.len(), a.len()));
        let error = a
            .iter()
            .zip(dado)
            .map(|(e, d)| {
                (e.x as f64 - (d.0.0 - z.origen.0 as f64)).abs().max((e.y as f64 - (d.0.1 - z.origen.1 as f64)).abs())
            })
            .fold(0.0, f64::max);
        c.comprobar(&format!("{nombre}: decimales de píxel"), error < 0.05, format!("error máximo {error:.4} px"));
        c.comprobar(
            &format!("{nombre}: fases"),
            bien_formado(e) && cuenta(e, PenPhase::Down) == 1 && cuenta(e, PenPhase::Leave) == 1,
            format!("Down {} Up {} Leave {}", cuenta(e, PenPhase::Down), cuenta(e, PenPhase::Up), cuenta(e, PenPhase::Leave)),
        );
    }

    fn probar_wintab(c: &Comun) {
        let z = esperar_ventana(c);
        let f = Falsa::cargar();
        c.comprobar("contexto Wintab abierto", f.estado() & 1 == 1, format!("estado {:#x}", f.estado()));

        let dado = trazo_wintab(&f, &z, 200, 0);
        let e = c.tomar();
        comparar_wintab(c, "primer trazo", &z, &dado, &e);
        let b = pen_backend(c);
        c.comprobar("vía", b == Backend::Wintab, format!("{b:?}"));
        {
            let r = c.r.lock().unwrap();
            c.comprobar(
                "el ratón que mueve la pluma se reconoce como pluma",
                r.pulsaciones.len() == 1 && r.pluma == [true],
                format!("{:?}", r.pluma),
            );
        }
        let dado = trazo_wintab(&f, &z, 100, 1);
        let e = c.tomar();
        comparar_wintab(c, "goma", &z, &dado, &e);
        c.comprobar("goma vista", apoyados(&e).iter().all(|e| e.eraser), "por nombre de cursor".into());

        raton_real(c, &z);

        // Casilla «Enable Windows Ink» marcada: el driver sigue sirviendo Wintab a la vez.
        let pluma = PlumaSintetica::new();
        let mut dado = vec![];
        for i in 0..150u32 {
            let p = z.en(0.1 + i as f32 / 200.0, 0.5);
            let (x, y) = cuentas((p.0 as f64, p.1 as f64));
            let pr = if (10..140).contains(&i) { 1 + i * 6 } else { 0 };
            unsafe { (f.paquete)(x, y, pr * 8, (pr > 0) as u32, 0) };
            match i {
                10 => pluma.bajar(p, pr, 0),
                11..140 => pluma.mover(p, pr, 0),
                140 => pluma.subir(p, 0),
                _ => pluma.aire(p, 0),
            };
            if pr > 0 {
                dado.push((p, pr));
            }
            sleep(Duration::from_millis(4));
        }
        pluma.irse(z.en(0.8, 0.5));
        let mut e = c.tomar();
        // Las lecturas en el aire previas a que Ink aparezca pueden ser de Wintab.
        let corte = e.iter().position(|e| e.phase == PenPhase::Leave).filter(|&i| i < 20).map_or(0, |i| i + 1);
        e.drain(..corte);
        comparar(c, "las dos vías a la vez: solo Ink", &z, &dado, &e);
        let b = pen_backend(c);
        c.comprobar("vía tras aparecer Ink", b == Backend::Ink, format!("{b:?}"));
        c.comprobar("cola Wintab sin pérdidas", f.estado() >> 8 == 0, format!("{} perdidos", f.estado() >> 8));
    }
}
