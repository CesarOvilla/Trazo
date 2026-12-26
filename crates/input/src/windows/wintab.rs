//! Cliente mínimo de Wintab 1.1, cargado en tiempo de ejecución.
use crate::logica::{Rect, presion_wintab};
use std::{
    ffi::c_void,
    mem::{transmute, zeroed},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{HMODULE, HWND, LPARAM},
    System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW,
    },
};
use windows_sys::core::{PCSTR, s, w};

pub const WT_PACKET: u32 = 0x7FF0;
pub const WT_PROXIMITY: u32 = 0x7FF5;

const WTI_DEFSYSCTX: u32 = 4;
const WTI_DEVICES: u32 = 100;
const WTI_CURSORS: u32 = 200;
const DVC_NPRESSURE: u32 = 15;
const CSR_NAME: u32 = 1;
const CXO_SYSTEM: u32 = 1;
const CXO_MESSAGES: u32 = 4;
const TPS_INVERT: u32 = 0x10;
/// Estado, tiempo, cursor, botones, X, Y y presión: los campos de `Paquete`.
const CAMPOS: u32 = 0x0002 | 0x0004 | 0x0020 | 0x0040 | 0x0080 | 0x0100 | 0x0400;

/// El orden lo fija Wintab (bits de `CAMPOS` de menor a mayor).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Paquete {
    pub status: u32,
    pub time: u32,
    pub cursor: u32,
    pub buttons: u32,
    pub x: i32,
    pub y: i32,
    pub pressure: u32,
}

/// LOGCONTEXTW.
#[repr(C)]
struct Contexto {
    name: [u16; 40],
    options: u32,
    status: u32,
    locks: u32,
    msg_base: u32,
    device: u32,
    pkt_rate: u32,
    pkt_data: u32,
    pkt_mode: u32,
    move_mask: u32,
    btn_dn_mask: u32,
    btn_up_mask: u32,
    in_org: [i32; 3],
    in_ext: [i32; 3],
    out_org: [i32; 3],
    out_ext: [i32; 3],
    sens: [u32; 3],
    sys_mode: i32,
    sys_org: [i32; 2],
    sys_ext: [i32; 2],
    sys_sens: [u32; 2],
}
const _: () = assert!(size_of::<Contexto>() == 212);

#[repr(C)]
#[derive(Default)]
struct Eje {
    min: i32,
    max: i32,
    units: u32,
    resolution: u32,
}

type Hctx = *mut c_void;
type InfoFn = unsafe extern "system" fn(u32, u32, *mut c_void) -> u32;
type OpenFn = unsafe extern "system" fn(HWND, *mut Contexto, i32) -> Hctx;
type CloseFn = unsafe extern "system" fn(Hctx) -> i32;
type PacketsGetFn = unsafe extern "system" fn(Hctx, i32, *mut c_void) -> i32;
type ConBoolFn = unsafe extern "system" fn(Hctx, i32) -> i32;

pub struct Wintab {
    ctx: Hctx,
    info: InfoFn,
    close: CloseFn,
    packets_get: PacketsGetFn,
    enable: ConBoolFn,
    overlap: ConBoolFn,
    rango: (i32, i32),
    /// Extensión de X e Y en cuentas de tableta.
    pub extension: (i32, i32),
    /// Zona de pantalla que declara el driver.
    pub pantalla: Rect,
    /// Último cursor consultado y si es la goma.
    goma: (u32, bool),
}

