use crate::paint::{Out, Rules, paint_with};
use crate::to_px;
use trazo_core::{Document, IRect, Mask, Px, Raster, mul};

/// Matriz afín `[a, b, c, d, e, f]`: x' = a·x + c·y + e ; y' = b·x + d·y + f.
pub type Affine = [f32; 6];

/// Píxeles levantados de la capa activa mientras se mueven, giran o escalan.
#[derive(Clone)]
pub struct Floating {
    /// Zona original de lo levantado.
    pub bounds: IRect,
    /// Capa sin lo levantado.
    pub base: Raster,
    /// Lo levantado, por filas, premultiplicado, del tamaño de `bounds`.
    pub pixels: Vec<Px>,
    /// Salió de la capa (y no de una imagen): en su sitio encaja sumando.
    lifted: bool,
}

/// Transformación inversa: del lienzo a los píxeles levantados.
struct Map {
    m: [f64; 9],
    /// Solo vale donde `a·x + b·y + c >= 0`.
    half: Option<[f64; 3]>,
}

impl Map {
    /// Invierte `m` (3×3 por filas); `sample` es un punto del origen que debe verse.
    fn inverse(m: [f64; 9], sample: (f64, f64)) -> Option<Self> {
        let [a, b, c, d, e, f, g, h, i] = m;
        let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
        if !det.is_finite() || det.abs() < 1e-9 {
            return None;
        }
        let mut n = [
            e * i - f * h, c * h - b * i, b * f - c * e,
            f * g - d * i, a * i - c * g, c * d - a * f,
            d * h - e * g, b * g - a * h, a * e - b * d,
        ]
        .map(|v| v / det);
        let w = g * sample.0 + h * sample.1 + i;
        let (x, y) = ((a * sample.0 + b * sample.1 + c) / w, (d * sample.0 + e * sample.1 + f) / w);
        let k = n[6] * x + n[7] * y + n[8];
        if !k.is_finite() || k == 0.0 {
            return None;
        }
        // Con esta escala el denominador vale 1 en el punto de muestra y es positivo
        // de este lado del horizonte.
        n = n.map(|v| v / k);
        Some(Self { m: n, half: None })
    }
    #[inline]
    fn at(&self, x: f64, y: f64) -> Option<(f64, f64, f64)> {
        if self.half.is_some_and(|l| l[0] * x + l[1] * y + l[2] < 0.0) {
            return None;
        }
        let m = &self.m;
        let w = m[6] * x + m[7] * y + m[8];
        (w > 1e-6).then(|| ((m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w, w))
    }
}

fn cubic(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2]
}

impl Floating {
    /// Levanta lo seleccionado, o todo lo pintado en la capa si no hay selección.
    /// `None` si no hay nada o la capa está bloqueada. No cambia la capa: eso lo hace
    /// `render`.
    pub fn lift(doc: &mut Document) -> Option<Self> {
        if !doc.can_paint() {
            return None;
        }
        let layer = &doc.active_layer().raster;
        let sel = doc.selection.as_ref();
        let area = sel.map_or(doc.bounds(), Mask::bounds);
        let mut bounds = IRect::EMPTY;
        for (tx, ty) in layer.tiles_in(area) {
            if layer.tile(tx, ty).is_none() {
                continue;
            }
            let r = layer.tile_rect(tx, ty).intersect(area);
            for y in r.y0..r.y1 {
                let on = |x: &i32| mul(layer.get(*x, y)[3], sel.map_or(255, |m| m.get(*x, y))) > 0;
                if let Some(a) = (r.x0..r.x1).find(on) {
                    let b = (a..r.x1).rev().find(on).unwrap_or(a);
                    bounds = bounds.union(IRect::new(a, y, b + 1, y + 1));
                }
            }
        }
        if bounds.is_empty() {
            return None;
        }
        let mut pixels = layer.read_region(bounds);
        let mut base = Raster::new(doc.width(), doc.height());
        if let Some(m) = sel {
            // Lo que queda es la resta exacta, para que al volver sume lo mismo.
            let mut rest = pixels.clone();
            for (i, (p, r)) in pixels.iter_mut().zip(&mut rest).enumerate() {
                let c = m.get(bounds.x0 + i as i32 % bounds.width(), bounds.y0 + i as i32 / bounds.width());
                *p = p.map(|v| mul(v, c));
                for k in 0..4 {
                    r[k] -= p[k];
                }
            }
            base = layer.clone();
            base.write_region(bounds, &rest);
            base.prune();
        }
        Some(Self { bounds, base, pixels, lifted: true })
    }

