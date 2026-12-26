use crate::{Blend, IRect, Raster};
use std::sync::Arc;

pub type LayerId = u64;
pub const MAX_LAYERS: usize = 64;

#[derive(Clone)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    /// 0.0..=1.0
    pub opacity: f32,
    pub blend: Blend,
    /// Recorte: solo se ve donde hay pintura en la primera capa sin recorte de abajo.
    pub clip: bool,
    /// Bloqueo de transparencia: pintar no cambia el alfa.
    pub alpha_lock: bool,
    /// Capa bloqueada: ninguna herramienta la modifica.
    pub locked: bool,
    /// Imagen para calcar: se ve en pantalla, pero no es parte del dibujo (ni al exportar
    /// ni para el bote). Siempre va bloqueada.
    pub trace: bool,
    pub raster: Raster,
}

/// Selección: un byte de cobertura por píxel del lienzo.
#[derive(Clone)]
pub struct Mask {
    pub w: i32,
    pub h: i32,
    pub data: Arc<Vec<u8>>,
}

impl Mask {
    pub fn new(w: i32, h: i32, data: Vec<u8>) -> Self {
        assert_eq!(data.len(), (w * h) as usize);
        Self { w, h, data: Arc::new(data) }
    }
    #[inline]
    pub fn get(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x >= self.w || y >= self.h { 0 } else { self.data[(y * self.w + x) as usize] }
    }
    pub fn is_empty(&self) -> bool {
        self.data.iter().all(|&v| v == 0)
    }
    pub fn bounds(&self) -> IRect {
        let mut r = IRect::EMPTY;
        for y in 0..self.h {
            let row = &self.data[(y * self.w) as usize..((y + 1) * self.w) as usize];
            if let Some(a) = row.iter().position(|&v| v > 0) {
                let b = row.iter().rposition(|&v| v > 0).unwrap();
                r = r.union(IRect::new(a as i32, y, b as i32 + 1, y + 1));
            }
        }
        r
    }
}

#[derive(Clone)]
pub struct Document {
    w: i32,
    h: i32,
    /// De abajo hacia arriba. Nunca vacío.
    pub layers: Vec<Layer>,
    /// Índice de la capa activa; siempre válido.
    pub active: usize,
    /// Color del fondo; `None` es transparente.
    pub background: Option<[u8; 3]>,
    pub selection: Option<Mask>,
    pub dpi: u32,
    next_id: LayerId,
}

