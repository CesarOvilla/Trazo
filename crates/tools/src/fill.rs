use crate::paint::{Out, lerp_px, paint};
use crate::{dist, to_px};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use trazo_core::{Blend, Document, IRect, Mask, Px, TILE, blend_px, composite_tile, flatten, mul, premul, unpremul};

/// De dónde toma los colores el bote o la varita.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Reference {
    #[default]
    Canvas,
    ActiveLayer,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FillOptions {
    /// Parecido de color, 0..=1.
    pub tolerance: f32,
    /// Crece (o encoge) el relleno, en píxeles, para meterse bajo la línea.
    pub expand: f32,
    /// Cierra huecos de hasta tantos píxeles; 0 lo apaga.
    pub gap: u32,
    /// Solo la zona conectada; si no, todo el color parecido.
    pub contiguous: bool,
    pub reference: Reference,
}
impl Default for FillOptions {
    fn default() -> Self {
        Self { tolerance: 0.15, expand: 1.5, gap: 0, contiguous: true, reference: Reference::Canvas }
    }
}

/// Diferencia perceptual 0..=1 (YIQ). Se compara sobre negro y sobre blanco para que
/// lo transparente no se confunda con ningún color.
fn color_dist(a: Px, b: Px) -> f32 {
    if a == b {
        return 0.0;
    }
    let d = |white: bool| {
        let k = if white { b[3] as f32 - a[3] as f32 } else { 0.0 };
        let [r, g, bl] = [0, 1, 2].map(|i| a[i] as f32 - b[i] as f32 + k);
        let y = 0.298_895 * r + 0.586_622 * g + 0.114_482 * bl;
        let i = 0.595_978 * r - 0.274_176 * g - 0.321_802 * bl;
        let q = 0.211_470 * r - 0.522_617 * g + 0.311_147 * bl;
        0.5053 * y * y + 0.299 * i * i + 0.1957 * q * q
    };
    (d(false).max(d(true)) / 35215.0).sqrt().min(1.0)
}

/// Relleno por líneas de barrido, conectividad de 4.
fn flood(w: usize, h: usize, pass: &[u8], seed: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    let mut stack = vec![seed];
    while let Some(i) = stack.pop() {
        if out[i] != 0 || pass[i] == 0 {
            continue;
        }
        let y = i / w;
        let (row0, row1) = (y * w, (y + 1) * w);
        let (mut a, mut b) = (i, i + 1);
        while a > row0 && pass[a - 1] != 0 {
            a -= 1;
        }
        while b < row1 && pass[b] != 0 {
            b += 1;
        }
        out[a..b].fill(255);
        let mut scan = |a: usize, b: usize| {
            let mut open = false;
            for j in a..b {
                let free = pass[j] != 0 && out[j] == 0;
                if free && !open {
                    stack.push(j);
                }
                open = free;
            }
        };
        if y > 0 {
            scan(a - w, b - w);
        }
        if y + 1 < h {
            scan(a + w, b + w);
        }
    }
    out
}

fn neighbors(w: usize, h: usize, i: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    [(x > 0).then(|| i - 1), (x + 1 < w).then_some(i + 1), (y > 0).then(|| i.wrapping_sub(w)), (y + 1 < h).then_some(i + w)]
        .into_iter()
        .flatten()
}

