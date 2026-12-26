//! Enganche de la ventana. Una subclase ve los mensajes antes que winit, los lee sin
//! consumirlos y los deja pasar: winit los convierte en `Touch` y así egui recibe la pluma
//! como puntero normal. winit descarta el historial al terminar cada mensaje
//! (`SkipPointerFrameMessages`), por eso la lectura va antes de `DefSubclassProc`.
mod wintab;

use crate::logica::{Arbitro, Lectura, Mapa, Rect, RelojPaquetes, himetrico_a_pantalla, presion_ink};
use crate::{Backend, PenEvent, now};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    ptr::null_mut,
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{ClientToScreen, EnumDisplayMonitors, HDC, HMONITOR},
    System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
    UI::{
        Controls::{
            FEEDBACK_PEN_BARRELVISUALIZATION, FEEDBACK_PEN_DOUBLETAP, FEEDBACK_PEN_PRESSANDHOLD,
            FEEDBACK_PEN_RIGHTTAP, FEEDBACK_PEN_TAP, SetWindowFeedbackSetting,
        },
        Input::Pointer::{
            GetPointerDeviceRects, GetPointerPenInfoHistory, GetPointerType, POINTER_FLAG_CANCELED,
            POINTER_FLAG_INCONTACT, POINTER_PEN_INFO,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
use windows_sys::core::w;
use wintab::{Paquete, Wintab};

const ID_SUBCLASE: usize = 0x5452_415A;
const TIMER_ESPERA: usize = 0x5452_0001;
const TIMER_WINTAB: usize = 0x5452_0002;
const WM_DEVICECHANGE: u32 = 0x0219;
const WM_TABLET_QUERYSYSTEMGESTURESTATUS: u32 = 0x02CC;
/// Pulsar y mantener, retroalimentación de toque y de botón lateral, cambio a panel táctil,
/// flicks (y sus teclas de respaldo) y desplazamiento suave.
const GESTOS_DESACTIVADOS: u32 = 0x1 | 0x8 | 0x10 | 0x100 | 0x200 | 0x8000 | 0x1_0000 | 0x8_0000 | 0x10_0000;
const PEN_FLAG_BARREL: u32 = 1;
const PEN_FLAG_INVERTED: u32 = 2;
const PEN_FLAG_ERASER: u32 = 4;
const PEN_MASK_PRESSURE: u32 = 1;

struct Compartido {
    hwnd: HWND,
    wake: Box<dyn Fn() + Send + Sync>,
    dll: Option<PathBuf>,
    enganchado: Cell<bool>,
    estado: RefCell<Estado>,
    fin_de_sesion: RefCell<Option<Box<dyn Fn()>>>,
}

struct Estado {
    arbitro: Arbitro,
    /// Puntero Ink que se está siguiendo.
    pluma: Option<u32>,
    historial: Vec<POINTER_PEN_INFO>,
    frecuencia: f64,
    wintab: Option<TabletaWintab>,
    /// Con `TRAZO_PLUMA`: últimas señales crudas anotadas, para diagnosticar plumas.
    diagnostico: Option<[u32; 4]>,
}

struct TabletaWintab {
    ctx: Wintab,
    mapa: Mapa,
    reloj: RelojPaquetes,
    paquetes: Vec<Paquete>,
}

pub struct Enganche(Option<Rc<Compartido>>);

impl Enganche {
    pub fn new(
        window: &impl HasWindowHandle,
        wake: Box<dyn Fn() + Send + Sync>,
        wintab: Option<&Path>,
    ) -> Self {
        now();
        let hwnd = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get() as HWND,
            _ => return Self(None),
        };
        let mut f = 0i64;
        unsafe { QueryPerformanceFrequency(&mut f) };
        let c = Rc::new(Compartido {
            hwnd,
            wake,
            dll: wintab.map(Path::to_owned),
            enganchado: Cell::new(false),
            estado: RefCell::new(Estado {
                arbitro: Arbitro::default(),
                pluma: None,
                historial: vec![],
                frecuencia: f.max(1) as f64,
                wintab: None,
                diagnostico: std::env::var_os("TRAZO_PLUMA").map(|_| [u32::MAX; 4]),
            }),
            fin_de_sesion: RefCell::new(None),
        });
        let refdata = Rc::into_raw(c.clone());
        if unsafe { SetWindowSubclass(hwnd, Some(procedimiento), ID_SUBCLASE, refdata as usize) } == 0 {
            drop(unsafe { Rc::from_raw(refdata) });
            return Self(None);
        }
        c.enganchado.set(true);
        ajustar_ventana(hwnd);
        c.abrir_wintab();
        Self(Some(c))
    }

    pub fn drain(&mut self) -> Vec<PenEvent> {
        self.con_estado(|e| e.arbitro.drain(now())).unwrap_or_default()
    }

    pub fn backend(&self) -> Backend {
        self.con_estado(|e| e.arbitro.backend()).unwrap_or(Backend::None)
    }

    pub fn pointer_is_pen(&self) -> bool {
        self.con_estado(|e| e.arbitro.puntero_es_pluma(now())).unwrap_or(false)
    }

    pub fn on_session_end(&mut self, f: Box<dyn Fn()>) {
        if let Some(mut g) = self.0.as_ref().and_then(|c| c.fin_de_sesion.try_borrow_mut().ok()) {
            *g = Some(f);
        }
    }

    fn con_estado<R>(&self, f: impl FnOnce(&mut Estado) -> R) -> Option<R> {
        let mut e = self.0.as_ref()?.estado.try_borrow_mut().ok()?;
        Some(f(&mut e))
    }
}

impl Drop for Enganche {
    fn drop(&mut self) {
        if let Some(c) = &self.0 {
            c.soltar();
        }
    }
}

/// Todo afecta solo a esta ventana. Las propiedades se quitan en `soltar`.
fn ajustar_ventana(hwnd: HWND) {
    unsafe {
        SetPropW(hwnd, w!("MicrosoftTabletPenServiceProperty"), GESTOS_DESACTIVADOS as usize as _);
        let no = 0i32;
        for efecto in EFECTOS {
            SetWindowFeedbackSetting(hwnd, efecto, 0, 4, (&raw const no).cast());
        }
    }
}

const EFECTOS: [i32; 5] = [
    FEEDBACK_PEN_BARRELVISUALIZATION,
    FEEDBACK_PEN_TAP,
    FEEDBACK_PEN_DOUBLETAP,
    FEEDBACK_PEN_PRESSANDHOLD,
    FEEDBACK_PEN_RIGHTTAP,
];

impl Compartido {
    /// Idempotente: la llaman el `Drop` y la destrucción de la ventana, en cualquier orden.
    fn soltar(&self) {
        if !self.enganchado.replace(false) {
            return;
        }
        // El contexto se cierra fuera del préstamo porque el driver puede mandar mensajes.
        let wintab = self.estado.try_borrow_mut().ok().and_then(|mut e| e.wintab.take());
        drop(wintab);
        unsafe {
            KillTimer(self.hwnd, TIMER_ESPERA);
            KillTimer(self.hwnd, TIMER_WINTAB);
            RemovePropW(self.hwnd, w!("MicrosoftTabletPenServiceProperty"));
            for efecto in EFECTOS {
                SetWindowFeedbackSetting(self.hwnd, efecto, 0, 0, std::ptr::null());
            }
            RemoveWindowSubclass(self.hwnd, Some(procedimiento), ID_SUBCLASE);
            // La referencia que tenía la subclase.
            Rc::decrement_strong_count(self as *const Self);
        }
    }

    fn abrir_wintab(&self) {
        if self.estado.try_borrow().map_or(true, |e| e.wintab.is_some()) {
            return;
        }
        let Some(ctx) = Wintab::abrir(self.hwnd, self.dll.as_deref()) else { return };
        let mut candidatos = vec![ctx.pantalla];
        candidatos.extend(rectangulos_de_pantalla());
        let mapa = Mapa::new(ctx.extension, candidatos);
        if let Ok(mut e) = self.estado.try_borrow_mut() {
            e.wintab =
                Some(TabletaWintab { ctx, mapa, reloj: RelojPaquetes::default(), paquetes: vec![] });
        }
    }

    /// Devuelve la respuesta si el mensaje no debe seguir hacia winit.
    fn mensaje(&self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_TABLET_QUERYSYSTEMGESTURESTATUS => return Some(GESTOS_DESACTIVADOS as LRESULT),
            // winit no la atiende y Windows mata el proceso al volver de este mensaje.
            WM_ENDSESSION if wparam != 0 => {
                if let Ok(g) = self.fin_de_sesion.try_borrow()
                    && let Some(f) = g.as_ref()
                {
                    f();
                }
                return None;
            }
            WM_TIMER if wparam == TIMER_WINTAB => {
                unsafe { KillTimer(self.hwnd, TIMER_WINTAB) };
                self.abrir_wintab();
                return Some(0);
            }
            // La tableta pudo conectarse, o el driver arrancar, después que la app.
            WM_DEVICECHANGE => {
                unsafe { SetTimer(self.hwnd, TIMER_WINTAB, 1500, None) };
                return None;
            }
            _ => {}
        }
        // Si está prestado es un mensaje reentrante; los paquetes siguen en la cola de Wintab.
        let mut guardia = self.estado.try_borrow_mut().ok()?;
        let e = &mut *guardia;
        let t = now();
        let mut respuesta = None;
        match msg {
            WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP => e.ink(self.hwnd, id_puntero(wparam), t),
            WM_POINTERLEAVE if e.pluma == Some(id_puntero(wparam)) => {
                e.arbitro.ink_salir();
                e.pluma = None;
            }
            WM_POINTERCAPTURECHANGED if e.pluma == Some(id_puntero(wparam)) => e.arbitro.ink_levantar(),
            WM_NCPOINTERDOWN | WM_NCPOINTERUPDATE | WM_NCPOINTERUP if es_pluma(id_puntero(wparam)) => {
                e.arbitro.ink_presente(t)
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_MBUTTONDOWN => e.arbitro.boton_raton(t),
            WM_TIMER if wparam == TIMER_ESPERA => {
                unsafe { KillTimer(self.hwnd, TIMER_ESPERA) };
                e.arbitro.confirmar_espera(t);
                if e.arbitro.esperando() {
                    unsafe { SetTimer(self.hwnd, TIMER_ESPERA, 50, None) };
                }
                respuesta = Some(0);
            }
            WM_ACTIVATE => {
                let activa = wparam & 0xffff != 0;
                match &e.wintab {
                    Some(w) => w.ctx.activar(activa),
                    None if activa => {
                        unsafe { SetTimer(self.hwnd, TIMER_WINTAB, 1500, None) };
                    }
                    None => {}
                }
            }
            wintab::WT_PACKET if e.es_wintab(lparam) => {
                let esperaba = e.arbitro.esperando();
                e.leer_wintab(self.hwnd, t);
                if e.arbitro.esperando() && !esperaba {
                    unsafe { SetTimer(self.hwnd, TIMER_ESPERA, 60, None) };
                }
                respuesta = Some(0);
            }
            wintab::WT_PROXIMITY if e.es_wintab(wparam as LPARAM) => {
                e.leer_wintab(self.hwnd, t);
                if lparam & 0xffff == 0 {
                    e.arbitro.wintab_salir(t);
                }
                respuesta = Some(0);
            }
            _ => return None,
        }
        let avisar = e.arbitro.hay_eventos();
        drop(guardia);
        if avisar {
            (self.wake)();
        }
        respuesta
    }
}

impl Estado {
    fn es_wintab(&self, ctx: LPARAM) -> bool {
        self.wintab.as_ref().is_some_and(|w| w.ctx.es(ctx))
    }

    fn ink(&mut self, hwnd: HWND, id: u32, t: f64) {
        if !es_pluma(id) {
            return;
        }
        if self.pluma.is_some_and(|p| p != id) {
            self.arbitro.ink_salir();
        }
        self.pluma = Some(id);
        let mut n = 0u32;
        if unsafe { GetPointerPenInfoHistory(id, &mut n, null_mut()) } == 0 || n == 0 {
            return;
        }
        self.historial.clear();
        self.historial.reserve(n as usize);
        if unsafe { GetPointerPenInfoHistory(id, &mut n, self.historial.as_mut_ptr()) } == 0 {
            return;
        }
        // `n` vuelve con el total disponible, que podría superar lo escrito.
        let n = (n as usize).min(self.historial.capacity());
        unsafe { self.historial.set_len(n) };

        let origen = origen_cliente(hwnd);
        let mut qpc = 0i64;
        unsafe { QueryPerformanceCounter(&mut qpc) };
        let (mut disp, mut pant) = (RECT::default(), RECT::default());
        if let Some(i) = self.historial.first() {
            unsafe { GetPointerDeviceRects(i.pointerInfo.sourceDevice, &mut disp, &mut pant) };
        }
        // El historial viene del más reciente al más antiguo.
        for i in self.historial.iter().rev() {
            let p = &i.pointerInfo;
            if let Some(antes) = &mut self.diagnostico {
                // Sin los avisos de «bajó, se movió, subió», que cambian en cada lectura.
                let ahora = [p.pointerFlags & 0xffff, i.penFlags, i.penMask, (i.pressure > 0) as u32];
                if *antes != ahora {
                    *antes = ahora;
                    println!(
                        "pluma: {t:.3} puntero {:#x} pluma {:#x} mascara {:#x} presion {} inclinacion {},{} cambio {}",
                        p.pointerFlags, i.penFlags, i.penMask, i.pressure, i.tiltX, i.tiltY, p.ButtonChangeType
                    );
                }
            }
            // Se usan las posiciones sin predicción: la predicha se pasa en las curvas.
            let (x, y) = himetrico_a_pantalla(
                (p.ptHimetricLocationRaw.x, p.ptHimetricLocationRaw.y),
                (p.ptPixelLocationRaw.x, p.ptPixelLocationRaw.y),
                rect(&disp),
                rect(&pant),
            );
            let edad = if p.PerformanceCount == 0 {
                0.0
            } else {
                (qpc - p.PerformanceCount as i64).max(0) as f64 / self.frecuencia
            };
            let contact = p.pointerFlags & POINTER_FLAG_INCONTACT != 0
                && p.pointerFlags & POINTER_FLAG_CANCELED == 0;
            let pressure = if i.penMask & PEN_MASK_PRESSURE != 0 {
                presion_ink(i.pressure)
            } else {
                // Pluma sin sensor de presión: un trazo de grosor medio.
                0.5
            };
            let l = Lectura {
                x: (x - origen.0) as f32,
                y: (y - origen.1) as f32,
                pressure,
                tilt_x: i.tiltX as f32,
                tilt_y: i.tiltY as f32,
                contact,
                barrel: i.penFlags & PEN_FLAG_BARREL != 0,
                eraser: i.penFlags & (PEN_FLAG_ERASER | PEN_FLAG_INVERTED) != 0,
                time: (t - edad).max(0.0),
            };
            self.arbitro.ink(l, t);
        }
    }

    fn leer_wintab(&mut self, hwnd: HWND, t: f64) {
        let Some(w) = &mut self.wintab else { return };
        w.ctx.leer(&mut w.paquetes);
        let Some(ultimo) = w.paquetes.last().copied() else { return };
        let mut c = POINT::default();
        unsafe { GetCursorPos(&mut c) };
        let cursor = (c.x, c.y);
        if w.ctx.presion(&ultimo) == 0.0 {
            w.mapa.observar(ultimo.x, ultimo.y, cursor);
        }
        let origen = origen_cliente(hwnd);
        for p in w.paquetes.drain(..) {
            let (x, y) = w.mapa.pantalla(p.x, p.y, cursor);
            let pressure = w.ctx.presion(&p);
            let l = Lectura {
                x: (x - origen.0) as f32,
                y: (y - origen.1) as f32,
                pressure,
                tilt_x: 0.0,
                tilt_y: 0.0,
                // Con presión, y no por el botón: así un driver que no entregue presión
                // deja a la app con el ratón, que al menos dibuja.
                contact: pressure > 0.0,
                barrel: p.buttons & 0b110 != 0,
                eraser: w.ctx.es_goma(&p),
                time: w.reloj.convertir(p.time, t),
            };
            self.arbitro.wintab(l, sobre_cliente(hwnd, origen, x, y), t);
        }
    }
}

fn id_puntero(wparam: WPARAM) -> u32 {
    (wparam & 0xffff) as u32
}

fn es_pluma(id: u32) -> bool {
    let mut tipo = 0;
    unsafe { GetPointerType(id, &mut tipo) != 0 && tipo == PT_PEN }
}

fn rect(r: &RECT) -> Rect {
    Rect {
        x: r.left as f64,
        y: r.top as f64,
        w: (r.right - r.left) as f64,
        h: (r.bottom - r.top) as f64,
    }
}

fn origen_cliente(hwnd: HWND) -> (f64, f64) {
    let mut o = POINT::default();
    unsafe { ClientToScreen(hwnd, &mut o) };
    (o.x as f64, o.y as f64)
}

fn sobre_cliente(hwnd: HWND, origen: (f64, f64), x: f64, y: f64) -> bool {
    let mut r = RECT::default();
    unsafe { GetClientRect(hwnd, &mut r) };
    let (cx, cy) = (x - origen.0, y - origen.1);
    cx >= 0.0
        && cy >= 0.0
        && cx < r.right as f64
        && cy < r.bottom as f64
        && unsafe { WindowFromPoint(POINT { x: x as i32, y: y as i32 }) } == hwnd
}

/// Escritorio completo y cada monitor: a qué puede estar asignada la tableta.
fn rectangulos_de_pantalla() -> Vec<Rect> {
    unsafe extern "system" fn anotar(_: HMONITOR, _: HDC, r: *mut RECT, lista: LPARAM) -> i32 {
        unsafe { (*(lista as *mut Vec<RECT>)).push(*r) };
        1
    }
    let mut monitores: Vec<RECT> = Vec::with_capacity(8);
    unsafe {
        EnumDisplayMonitors(null_mut(), std::ptr::null(), Some(anotar), &raw mut monitores as LPARAM);
        let mut v = vec![Rect {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN) as f64,
            y: GetSystemMetrics(SM_YVIRTUALSCREEN) as f64,
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN) as f64,
            h: GetSystemMetrics(SM_CYVIRTUALSCREEN) as f64,
        }];
        v.extend(monitores.iter().map(rect));
        v
    }
}

unsafe extern "system" fn procedimiento(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    refdata: usize,
) -> LRESULT {
    // Referencia propia: la app puede soltar `PenInput` dentro de este mismo mensaje, porque
    // winit ejecuta su bucle desde el procedimiento de ventana.
    let c = unsafe {
        let p = refdata as *const Compartido;
        Rc::increment_strong_count(p);
        Rc::from_raw(p)
    };
    if msg == WM_DESTROY || msg == WM_NCDESTROY {
        let _ = catch_unwind(AssertUnwindSafe(|| c.soltar()));
    } else if c.enganchado.get()
        && let Ok(Some(r)) = catch_unwind(AssertUnwindSafe(|| c.mensaje(msg, wparam, lparam)))
    {
        return r;
    }
    // Sin préstamos vivos: winit puede llamar a la app, y ella a `drain()`, desde aquí.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
