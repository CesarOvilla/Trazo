//! Archivos: formato propio `.trazo`, galería con autoguardado, exportar e importar.
mod atomic;
mod autosave;
mod export;
mod format;
mod gallery;
mod import;
mod psd;
mod render;
mod timelapse;
mod video;

pub use autosave::AutoSaver;
pub use export::{ExportFormat, export};
pub use format::{FORMAT_VERSION, MAX_PIXELS, MAX_SIDE, load_document, save_document};
pub use gallery::{Artwork, Gallery};
pub use import::import_image;
pub use psd::import_psd;
pub use timelapse::{MAX_FRAMES, Timelapse};

pub type Result<T> = std::result::Result<T, String>; // Mensajes en español, listos para mostrar.
