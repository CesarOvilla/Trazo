//! Lector propio: el archivo no es de fiar, así que nada de índices sin comprobar.
use super::{BACKGROUND_NAME, KEYS};
use crate::Result;
use crate::atomic::io_msg;
use crate::format::check_size;
use std::path::Path;
use trazo_core::{Blend, Document, IRect, Layer, MAX_LAYERS, Px, Raster, premul};

/// Suma de áreas de todas las capas que se acepta descomprimir.
const MAX_LAYER_PIXELS: i64 = 600_000_000;
const MAX_FILE: u64 = 1 << 30;

fn damaged() -> String {
    "El archivo PSD está dañado.".into()
}

struct Cur<'a>(&'a [u8]);

impl<'a> Cur<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or_else(damaged)?;
        self.0 = b;
        Ok(a)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| damaged())
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.array()?))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(self.array()?))
    }
    /// Bloque precedido por su longitud de 32 bits.
    fn block(&mut self) -> Result<Cur<'a>> {
        let n = self.u32()? as usize;
        Ok(Cur(self.take(n)?))
    }
}

struct Record {
    top: i32,
    left: i32,
    w: usize,
    h: usize,
    channels: Vec<(i16, usize)>,
    blend: Blend,
    opacity: u8,
    clip: bool,
    flags: u8,
    name: String,
    locked: bool,
    /// Tipo de separador de grupo (`lsct`).
    section: u32,
    /// Máscara de capa: rectángulo, color por defecto y banderas.
    mask: Option<([i32; 4], u8, u8)>,
}

fn rect_size(top: i32, left: i32, bottom: i32, right: i32) -> Result<(usize, usize)> {
    let (w, h) = (right as i64 - left as i64, bottom as i64 - top as i64);
    if !(0..=30_000).contains(&w) || !(0..=30_000).contains(&h) {
        return Err(damaged());
    }
    Ok((w as usize, h as usize))
}

fn record(c: &mut Cur) -> Result<Record> {
    let (top, left, bottom, right) = (c.i32()?, c.i32()?, c.i32()?, c.i32()?);
    let (w, h) = rect_size(top, left, bottom, right)?;
    let n = c.u16()?;
    if n > 56 {
        return Err(damaged());
    }
    let channels = (0..n)
        .map(|_| Ok((c.u16()? as i16, c.u32()? as usize)))
        .collect::<Result<Vec<_>>>()?;
    if &c.array::<4>()? != b"8BIM" {
        return Err(damaged());
    }
    let key = c.array::<4>()?;
    let blend = KEYS.iter().find(|k| *k.1 == key).map_or(Blend::Normal, |k| k.0);
    let (opacity, clip, flags) = (c.u8()?, c.u8()? != 0, c.u8()?);
    c.u8()?;
    let mut extra = c.block()?;
    let mut m = extra.block()?;
    let mask = if m.0.len() >= 18 {
        let r = [m.i32()?, m.i32()?, m.i32()?, m.i32()?];
        Some((r, m.u8()?, m.u8()?))
    } else {
        None
    };
    extra.block()?;
    let len = extra.u8()? as usize;
    let mut name = String::from_utf8_lossy(extra.take(len)?).into_owned();
    extra.take((len + 1).next_multiple_of(4) - len - 1)?;
    let (mut locked, mut section) = (false, 0);
    while extra.0.len() >= 12 {
        let sig = extra.array::<4>()?;
        if &sig != b"8BIM" && &sig != b"8B64" {
            break;
        }
        let key = extra.array::<4>()?;
        let len = extra.u32()? as usize;
        let mut data = Cur(extra.take(len)?);
        if len % 2 == 1 {
            let _ = extra.take(1);
        }
        match &key {
            b"luni" => {
                let n = data.u32()? as usize;
                let units = data.take(n.checked_mul(2).ok_or_else(damaged)?)?;
                let units: Vec<u16> = units.as_chunks::<2>().0.iter().map(|&b| u16::from_be_bytes(b)).collect();
                name = String::from_utf16_lossy(&units).trim_end_matches('\0').to_string();
            }
            b"lspf" => locked = data.u32()? & 0x8000_0000 != 0,
            b"lsct" | b"lsdk" => section = data.u32()?,
            _ => {}
        }
    }
    Ok(Record { top, left, w, h, channels, blend, opacity, clip, flags, name, locked, section, mask })
}

