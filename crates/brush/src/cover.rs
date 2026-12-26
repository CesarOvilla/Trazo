//! Cobertura del trazo por tiles en coma flotante y recomposición sobre la copia base.
use crate::BrushMode;
use crate::dab::Dab;
use crate::paper::{SIDE, clamp01, paper, smooth};
use rayon::prelude::*;
use std::sync::Arc;
use trazo_core::{IRect, Mask, Px, Raster, TILE, Tile};

pub const N: usize = (TILE * TILE) as usize;
const T: usize = TILE as usize;
/// Píxeles de trabajo a partir de los cuales repartir entre hilos compensa.
const PARALLEL: i64 = 120_000;

#[derive(Clone)]
pub struct CoverTile {
    a: Box<[f32]>,
    /// Color por píxel, solo en pinceles que recogen color.
    rgb: Option<Box<[[f32; 3]]>>,
    /// Última estampa que lo tocó.
    pub last_step: u32,
}

pub struct Cover {
    pub tiles: Vec<Option<Box<CoverTile>>>,
    tw: i32,
    bounds: IRect,
    colored: bool,
    grain: f32,
}

/// Zona tocada de un tile, en coordenadas del lienzo.
pub type Touched = Vec<((i32, i32), IRect)>;

impl Cover {
    pub fn new(r: &Raster, colored: bool, grain: f32) -> Self {
        let n = (r.tiles_x() * r.tiles_y()) as usize;
        Self { tiles: vec![None; n], tw: r.tiles_x(), bounds: r.bounds(), colored, grain: clamp01(grain) }
    }
    pub fn index(&self, t: (i32, i32)) -> usize {
        (t.1 * self.tw + t.0) as usize
    }
    /// Suma las estampas en orden. El orden dentro de cada tile no depende de los hilos.
    pub fn accumulate(&mut self, dabs: &[Dab], bristles: &[f32]) -> Touched {
        struct Job<'a> {
            at: (i32, i32),
            rect: IRect,
            tile: Box<CoverTile>,
            dabs: Vec<&'a Dab>,
        }
        let mut slot = vec![u32::MAX; self.tiles.len()];
        let mut jobs: Vec<Job> = vec![];
        let mut work = 0i64;
        for d in dabs {
            let r = d.rect.intersect(self.bounds);
            if r.is_empty() || d.cap <= 0.0 {
                continue;
            }
            work += r.width() as i64 * r.height() as i64;
            for ty in r.y0 / TILE..=(r.y1 - 1) / TILE {
                for tx in r.x0 / TILE..=(r.x1 - 1) / TILE {
                    let i = self.index((tx, ty));
                    if slot[i] == u32::MAX {
                        slot[i] = jobs.len() as u32;
                        let colored = self.colored;
                        let tile = self.tiles[i].take().unwrap_or_else(|| {
                            Box::new(CoverTile {
                                a: vec![0.0; N].into_boxed_slice(),
                                rgb: colored.then(|| vec![[0.0; 3]; N].into_boxed_slice()),
                                last_step: 0,
                            })
                        });
                        jobs.push(Job { at: (tx, ty), rect: IRect::EMPTY, tile, dabs: vec![] });
                    }
                    let j = &mut jobs[slot[i] as usize];
                    let t = IRect::new(tx * TILE, ty * TILE, (tx + 1) * TILE, (ty + 1) * TILE);
                    j.rect = j.rect.union(r.intersect(t));
                    j.dabs.push(d);
                }
            }
        }
        let (grain, bounds) = (self.grain, self.bounds);
        let run = |j: &mut Job| {
            for group in j.dabs.chunk_by(|a, b| a.step == b.step) {
                j.tile.last_step = group[0].step;
                stamp(&mut j.tile, j.at, bounds, group, grain, bristles);
            }
        };
        if work > PARALLEL && jobs.len() > 1 { jobs.par_iter_mut().for_each(run) } else { jobs.iter_mut().for_each(run) }
        jobs.into_iter()
            .map(|j| {
                let i = self.index(j.at);
                self.tiles[i] = Some(j.tile);
                (j.at, j.rect)
            })
            .collect()
    }
}

