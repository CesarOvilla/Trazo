//! Difuminar y desenfocar: modifican una copia de trabajo de la capa en coma flotante.
//! En premultiplicado, así los píxeles transparentes no aportan negro.
use crate::BrushMode;
use crate::cover::{N, Touched};
use crate::dab::Dab;
use rayon::prelude::*;
use std::sync::Arc;
use trazo_core::{IRect, Mask, Raster, TILE, Tile};

type F4 = [f32; 4];

pub struct Work {
    pub tiles: Vec<Option<Box<[F4]>>>,
    tw: i32,
    bounds: IRect,
    /// Pintura que arrastra la punta, una por copia simétrica.
    carried: Vec<Option<Vec<F4>>>,
    /// Medio lado del cuadrado arrastrado.
    half: i32,
    size: f32,
    buf: Vec<F4>,
    tmp: Vec<F4>,
}

#[inline(always)]
fn mix(a: F4, b: F4, t: f32) -> F4 {
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t)
}

impl Work {
    pub fn new(r: &Raster, copies: usize, size: f32) -> Self {
        Self {
            tiles: vec![None; (r.tiles_x() * r.tiles_y()) as usize],
            tw: r.tiles_x(),
            bounds: r.bounds(),
            carried: vec![None; copies],
            half: (size * 0.5).ceil() as i32 + 2,
            size,
            buf: vec![],
            tmp: vec![],
        }
    }
    /// Lee `r` en `self.buf`. Fuera del lienzo repite el borde: si leyera transparente,
    /// el difuminado metería huecos desde la orilla.
    fn read(&mut self, base: &Raster, r: IRect) {
        let w = r.width() as usize;
        self.buf.clear();
        self.buf.resize(w * r.height() as usize, [0.0; 4]);
        let inside = r.intersect(self.bounds);
        if inside.is_empty() {
            return;
        }
        for (tx, ty) in base.tiles_in(inside) {
            let c = base.tile_rect(tx, ty).intersect(inside);
            let n = c.width() as usize;
            let work = self.tiles[(ty * self.tw + tx) as usize].as_ref();
            let orig = base.tile(tx, ty);
            for y in c.y0..c.y1 {
                let s = ((y - ty * TILE) * TILE + c.x0 - tx * TILE) as usize;
                let d = (y - r.y0) as usize * w + (c.x0 - r.x0) as usize;
                let dst = &mut self.buf[d..d + n];
                if let Some(t) = work {
                    dst.copy_from_slice(&t[s..s + n]);
                } else if let Some(t) = orig {
                    for (d, s) in dst.iter_mut().zip(&t.pixels()[s..s + n]) {
                        *d = s.map(|v| v as f32 / 255.0);
                    }
                }
            }
        }
        if inside != r {
            let (l, rt) = ((inside.x0 - r.x0) as usize, (inside.x1 - r.x0) as usize);
            for y in inside.y0..inside.y1 {
                let row = &mut self.buf[(y - r.y0) as usize * w..][..w];
                let (a, b) = (row[l], row[rt - 1]);
                row[..l].fill(a);
                row[rt..].fill(b);
            }
            for y in r.y0..r.y1 {
                if y < inside.y0 || y >= inside.y1 {
                    let s = (y.clamp(inside.y0, inside.y1 - 1) - r.y0) as usize * w;
                    self.buf.copy_within(s..s + w, (y - r.y0) as usize * w);
                }
            }
        }
    }
    pub fn apply(&mut self, base: &Raster, sel: Option<&Mask>, mode: BrushMode, dabs: &[Dab], bristles: &[f32]) -> Touched {
        let mut touched: Touched = vec![];
        for d in dabs {
            let area = d.rect.intersect(self.bounds);
            let smudge = mode == BrushMode::Smudge;
            if area.is_empty() {
                // Fuera del lienzo no hay pintura que arrastrar.
                self.carried[d.copy as usize] = None;
                continue;
            }
            // Zona de la que sale lo que se mezcla en el lienzo, y con qué fuerza.
            let (from, strength) = if smudge {
                let (cx, cy) = (d.cx.floor() as i32, d.cy.floor() as i32);
                let from = IRect::new(cx - self.half, cy - self.half, cx + self.half + 1, cy + self.half + 1);
                self.read(base, from);
                // La carga retiene más cuanto más se aprieta.
                let keep = d.flow.powf(1.0 / d.cap.max(0.02));
                match &mut self.carried[d.copy as usize] {
                    c @ None => {
                        *c = Some(self.buf.clone());
                        continue;
                    }
                    Some(c) => {
                        for (c, b) in c.iter_mut().zip(&self.buf) {
                            *c = mix(*b, *c, keep);
                        }
                    }
                }
                (from, 1.0)
            } else {
                let k = (self.size * 0.07).round().clamp(1.0, 12.0) as i32;
                let from = area.expand(2 * k);
                self.read(base, from);
                box_blur(&mut self.buf, &mut self.tmp, from.width() as usize, k as usize);
                (from, d.flow * d.cap)
            };
            let w = from.width() as usize;
            let src = if smudge { self.carried[d.copy as usize].as_ref().unwrap_or(&self.buf) } else { &self.buf };
            for (tx, ty) in base.tiles_in(area) {
                let c = base.tile_rect(tx, ty).intersect(area).intersect(from);
                if c.is_empty() {
                    continue;
                }
                let orig = base.tile(tx, ty);
                let t = self.tiles[(ty * self.tw + tx) as usize].get_or_insert_with(|| match orig {
                    Some(t) => t.pixels().iter().map(|p| p.map(|v| v as f32 / 255.0)).collect(),
                    None => vec![[0.0; 4]; N].into_boxed_slice(),
                });
                let n = c.width() as usize;
                for y in c.y0..c.y1 {
                    let mut m = [0f32; TILE as usize];
                    d.mask_row(y, c.x0, &mut m[..n], bristles);
                    let o = ((y - ty * TILE) * TILE + c.x0 - tx * TILE) as usize;
                    let s = (y - from.y0) as usize * w + (c.x0 - from.x0) as usize;
                    for i in 0..n {
                        if m[i] > 0.0 && sel.is_none_or(|k| k.get(c.x0 + i as i32, y) > 0) {
                            t[o + i] = mix(t[o + i], src[s + i], m[i] * strength);
                        }
                    }
                }
                match touched.iter_mut().find(|t| t.0 == (tx, ty)) {
                    Some(t) => t.1 = t.1.union(c),
                    None => touched.push(((tx, ty), c)),
                }
            }
        }
        touched
    }
    /// Lleva la copia de trabajo a la capa, mezclada con la base según la opacidad.
    pub fn recompose(&self, layer: &mut Raster, base: &Raster, sel: Option<&Mask>, lock: bool, opacity: f32, touched: &Touched) {
        let jobs: Vec<_> = touched
            .iter()
            .map(|&(at, r)| {
                let t = layer.tile(at.0, at.1).cloned();
                layer.set_tile(at.0, at.1, None);
                (at, r, t)
            })
            .collect();
        let done: Vec<_> = jobs
            .into_par_iter()
            .with_min_len(4)
            .map(|(at, r, tile)| {
                let Some(work) = &self.tiles[(at.1 * self.tw + at.0) as usize] else { return (at, tile) };
                let orig = base.tile(at.0, at.1);
                if lock && orig.is_none() {
                    return (at, tile);
                }
                let fresh = tile.is_none();
                let mut tile = tile.unwrap_or_else(|| Arc::new(Tile::empty()));
                let out = Arc::make_mut(&mut tile).pixels_mut();
                let mut any = false;
                for y in r.y0..r.y1 {
                    for x in r.x0..r.x1 {
                        let i = ((y - at.1 * TILE) * TILE + x - at.0 * TILE) as usize;
                        let b = orig.map_or([0; 4], |t| t.pixels()[i]);
                        let k = opacity * sel.map_or(1.0, |s| s.get(x, y) as f32 / 255.0);
                        let bf = b.map(|v| v as f32 / 255.0);
                        let mut w = work[i];
                        if lock {
                            // Solo cambia el color; donde el arrastre quedó transparente no hay color fiable.
                            w = if w[3] > 0.004 { w.map(|v| v / work[i][3] * bf[3]) } else { bf };
                            w[3] = bf[3];
                        }
                        let v = mix(bf, w, k);
                        let a = (v[3] * 255.0 + 0.5) as u8;
                        let c = |j: usize| ((v[j] * 255.0 + 0.5) as u8).min(a);
                        out[i] = [c(0), c(1), c(2), a];
                        any |= a > 0;
                    }
                }
                (at, (any || !fresh).then_some(tile))
            })
            .collect();
        for (at, t) in done {
            layer.set_tile(at.0, at.1, t);
        }
    }
}