fn unpack(mut src: &[u8], out: &mut [u8]) -> Result<()> {
    let mut at = 0;
    while at < out.len() {
        let (&n, rest) = src.split_first().ok_or_else(damaged)?;
        src = rest;
        if n < 128 {
            let n = n as usize + 1;
            let (a, b) = src.split_at_checked(n).ok_or_else(damaged)?;
            out.get_mut(at..at + n).ok_or_else(damaged)?.copy_from_slice(a);
            src = b;
            at += n;
        } else if n > 128 {
            let n = 257 - n as usize;
            let (&v, rest) = src.split_first().ok_or_else(damaged)?;
            src = rest;
            out.get_mut(at..at + n).ok_or_else(damaged)?.fill(v);
            at += n;
        }
    }
    Ok(())
}

/// Recorte `clip` (en coordenadas de la capa) de un plano `w`×`h`.
/// `counts` son las longitudes de fila si va en RLE.
fn crop_plane(data: &[u8], counts: Option<&[u8]>, w: usize, h: usize, clip: [usize; 4]) -> Result<Vec<u8>> {
    let [x0, y0, x1, y1] = clip;
    let mut out = vec![0; (x1 - x0) * (y1 - y0)];
    if out.is_empty() {
        return Ok(out);
    }
    let mut rest = data;
    let mut row = vec![0; w];
    for y in 0..h.min(y1) {
        let len = match counts {
            Some(c) => {
                let b = c.get(y * 2..y * 2 + 2).ok_or_else(damaged)?;
                u16::from_be_bytes([b[0], b[1]]) as usize
            }
            None => w,
        };
        let (line, tail) = rest.split_at_checked(len).ok_or_else(damaged)?;
        rest = tail;
        if y < y0 {
            continue;
        }
        if counts.is_some() {
            unpack(line, &mut row)?;
        } else {
            row.copy_from_slice(line);
        }
        let at = (y - y0) * (x1 - x0);
        out[at..at + x1 - x0].copy_from_slice(&row[x0..x1]);
    }
    Ok(out)
}

/// Un canal de capa: compresión + datos.
fn channel(data: &[u8], w: usize, h: usize, clip: [usize; 4]) -> Result<Vec<u8>> {
    let mut c = Cur(data);
    match c.u16()? {
        0 => crop_plane(c.0, None, w, h, clip),
        1 => {
            let counts = c.take(h * 2)?;
            crop_plane(c.0, Some(counts), w, h, clip)
        }
        _ => Err("Este PSD usa una compresión que no se admite. Vuelve a guardarlo con compatibilidad máxima.".into()),
    }
}

fn clip_to_canvas(top: i32, left: i32, w: usize, h: usize, canvas: IRect) -> (IRect, [usize; 4]) {
    let r = IRect::new(left, top, left.saturating_add(w as i32), top.saturating_add(h as i32)).intersect(canvas);
    if r.is_empty() {
        return (r, [0; 4]);
    }
    let x = |v: i32| (v as i64 - left as i64) as usize;
    let y = |v: i32| (v as i64 - top as i64) as usize;
    (r, [x(r.x0), y(r.y0), x(r.x1), y(r.y1)])
}