/// Aplica las estampas de un mismo instante como una sola (máximo de sus máscaras), para
/// que las copias simétricas no se sumen donde coinciden. En puntas difusas ya separadas
/// se pasa poco a poco a la suma normal: el máximo dejaría una veta clara en el eje.
///
/// Cada estampa acerca la cobertura a `tope·min(1, m/flujo)`. Con flujo 1 eso es la
/// envolvente de las estampas (bordes con antialias limpio y presión que nunca se
/// satura); con flujo bajo, la acumulación clásica de aerógrafo.
fn stamp(tile: &mut CoverTile, at: (i32, i32), bounds: IRect, group: &[&Dab], grain: f32, bristles: &[f32]) {
    let t = IRect::new(at.0 * TILE, at.1 * TILE, (at.0 + 1) * TILE, (at.1 + 1) * TILE).intersect(bounds);
    let d0 = group[0];
    let area = group.iter().fold(IRect::EMPTY, |r, d| r.union(d.rect.intersect(t)));
    let n = area.width() as usize;
    let (f, cap) = (d0.flow, d0.cap);
    let f2 = f * f;
    let blend = if group.len() > 1 && f < 0.999 { d0.apart } else { 0.0 };
    for y in area.y0..area.y1 {
        let mut buf = [0f32; T];
        let mut left = [1f32; T];
        let mut any = false;
        for d in group {
            let r = d.rect.intersect(t);
            if y >= r.y0 && y < r.y1 {
                any = true;
                let span = (r.x0 - area.x0) as usize..(r.x1 - area.x0) as usize;
                if blend > 0.0 {
                    let mut one = [0f32; T];
                    d.mask_row(y, r.x0, &mut one[span.clone()], bristles);
                    for i in span {
                        buf[i] = buf[i].max(one[i]);
                        left[i] *= 1.0 - one[i];
                    }
                } else {
                    d.mask_row(y, r.x0, &mut buf[span], bristles);
                }
            }
        }
        if !any {
            continue;
        }
        if blend > 0.0 {
            for (m, l) in buf[..n].iter_mut().zip(&left) {
                *m += (1.0 - l - *m) * blend;
            }
        }
        let m = &buf[..n];
        let mut caps = [cap; T];
        if grain > 0.0 {
            let row = &paper().fine[(y as usize & (SIDE - 1)) * SIDE..][..SIDE];
            // Más presión hunde el lápiz en el papel: se llenan los valles.
            let fill = 0.18 + 0.5 * d0.pressure;
            for (i, c) in caps[..n].iter_mut().enumerate() {
                let h = row[(area.x0 as usize + i) & (SIDE - 1)];
                let lo = fill * (0.35 + 0.65 * m[i]);
                *c *= 1.0 - grain * clamp01((h - lo) * 1.7);
            }
        }
        let o = ((y - t.y0) * TILE + area.x0 - at.0 * TILE) as usize;
        let cov = &mut tile.a[o..o + n];
        match &mut tile.rgb {
            None => {
                for ((a, m), c) in cov.iter_mut().zip(m).zip(&caps) {
                    let fm = f * m;
                    *a += (c * fm - *a * fm.max(f2)).max(0.0);
                }
            }
            Some(rgb) => {
                for (((a, m), c), px) in cov.iter_mut().zip(m).zip(&caps).zip(&mut rgb[o..o + n]) {
                    let fm = f * m;
                    if fm <= 0.0 {
                        continue;
                    }
                    let inc = (c * fm - *a * fm.max(f2)).max(0.0);
                    *a += inc;
                    let w = fm.max(inc / a.max(1e-9));
                    for (p, c) in px.iter_mut().zip(d0.rgb) {
                        *p += (c - *p) * w;
                    }
                }
            }
        }
    }
}

/// Cómo se lleva la cobertura a la capa.
pub struct Paint<'a> {
    pub base: &'a Raster,
    pub selection: Option<&'a Mask>,
    pub mode: BrushMode,
    pub alpha_lock: bool,
    pub opacity: f32,
    pub color: [f32; 3],
    pub wet_edge: f32,
}

/// Acuarela: el pigmento se junta donde la cobertura es media, o sea en el borde.
#[inline(always)]
fn pool(c: f32, e: f32) -> f32 {
    const PEAK: f32 = 0.5;
    let ring = if c < PEAK { smooth(c / PEAK) } else { 1.0 - 0.6 * smooth((c - PEAK) / (1.0 - PEAK)) };
    c + (ring - c) * e
}