/// Relleno que no cruza aberturas de hasta `gap` píxeles. Se rellena el núcleo (lo que
/// está lejos de toda barrera) y luego todos los núcleos avanzan a la vez hacia las
/// líneas: el color llega hasta ellas y en una abertura se topa con el de afuera.
fn flood_gap(w: usize, h: usize, pass: &[u8], seed: usize, gap: u32) -> Vec<u8> {
    let near = dist::nearest(w, h, |i| pass[i] == 0);
    let clear: Vec<f32> = near
        .par_iter()
        .enumerate()
        .map(|(i, &n)| {
            let (x, y) = (i % w, i / w);
            let edge = (x + 1).min(w - x).min(y + 1).min(h - y) as f32;
            dist::dist2(w, i, n).min(edge * edge)
        })
        .collect();
    let mut gap = gap.min((w + h) as u32);
    while gap > 0 {
        let r = (gap as f32 + 1.0) / 2.0 + 0.25;
        let core: Vec<u8> = clear.par_iter().map(|&d| (d > r * r) as u8).collect();
        if let Some(start) = nearest_core(w, h, pass, &core, seed, (r * 4.0) as usize + 4) {
            let ours = flood(w, h, &core, start);
            let mut label: Vec<u8> =
                ours.par_iter().zip(&core).map(|(&o, &c)| if o != 0 { 1 } else { c * 2 }).collect();
            let open = |l: &[u8], j: usize| l[j] == 0 && pass[j] != 0;
            let mut front: Vec<usize> = (0..w * h)
                .into_par_iter()
                .filter(|&i| label[i] != 0 && neighbors(w, h, i).any(|j| open(&label, j)))
                .collect();
            for _ in 0..(r * 6.0) as usize + 2 {
                let mut next = vec![];
                for &i in &front {
                    for j in neighbors(w, h, i) {
                        if open(&label, j) {
                            label[j] = label[i];
                            next.push(j);
                        }
                    }
                }
                front = next;
            }
            label.par_iter_mut().for_each(|l| *l = if *l == 1 { 255 } else { 0 });
            return label;
        }
        // Zona más angosta que el hueco pedido: se prueba con uno menor.
        gap /= 2;
    }
    flood(w, h, pass, seed)
}

fn nearest_core(w: usize, h: usize, pass: &[u8], core: &[u8], seed: usize, limit: usize) -> Option<usize> {
    let mut seen = vec![false; w * h];
    seen[seed] = true;
    let mut front = vec![seed];
    for _ in 0..=limit {
        if let Some(&i) = front.iter().find(|&&i| core[i] != 0) {
            return Some(i);
        }
        let mut next = vec![];
        for &i in &front {
            for j in neighbors(w, h, i) {
                if pass[j] != 0 && !seen[j] {
                    seen[j] = true;
                    next.push(j);
                }
            }
        }
        front = next;
    }
    None
}

/// Crece la zona hasta meterse bajo la línea, sin salir por el otro lado: avanza solo
/// mientras el dibujo no vuelva a parecerse al color de partida.
fn expand(w: usize, h: usize, inside: &[u8], px: f32, ink: impl Fn(usize) -> f32 + Sync) -> Vec<u8> {
    let mut cov = dist::grow(w, h, inside, px);
    if px.is_nan() || px <= 0.0 {
        return cov;
    }
    let around = |i: usize| {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy))).filter_map(move |(x, y)| {
            (x >= 0 && y >= 0 && x < w as i32 && y < h as i32).then(|| y as usize * w + x as usize)
        })
    };
    let mut ok = inside.to_vec();
    let mut front: Vec<usize> =
        (0..w * h).into_par_iter().filter(|&i| inside[i] != 0 && around(i).any(|j| inside[j] == 0)).collect();
    while !front.is_empty() {
        let mut next = vec![];
        for &i in &front {
            let here = if inside[i] != 0 { 0.0 } else { ink(i) - 0.02 };
            for j in around(i) {
                if ok[j] == 0 && cov[j] != 0 && ink(j) >= here {
                    ok[j] = 255;
                    next.push(j);
                }
            }
        }
        front = next;
    }
    cov.par_iter_mut().zip(ok).for_each(|(c, ok)| *c &= ok);
    cov
}

/// Zona (0 o 255) que corresponde al punto y su cobertura ya crecida. `within` limita
/// por dónde puede pasar.
fn region(doc: &Document, x: i32, y: i32, o: &FillOptions, within: Option<&Mask>) -> Option<(Vec<u8>, Vec<u8>)> {
    if !doc.bounds().contains(x, y) || within.is_some_and(|m| m.get(x, y) == 0) {
        return None;
    }
    let (w, h) = (doc.width() as usize, doc.height() as usize);
    let img = match o.reference {
        Reference::Canvas => flatten(doc),
        Reference::ActiveLayer => doc.active_layer().raster.read_region(doc.bounds()),
    };
    let seed = y as usize * w + x as usize;
    let (c, tol) = (img[seed], o.tolerance.clamp(0.0, 1.0));
    let pass: Vec<u8> = img
        .par_iter()
        .enumerate()
        .map(|(i, &p)| {
            let ok = color_dist(p, c) <= tol && within.is_none_or(|m| m.get((i % w) as i32, (i / w) as i32) != 0);
            if ok { 255 } else { 0 }
        })
        .collect();
    let inside = match (o.contiguous, o.gap) {
        (false, _) => pass,
        (true, 0) => flood(w, h, &pass, seed),
        (true, g) => flood_gap(w, h, &pass, seed, g),
    };
    let cov = expand(w, h, &inside, o.expand, |i| color_dist(img[i], c));
    Some((inside, cov))
}