impl Wintab {
    /// `None` si no hay driver, no hay tableta o no entrega presión.
    pub fn abrir(hwnd: HWND, dll: Option<&Path>) -> Option<Self> {
        unsafe {
            // La biblioteca no se descarga nunca: hay drivers que dejan hilos corriendo.
            let lib = match dll {
                None => LoadLibraryExW(w!("wintab32.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32),
                Some(p) => {
                    let ruta: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
                    LoadLibraryExW(ruta.as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH)
                }
            };
            if lib.is_null() {
                return None;
            }
            let info: InfoFn = transmute(funcion(lib, s!("WTInfoW"))?);
            let open: OpenFn = transmute(funcion(lib, s!("WTOpenW"))?);
            let close: CloseFn = transmute(funcion(lib, s!("WTClose"))?);
            let packets_get: PacketsGetFn = transmute(funcion(lib, s!("WTPacketsGet"))?);
            let enable: ConBoolFn = transmute(funcion(lib, s!("WTEnable"))?);
            let overlap: ConBoolFn = transmute(funcion(lib, s!("WTOverlap"))?);
            let cola: ConBoolFn = transmute(funcion(lib, s!("WTQueueSizeSet"))?);

            let mut lc: Contexto = zeroed();
            if info(WTI_DEFSYSCTX, 0, (&raw mut lc).cast()) == 0 {
                return None;
            }
            // El contexto por omisión puede venir con «cualquier dispositivo» (-1).
            let disp = if lc.device > 99 { 0 } else { lc.device };
            let mut eje = Eje::default();
            if info(WTI_DEVICES + disp, DVC_NPRESSURE, (&raw mut eje).cast()) == 0 || eje.max <= eje.min {
                return None;
            }
            let extension = (lc.in_ext[0].saturating_abs(), lc.in_ext[1].saturating_abs());
            if extension.0 == 0 || extension.1 == 0 {
                return None;
            }
            lc.options |= CXO_SYSTEM | CXO_MESSAGES;
            lc.msg_base = WT_PACKET;
            lc.pkt_data = CAMPOS;
            lc.pkt_mode = 0;
            lc.move_mask = CAMPOS;
            lc.btn_up_mask = lc.btn_dn_mask;
            // Salida en cuentas de tableta: la conversión a píxeles conserva los decimales.
            lc.out_org = [0; 3];
            lc.out_ext[0] = extension.0;
            lc.out_ext[1] = extension.1;
            let pantalla = Rect {
                x: lc.sys_org[0] as f64,
                y: lc.sys_org[1] as f64,
                w: lc.sys_ext[0].saturating_abs() as f64,
                h: lc.sys_ext[1].saturating_abs() as f64,
            };
            let ctx = open(hwnd, &mut lc, 1);
            if ctx.is_null() {
                return None;
            }
            // Si se rechaza un tamaño la cola anterior ya no existe: hay que bajar hasta que entre.
            for n in [512, 256, 128, 64, 32, 16, 8] {
                if cola(ctx, n) != 0 {
                    break;
                }
            }
            Some(Self {
                ctx,
                info,
                close,
                packets_get,
                enable,
                overlap,
                rango: (eje.min, eje.max),
                extension,
                pantalla,
                goma: (u32::MAX, false),
            })
        }
    }

    pub fn es(&self, ctx: LPARAM) -> bool {
        self.ctx as LPARAM == ctx
    }

    pub fn leer(&mut self, out: &mut Vec<Paquete>) {
        loop {
            let mut lote = [Paquete::default(); 64];
            let n = unsafe { (self.packets_get)(self.ctx, lote.len() as i32, lote.as_mut_ptr().cast()) };
            let n = n.clamp(0, lote.len() as i32) as usize;
            out.extend_from_slice(&lote[..n]);
            if n < lote.len() {
                return;
            }
        }
    }

    pub fn presion(&self, p: &Paquete) -> f32 {
        presion_wintab(p.pressure, self.rango.0, self.rango.1)
    }

    /// La goma se reconoce por la pluma invertida o por el nombre del cursor.
    pub fn es_goma(&mut self, p: &Paquete) -> bool {
        if self.goma.0 != p.cursor {
            let mut nombre = [0u16; 256];
            let bytes = unsafe { (self.info)(WTI_CURSORS.wrapping_add(p.cursor), CSR_NAME, null_mut()) };
            if bytes > 0 && bytes as usize <= size_of_val(&nombre) {
                unsafe {
                    (self.info)(WTI_CURSORS.wrapping_add(p.cursor), CSR_NAME, nombre.as_mut_ptr().cast())
                };
            }
            let nombre = String::from_utf16_lossy(&nombre).to_lowercase();
            self.goma = (p.cursor, nombre.contains("eraser"));
        }
        self.goma.1 || p.status & TPS_INVERT != 0
    }

    /// Solo recibe paquetes el contexto que está encima.
    pub fn activar(&self, activa: bool) {
        unsafe {
            if activa {
                (self.enable)(self.ctx, 1);
            }
            (self.overlap)(self.ctx, activa as i32);
        }
    }
}

impl Drop for Wintab {
    fn drop(&mut self) {
        unsafe { (self.close)(self.ctx) };
    }
}

unsafe fn funcion(lib: HMODULE, nombre: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe { GetProcAddress(lib, nombre) }
}