impl Document {
    pub fn new(w: i32, h: i32) -> Self {
        let mut d = Self {
            w,
            h,
            layers: vec![],
            active: 0,
            background: Some([255; 3]),
            selection: None,
            dpi: 300,
            next_id: 1,
        };
        d.add_layer();
        d
    }
    /// Para cargar de disco. `layers` no puede ir vacío y todas miden lo mismo.
    pub fn from_layers(w: i32, h: i32, layers: Vec<Layer>, active: usize) -> Self {
        assert!(!layers.is_empty());
        assert!(layers.iter().all(|l| l.raster.width() == w && l.raster.height() == h));
        let next_id = layers.iter().map(|l| l.id).max().unwrap() + 1;
        let active = active.min(layers.len() - 1);
        Self { w, h, layers, active, background: Some([255; 3]), selection: None, dpi: 300, next_id }
    }
    pub fn width(&self) -> i32 {
        self.w
    }
    pub fn height(&self) -> i32 {
        self.h
    }
    pub fn bounds(&self) -> IRect {
        IRect::new(0, 0, self.w, self.h)
    }
    pub fn active_layer(&self) -> &Layer {
        &self.layers[self.active]
    }
    pub fn active_layer_mut(&mut self) -> &mut Layer {
        &mut self.layers[self.active]
    }
    /// ¿Se puede pintar en la capa activa?
    pub fn can_paint(&self) -> bool {
        let l = self.active_layer();
        l.visible && !l.locked
    }
    /// Agrega una capa vacía sobre la activa y la activa. `false` si ya no caben.
    pub fn add_layer(&mut self) -> bool {
        let r = Raster::new(self.w, self.h);
        self.insert_raster(r, None)
    }
    pub fn insert_raster(&mut self, raster: Raster, name: Option<String>) -> bool {
        assert_eq!((raster.width(), raster.height()), (self.w, self.h));
        if self.layers.len() >= MAX_LAYERS {
            return false;
        }
        let id = self.next_id;
        self.next_id += 1;
        let l = Layer {
            id,
            name: name.unwrap_or_else(|| format!("Capa {id}")),
            visible: true,
            opacity: 1.0,
            blend: Blend::Normal,
            clip: false,
            alpha_lock: false,
            locked: false,
            trace: false,
            raster,
        };
        let at = if self.layers.is_empty() { 0 } else { self.active + 1 };
        self.layers.insert(at, l);
        self.active = at;
        true
    }
    pub fn duplicate_layer(&mut self) -> bool {
        if self.layers.len() >= MAX_LAYERS {
            return false;
        }
        let mut l = self.active_layer().clone();
        l.id = self.next_id;
        self.next_id += 1;
        l.name = format!("{} (copia)", l.name);
        self.active += 1;
        self.layers.insert(self.active, l);
        true
    }
    /// Borra la capa activa. Si es la única, la deja vacía.
    pub fn remove_layer(&mut self) {
        if self.layers.len() == 1 {
            self.layers[0].raster.clear();
            return;
        }
        self.layers.remove(self.active);
        self.active = self.active.saturating_sub(1);
    }
    /// Mueve la capa `from` para que quede en el índice `to`. La activa la sigue.
    pub fn move_layer(&mut self, from: usize, to: usize) {
        if from >= self.layers.len() || to >= self.layers.len() || from == to {
            return;
        }
        let id = self.active_layer().id;
        let l = self.layers.remove(from);
        self.layers.insert(to, l);
        self.active = self.layers.iter().position(|l| l.id == id).unwrap();
    }
    /// Funde la capa activa sobre la de abajo. `false` si no hay o está bloqueada.
    pub fn merge_down(&mut self) -> bool {
        if self.active == 0 || self.layers[self.active - 1].locked {
            return false;
        }
        let i = self.active;
        let top = self.layers[i].clone();
        // Una capa recortada se funde contra la capa que la recorta; si la de abajo
        // también recorta, comparten base y basta con fundirlas entre sí.
        let clip = top.clip && !self.layers[i - 1].clip;
        let below = &mut self.layers[i - 1];
        if top.visible {
            // La opacidad de abajo pasa a sus píxeles: si no, también aclararía lo fundido.
            if below.opacity < 1.0 {
                let k = (below.opacity.max(0.0) * 255.0 + 0.5) as u8;
                for (tx, ty) in below.raster.tiles_in(below.raster.bounds()) {
                    if below.raster.tile(tx, ty).is_some() {
                        for p in below.raster.tile_mut(tx, ty).pixels_mut() {
                            *p = p.map(|v| crate::mul(v, k));
                        }
                    }
                }
                below.opacity = 1.0;
            }
            for (tx, ty) in below.raster.tiles_in(below.raster.bounds()) {
                let Some(t) = top.raster.tile(tx, ty) else { continue };
                let dst = below.raster.tile_mut(tx, ty).pixels_mut();
                for (d, s) in dst.iter_mut().zip(t.pixels()) {
                    *d = crate::composite::layer_px(*d, *s, top.opacity, top.blend, clip.then_some(d[3]));
                }
            }
        }
        self.layers.remove(i);
        self.active = i - 1;
        true
    }
    /// Reemplaza tamaño y capas a la vez (recortar, redimensionar, girar lienzo).
    /// Quita la selección. `f` recibe cada imagen y la devuelve en `w`×`h`.
    pub fn map_rasters(&mut self, w: i32, h: i32, f: impl Fn(&Raster) -> Raster) {
        for l in &mut self.layers {
            l.raster = f(&l.raster);
            assert_eq!((l.raster.width(), l.raster.height()), (w, h));
        }
        self.w = w;
        self.h = h;
        self.selection = None;
    }
}
