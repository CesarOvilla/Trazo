//! Imagen compuesta y reducida, para miniaturas y fotogramas.
use trazo_core::{Document, Px, flatten, mul, unpremul};

/// Reduce promediando bloques; `dw`×`dh` no mayores que el origen.
pub fn downscale(src: &[Px], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<Px> {
    let mut out = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        let (y0, y1) = (y * sh / dh, ((y + 1) * sh / dh).max(y * sh / dh + 1).min(sh));
        for x in 0..dw {
            let (x0, x1) = (x * sw / dw, ((x + 1) * sw / dw).max(x * sw / dw + 1).min(sw));
            let mut s = [0u64; 4];
            for row in y0..y1 {
                for p in &src[row * sw + x0..row * sw + x1] {
                    for i in 0..4 {
                        s[i] += p[i] as u64;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            out.push(s.map(|v| ((v + n / 2) / n) as u8));
        }
    }
    out
}

/// Tamaño con el lado mayor ≤ `max`.
pub fn fit(w: usize, h: usize, max: usize) -> (usize, usize) {
    let big = w.max(h);
    if big <= max {
        return (w, h);
    }
    (((w * max + big / 2) / big).max(1), ((h * max + big / 2) / big).max(1))
}

pub fn thumbnail(doc: &Document) -> (usize, usize, Vec<Px>) {
    let (w, h) = (doc.width() as usize, doc.height() as usize);
    let (dw, dh) = fit(w, h, 512);
    (dw, dh, downscale(&flatten(doc), w, h, dw, dh))
}

pub fn straight_rgba(px: &[Px]) -> Vec<u8> {
    px.iter()
        .flat_map(|&p| {
            let c = unpremul(p);
            [c[0], c[1], c[2], p[3]]
        })
        .collect()
}

/// RGB opaco sobre `bg`.
pub fn rgb_over(px: &[Px], bg: [u8; 3]) -> Vec<u8> {
    px.iter()
        .flat_map(|p| {
            let k = 255 - p[3];
            [0, 1, 2].map(|i| p[i].saturating_add(mul(bg[i], k)))
        })
        .collect()
}
