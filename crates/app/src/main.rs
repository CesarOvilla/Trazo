#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::{egui, egui_wgpu, wgpu};
use trazo_app::{app::App, capture::Capture, crash, model::prefs::data_dir, update};
use std::future::Future;
use trazo_io::Gallery;

fn icon() -> Option<egui::IconData> {
    let i = image::load_from_memory(include_bytes!("../assets/icono.png")).ok()?.into_rgba8();
    Some(egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() })
}

fn main() {
    crash::install();
    let capture = Capture::from_env();
    // Dos ventanas con el mismo dibujo se pisarían al guardar. El candado se suelta al salir.
    let _ = std::fs::create_dir_all(data_dir());
    let lock = std::fs::File::create(data_dir().join("abierto.lock"));
    if let Ok(f) = &lock
        && matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock))
    {
        trazo_input::focus_window("Trazo");
        return;
    }
    // `TRAZO_GALERIA` cambia la carpeta de dibujos para pruebas.
    let gallery = match std::env::var_os("TRAZO_GALERIA").filter(|v| !v.is_empty()) {
        Some(d) => Gallery::open(d.into()),
        None => Gallery::open_default(),
    };
    let gallery = match gallery {
        Ok(g) => g,
        Err(e) => return fatal(&format!("No se pudo abrir la carpeta de tus dibujos.\n\n{e}")),
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Trazo")
        .with_app_id("Trazo")
        .with_inner_size([1280.0, 760.0])
        .with_min_inner_size([760.0, 480.0])
        .with_maximized(capture.is_none());
    if let Some(i) = icon() {
        viewport = viewport.with_icon(i);
    }
    let mut wgpu_options = egui_wgpu::WgpuConfiguration::default();
    // Un solo cuadro en cola: el trazo va más pegado a la pluma.
    let latency = std::env::var("TRAZO_LATENCIA").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    wgpu_options.surface.desired_maximum_frame_latency = Some(latency);
    // Para medir en una PC sin monitor, donde esperar a la pantalla lo hace todo lento.
    if std::env::var_os("TRAZO_SIN_VSYNC").is_some() {
        wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    if cfg!(windows)
        && let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup
        && let Some(b) = windows_backends()
    {
        setup.instance_descriptor.backends = b;
    }
    let options = eframe::NativeOptions { viewport, wgpu_options, centered: true, ..Default::default() };
    let r = eframe::run_native(
        "Trazo",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, gallery, &data_dir(), capture)))),
    );
    if let Err(e) = r {
        fatal(&format!("Trazo no pudo abrir su ventana. Actualizar los controladores de video suele arreglarlo.\n\n{e}"));
    }
    drop(lock);
    if let Err(e) = update::install_pending() {
        fatal(&format!("No se pudo instalar la versión nueva. Trazo sigue como estaba y puedes abrirlo otra vez.\n\n{e}"));
    }
}

/// DirectX 12 si lo hay: con Vulkan, en algunas PC la ventana sale en blanco. `None` deja
/// lo de siempre (o lo que diga `WGPU_BACKEND`).
fn windows_backends() -> Option<wgpu::Backends> {
    use std::task::{Context, Poll, Waker};
    if std::env::var_os("WGPU_BACKEND").is_some() {
        return None;
    }
    let dx12 = wgpu::Backends::DX12;
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = dx12;
    let instance = wgpu::Instance::new(desc);
    let mut found = std::pin::pin!(instance.enumerate_adapters(dx12));
    // Fuera de la web la respuesta es inmediata.
    match found.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(a) if !a.is_empty() => Some(dx12),
        _ => None,
    }
}

/// Sin ventana propia todavía: el aviso va en un diálogo del sistema.
fn fatal(text: &str) {
    crash::log(text);
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Trazo").set_description(text).show();
}
