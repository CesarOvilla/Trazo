//! De lecturas de la pluma a una curva suave: guía, estabilizador e interpolación.
use crate::paper::smooth;
use crate::{Guide, PenSample};
use std::collections::VecDeque;

/// Separación mínima entre puntos de control; por debajo solo hay ruido de cuantización.
const MIN_STEP: f32 = 0.8;
/// Constante de tiempo del filtro de presión, en segundos.
const PRESSURE_TAU: f64 = 0.008;

#[derive(Clone, Copy, Debug, Default)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
    pub p: f32,
}

impl Pt {
    fn dist(self, o: Pt) -> f32 {
        (self.x - o.x).hypot(self.y - o.y)
    }
    fn lerp(self, o: Pt, t: f32) -> Pt {
        Pt { x: self.x + (o.x - self.x) * t, y: self.y + (o.y - self.y) * t, p: self.p + (o.p - self.p) * t }
    }
    fn map2(self, o: Pt, f: impl Fn(f32, f32) -> f32) -> Pt {
        Pt { x: f(self.x, o.x), y: f(self.y, o.y), p: f(self.p, o.p) }
    }
}

/// Punto de la curva ya aplanada, con su longitud de arco.
#[derive(Clone, Copy, Debug)]
pub struct PathPt {
    pub x: f32,
    pub y: f32,
    pub p: f32,
    pub s: f64,
}

/// Estabilizador: dos filtros de primer orden en función de la **distancia** recorrida,
/// integrados con la solución exacta para una entrada lineal. Así el resultado no
/// depende de cuántas lecturas por segundo mande la tableta y suaviza igual el
/// temblor de un trazo lento que el de uno rápido.
struct Stabilizer {
    /// Retraso en píxeles del lienzo.
    d: f32,
    /// Píxeles de pantalla por píxel del lienzo.
    scale: f32,
    q1: Pt,
    q2: Pt,
    /// Camino reciente sin filtrar, con su longitud acumulada.
    raw: VecDeque<(Pt, f64)>,
}

impl Stabilizer {
    fn new(level: u8, scale: f32, p: Pt) -> Self {
        let scale = if scale.is_finite() && scale > 0.0 { scale.clamp(1e-3, 1e3) } else { 1.0 };
        let l = level.min(10) as f32;
        Self { d: (3.0 * l + 0.9 * l * l) / scale, scale, q1: p, q2: p, raw: VecDeque::from([(p, 0.0)]) }
    }
    fn follow(tau: f32, q: Pt, i0: Pt, i1: Pt, h: f32) -> Pt {
        let e = (-h / tau).exp();
        let lag = i0.map2(i1, |a, b| (b - a) / h * tau);
        let start = q.map2(i0, |q, i| q - i).map2(lag, |a, b| a + b);
        i1.map2(lag, |a, b| a - b).map2(start, |a, b| a + b * e)
    }
    fn push(&mut self, p: Pt, out: &mut Vec<Pt>) {
        let (last, s) = *self.raw.back().unwrap_or(&(p, 0.0));
        let ds = last.dist(p);
        if ds < 1e-3 {
            if let Some(b) = self.raw.back_mut() {
                b.0.p = b.0.p.max(p.p);
            }
            if s == 0.0 {
                // Aún no se mueve: la presión del primer punto sí debe crecer.
                self.q1.p = self.q1.p.max(p.p);
                self.q2.p = self.q1.p;
                out.push(self.q2);
            }
            return;
        }
        let n = (ds / (self.d / 16.0).max(0.5 / self.scale)).ceil().clamp(1.0, 256.0);
        let mut a = last;
        for i in 1..=n as i32 {
            let b = last.lerp(p, i as f32 / n);
            let q = Self::follow(self.d * 0.5, self.q1, a, b, ds / n);
            self.q2 = Self::follow(self.d * 0.5, self.q2, self.q1, q, ds / n);
            self.q1 = q;
            out.push(self.q2);
            a = b;
        }
        let s = s + ds as f64;
        self.raw.push_back((p, s));
        while self.raw.len() > 2 && self.raw[1].1 < s - 2.0 * self.d as f64 {
            self.raw.pop_front();
        }
    }
    fn raw_at(&self, s: f64) -> Pt {
        let i = self.raw.partition_point(|r| r.1 < s);
        if i == 0 {
            return self.raw[0].0;
        }
        let Some(&(b, sb)) = self.raw.get(i) else { return self.raw[i - 1].0 };
        let (a, sa) = self.raw[i - 1];
        a.lerp(b, ((s - sa) / (sb - sa).max(1e-9)) as f32)
    }
    /// Al levantar, recorre lo que faltaba siguiendo el camino real de la mano, cada vez
    /// menos suavizado, y va absorbiendo la diferencia con el punto donde iba el filtro.
    fn finish(&self, out: &mut Vec<Pt>) {
        let Some(&(end, total)) = self.raw.back() else { return };
        let len = total.min(self.d as f64);
        if len < 1e-3 {
            return;
        }
        let at = |s: f64| {
            let w = (0.5 * self.d as f64).min(total - s).min(s - self.raw[0].1).max(0.0);
            let mut a = Pt::default();
            for k in 0..9 {
                a = a.map2(self.raw_at(s + w * (k - 4) as f64 / 4.0), |a, b| a + b / 9.0);
            }
            a
        };
        let off = self.q2.map2(at(total - len), |a, b| a - b);
        let n = (len * self.scale as f64 / 2.0).ceil().clamp(4.0, 200.0) as i32;
        for i in 1..n {
            let u = i as f32 / n as f32;
            out.push(at(total - len + len * u as f64).map2(off, |c, e| c + e * (1.0 - smooth(u))));
        }
        out.push(end);
    }
}