/// Rellena desde `(x, y)`. La selección también frena el avance.
///
/// En el borde no tapa la línea que haya en la propia capa: cambia solo la parte del
/// píxel que era del color anterior, así no queda halo ni se adelgaza el trazo.
pub fn bucket_fill(doc: &mut Document, x: i32, y: i32, color: [u8; 3], opacity: f32, o: &FillOptions) -> IRect {
    if !doc.can_paint() {
        return IRect::EMPTY;
    }
    let Some((inside, cov)) = region(doc, x, y, o, doc.selection.as_ref()) else { return IRect::EMPTY };
    let (w, h) = (doc.width() as usize, doc.height() as usize);
    let layer = doc.active_layer().raster.clone();
    let was = layer.get(x, y);
    let op = crate::byte(opacity);
    let becomes = blend_px(Blend::Normal, was, premul(color, op));
    let floor = o.tolerance.clamp(0.02, 1.0);
    paint(doc, dist::cov_bounds(w, &cov), |x, y, old| {
        let i = y as usize * w + x as usize;
        if cov[i] == 0 {
            return Out::Keep;
        }
        if inside[i] != 0 && neighbors(w, h, i).all(|j| inside[j] != 0) {
            return Out::Over(premul(color, mul(op, cov[i])));
        }
        if was[3] == 0 {
            // Sobre transparente la tinta ya trae su cobertura: basta pintar detrás.
            return Out::Set(lerp_px(old, blend_px(Blend::Normal, becomes, old), cov[i]));
        }
        // El color pleno de la línea se busca cerca: una línea fina no llega a él en
        // cada píxel.
        let mut max = floor;
        for ny in y - 3..=y + 3 {
            for nx in x - 3..=x + 3 {
                if nx >= 0 && ny >= 0 && nx < w as i32 && ny < h as i32 {
                    max = max.max(color_dist(layer.get(nx, ny), was));
                }
            }
        }
        let k = 1.0 - (color_dist(old, was) / max).min(1.0);
        let new = to_px(std::array::from_fn(|c| old[c] as f32 + k * (becomes[c] as f32 - was[c] as f32)));
        Out::Set(lerp_px(old, new, cov[i]))
    })
}

/// Fuera del lienzo devuelve una selección vacía. No mira la selección actual.
pub fn magic_wand(doc: &Document, x: i32, y: i32, o: &FillOptions) -> Mask {
    let (w, h) = (doc.width(), doc.height());
    let data = match region(doc, x, y, o, None) {
        Some((_, cov)) => cov,
        None => vec![0; (w * h) as usize],
    };
    Mask::new(w, h, data)
}

/// Color compuesto (o de la capa) bajo el cursor; `None` si es transparente. Donde aún no
/// hay pintura toma el color verdadero de la imagen para calcar, no el aclarado.
pub fn pick_color(doc: &Document, x: i32, y: i32, r: Reference) -> Option<[u8; 3]> {
    if !doc.bounds().contains(x, y) {
        return None;
    }
    if r == Reference::Canvas && !doc.layers.iter().any(|l| l.visible && !l.trace && l.raster.get(x, y)[3] > 0) {
        let photo = doc.layers.iter().rev().filter(|l| l.trace && l.visible).map(|l| l.raster.get(x, y));
        if let Some(p) = photo.into_iter().find(|p| p[3] > 0) {
            return Some(unpremul(p));
        }
    }
    let p = match r {
        Reference::Canvas => composite_tile(doc, x / TILE, y / TILE)[(y % TILE * TILE + x % TILE) as usize],
        Reference::ActiveLayer => doc.active_layer().raster.get(x, y),
    };
    (p[3] > 0).then(|| unpremul(p))
}
