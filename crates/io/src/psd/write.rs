use super::{BACKGROUND_NAME, KEYS};
use crate::Result;
use trazo_core::{Document, IRect, Px, Raster, flatten, unpremul};

fn u16be(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_be_bytes());
}
fn u32be(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_be_bytes());
}

fn size(n: usize) -> Result<u32> {
    u32::try_from(n).map_err(|_| "El dibujo es demasiado grande para PSD.".to_string())
}

/// PackBits de una fila.
fn pack(row: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < row.len() {
        let run = row[i..].iter().take(128).take_while(|&&b| b == row[i]).count();
        if run >= 3 {
            out.push((257 - run) as u8);
            out.push(row[i]);
            i += run;
            continue;
        }
        let start = i;
        while i < row.len() && i - start < 128 && !(i + 2 < row.len() && row[i] == row[i + 1] && row[i] == row[i + 2]) {
            i += 1;
        }
        out.push((i - start - 1) as u8);
        out.extend_from_slice(&row[start..i]);
    }
}

/// Filas RLE de un plano: (longitudes de fila, datos).
fn rle(plane: &[u8], w: usize, counts: &mut Vec<u8>, data: &mut Vec<u8>) {
    for row in plane.chunks(w.max(1)) {
        let before = data.len();
        pack(row, data);
        u16be(counts, (data.len() - before) as u16);
    }
}

/// Caja de los píxeles no transparentes.
fn bbox(r: &Raster) -> IRect {
    let mut out = IRect::EMPTY;
    for ty in 0..r.tiles_y() {
        for tx in 0..r.tiles_x() {
            let Some(t) = r.tile(tx, ty) else { continue };
            let c = r.tile_rect(tx, ty);
            for y in c.y0..c.y1 {
                let start = ((y - c.y0) * trazo_core::TILE) as usize;
                let row = &t.pixels()[start..start + c.width() as usize];
                if let Some(a) = row.iter().position(|p| p[3] != 0) {
                    let b = row.iter().rposition(|p| p[3] != 0).unwrap_or(a);
                    out = out.union(IRect::new(c.x0 + a as i32, y, c.x0 + b as i32 + 1, y + 1));
                }
            }
        }
    }
    out
}

struct Info<'a> {
    name: &'a str,
    rect: IRect,
    blend: &'static [u8; 4],
    opacity: f32,
    visible: bool,
    clip: bool,
    alpha_lock: bool,
    locked: bool,
}

/// Canales en el orden -1 (alfa), R, G, B; sin premultiplicar.
fn channels(px: &[Px], w: usize) -> [Vec<u8>; 4] {
    let straight: Vec<[u8; 3]> = px.iter().map(|&p| unpremul(p)).collect();
    let planes: [Vec<u8>; 4] = [
        px.iter().map(|p| p[3]).collect(),
        straight.iter().map(|c| c[0]).collect(),
        straight.iter().map(|c| c[1]).collect(),
        straight.iter().map(|c| c[2]).collect(),
    ];
    planes.map(|p| {
        let mut out = Vec::new();
        if p.is_empty() {
            u16be(&mut out, 0);
            return out;
        }
        let (mut counts, mut data) = (Vec::new(), Vec::new());
        rle(&p, w, &mut counts, &mut data);
        u16be(&mut out, 1);
        out.extend_from_slice(&counts);
        out.extend_from_slice(&data);
        out
    })
}

