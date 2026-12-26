//! Abre un programa y lo maneja con una pluma sintética (solo Windows).
//!
//!   pluma.exe <programa> <orden>...
//!   toca:X,Y            toque en píxeles del área cliente
//!   onda:X0,Y,X1,ALTO,MS trazo ondulado con presión que sube y baja, ~300 lecturas/s
//!   boton:X0,Y,X1,PRESION como el botón de arriba de la Huion: contacto sin presión en el aire
//!                         y luego una línea con esa presión (0: nunca se apoya)
//!   espera:MS
//!   escribe:TEXTO       texto y Enter en el diálogo de archivos que abrió el programa
//!   doble               abre el programa otra vez; debe salir solo
//!   sesion              avisa a la ventana de que Windows se apaga
//! Al final cierra la ventana y espera a que el programa termine.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    win::main()
}

#[cfg(windows)]
mod win {
    use std::{thread::sleep, time::{Duration, Instant}};
    use windows_sys::Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::ClientToScreen,
        UI::{Controls::*, Input::{KeyboardAndMouse::*, Pointer::*}, WindowsAndMessaging::*},
    };

    struct Pen(HSYNTHETICPOINTERDEVICE);
    impl Pen {
        fn put(&self, (x, y): (i32, i32), flags: u32, pressure: u32) {
            let mut i = POINTER_TYPE_INFO { r#type: PT_PEN, ..Default::default() };
            let mut p = POINTER_PEN_INFO::default();
            p.pointerInfo.pointerType = PT_PEN;
            p.pointerInfo.pointerFlags = flags;
            p.pointerInfo.ptPixelLocation = POINT { x, y };
            p.penMask = 1;
            p.pressure = pressure;
            i.Anonymous.penInfo = p;
            if unsafe { InjectSyntheticPointerInput(self.0, &i, 1) } == 0 {
                println!("no se inyectó {x},{y}");
            }
        }
        /// Recorre los puntos a ritmo fijo; la punta toca todo el camino.
        fn draw(&self, total: Duration, f: impl Fn(f32) -> ((i32, i32), u32)) {
            const TOUCH: u32 = POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT;
            for _ in 0..5 {
                self.put(f(0.0).0, POINTER_FLAG_INRANGE | POINTER_FLAG_UPDATE, 0);
                sleep(Duration::from_millis(8));
            }
            let t0 = Instant::now();
            let mut first = true;
            loop {
                let t = (t0.elapsed().as_secs_f32() / total.as_secs_f32()).min(1.0);
                let (at, pr) = f(t);
                self.put(at, TOUCH | if first { POINTER_FLAG_DOWN } else { POINTER_FLAG_UPDATE }, pr);
                first = false;
                if t >= 1.0 {
                    break;
                }
                let next = t0.elapsed() + Duration::from_micros(3300);
                while t0.elapsed() < next {
                    std::hint::spin_loop();
                }
            }
            let end = f(1.0).0;
            self.put(end, POINTER_FLAG_INRANGE | POINTER_FLAG_UP, 0);
            sleep(Duration::from_millis(8));
            self.put(end, POINTER_FLAG_INRANGE | POINTER_FLAG_UPDATE, 0);
            sleep(Duration::from_millis(8));
            self.put(end, POINTER_FLAG_UPDATE, 0);
            sleep(Duration::from_millis(60));
        }
    }

    pub fn main() {
        let mut args = std::env::args().skip(1);
        let program = args.next().expect("falta el programa");
        let mut child = std::process::Command::new(&program).spawn().expect("no abrió");
        let title: Vec<u16> = "Trazo\0".encode_utf16().collect();
        let mut hwnd: HWND = std::ptr::null_mut();
        for _ in 0..150 {
            sleep(Duration::from_millis(100));
            hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
            if !hwnd.is_null() {
                break;
            }
        }
        assert!(!hwnd.is_null(), "no apareció la ventana");
        sleep(Duration::from_millis(2000));
        let mut o = POINT::default();
        unsafe {
            SetForegroundWindow(hwnd);
            ClientToScreen(hwnd, &mut o);
        }
        let pen = Pen(unsafe { CreateSyntheticPointerDevice(PT_PEN, 1, POINTER_FEEDBACK_DEFAULT) });
        assert!(!pen.0.is_null(), "sin pluma sintética");
        for a in args {
            let (k, v) = a.split_once(':').unwrap_or((&a, ""));
            let n: Vec<i32> = v.split(',').filter_map(|s| s.parse().ok()).collect();
            match (k, n.as_slice()) {
                ("toca", &[x, y]) => {
                    pen.draw(Duration::from_millis(70), |_| ((o.x + x, o.y + y), 500));
                    sleep(Duration::from_millis(500));
                }
                ("onda", &[x0, y, x1, h, ms]) => pen.draw(Duration::from_millis(ms as u64), |t| {
                    let x = x0 as f32 + (x1 - x0) as f32 * t;
                    let y = y as f32 + h as f32 * (t * 12.0).sin();
                    let p = 30.0 + 990.0 * (t * std::f32::consts::PI * 3.0).sin().abs();
                    ((o.x + x as i32, o.y + y as i32), p as u32)
                }),
                ("boton", &[x0, y, x1, p]) => pen.draw(Duration::from_millis(1500), |t| {
                    let x = x0 as f32 + (x1 - x0) as f32 * ((t - 0.3) / 0.6).clamp(0.0, 1.0);
                    let toca = (0.3..0.9).contains(&t);
                    ((o.x + x as i32, o.y + y), if toca { p as u32 } else { 0 })
                }),
                ("doble", _) => {
                    let t = Instant::now();
                    let r = std::process::Command::new(&program).spawn().and_then(|mut c| {
                        while t.elapsed().as_secs() < 5 {
                            if let Some(s) = c.try_wait()? {
                                return Ok(Some(s));
                            }
                            sleep(Duration::from_millis(20));
                        }
                        c.kill()?;
                        Ok(None)
                    });
                    println!("segunda ventana: {r:?} en {} ms", t.elapsed().as_millis());
                }
                ("sesion", _) => unsafe {
                    let t = Instant::now();
                    let mut r = 0;
                    SendMessageTimeoutW(hwnd, WM_QUERYENDSESSION, 0, 0, SMTO_BLOCK, 5000, &mut r);
                    SendMessageTimeoutW(hwnd, WM_ENDSESSION, 1, 0, SMTO_BLOCK, 5000, &mut r);
                    println!("fin de sesión atendido en {} ms", t.elapsed().as_millis());
                    // Como hace Windows: el proceso muere sin más avisos.
                    let _ = child.kill();
                },
                ("escribe", _) => unsafe {
                    // Solo en un diálogo del propio programa: nunca en otra ventana.
                    let w = GetForegroundWindow();
                    let (mut pid, mut class) = (0, [0u16; 16]);
                    GetWindowThreadProcessId(w, &mut pid);
                    let len = GetClassNameW(w, class.as_mut_ptr(), 16) as usize;
                    if pid != child.id() || String::from_utf16_lossy(&class[..len]) != "#32770" {
                        println!("no hay diálogo abierto");
                        continue;
                    }
                    let key = |vk: u16, scan: u16, flags: u32| {
                        let mut i = INPUT { r#type: INPUT_KEYBOARD, ..Default::default() };
                        i.Anonymous.ki = KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 };
                        SendInput(1, &i, std::mem::size_of::<INPUT>() as i32);
                        sleep(Duration::from_millis(4));
                    };
                    for c in v.encode_utf16() {
                        key(0, c, KEYEVENTF_UNICODE);
                        key(0, c, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
                    }
                    sleep(Duration::from_millis(400));
                    key(VK_RETURN, 0, 0);
                    key(VK_RETURN, 0, KEYEVENTF_KEYUP);
                },
                ("espera", &[ms]) => sleep(Duration::from_millis(ms as u64)),
                _ => println!("orden desconocida: {a}"),
            }
        }
        unsafe {
            DestroySyntheticPointerDevice(pen.0);
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        println!("cierre: {:?}", child.wait());
    }
}
