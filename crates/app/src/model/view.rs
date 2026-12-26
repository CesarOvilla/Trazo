//! Vista del lienzo: desplazamiento, zoom, giro y espejo. Todo en píxeles físicos de la
//! ventana, que es en lo que llega la pluma.

pub type P2 = (f32, f32);

/// Zona de la ventana donde se ve el lienzo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Píxeles físicos por punto de interfaz.
    pub ppp: f32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0, w: 800.0, h: 600.0, ppp: 1.0 }
    }
}

impl Viewport {
    pub fn center(&self) -> P2 {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn contains(&self, p: P2) -> bool {
        p.0 >= self.x && p.1 >= self.y && p.0 < self.x + self.w && p.1 < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Del centro de la zona visible al centro del lienzo.
    pub offset: P2,
    /// Píxeles de pantalla por píxel del lienzo.
    pub scale: f32,
    /// Radianes, sentido horario en pantalla.
    pub angle: f32,
    pub flip: bool,
}

pub const MIN_SCALE: f32 = 0.02;
pub const MAX_SCALE: f32 = 64.0;

impl Default for View {
    fn default() -> Self {
        Self { offset: (0.0, 0.0), scale: 1.0, angle: 0.0, flip: false }
    }
}

impl View {
    pub fn to_screen(&self, vp: &Viewport, doc: (i32, i32), p: P2) -> P2 {
        let (mut dx, dy) = (p.0 - doc.0 as f32 / 2.0, p.1 - doc.1 as f32 / 2.0);
        if self.flip {
            dx = -dx;
        }
        let (s, c) = self.angle.sin_cos();
        let o = vp.center();
        (
            o.0 + self.offset.0 + (dx * c - dy * s) * self.scale,
            o.1 + self.offset.1 + (dx * s + dy * c) * self.scale,
        )
    }

    pub fn to_canvas(&self, vp: &Viewport, doc: (i32, i32), p: P2) -> P2 {
        let o = vp.center();
        let (x, y) = ((p.0 - o.0 - self.offset.0) / self.scale, (p.1 - o.1 - self.offset.1) / self.scale);
        let (s, c) = self.angle.sin_cos();
        let (mut dx, dy) = (x * c + y * s, -x * s + y * c);
        if self.flip {
            dx = -dx;
        }
        (dx + doc.0 as f32 / 2.0, dy + doc.1 as f32 / 2.0)
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.offset.0 += dx;
        self.offset.1 += dy;
    }

    /// Acerca o aleja sin mover el punto `at` de la pantalla.
    pub fn zoom_around(&mut self, vp: &Viewport, at: P2, factor: f32) {
        let new = (self.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
        let k = new / self.scale;
        let o = vp.center();
        let (rx, ry) = (at.0 - o.0, at.1 - o.1);
        self.offset = (rx + (self.offset.0 - rx) * k, ry + (self.offset.1 - ry) * k);
        self.scale = new;
    }

    /// Lleva el punto `c` del lienzo al centro de la zona visible.
    pub fn center_on(&mut self, vp: &Viewport, doc: (i32, i32), c: P2) {
        let (p, o) = (self.to_screen(vp, doc, c), vp.center());
        self.pan(o.0 - p.0, o.1 - p.1);
    }

    /// Esquinas de la zona visible en el lienzo, o `None` si el lienzo se ve completo.
    pub fn visible_quad(&self, vp: &Viewport, doc: (i32, i32)) -> Option<[P2; 4]> {
        let (w, h) = (doc.0 as f32, doc.1 as f32);
        let whole = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].iter().all(|c| {
            let p = self.to_screen(vp, doc, *c);
            p.0 >= vp.x - 1.0 && p.1 >= vp.y - 1.0 && p.0 <= vp.x + vp.w + 1.0 && p.1 <= vp.y + vp.h + 1.0
        });
        let (r, b) = (vp.x + vp.w, vp.y + vp.h);
        (!whole).then(|| [(vp.x, vp.y), (r, vp.y), (r, b), (vp.x, b)].map(|p| self.to_canvas(vp, doc, p)))
    }

    pub fn rotate_around(&mut self, vp: &Viewport, at: P2, da: f32) {
        let o = vp.center();
        let (rx, ry) = (at.0 - o.0, at.1 - o.1);
        let (x, y) = (self.offset.0 - rx, self.offset.1 - ry);
        let (s, c) = da.sin_cos();
        self.offset = (rx + x * c - y * s, ry + x * s + y * c);
        self.angle = wrap(self.angle + da);
    }

    /// Refleja lo que se ve, como si la pantalla se mirara en un espejo.
    pub fn mirror(&mut self) {
        self.flip = !self.flip;
        self.angle = wrap(-self.angle);
        self.offset.0 = -self.offset.0;
    }

    /// Lienzo completo, derecho y centrado. Conserva el espejo. Deja libre la franja de
    /// arriba, donde van los botones, si no obliga a verlo mucho más chico.
    pub fn fit(&mut self, vp: &Viewport, doc: (i32, i32)) {
        let (m, bar) = (14.0 * vp.ppp, 62.0 * vp.ppp);
        let scale = |h: f32| ((vp.w - 2.0 * m) / doc.0 as f32).min((h - 2.0 * m) / doc.1 as f32);
        let (full, under) = (scale(vp.h), scale(vp.h - bar));
        let (k, y) = if under >= full * 0.8 { (under, bar / 2.0) } else { (full, 0.0) };
        *self = Self {
            scale: k.clamp(MIN_SCALE, MAX_SCALE),
            flip: self.flip,
            offset: (0.0, y),
            ..Self::default()
        };
    }
}

fn wrap(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}