/// Lee los píxeles de una capa; consume sus canales de `data`.
fn pixels(rec: &Record, data: &mut Cur, w: i32, h: i32) -> Result<Raster> {
    let canvas = IRect::new(0, 0, w, h);
    let (r, clip) = clip_to_canvas(rec.top, rec.left, rec.w, rec.h, canvas);
    let n = r.width() as usize * r.height() as usize;
    let mut planes: [Option<Vec<u8>>; 4] = [None, None, None, None];
    let mut mask = None;
    for &(id, len) in &rec.channels {
        let bytes = data.take(len)?;
        match id {
            -1..=2 if n > 0 => planes[(id + 1) as usize] = Some(channel(bytes, rec.w, rec.h, clip)?),
            -2 => mask = Some(bytes),
            _ => {}
        }
    }
    let mut raster = Raster::new(w, h);
    if n == 0 {
        return Ok(raster);
    }
    let get = |p: usize, i: usize, default: u8| planes[p].as_ref().map_or(default, |v| v[i]);
    let mut px: Vec<Px> = (0..n)
        .map(|i| premul([get(1, i, 0), get(2, i, 0), get(3, i, 0)], get(0, i, 255)))
        .collect();
    // La máscara de capa se aplica para conservar lo que se veía.
    if let (Some(bytes), Some(([top, left, bottom, right], default, flags))) = (mask, rec.mask)
        && flags & 0x02 == 0
    {
        let (mw, mh) = rect_size(top, left, bottom, right)?;
        let (mr, mclip) = clip_to_canvas(top, left, mw, mh, r);
        let plane = if mr.is_empty() { vec![] } else { channel(bytes, mw, mh, mclip)? };
        for (i, p) in px.iter_mut().enumerate() {
            let (x, y) = (r.x0 + i as i32 % r.width(), r.y0 + i as i32 / r.width());
            let k = if mr.contains(x, y) {
                plane[((y - mr.y0) * mr.width() + x - mr.x0) as usize]
            } else {
                default
            };
            *p = p.map(|v| trazo_core::mul(v, k));
        }
    }
    raster.write_region(r, &px);
    raster.prune();
    Ok(raster)
}

fn layer(id: u64, name: String, raster: Raster) -> Layer {
    Layer {
        id,
        name,
        visible: true,
        opacity: 1.0,
        blend: Blend::Normal,
        clip: false,
        alpha_lock: false,
        locked: false,
        trace: false,
        raster,
    }
}

/// El color si la capa es el fondo que exporta Trazo.
fn background_of(l: &Layer) -> Option<[u8; 3]> {
    if l.name != BACKGROUND_NAME || !l.visible || l.opacity < 1.0 || l.blend != Blend::Normal || l.clip {
        return None;
    }
    let c = l.raster.get(0, 0);
    let all = l.raster.read_region(l.raster.bounds());
    (c[3] == 255 && all.iter().all(|&p| p == c)).then_some([c[0], c[1], c[2]])
}