/// Curva de Hermite con tangentes de Catmull-Rom centrípeta. Va una lectura por detrás.
#[derive(Default)]
struct Curve {
    /// Último nodo fijado con su tangente.
    prev: Option<(Pt, Pt)>,
    cand: Option<Pt>,
    /// Última posición recibida aunque estuviera demasiado cerca.
    last: Pt,
    s: f64,
}

impl Curve {
    fn push(&mut self, pt: Pt, guide: &GuideState, out: &mut Vec<PathPt>) {
        self.last = pt;
        let Some(c) = self.cand else {
            self.cand = Some(pt);
            out.push(PathPt { x: pt.x, y: pt.y, p: pt.p, s: 0.0 });
            return;
        };
        if c.dist(pt) < MIN_STEP {
            let p = c.p.max(pt.p);
            self.cand = Some(Pt { p, ..c });
            if self.prev.is_none() {
                out.push(PathPt { x: c.x, y: c.y, p, s: 0.0 });
            }
            return;
        }
        self.settle(Some(pt), guide, out);
        self.cand = Some(pt);
    }
    /// Fija el candidato ahora que se conoce el siguiente punto y dibuja su tramo.
    fn settle(&mut self, next: Option<Pt>, guide: &GuideState, out: &mut Vec<PathPt>) {
        let Some(mut c) = self.cand else { return };
        let zero = Pt::default();
        let Some((a, ta)) = self.prev else {
            self.prev = Some((c, zero));
            return;
        };
        let t01 = a.dist(c).sqrt().max(1e-3);
        let tan = match next {
            Some(n) => {
                // Puntos muy juntos: escalones de cuantización del ratón o la tableta.
                let near = (1.0 - (a.dist(c).max(c.dist(n)) - 2.0) / 3.0).clamp(0.0, 1.0);
                let mid = a.lerp(n, 0.5);
                c = guide.snap(c.lerp(mid, 0.5 * near));
                let t01 = a.dist(c).sqrt().max(1e-3);
                let t12 = c.dist(n).sqrt().max(1e-3);
                let k = |p0: f32, p1: f32, p2: f32| (p1 - p0) / t01 - (p2 - p0) / (t01 + t12) + (p2 - p1) / t12;
                Pt { x: k(a.x, c.x, n.x), y: k(a.y, c.y, n.y), p: 0.0 }
            }
            None => c.map2(a, |c, a| 1.5 * (c - a) / t01).map2(ta, |v, t| v - 0.5 * t),
        };
        // Sin nodo anterior la tangente inicial es la natural del tramo.
        let ta = if ta.x == 0.0 && ta.y == 0.0 {
            c.map2(a, |c, a| 1.5 * (c - a) / t01).map2(tan, |v, t| v - 0.5 * t)
        } else {
            ta
        };
        let len = a.dist(c);
        let n = (len / 2.0).ceil().clamp(1.0, 400.0) as i32;
        let (mut lx, mut ly) = (a.x, a.y);
        for i in 1..=n {
            let u = i as f32 / n as f32;
            let (u2, u3) = (u * u, u * u * u);
            let (h0, h1) = (2.0 * u3 - 3.0 * u2 + 1.0, u3 - 2.0 * u2 + u);
            let (h2, h3) = (3.0 * u2 - 2.0 * u3, u3 - u2);
            let f = |a: f32, ta: f32, c: f32, tc: f32| h0 * a + h1 * t01 * ta + h2 * c + h3 * t01 * tc;
            let q = guide.snap(Pt { x: f(a.x, ta.x, c.x, tan.x), y: f(a.y, ta.y, c.y, tan.y), p: a.p + (c.p - a.p) * u });
            self.s += (q.x - lx).hypot(q.y - ly) as f64;
            (lx, ly) = (q.x, q.y);
            out.push(PathPt { x: q.x, y: q.y, p: q.p, s: self.s });
        }
        self.prev = Some((c, tan));
    }
    fn finish(&mut self, guide: &GuideState, out: &mut Vec<PathPt>) {
        let Some(c) = self.cand else { return };
        if self.prev.is_none() {
            return;
        }
        if c.dist(self.last) > 0.05 {
            self.settle(Some(self.last), guide, out);
            self.cand = Some(self.last);
        }
        self.settle(None, guide, out);
    }
}

/// Reglas que mueven la posición. Las simetrías no pasan por aquí.
struct GuideState {
    guide: Guide,
    start: Pt,
    /// Dirección unitaria de la recta; en `Radial` puede no saberse todavía.
    dir: Option<(f32, f32)>,
    radius: f32,
}

