use crate::Result;
use crate::atomic::io_msg;
use crate::format::check_size;
use image::{DynamicImage, ImageDecoder, ImageReader};
use std::path::Path;
use trazo_core::premul;

/// PNG, JPEG, BMP o WebP → (ancho, alto, píxeles premultiplicados).
pub fn import_image(path: &Path) -> Result<(i32, i32, Vec<[u8; 4]>)> {
    let bad = |_| "No se pudo leer la imagen: está dañada o su formato no se admite (PNG, JPEG, BMP o WebP).".to_string();
    // Por contenido y no por extensión: hay fotos `.png` que en realidad son JPEG.
    let reader = ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| io_msg("abrir", path, &e))?;
    let mut decoder = reader.into_decoder().map_err(bad)?;
    let (w, h) = decoder.dimensions();
    check_size(w as i64, h as i64)?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(bad)?;
    img.apply_orientation(orientation);
    let img = img.into_rgba8();
    let px = img.pixels().map(|p| premul([p[0], p[1], p[2]], p[3])).collect();
    Ok((img.width() as i32, img.height() as i32, px))
}