fn parse(bytes: &[u8]) -> Result<Document> {
    let mut c = Cur(bytes);
    if &c.array::<4>()? != b"8BPS" || c.u16()? != 1 {
        return Err("El archivo no es un PSD (o es PSB, que no se admite).".into());
    }
    c.take(6)?;
    let nch = c.u16()? as usize;
    let (h, w) = (c.u32()?, c.u32()?);
    let (depth, mode) = (c.u16()?, c.u16()?);
    if depth != 8 || mode != 3 {
        return Err("Solo se pueden abrir PSD en modo RGB de 8 bits.".into());
    }
    check_size(w as i64, h as i64)?;
    if !(3..=56).contains(&nch) {
        return Err(damaged());
    }
    let (w, h) = (w as i32, h as i32);
    c.block()?;

    let mut dpi = 300;
    let mut res = c.block()?;
    while res.0.len() >= 12 {
        if &res.array::<4>()? != b"8BIM" {
            break;
        }
        let id = res.u16()?;
        let name = res.u8()? as usize;
        res.take((name + 1).next_multiple_of(2) - 1)?;
        let len = res.u32()? as usize;
        let mut data = Cur(res.take(len)?);
        if len % 2 == 1 {
            let _ = res.take(1);
        }
        if id == 0x03ED {
            dpi = (data.u32()? >> 16).clamp(1, 10_000);
        }
    }

    let mut section = c.block()?;
    let mut layers: Vec<Layer> = vec![];
    let mut transparency = false;
    let mut info = if section.0.is_empty() { Cur(&[]) } else { section.block()? };
    if !info.0.is_empty() {
        let count = info.u16()? as i16;
        transparency = count < 0;
        let count = count.unsigned_abs() as usize;
        // Cada grupo añade dos registros.
        if count > MAX_LAYERS * 4 {
            return Err(format!("El PSD tiene demasiadas capas (máximo {MAX_LAYERS})."));
        }
        let records = (0..count).map(|_| record(&mut info)).collect::<Result<Vec<_>>>()?;
        let area: i64 = records
            .iter()
            .map(|r| {
                let (c, _) = clip_to_canvas(r.top, r.left, r.w, r.h, IRect::new(0, 0, w, h));
                c.width() as i64 * c.height() as i64
            })
            .sum();
        if area > MAX_LAYER_PIXELS {
            return Err("El PSD es demasiado grande para abrirlo.".into());
        }
        // De abajo arriba: 3 abre un grupo por debajo y 1/2 es la carpeta que lo cierra.
        let mut groups = vec![];
        for rec in records {
            let visible = rec.flags & 0x02 == 0;
            let opacity = rec.opacity as f32 / 255.0;
            match rec.section {
                1 | 2 => {
                    for l in &mut layers[groups.pop().unwrap_or(0)..] {
                        l.visible &= visible;
                        l.opacity *= opacity;
                    }
                }
                3 => groups.push(layers.len()),
                _ => {}
            }
            if rec.section != 0 {
                for &(_, len) in &rec.channels {
                    info.take(len)?;
                }
                continue;
            }
            if layers.len() > MAX_LAYERS {
                return Err(format!("El PSD tiene demasiadas capas (máximo {MAX_LAYERS})."));
            }
            let raster = pixels(&rec, &mut info, w, h)?;
            let mut l = layer(layers.len() as u64 + 1, rec.name.clone(), raster);
            l.visible = visible;
            l.opacity = opacity;
            l.blend = rec.blend;
            l.clip = rec.clip;
            l.alpha_lock = rec.flags & 0x01 != 0;
            l.locked = rec.locked;
            layers.push(l);
        }
    }

    let mut background = None;
    if layers.len() > 1
        && let Some(color) = background_of(&layers[0])
    {
        background = Some(color);
        layers.remove(0);
    }
    if layers.len() > MAX_LAYERS {
        return Err(format!("El PSD tiene demasiadas capas (máximo {MAX_LAYERS})."));
    }
    // Sin capas: queda la imagen compuesta.
    if layers.is_empty() {
        let compression = c.u16()?;
        let (wu, hu) = (w as usize, h as usize);
        let planes = nch.min(4);
        let counts = match compression {
            0 => None,
            1 => Some(c.take(nch * hu * 2)?),
            _ => return Err(damaged()),
        };
        let mut data = c.0;
        let mut out = vec![];
        for i in 0..planes {
            let row_counts = counts.map(|v| &v[i * hu * 2..(i + 1) * hu * 2]);
            let len = match row_counts {
                Some(r) => r.as_chunks::<2>().0.iter().map(|&b| u16::from_be_bytes(b) as usize).sum(),
                None => wu * hu,
            };
            let (plane, rest) = data.split_at_checked(len).ok_or_else(damaged)?;
            data = rest;
            out.push(crop_plane(plane, row_counts, wu, hu, [0, 0, wu, hu])?);
        }
        let alpha = transparency && planes == 4;
        let px: Vec<Px> = (0..wu * hu)
            .map(|i| {
                let a = if alpha { out[3][i] } else { 255 };
                // Deshace el fundido sobre blanco.
                let f = |p: usize| out[p][i].saturating_sub(255 - a);
                [f(0), f(1), f(2), a]
            })
            .collect();
        layers.push(layer(1, "Capa 1".into(), Raster::from_pixels(w, h, &px)));
    }
    let top = layers.len() - 1;
    let mut doc = Document::from_layers(w, h, layers, top);
    doc.background = background;
    doc.dpi = dpi;
    Ok(doc)
}

/// PSD con capas de 8 bits RGB.
pub fn import_psd(path: &Path) -> Result<Document> {
    let err = |e: std::io::Error| io_msg("abrir", path, &e);
    if std::fs::metadata(path).map_err(err)?.len() > MAX_FILE {
        return Err("El PSD es demasiado grande para abrirlo.".into());
    }
    parse(&std::fs::read(path).map_err(err)?)
}