    /// Para colocar una imagen pegada o importada (premultiplicada). Queda centrada a
    /// tamaño real, aunque se salga del lienzo.
    pub fn from_image(doc: &Document, w: i32, h: i32, mut px: Vec<Px>) -> Self {
        let (w, h) = (w.max(0), h.max(0));
        px.resize(w as usize * h as usize, [0; 4]);
        let (x, y) = ((doc.width() - w).div_euclid(2), (doc.height() - h).div_euclid(2));
        Self { bounds: IRect::new(x, y, x + w, y + h), base: doc.active_layer().raster.clone(), pixels: px, lifted: false }
    }

    /// Pinta `base` + lo levantado transformado en la capa activa. `fast` usa vecino más
    /// cercano para arrastrar; si no, muestreo de calidad (también al reducir).
    ///
    /// No se limita a la selección (lo movido debe poder salir de ella). Lo levantado
    /// se lleva su transparencia aunque el alfa esté bloqueado; una imagen sí respeta
    /// el bloqueo.
    pub fn render(&self, doc: &mut Document, m: &Affine, fast: bool) -> IRect {
        let [a, b, c, d, e, f] = m.map(|v| v as f64);
        let o = self.bounds;
        let (x0, y0) = (o.x0 as f64, o.y0 as f64);
        let (w, h) = (o.width() as f64, o.height() as f64);
        let fwd = [a, c, a * x0 + c * y0 + e, b, d, b * x0 + d * y0 + f, 0.0, 0.0, 1.0];
        let q = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]
            .map(|(u, v)| (fwd[0] * u + fwd[1] * v + fwd[2], fwd[3] * u + fwd[4] * v + fwd[5]));
        let maps: Vec<Map> = Map::inverse(fwd, (w / 2.0, h / 2.0)).into_iter().collect();
        self.draw(doc, &maps, &q, fast)
    }

    /// Igual, llevando las cuatro esquinas (en orden horario desde arriba a la izquierda)
    /// a posiciones libres, con perspectiva. Si no forman un cuadrilátero convexo no hay
    /// perspectiva posible y se dobla en dos triángulos.
    pub fn render_quad(&self, doc: &mut Document, q: &[(f32, f32); 4], fast: bool) -> IRect {
        let q = q.map(|p| (p.0 as f64, p.1 as f64));
        let (w, h) = (self.bounds.width() as f64, self.bounds.height() as f64);
        let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        let turns: [f64; 4] = std::array::from_fn(|i| cross(q[i], q[(i + 1) % 4], q[(i + 2) % 4]));
        let convex = turns.iter().all(|t| *t > 1e-3) || turns.iter().all(|t| *t < -1e-3);
        let maps: Vec<Map> = if convex {
            // Cuadrado unidad a cuadrilátero (Heckbert), con el origen en píxeles.
            let (sx, sy) = (q[0].0 - q[1].0 + q[2].0 - q[3].0, q[0].1 - q[1].1 + q[2].1 - q[3].1);
            let (d1, d2) = ((q[1].0 - q[2].0, q[1].1 - q[2].1), (q[3].0 - q[2].0, q[3].1 - q[2].1));
            let det = d1.0 * d2.1 - d2.0 * d1.1;
            let g = (sx * d2.1 - d2.0 * sy) / det;
            let k = (d1.0 * sy - sx * d1.1) / det;
            let m = [
                (q[1].0 - q[0].0 + g * q[1].0) / w, (q[3].0 - q[0].0 + k * q[3].0) / h, q[0].0,
                (q[1].1 - q[0].1 + g * q[1].1) / w, (q[3].1 - q[0].1 + k * q[3].1) / h, q[0].1,
                g / w, k / h, 1.0,
            ];
            Map::inverse(m, (w / 2.0, h / 2.0)).into_iter().collect()
        } else {
            let src = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
            // La diagonal que deja un vértice a cada lado no se pliega.
            let first = if cross(q[0], q[2], q[1]) * cross(q[0], q[2], q[3]) < 0.0 { 0 } else { 1 };
            [[first, first + 1, first + 2], [first + 2, (first + 3) % 4, first]]
                .into_iter()
                .filter_map(|t| triangle(t.map(|i| src[i]), t.map(|i| q[i])))
                .collect()
        };
        self.draw(doc, &maps, &q, fast)
    }

    fn draw(&self, doc: &mut Document, maps: &[Map], q: &[(f64, f64); 4], fast: bool) -> IRect {
        let o = self.bounds;
        let rules = Rules { base: Some(&self.base), selection: false, alpha_lock: !self.lifted };
        let home = [(o.x0, o.y0), (o.x1, o.y0), (o.x1, o.y1), (o.x0, o.y1)];
        let (w, h) = (o.width(), o.height());
        if q.iter().zip(home).all(|(p, e)| (p.0 - e.0 as f64).abs() < 1e-3 && (p.1 - e.1 as f64).abs() < 1e-3) {
            return paint_with(doc, rules, o, |x, y, old| {
                let p = self.pixels[((y - o.y0) * w + x - o.x0) as usize];
                if p[3] == 0 {
                    Out::Keep
                } else if self.lifted {
                    Out::Set(std::array::from_fn(|i| old[i].saturating_add(p[i])))
                } else {
                    Out::Over(p)
                }
            });
        }
        let (xs, ys) = (q.map(|p| p.0), q.map(|p| p.1));
        let min = |v: [f64; 4]| v.into_iter().fold(f64::MAX, f64::min).floor() as i32;
        let max = |v: [f64; 4]| v.into_iter().fold(f64::MIN, f64::max).ceil() as i32;
        let finite = xs.iter().chain(&ys).all(|v| v.is_finite());
        let area = if maps.is_empty() || !finite {
            IRect::EMPTY
        } else {
            let far = 1 << 28;
            let clip = |v: i32| v.clamp(-far, far);
            IRect::new(clip(min(xs)), clip(min(ys)), clip(max(xs)), clip(max(ys))).expand(2)
        };
        let (fw, fh) = (w as f64, h as f64);
        paint_with(doc, rules, area, |x, y, _| {
            let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
            for m in maps {
                let Some((u, v, den)) = m.at(cx, cy) else { continue };
                if fast {
                    if u >= 0.0 && v >= 0.0 && u < fw && v < fh {
                        return Out::Over(self.pixels[v as usize * w as usize + u as usize]);
                    }
                    continue;
                }
                let k = &m.m;
                let (ux, vx) = ((k[0] - u * k[6]) / den, (k[3] - v * k[6]) / den);
                let (uy, vy) = ((k[1] - u * k[7]) / den, (k[4] - v * k[7]) / den);
                let (rx, ry) = (ux.abs() + uy.abs() + 2.0, vx.abs() + vy.abs() + 2.0);
                if u < -rx || v < -ry || u > fw + rx || v > fh + ry {
                    continue;
                }
                let count = |s: f64| (s - 0.05).ceil().clamp(1.0, 64.0) as i32;
                let (nx, ny) = (count(ux.hypot(vx)), count(uy.hypot(vy)));
                let p = if nx * ny == 1 {
                    self.bicubic(u - 0.5, v - 0.5)
                } else {
                    let mut sum = [0f32; 4];
                    for j in 0..ny {
                        let ty = (j as f64 + 0.5) / ny as f64 - 0.5;
                        for i in 0..nx {
                            let tx = (i as f64 + 0.5) / nx as f64 - 0.5;
                            let s = self.bilinear(u + ux * tx + uy * ty - 0.5, v + vx * tx + vy * ty - 0.5);
                            for c in 0..4 {
                                sum[c] += s[c];
                            }
                        }
                    }
                    sum.map(|s| s / (nx * ny) as f32)
                };
                let p = to_px(p);
                if p[3] > 0 {
                    return Out::Over(p);
                }
            }
            Out::Keep
        })
    }

    #[inline]
    fn px(&self, x: i32, y: i32) -> [f32; 4] {
        if x < 0 || y < 0 || x >= self.bounds.width() || y >= self.bounds.height() {
            return [0.0; 4];
        }
        self.pixels[y as usize * self.bounds.width() as usize + x as usize].map(|v| v as f32)
    }
    #[inline]
    fn bilinear(&self, u: f64, v: f64) -> [f32; 4] {
        let (x, y) = (u.floor(), v.floor());
        let (fx, fy) = ((u - x) as f32, (v - y) as f32);
        let (x, y) = (x as i32, y as i32);
        let (a, b, c, d) = (self.px(x, y), self.px(x + 1, y), self.px(x, y + 1), self.px(x + 1, y + 1));
        std::array::from_fn(|i| {
            let t = a[i] + (b[i] - a[i]) * fx;
            t + (c[i] + (d[i] - c[i]) * fx - t) * fy
        })
    }
    #[inline]
    fn bicubic(&self, u: f64, v: f64) -> [f32; 4] {
        let (x, y) = (u.floor(), v.floor());
        let (kx, ky) = (cubic((u - x) as f32), cubic((v - y) as f32));
        let (x, y) = (x as i32 - 1, y as i32 - 1);
        let mut out = [0f32; 4];
        for (j, ky) in ky.iter().enumerate() {
            for (i, kx) in kx.iter().enumerate() {
                let p = self.px(x + i as i32, y + j as i32);
                for c in 0..4 {
                    out[c] += p[c] * kx * ky;
                }
            }
        }
        out
    }
}

