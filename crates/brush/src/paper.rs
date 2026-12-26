//! Ruido: grano de papel fijo al lienzo y azar determinista.
use std::sync::OnceLock;

pub const SIDE: usize = 512;

/// Relieve del papel, 0..=1 con reparto uniforme. `fine` es el grano, `rough` deforma bordes.
pub struct Paper {
    pub fine: Vec<f32>,
    pub rough: Vec<f32>,
}

/// SplitMix64.
#[derive(Clone, Copy)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// 0..1
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// -1..1
    pub fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

/// Ruido de valores periódico, sumando octavas `(celda en px, peso)` y ecualizado.
fn noise(seed: u64, octaves: &[(usize, f32)]) -> Vec<f32> {
    let mut out = vec![0f32; SIDE * SIDE];
    for (k, &(cell, weight)) in octaves.iter().enumerate() {
        let n = SIDE / cell;
        let mut rng = Rng(seed + k as u64 * 977);
        let grid: Vec<f32> = (0..n * n).map(|_| rng.unit()).collect();
        for y in 0..SIDE {
            let (gy, fy) = (y / cell, smooth((y % cell) as f32 / cell as f32));
            for x in 0..SIDE {
                let (gx, fx) = (x / cell, smooth((x % cell) as f32 / cell as f32));
                let g = |x: usize, y: usize| grid[y % n * n + x % n];
                let a = g(gx, gy) + (g(gx + 1, gy) - g(gx, gy)) * fx;
                let b = g(gx, gy + 1) + (g(gx + 1, gy + 1) - g(gx, gy + 1)) * fx;
                out[y * SIDE + x] += weight * (a + (b - a) * fy);
            }
        }
    }
    // Ecualizar: así un umbral `u` deja pasar siempre la fracción `u` del papel.
    const BINS: usize = 4096;
    let (lo, hi) = out.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    let bin = |v: f32| (((v - lo) / (hi - lo) * (BINS - 1) as f32) as usize).min(BINS - 1);
    let mut hist = vec![0u32; BINS];
    out.iter().for_each(|&v| hist[bin(v)] += 1);
    let mut acc = 0;
    for h in &mut hist {
        acc += *h;
        *h = acc;
    }
    out.iter().map(|&v| hist[bin(v)] as f32 / (SIDE * SIDE) as f32).collect()
}

pub fn paper() -> &'static Paper {
    static P: OnceLock<Paper> = OnceLock::new();
    P.get_or_init(|| Paper {
        fine: noise(11, &[(1, 0.4), (2, 0.5), (4, 0.22), (16, 0.06)]),
        rough: noise(29, &[(2, 0.25), (4, 0.4), (8, 0.35), (16, 0.2)]),
    })
}

#[inline(always)]
pub fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}
// `max` y `min` convierten un NaN en 0; `clamp` lo dejaría pasar.
#[allow(clippy::manual_clamp)]
#[inline(always)]
pub fn clamp01(v: f32) -> f32 {
    v.max(0.0).min(1.0)
}