fn record(records: &mut Vec<u8>, l: &Info, lens: [usize; 4]) -> Result<()> {
    for v in [l.rect.y0, l.rect.x0, l.rect.y1, l.rect.x1] {
        u32be(records, v as u32);
    }
    u16be(records, 4);
    for (id, len) in [-1i16, 0, 1, 2].into_iter().zip(lens) {
        u16be(records, id as u16);
        u32be(records, size(len)?);
    }
    records.extend_from_slice(b"8BIM");
    records.extend_from_slice(l.blend);
    records.push((l.opacity.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
    records.push(l.clip as u8);
    records.push(0x08 | u8::from(l.alpha_lock) | if l.visible { 0 } else { 0x02 });
    records.push(0);

    let mut extra = Vec::new();
    u32be(&mut extra, 0); // máscara
    u32be(&mut extra, 0); // rangos de fusión
    // Nombre Pascal (solo ASCII); el bueno va en `luni`.
    let ascii: Vec<u8> = l.name.chars().take(63).map(|c| if c.is_ascii() { c as u8 } else { b'?' }).collect();
    let start = extra.len();
    extra.push(ascii.len() as u8);
    extra.extend_from_slice(&ascii);
    while !(extra.len() - start).is_multiple_of(4) {
        extra.push(0);
    }
    let name: Vec<u16> = l.name.encode_utf16().take(255).collect();
    extra.extend_from_slice(b"8BIMluni");
    u32be(&mut extra, (4 + name.len() * 2).next_multiple_of(4) as u32);
    u32be(&mut extra, name.len() as u32);
    for u in &name {
        u16be(&mut extra, *u);
    }
    if name.len() % 2 == 1 {
        u16be(&mut extra, 0);
    }
    if l.alpha_lock || l.locked {
        extra.extend_from_slice(b"8BIMlspf");
        u32be(&mut extra, 4);
        u32be(&mut extra, if l.locked { 0x8000_0000 } else { 1 });
    }
    u32be(records, extra.len() as u32);
    records.extend_from_slice(&extra);
    Ok(())
}

pub(crate) fn encode(doc: &Document) -> Result<Vec<u8>> {
    let (w, h) = (doc.width() as usize, doc.height() as usize);
    let (mut records, mut data) = (Vec::new(), Vec::new());
    let mut count = 0i16;
    let mut add = |info: Info, px: &[Px]| -> Result<()> {
        let ch = channels(px, info.rect.width() as usize);
        record(&mut records, &info, [ch[0].len(), ch[1].len(), ch[2].len(), ch[3].len()])?;
        for c in ch {
            data.extend_from_slice(&c);
        }
        count += 1;
        Ok(())
    };
    if let Some(c) = doc.background {
        let info = Info {
            name: BACKGROUND_NAME,
            rect: doc.bounds(),
            blend: b"norm",
            opacity: 1.0,
            visible: true,
            clip: false,
            alpha_lock: false,
            locked: false,
        };
        add(info, &vec![[c[0], c[1], c[2], 255]; w * h])?;
    }
    let mut has_base = false;
    for l in &doc.layers {
        let rect = bbox(&l.raster);
        let info = Info {
            name: &l.name,
            rect,
            blend: KEYS.iter().find(|k| k.0 == l.blend).map_or(b"norm", |k| k.1),
            opacity: l.opacity,
            // La imagen para calcar va apagada: no es parte del dibujo.
            visible: l.visible && !l.trace,
            // Sin base propia no recorta; en PSD recortaría contra el fondo.
            clip: l.clip && has_base && !l.trace,
            alpha_lock: l.alpha_lock,
            locked: l.locked,
        };
        has_base |= !l.clip;
        add(info, &l.raster.read_region(rect))?;
    }

    let mut out = b"8BPS".to_vec();
    u16be(&mut out, 1);
    out.extend_from_slice(&[0; 6]);
    let alpha = doc.background.is_none();
    let nch = if alpha { 4 } else { 3 };
    u16be(&mut out, nch);
    u32be(&mut out, h as u32);
    u32be(&mut out, w as u32);
    u16be(&mut out, 8);
    u16be(&mut out, 3); // RGB
    u32be(&mut out, 0); // modo de color

    // Recursos: resolución.
    let dpi = doc.dpi.clamp(1, 30_000) << 16;
    u32be(&mut out, 28);
    out.extend_from_slice(b"8BIM");
    u16be(&mut out, 0x03ED);
    u16be(&mut out, 0);
    u32be(&mut out, 16);
    for _ in 0..2 {
        u32be(&mut out, dpi);
        u16be(&mut out, 1);
        u16be(&mut out, 2);
    }

    let mut info = Vec::new();
    // Negativo: el cuarto canal de la imagen compuesta es su transparencia.
    u16be(&mut info, if alpha { -count } else { count } as u16);
    info.extend_from_slice(&records);
    info.extend_from_slice(&data);
    info.resize(info.len().next_multiple_of(4), 0);
    u32be(&mut out, size(info.len() + 8)?);
    u32be(&mut out, info.len() as u32);
    out.extend_from_slice(&info);
    u32be(&mut out, 0); // máscara global

    // Imagen compuesta. Como hace Photoshop, lo transparente va fundido sobre blanco.
    let flat = flatten(doc);
    let (mut counts, mut pixels) = (Vec::new(), Vec::new());
    for c in 0..nch as usize {
        let plane: Vec<u8> = flat
            .iter()
            .map(|p| if c == 3 { p[3] } else { p[c].saturating_add(255 - p[3]) })
            .collect();
        rle(&plane, w, &mut counts, &mut pixels);
    }
    u16be(&mut out, 1);
    out.extend_from_slice(&counts);
    out.extend_from_slice(&pixels);
    Ok(out)
}