/// Afín que lleva un triángulo del origen al lienzo, limitada a su lado de la
/// diagonal (del tercer vértice al primero).
fn triangle(s: [(f64, f64); 3], q: [(f64, f64); 3]) -> Option<Map> {
    let (s1, s2) = ((s[1].0 - s[0].0, s[1].1 - s[0].1), (s[2].0 - s[0].0, s[2].1 - s[0].1));
    let (q1, q2) = ((q[1].0 - q[0].0, q[1].1 - q[0].1), (q[2].0 - q[0].0, q[2].1 - q[0].1));
    let det = s1.0 * s2.1 - s2.0 * s1.1;
    let col = |a: f64, b: f64| ((a * s2.1 - b * s1.1) / det, (b * s1.0 - a * s2.0) / det);
    let ((a, c), (b, d)) = (col(q1.0, q2.0), col(q1.1, q2.1));
    let m = [a, c, q[0].0 - a * s[0].0 - c * s[0].1, b, d, q[0].1 - b * s[0].0 - d * s[0].1, 0.0, 0.0, 1.0];
    let mut map = Map::inverse(m, s[0])?;
    let (nx, ny) = (q[0].1 - q[2].1, q[2].0 - q[0].0);
    let k = -(nx * q[0].0 + ny * q[0].1);
    let side = if nx * q[1].0 + ny * q[1].1 + k >= 0.0 { 1.0 } else { -1.0 };
    map.half = Some([nx * side, ny * side, k * side]);
    Some(map)
}
