use crate::IRect;
use std::sync::Arc;

/// Lado de un tile en píxeles.
pub const TILE: i32 = 128;
const N: usize = (TILE * TILE) as usize;
pub type Px = [u8; 4];

#[derive(Clone)]
pub struct Tile(Box<[Px]>);

impl Tile {
    pub fn empty() -> Self {
        Self(vec![[0; 4]; N].into_boxed_slice())
    }
    /// `TILE * TILE` píxeles por filas.
    pub fn pixels(&self) -> &[Px] {
        &self.0
    }
    pub fn pixels_mut(&mut self) -> &mut [Px] {
        &mut self.0
    }
}

/// Imagen por tiles. Un tile `None` es transparente. En los tiles del borde los
/// píxeles fuera de la imagen existen, pero deben quedar transparentes.
#[derive(Clone)]
pub struct Raster {
    w: i32,
    h: i32,
    tw: i32,
    tiles: Vec<Option<Arc<Tile>>>,
}

impl Raster {
    pub fn new(w: i32, h: i32) -> Self {
        assert!(w > 0 && h > 0);
        let tw = (w + TILE - 1) / TILE;
        let th = (h + TILE - 1) / TILE;
        Self { w, h, tw, tiles: vec![None; (tw * th) as usize] }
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
    pub fn tiles_x(&self) -> i32 {
        self.tw
    }
    pub fn tiles_y(&self) -> i32 {
        self.tiles.len() as i32 / self.tw
    }
    fn idx(&self, tx: i32, ty: i32) -> Option<usize> {
        (tx >= 0 && ty >= 0 && tx < self.tw && ty < self.tiles_y()).then(|| (ty * self.tw + tx) as usize)
    }
    pub fn tile(&self, tx: i32, ty: i32) -> Option<&Arc<Tile>> {
        self.tiles[self.idx(tx, ty)?].as_ref()
    }
    /// Tile para escribir; lo crea si faltaba y lo separa si estaba compartido.
    pub fn tile_mut(&mut self, tx: i32, ty: i32) -> &mut Tile {
        let i = self.idx(tx, ty).expect("tile fuera de la imagen");
        Arc::make_mut(self.tiles[i].get_or_insert_with(|| Arc::new(Tile::empty())))
    }
    pub fn set_tile(&mut self, tx: i32, ty: i32, t: Option<Arc<Tile>>) {
        let i = self.idx(tx, ty).expect("tile fuera de la imagen");
        self.tiles[i] = t;
    }
    /// Rectángulo del tile recortado a la imagen.
    pub fn tile_rect(&self, tx: i32, ty: i32) -> IRect {
        IRect::new(tx * TILE, ty * TILE, (tx + 1) * TILE, (ty + 1) * TILE).intersect(self.bounds())
    }
    /// Coordenadas de los tiles que toca `r`.
    pub fn tiles_in(&self, r: IRect) -> Vec<(i32, i32)> {
        let r = r.intersect(self.bounds());
        if r.is_empty() {
            return vec![];
        }
        let mut v = vec![];
        for ty in r.y0 / TILE..=(r.y1 - 1) / TILE {
            for tx in r.x0 / TILE..=(r.x1 - 1) / TILE {
                v.push((tx, ty));
            }
        }
        v
    }
    /// Fuera de la imagen es transparente.
    #[inline]
    pub fn get(&self, x: i32, y: i32) -> Px {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return [0; 4];
        }
        match &self.tiles[(y / TILE * self.tw + x / TILE) as usize] {
            Some(t) => t.0[(y % TILE * TILE + x % TILE) as usize],
            None => [0; 4],
        }
    }
    /// Fuera de la imagen no hace nada. Para muchos píxeles usa `tile_mut`.
    #[inline]
    pub fn set(&mut self, x: i32, y: i32, p: Px) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        self.tile_mut(x / TILE, y / TILE).0[(y % TILE * TILE + x % TILE) as usize] = p;
    }
    /// Copia una región (puede salirse de la imagen) a un búfer por filas.
    pub fn read_region(&self, r: IRect) -> Vec<Px> {
        let w = r.width() as usize;
        let mut out = vec![[0; 4]; w * r.height() as usize];
        for (tx, ty) in self.tiles_in(r) {
            let Some(t) = self.tile(tx, ty) else { continue };
            let c = self.tile_rect(tx, ty).intersect(r);
            let n = c.width() as usize;
            for y in c.y0..c.y1 {
                let s = ((y % TILE) * TILE + c.x0 % TILE) as usize;
                let d = (y - r.y0) as usize * w + (c.x0 - r.x0) as usize;
                out[d..d + n].copy_from_slice(&t.0[s..s + n]);
            }
        }
        out
    }
    /// Escribe un búfer por filas en `r`, recortando a la imagen. Reemplaza.
    pub fn write_region(&mut self, r: IRect, src: &[Px]) {
        let w = r.width() as usize;
        assert_eq!(src.len(), w * r.height() as usize);
        for (tx, ty) in self.tiles_in(r) {
            let c = self.tile_rect(tx, ty).intersect(r);
            let n = c.width() as usize;
            let t = self.tile_mut(tx, ty);
            for y in c.y0..c.y1 {
                let d = ((y % TILE) * TILE + c.x0 % TILE) as usize;
                let s = (y - r.y0) as usize * w + (c.x0 - r.x0) as usize;
                t.0[d..d + n].copy_from_slice(&src[s..s + n]);
            }
        }
    }
    pub fn from_pixels(w: i32, h: i32, src: &[Px]) -> Self {
        let mut r = Self::new(w, h);
        r.write_region(r.bounds(), src);
        r.prune();
        r
    }
    pub fn clear(&mut self) {
        self.tiles.fill(None);
    }
    /// Suelta los tiles que quedaron transparentes.
    pub fn prune(&mut self) {
        for t in &mut self.tiles {
            if t.as_ref().is_some_and(|t| t.0.iter().all(|p| p[3] == 0)) {
                *t = None;
            }
        }
    }
    /// Zona (por tiles) en que difieren dos imágenes, comparando punteros.
    pub fn diff(&self, o: &Self) -> IRect {
        if (self.w, self.h) != (o.w, o.h) {
            return self.bounds().union(o.bounds());
        }
        let mut r = IRect::EMPTY;
        for ty in 0..self.tiles_y() {
            for tx in 0..self.tw {
                let same = match (self.tile(tx, ty), o.tile(tx, ty)) {
                    (None, None) => true,
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    _ => false,
                };
                if !same {
                    r = r.union(self.tile_rect(tx, ty));
                }
            }
        }
        r
    }
}