impl GuideState {
    fn new(guide: Guide, start: Pt) -> Self {
        let mut g = Self { guide, start, dir: None, radius: 0.0 };
        match guide {
            Guide::Line { angle } => g.dir = Some((angle.to_radians().cos(), angle.to_radians().sin())),
            Guide::Circle { cx, cy } => g.radius = (start.x - cx).hypot(start.y - cy),
            _ => g.find_radial(start),
        }
        g
    }
    fn find_radial(&mut self, p: Pt) {
        if let (Guide::Radial { cx, cy }, None) = (self.guide, self.dir) {
            let (dx, dy) = (p.x - cx, p.y - cy);
            let d = dx.hypot(dy);
            if d > 3.0 {
                self.dir = Some((dx / d, dy / d));
            }
        }
    }
    fn snap(&self, p: Pt) -> Pt {
        let onto = |ox: f32, oy: f32| match self.dir {
            Some((dx, dy)) => {
                let t = (p.x - ox) * dx + (p.y - oy) * dy;
                Pt { x: ox + dx * t, y: oy + dy * t, p: p.p }
            }
            None => Pt { x: ox, y: oy, p: p.p },
        };
        match self.guide {
            Guide::Line { .. } => onto(self.start.x, self.start.y),
            Guide::Radial { cx, cy } => onto(cx, cy),
            Guide::Circle { cx, cy } => {
                let (dx, dy) = (p.x - cx, p.y - cy);
                let d = dx.hypot(dy);
                if d < 1e-3 {
                    return Pt { p: p.p, ..self.start };
                }
                Pt { x: cx + dx / d * self.radius, y: cy + dy / d * self.radius, p: p.p }
            }
            _ => p,
        }
    }
}

pub struct PathBuilder {
    guide: GuideState,
    stab: Option<Stabilizer>,
    curve: Curve,
    pressure: f32,
    time: f64,
    last_fed: Pt,
}

fn clean(s: &PenSample) -> Option<Pt> {
    if !s.x.is_finite() || !s.y.is_finite() {
        return None;
    }
    let p = if s.pressure.is_finite() { s.pressure.clamp(0.0, 1.0) } else { 1.0 };
    Some(Pt { x: s.x.clamp(-2e4, 6e4), y: s.y.clamp(-2e4, 6e4), p })
}

impl PathBuilder {
    pub fn new(s: &PenSample, stabilizer: u8, scale: f32, guide: Guide, out: &mut Vec<PathPt>) -> Self {
        let p = clean(s).unwrap_or_default();
        let guide = GuideState::new(guide, p);
        let first = guide.snap(p);
        let mut b = Self {
            guide,
            stab: (stabilizer > 0).then(|| Stabilizer::new(stabilizer, scale, p)),
            curve: Curve::default(),
            pressure: p.p,
            time: s.time,
            last_fed: first,
        };
        b.curve.push(first, &b.guide, out);
        b
    }
    pub fn push(&mut self, s: &PenSample, out: &mut Vec<PathPt>) {
        let Some(mut p) = clean(s) else { return };
        let dt = s.time - self.time;
        let dt = if dt > 0.0 && dt.is_finite() { dt } else { 1.0 / 300.0 };
        self.time = s.time;
        self.pressure += (p.p - self.pressure) * (1.0 - (-dt / PRESSURE_TAU).exp()) as f32;
        p.p = self.pressure;
        self.guide.find_radial(p);
        match &mut self.stab {
            None => self.feed(p, out),
            Some(st) => {
                let mut v = vec![];
                st.push(p, &mut v);
                v.into_iter().for_each(|q| self.feed(q, out));
            }
        }
    }
    fn feed(&mut self, p: Pt, out: &mut Vec<PathPt>) {
        let q = self.guide.snap(p);
        if let Guide::Circle { cx, cy } = self.guide.guide {
            // Entre dos lecturas lejanas hay que ir por el arco, no por la cuerda.
            let a0 = (self.last_fed.y - cy).atan2(self.last_fed.x - cx);
            let mut da = (q.y - cy).atan2(q.x - cx) - a0;
            if da > std::f32::consts::PI {
                da -= std::f32::consts::TAU;
            } else if da < -std::f32::consts::PI {
                da += std::f32::consts::TAU;
            }
            let r = self.guide.radius;
            let n = (da.abs() / 0.2).ceil().max(1.0) as i32;
            for i in 1..n {
                let u = i as f32 / n as f32;
                let (sn, cs) = (a0 + da * u).sin_cos();
                let m = Pt { x: cx + r * cs, y: cy + r * sn, p: self.last_fed.p + (q.p - self.last_fed.p) * u };
                self.curve.push(m, &self.guide, out);
            }
        }
        self.last_fed = q;
        self.curve.push(q, &self.guide, out);
    }
    pub fn finish(&mut self, out: &mut Vec<PathPt>) {
        if let Some(st) = self.stab.take() {
            let mut v = vec![];
            st.finish(&mut v);
            v.into_iter().for_each(|q| self.feed(q, out));
        }
        self.curve.finish(&self.guide, out);
    }
}