/// Media móvil separable con ventana `2k+1`; las estampas sucesivas la vuelven gaussiana.
fn box_blur(buf: &mut [F4], tmp: &mut Vec<F4>, w: usize, k: usize) {
    let h = buf.len() / w;
    let inv = 1.0 / (2 * k + 1) as f32;
    tmp.clear();
    tmp.resize(buf.len(), [0.0; 4]);
    for y in 0..h {
        let s = &buf[y * w..][..w];
        let d = &mut tmp[y * w..][..w];
        let mut sum = [0f32; 4];
        for i in 0..=2 * k {
            let p = s[i.saturating_sub(k).min(w - 1)];
            (0..4).for_each(|c| sum[c] += p[c]);
        }
        for x in 0..w {
            d[x] = sum.map(|v| (v * inv).max(0.0));
            let (a, b) = (s[(x + k + 1).min(w - 1)], s[x.saturating_sub(k)]);
            (0..4).for_each(|c| sum[c] += a[c] - b[c]);
        }
    }
    let mut sum = vec![[0f32; 4]; w];
    for i in 0..=2 * k {
        let r = i.saturating_sub(k).min(h - 1);
        for (s, p) in sum.iter_mut().zip(&tmp[r * w..][..w]) {
            (0..4).for_each(|c| s[c] += p[c]);
        }
    }
    for y in 0..h {
        for (d, s) in buf[y * w..][..w].iter_mut().zip(&sum) {
            *d = s.map(|v| (v * inv).max(0.0));
        }
        let (a, b) = (&tmp[(y + k + 1).min(h - 1) * w..][..w], &tmp[y.saturating_sub(k) * w..][..w]);
        for ((s, a), b) in sum.iter_mut().zip(a).zip(b) {
            (0..4).for_each(|c| s[c] += a[c] - b[c]);
        }
    }
}
