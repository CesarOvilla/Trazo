//! JPEG → H.264 (openh264) → MP4.
use crate::Result;
use crate::atomic::{Temp, io_msg};
use image::{RgbImage, imageops};
use mp4::{AvcConfig, MediaConfig, Mp4Config, Mp4Sample, Mp4Writer, TrackConfig, TrackType};
use openh264::OpenH264API;
use openh264::encoder::{BitRate, Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod, VuiConfig};
use openh264::formats::{RgbSliceU8, YUVBuffer};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

const FPS: u32 = 30;
const TIMESCALE: u32 = 30_000;

fn load(path: &Path) -> Option<RgbImage> {
    let mut r = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    r.limits(limits);
    Some(r.decode().ok()?.into_rgb8())
}

/// Ajusta al tamaño del video con bordes negros (el lienzo pudo cambiar a media obra).
fn fit(img: RgbImage, w: u32, h: u32) -> RgbImage {
    if img.dimensions() == (w, h) {
        return img;
    }
    let k = (w as f64 / img.width() as f64).min(h as f64 / img.height() as f64);
    let (nw, nh) = (
        ((img.width() as f64 * k).round() as u32).clamp(1, w),
        ((img.height() as f64 * k).round() as u32).clamp(1, h),
    );
    let small = imageops::resize(&img, nw, nh, imageops::FilterType::Triangle);
    let mut out = RgbImage::new(w, h);
    imageops::replace(&mut out, &small, ((w - nw) / 2) as i64, ((h - nh) / 2) as i64);
    out
}

/// Quita el código de inicio de Annex B.
fn payload(nal: &[u8]) -> &[u8] {
    let zeros = nal.iter().take_while(|&&b| b == 0).count();
    nal.get(zeros + 1..).unwrap_or_default()
}

pub fn export(frames: &[PathBuf], path: &Path, seconds: u32) -> Result<()> {
    let fail = |e: &dyn std::fmt::Display| format!("No se pudo crear el video: {e}.");
    // El último fotograma legible fija el tamaño.
    let (w, h) = frames
        .iter()
        .rev()
        .find_map(|p| load(p).map(|i| i.dimensions()))
        .ok_or("Todavía no hay nada grabado.")?;
    let (w, h) = (w & !1, h & !1);
    let n = frames.len();
    let total = (seconds.clamp(1, 600) * FPS) as usize;
    // Si sobran fotogramas se reparten de extremo a extremo; si faltan, se repiten.
    let pick = |i: usize| if n >= total { i * (n - 1) / (total - 1) } else { i * n / total };
    let order = (0..total).map(pick).chain(std::iter::repeat_n(n - 1, FPS as usize));

    let config = EncoderConfig::new()
        .bitrate(BitRate::from_bps(6_000_000))
        .max_frame_rate(FrameRate::from_hz(FPS as f32))
        .intra_frame_period(IntraFramePeriod::from_num_frames(FPS * 2))
        .skip_frames(false)
        .vui(VuiConfig::bt601());
    let mut enc = Encoder::with_api_config(OpenH264API::from_source(), config).map_err(|e| fail(&e))?;

    let tmp = Temp::name_for(path);
    let file = File::create(&tmp.path).map_err(|e| io_msg("crear el video", path, &e))?;
    let brand = |s: &str| s.parse().map_err(|e: mp4::Error| fail(&e));
    let mut mp4 = Mp4Writer::write_start(
        BufWriter::new(file),
        &Mp4Config {
            major_brand: brand("isom")?,
            minor_version: 512,
            compatible_brands: vec![brand("isom")?, brand("iso2")?, brand("avc1")?, brand("mp41")?],
            timescale: TIMESCALE,
        },
    )
    .map_err(|e| fail(&e))?;

    let (mut sps, mut pps) = (Vec::new(), Vec::new());
    let mut track = false;
    let mut current: Option<(usize, YUVBuffer)> = None;
    let mut time = 0;
    for i in order {
        if current.as_ref().is_none_or(|c| c.0 != i) {
            // Un fotograma dañado deja en pantalla el anterior.
            let img = match load(&frames[i]) {
                Some(img) => Some(img),
                None if current.is_none() => frames.iter().find_map(|p| load(p)),
                None => None,
            };
            if let Some(img) = img {
                let img = fit(img, w, h);
                let rgb = RgbSliceU8::new(img.as_raw(), (w as usize, h as usize));
                current = Some((i, YUVBuffer::from_rgb8_source(rgb)));
            }
        }
        let Some((_, yuv)) = &current else { continue };
        let bits = enc.encode(yuv).map_err(|e| fail(&e))?;
        let is_sync = bits.frame_type() == FrameType::IDR;
        let mut sample = Vec::new();
        for l in 0..bits.num_layers() {
            let Some(layer) = bits.layer(l) else { continue };
            for k in 0..layer.nal_count() {
                let Some(nal) = layer.nal_unit(k).map(payload) else { continue };
                match nal.first().map(|b| b & 0x1f) {
                    Some(7) => sps = nal.to_vec(),
                    Some(8) => pps = nal.to_vec(),
                    Some(_) => {
                        sample.extend_from_slice(&(nal.len() as u32).to_be_bytes());
                        sample.extend_from_slice(nal);
                    }
                    None => {}
                }
            }
        }
        if !track {
            if sps.len() < 4 || pps.is_empty() {
                return Err(fail(&"el codificador no entregó la cabecera"));
            }
            mp4.add_track(&TrackConfig {
                track_type: TrackType::Video,
                timescale: TIMESCALE,
                language: "und".into(),
                media_conf: MediaConfig::AvcConfig(AvcConfig {
                    width: w as u16,
                    height: h as u16,
                    seq_param_set: sps.clone(),
                    pic_param_set: pps.clone(),
                }),
            })
            .map_err(|e| fail(&e))?;
            track = true;
        }
        let duration = TIMESCALE / FPS;
        let sample = Mp4Sample { start_time: time, duration, rendering_offset: 0, is_sync, bytes: sample.into() };
        mp4.write_sample(1, &sample).map_err(|e| fail(&e))?;
        time += duration as u64;
    }
    mp4.write_end().map_err(|e| fail(&e))?;
    let file = mp4.into_writer().into_inner().map_err(|e| fail(&e))?;
    file.sync_all().map_err(|e| io_msg("guardar el video", path, &e))?;
    drop(file);
    tmp.commit(path)
}
