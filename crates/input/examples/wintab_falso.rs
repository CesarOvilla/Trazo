//! Doble de pruebas de `wintab32.dll`: publica una tableta de 21200 × 13200 cuentas y 8192
//! niveles, y pone en su cola los paquetes que le da la sonda. No es un driver.
#![cfg(windows)]
#![allow(non_snake_case, clippy::missing_safety_doc)]
use std::{collections::VecDeque, ffi::c_void, sync::Mutex};
use windows_sys::Win32::{
    Foundation::HWND,
    System::SystemInformation::GetTickCount,
    UI::WindowsAndMessaging::{GetSystemMetrics, PostMessageW, SM_CXSCREEN, SM_CYSCREEN},
};

const CTX: usize = 0xBEB0;
struct Estado {
    hwnd: usize,
    abierto: bool,
    capacidad: usize,
    cola: VecDeque<[u32; 7]>,
    perdidos: u32,
    encima: i32,
}
static ESTADO: Mutex<Estado> = Mutex::new(Estado {
    hwnd: 0,
    abierto: false,
    capacidad: 8,
    cola: VecDeque::new(),
    perdidos: 0,
    encima: 0,
});

unsafe fn copiar<T: Copy>(v: &[T], out: *mut c_void) -> u32 {
    if !out.is_null() {
        unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), out.cast(), v.len()) };
    }
    size_of_val(v) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WTInfoW(cat: u32, idx: u32, out: *mut c_void) -> u32 {
    unsafe {
        match (cat, idx) {
            (4, 0) => {
                // LOGCONTEXTW: 40 u16 + 33 campos de 4 bytes.
                let mut lc = [0u32; 53];
                lc[29] = 1; // botones que pulsan
                (lc[34], lc[35]) = (21200, 13200); // lcInExt
                (lc[40], lc[41]) = (21200, 13200); // lcOutExt
                (lc[49], lc[50]) = (GetSystemMetrics(SM_CXSCREEN) as u32, GetSystemMetrics(SM_CYSCREEN) as u32);
                copiar(&lc, out)
            }
            (100, 15) => copiar(&[0i32, 8191, 0, 0], out),
            (200, 1) => copiar(&"Pen\0".encode_utf16().collect::<Vec<_>>(), out),
            (201, 1) => copiar(&"Eraser\0".encode_utf16().collect::<Vec<_>>(), out),
            _ => 0,
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WTOpenW(hwnd: HWND, lc: *mut u32, _activar: i32) -> *mut c_void {
    let lc = unsafe { std::slice::from_raw_parts(lc, 53) };
    // Rechaza lo que un driver real no entendería: sin cursor de sistema o sin mensajes.
    if lc[20] & 5 != 5 || lc[23] != 0x7FF0 || lc[26] != 0x05E6 {
        return std::ptr::null_mut();
    }
    let mut e = ESTADO.lock().unwrap();
    e.hwnd = hwnd as usize;
    e.abierto = true;
    CTX as *mut c_void
}

#[unsafe(no_mangle)]
pub extern "system" fn WTClose(_ctx: *mut c_void) -> i32 {
    ESTADO.lock().unwrap().abierto = false;
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn WTPacketsGet(_ctx: *mut c_void, max: i32, out: *mut c_void) -> i32 {
    let mut e = ESTADO.lock().unwrap();
    let n = e.cola.len().min(max as usize);
    let v: Vec<_> = e.cola.drain(..n).collect();
    unsafe { copiar(&v, out) };
    n as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn WTEnable(_ctx: *mut c_void, _si: i32) -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn WTOverlap(_ctx: *mut c_void, si: i32) -> i32 {
    ESTADO.lock().unwrap().encima = si;
    1
}

/// Rechaza colas de más de 128, como muchos drivers.
#[unsafe(no_mangle)]
pub extern "system" fn WTQueueSizeSet(_ctx: *mut c_void, n: i32) -> i32 {
    if n > 128 {
        return 0;
    }
    ESTADO.lock().unwrap().capacidad = n as usize;
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn falso_paquete(x: i32, y: i32, presion: u32, botones: u32, cursor: u32) {
    let mut e = ESTADO.lock().unwrap();
    if e.cola.len() >= e.capacidad {
        e.perdidos += 1;
        return;
    }
    let t = unsafe { GetTickCount() };
    e.cola.push_back([0, t, cursor, botones, x as u32, y as u32, presion]);
    unsafe { PostMessageW(e.hwnd as HWND, 0x7FF0, 0, CTX as isize) };
}

#[unsafe(no_mangle)]
pub extern "system" fn falso_proximidad(entra: i32) {
    let e = ESTADO.lock().unwrap();
    unsafe { PostMessageW(e.hwnd as HWND, 0x7FF5, CTX, entra as isize) };
}

/// Bit 0: contexto abierto. Bit 1: encima. Del 8 en adelante: paquetes perdidos por la cola.
#[unsafe(no_mangle)]
pub extern "system" fn falso_estado() -> u32 {
    let e = ESTADO.lock().unwrap();
    e.abierto as u32 | (e.encima as u32) << 1 | e.perdidos << 8
}