impl Paint<'_> {
    /// Reescribe `touched` en la capa a partir de la base y la cobertura.
    pub fn recompose(&self, layer: &mut Raster, cover: &Cover, touched: &Touched) {
        struct Job<'a> {
            at: (i32, i32),
            rect: IRect,
            tile: Arc<Tile>,
            cover: Option<&'a CoverTile>,
        }
        let mut jobs = vec![];
        let mut work = 0;
        for &(at, rect) in touched {
            let rect = rect.intersect(cover.bounds);
            let cov = cover.tiles[cover.index(at)].as_deref();
            let tile = match layer.tile(at.0, at.1) {
                Some(t) => t.clone(),
                None if self.creates(at, rect, cov) => Arc::new(Tile::empty()),
                None => continue,
            };
            // Se saca del ráster para poder escribir en varios tiles a la vez.
            layer.set_tile(at.0, at.1, None);
            work += rect.width() as i64 * rect.height() as i64;
            jobs.push(Job { at, rect, tile, cover: cov });
        }
        let run = |j: &mut Job| self.tile(Arc::make_mut(&mut j.tile).pixels_mut(), j.at, j.rect, j.cover);
        if work > PARALLEL / 2 && jobs.len() > 1 {
            jobs.par_iter_mut().for_each(run)
        } else {
            jobs.iter_mut().for_each(run)
        }
        for j in jobs {
            layer.set_tile(j.at.0, j.at.1, Some(j.tile));
        }
    }
    /// ¿Hay algo que pintar en un tile que aún no existe?
    fn creates(&self, at: (i32, i32), r: IRect, cov: Option<&CoverTile>) -> bool {
        let Some(c) = cov else { return false };
        if self.alpha_lock || self.mode == BrushMode::Erase {
            return false;
        }
        (r.y0..r.y1).any(|y| {
            let o = ((y - at.1 * TILE) * TILE - at.0 * TILE) as isize;
            (r.x0..r.x1).any(|x| {
                c.a[(o + x as isize) as usize] * self.opacity > 0.5 / 255.0
                    && self.selection.is_none_or(|s| s.get(x, y) > 0)
            })
        })
    }
    fn tile(&self, out: &mut [Px], at: (i32, i32), r: IRect, cov: Option<&CoverTile>) {
        const CLEAR: [Px; T] = [[0; 4]; T];
        let base = self.base.tile(at.0, at.1);
        let n = r.width() as usize;
        for y in r.y0..r.y1 {
            let o = ((y - at.1 * TILE) * TILE + r.x0 - at.0 * TILE) as usize;
            let src: &[Px] = base.map_or(&CLEAR[..n], |b| &b.pixels()[o..o + n]);
            let dst = &mut out[o..o + n];
            let Some(cov) = cov else {
                dst.copy_from_slice(src);
                continue;
            };
            let mut a = [0f32; T];
            let a = &mut a[..n];
            for (a, c) in a.iter_mut().zip(&cov.a[o..o + n]) {
                *a = if self.wet_edge > 0.0 { pool(*c, self.wet_edge) } else { *c } * self.opacity;
            }
            if let Some(s) = self.selection {
                for (i, a) in a.iter_mut().enumerate() {
                    *a *= s.get(r.x0 + i as i32, y) as f32 / 255.0;
                }
            }
            if self.mode == BrushMode::Erase {
                for ((d, s), a) in dst.iter_mut().zip(src).zip(a.iter()) {
                    *d = s.map(|v| (v as f32 * (1.0 - a) + 0.5) as u8);
                }
                continue;
            }
            let rgb = cov.rgb.as_ref().map(|c| &c[o..o + n]);
            for i in 0..n {
                let (s, k) = (src[i], a[i]);
                let c = rgb.map_or(self.color, |c| c[i]);
                // Con el alfa bloqueado, la pintura solo cubre lo que ya había.
                let top = if self.alpha_lock { s[3] as f32 * k } else { 255.0 * k };
                let f = |j: usize| (c[j] * top + s[j] as f32 * (1.0 - k) + 0.5) as u8;
                let al = if self.alpha_lock { s[3] } else { (top + s[3] as f32 * (1.0 - k) + 0.5) as u8 };
                dst[i] = [f(0), f(1), f(2), al];
            }
        }
    }
}
