//! Pluma de la tableta. En Windows lee la presión real; en otros sistemas no entrega
//! nada y la app usa el ratón.
use raw_window_handle::HasWindowHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PenPhase {
    /// La punta está cerca, sin tocar.
    Hover,
    Down,
    Move,
    Up,
    /// La pluma se alejó de la tableta.
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PenEvent {
    pub phase: PenPhase,
    /// Píxeles físicos con decimales, relativos al área cliente de la ventana.
    pub x: f32,
    pub y: f32,
    /// 0.0..=1.0
    pub pressure: f32,
    pub tilt_x: f32,
    pub tilt_y: f32,
    /// Botón lateral de la pluma apretado.
    pub barrel: bool,
    /// Extremo de goma.
    pub eraser: bool,
    /// Segundos, monótono, de la misma base que `now()`.
    pub time: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// Windows Ink (WM_POINTER).
    Ink,
    Wintab,
    /// Sin tableta: solo ratón.
    None,
}

#[doc(hidden)]
pub mod logica;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as plataforma;

#[cfg(not(windows))]
mod plataforma {
    /// Sin pluma: la app usa el ratón.
    pub struct Enganche;
    impl Enganche {
        pub fn new(
            _window: &impl raw_window_handle::HasWindowHandle,
            _wake: Box<dyn Fn() + Send + Sync>,
            _wintab: Option<&std::path::Path>,
        ) -> Self {
            Self
        }
        pub fn drain(&mut self) -> Vec<crate::PenEvent> {
            vec![]
        }
        pub fn backend(&self) -> crate::Backend {
            crate::Backend::None
        }
        pub fn pointer_is_pen(&self) -> bool {
            false
        }
        pub fn on_session_end(&mut self, _f: Box<dyn Fn()>) {}
    }
}

/// Se crea, se usa y se suelta en el hilo de la interfaz (no es `Send`).
pub struct PenInput {
    enganche: plataforma::Enganche,
    _hilo: std::marker::PhantomData<*const ()>,
}

impl PenInput {
    /// Engancha la ventana. Llamar en el hilo de la interfaz, con la ventana ya creada.
    /// `wake` se llama al llegar datos para pedir un cuadro nuevo.
    pub fn install(window: &impl HasWindowHandle, wake: Box<dyn Fn() + Send + Sync>) -> Self {
        Self::install_con_wintab(window, wake, None)
    }

    /// Para pruebas: usa otra biblioteca en lugar de la `wintab32.dll` del sistema.
    #[doc(hidden)]
    pub fn install_con_wintab(
        window: &impl HasWindowHandle,
        wake: Box<dyn Fn() + Send + Sync>,
        wintab: Option<&std::path::Path>,
    ) -> Self {
        Self {
            enganche: plataforma::Enganche::new(window, wake, wintab),
            _hilo: std::marker::PhantomData,
        }
    }

    /// Todos los eventos desde la última llamada, en orden y sin perder intermedios.
    pub fn drain(&mut self) -> Vec<PenEvent> {
        self.enganche.drain()
    }

    /// Vía por la que han llegado datos de presión.
    pub fn backend(&self) -> Backend {
        self.enganche.backend()
    }

    /// Si el puntero que ve egui lo está moviendo la pluma. La pluma llega siempre por dos
    /// caminos: `drain()` y el puntero normal de egui. Mientras esto sea `true`, el lienzo
    /// debe dibujar solo con `drain()` e ignorar el puntero de egui; los botones y paneles
    /// usan siempre el de egui.
    pub fn pointer_is_pen(&self) -> bool {
        self.enganche.pointer_is_pen()
    }

    /// `f` corre cuando Windows se apaga o cierra la sesión. El proceso termina en cuanto
    /// vuelve: debe dejar todo guardado antes de regresar.
    pub fn on_session_end(&mut self, f: Box<dyn Fn()>) {
        self.enganche.on_session_end(f);
    }
}

pub fn now() -> f64 {
    use std::{sync::OnceLock, time::Instant};
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Trae al frente una ventana ya abierta con ese título (solo Windows).
pub fn focus_window(title: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow};
        let t: Vec<u16> = title.encode_utf16().chain([0]).collect();
        // SAFETY: `t` termina en cero y vive durante la llamada; las demás admiten cualquier ventana.
        unsafe {
            let h = FindWindowW(std::ptr::null(), t.as_ptr());
            if !h.is_null() {
                if IsIconic(h) != 0 {
                    ShowWindow(h, SW_RESTORE);
                }
                SetForegroundWindow(h);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = title;
}
