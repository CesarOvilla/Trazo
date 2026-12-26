use crate::atomic::write_bytes;
use crate::{Result, psd, render};
use image::ImageEncoder;
use image::codecs::jpeg::{JpegEncoder, PixelDensity};
use image::codecs::png::PngEncoder;
use std::path::Path;
use trazo_core::{Document, flatten};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Png,
    /// PNG sin el color de fondo.
    PngTransparent,
    Jpeg,
    /// Con capas.
    Psd,
}

pub fn export(doc: &Document, path: &Path, f: ExportFormat) -> Result<()> {
    crate::format::check_size(doc.width() as i64, doc.height() as i64)?;
    let (w, h) = (doc.width() as u32, doc.height() as u32);
    let fail = |e: image::ImageError| format!("No se pudo exportar la imagen: {e}.");
    let mut out = Vec::new();
    match f {
        ExportFormat::Psd => out = psd::encode(doc)?,
        ExportFormat::Png | ExportFormat::PngTransparent => {
            let px = if f == ExportFormat::PngTransparent {
                let mut d = doc.clone();
                d.background = None;
                flatten(&d)
            } else {
                flatten(doc)
            };
            PngEncoder::new(&mut out)
                .write_image(&render::straight_rgba(&px), w, h, image::ExtendedColorType::Rgba8)
                .map_err(fail)?;
        }
        ExportFormat::Jpeg => {
            let rgb = render::rgb_over(&flatten(doc), [255; 3]);
            let mut enc = JpegEncoder::new_with_quality(&mut out, 93);
            enc.set_pixel_density(PixelDensity::dpi(doc.dpi.clamp(1, u16::MAX as u32) as u16));
            enc.encode(&rgb, w, h, image::ExtendedColorType::Rgb8).map_err(fail)?;
        }
    }
    write_bytes(path, &out)
}
