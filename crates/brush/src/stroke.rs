use crate::cover::{Cover, Paint, Touched};
use crate::dab::{self, Copy2, Ctx, Dab, Taper, Walker};
use crate::path::{PathBuilder, PathPt};
use crate::work::Work;
use crate::{BrushMode, BrushPreset, PenSample, StrokeParams, Tip};
use std::collections::VecDeque;
use std::sync::Arc;
use trazo_core::{Document, IRect, LayerId, Mask, Raster, TILE};

/// Trazo en curso. Modifica la capa activa en vivo respetando selección, bloqueo de
/// transparencia y capa bloqueada. El historial lo lleva quien llama (`push` antes).
pub struct Stroke(Option<Box<Active>>);

/// Con afinado, el final del trazo no se conoce hasta levantar. Este caminante va por
/// detrás de la cola y guarda la cobertura ya definitiva; al terminar, la cola se vuelve
/// a dibujar sobre ella.
struct Settled {
    walker: Walker,
    cover: Cover,
    pending: VecDeque<PathPt>,
}

struct Active {
    brush: BrushPreset,
    color: [f32; 3],
    layer: LayerId,
    base: Raster,
    selection: Option<Mask>,
    alpha_lock: bool,
    copies: Vec<Copy2>,
    bristles: Vec<f32>,
    taper: Taper,
    path: PathBuilder,
    walker: Walker,
    cover: Cover,
    settled: Option<Settled>,
    /// Solo en difuminar y desenfocar.
    work: Option<Work>,
    length: f64,
}

fn dirty(touched: &Touched) -> IRect {
    touched.iter().fold(IRect::EMPTY, |r, t| r.union(t.1))
}

impl Stroke {
    /// Empieza el trazo y devuelve la zona modificada.
    pub fn begin(doc: &mut Document, params: StrokeParams, s: PenSample) -> (Self, IRect) {
        let l = doc.active_layer();
        let brush = params.brush;
        // Con la transparencia bloqueada borrar no puede hacer nada.
        if !doc.can_paint() || (l.alpha_lock && brush.mode == BrushMode::Erase) || !s.x.is_finite() || !s.y.is_finite() {
            return (Self(None), IRect::EMPTY);
        }
        let seed = brush.id.bytes().fold(((s.x.to_bits() as u64) << 32) | s.y.to_bits() as u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100_0000_01B3)
        });
        let local = matches!(brush.mode, BrushMode::Smudge | BrushMode::Blur);
        let copies = dab::copies(params.guide);
        let taper = if local { Taper { strength: 1.0, ..Default::default() } } else { Taper::new(&brush) };
        let cover = || Cover::new(&l.raster, brush.wet_mix > 0.0 && brush.mode == BrushMode::Paint, brush.grain);
        let mut pts = vec![];
        let mut a = Active {
            color: params.color.map(|c| c as f32 / 255.0),
            layer: l.id,
            base: l.raster.clone(),
            selection: doc.selection.clone(),
            alpha_lock: l.alpha_lock,
            bristles: dab::bristles(seed, brush.size),
            path: PathBuilder::new(&s, params.stabilizer, params.scale, params.guide, &mut pts),
            walker: Walker::new(seed),
            settled: (taper.lag() > 0.0)
                .then(|| Settled { walker: Walker::new(seed), cover: cover(), pending: VecDeque::new() }),
            work: local.then(|| Work::new(&l.raster, copies.len(), brush.size)),
            cover: cover(),
            taper,
            copies,
            brush,
            length: 0.0,
        };
        let r = a.advance(doc, &pts);
        (Self(Some(Box::new(a))), r)
    }
    pub fn push(&mut self, doc: &mut Document, s: &[PenSample]) -> IRect {
        let Some(a) = &mut self.0 else { return IRect::EMPTY };
        let mut pts = vec![];
        s.iter().for_each(|s| a.path.push(s, &mut pts));
        a.advance(doc, &pts)
    }
    /// Termina: alcanza la última muestra y aplica el afinado de salida.
    pub fn finish(self, doc: &mut Document) -> IRect {
        let Some(mut a) = self.0 else { return IRect::EMPTY };
        let r = a.finish(doc);
        a.tidy(doc);
        r
    }
    /// Deja la capa como estaba antes del trazo.
    pub fn cancel(self, doc: &mut Document) -> IRect {
        let Some(a) = self.0 else { return IRect::EMPTY };
        let tiles = a.touched_tiles();
        let Some(l) = a.layer(doc) else { return IRect::EMPTY };
        let mut r = IRect::EMPTY;
        for (tx, ty) in tiles {
            l.set_tile(tx, ty, a.base.tile(tx, ty).cloned());
            r = r.union(a.base.tile_rect(tx, ty));
        }
        r
    }
}

impl Active {
    /// La capa del trazo, aunque entretanto hayan cambiado la activa.
    fn layer<'d>(&self, doc: &'d mut Document) -> Option<&'d mut Raster> {
        let l = doc.layers.iter_mut().find(|l| l.id == self.layer)?;
        ((l.raster.width(), l.raster.height()) == (self.base.width(), self.base.height())).then_some(&mut l.raster)
    }
    fn touched_tiles(&self) -> Vec<(i32, i32)> {
        let tw = self.base.tiles_x();
        let has = |i: usize| self.cover.tiles[i].is_some() || self.work.as_ref().is_some_and(|w| w.tiles[i].is_some());
        (0..self.cover.tiles.len()).filter(|&i| has(i)).map(|i| (i as i32 % tw, i as i32 / tw)).collect()
    }
    fn ctx(&self, taper: Taper) -> Ctx<'_> {
        Ctx { brush: &self.brush, copies: &self.copies, base: &self.base, color: self.color, taper }
    }
    fn paint(&self) -> Paint<'_> {
        Paint {
            base: &self.base,
            selection: self.selection.as_ref(),
            mode: self.brush.mode,
            alpha_lock: self.alpha_lock,
            opacity: self.brush.opacity.clamp(0.0, 1.0),
            color: self.color,
            wet_edge: if self.brush.mode == BrushMode::Paint { self.brush.wet_edge.clamp(0.0, 1.0) } else { 0.0 },
        }
    }

    /// Consume puntos nuevos de la curva y actualiza la capa.
    fn advance(&mut self, doc: &mut Document, pts: &[PathPt]) -> IRect {
        let mut dabs = vec![];
        let mut w = self.walker.clone();
        pts.iter().for_each(|p| w.walk(&self.ctx(self.taper), *p, &mut dabs));
        self.walker = w;
        if let Some(p) = pts.last() {
            self.length = p.s;
        }
        self.settle(pts);
        self.apply(doc, &dabs)
    }
    fn settle(&mut self, pts: &[PathPt]) {
        let Some(mut st) = self.settled.take() else { return };
        st.pending.extend(pts);
        let safe = self.length - self.taper.lag() as f64;
        let mut dabs = vec![];
        while st.pending.front().is_some_and(|p| p.s <= safe) {
            if let Some(p) = st.pending.pop_front() {
                st.walker.walk(&self.ctx(self.taper), p, &mut dabs);
            }
        }
        st.cover.accumulate(&dabs, &self.bristles);
        self.settled = Some(st);
    }
    fn apply(&mut self, doc: &mut Document, dabs: &[Dab]) -> IRect {
        if dabs.is_empty() || self.layer(doc).is_none() {
            return IRect::EMPTY;
        }
        if let Some(mut w) = self.work.take() {
            let sel = self.selection.as_ref();
            let t = w.apply(&self.base, sel, self.brush.mode, dabs, &self.bristles);
            if let Some(l) = self.layer(doc) {
                w.recompose(l, &self.base, sel, self.alpha_lock, self.brush.opacity.clamp(0.0, 1.0), &t);
            }
            self.work = Some(w);
            return dirty(&t);
        }
        let t = self.cover.accumulate(dabs, &self.bristles);
        if let Some(l) = self.layer(doc) {
            self.paint().recompose(l, &self.cover, &t);
        }
        dirty(&t)
    }
    fn finish(&mut self, doc: &mut Document) -> IRect {
        let mut pts = vec![];
        self.path.finish(&mut pts);
        let Some(mut st) = self.settled.take() else {
            let r = self.advance(doc, &pts);
            let mut dabs = vec![];
            let mut w = self.walker.clone();
            w.end(&self.ctx(self.taper), &mut dabs);
            return r.union(self.apply(doc, &dabs));
        };
        if let Some(p) = pts.last() {
            self.length = p.s;
        }
        // Los tiles con estampas de la cola vuelven a la cobertura definitiva.
        let mut touched: Touched = vec![];
        let from = st.walker.step;
        for (tx, ty) in self.touched_tiles() {
            let i = self.cover.index((tx, ty));
            if self.cover.tiles[i].as_ref().is_some_and(|t| t.last_step >= from) {
                self.cover.tiles[i] = st.cover.tiles[i].take();
                touched.push(((tx, ty), self.base.tile_rect(tx, ty)));
            }
        }
        st.pending.extend(pts);
        let taper = self.taper.closed(self.length, self.brush.size);
        let mut dabs = vec![];
        for p in st.pending {
            st.walker.walk(&self.ctx(taper), p, &mut dabs);
        }
        st.walker.end(&self.ctx(taper), &mut dabs);
        for (at, r) in self.cover.accumulate(&dabs, &self.bristles) {
            if !touched.iter().any(|t| t.0 == at) {
                touched.push((at, r));
            }
        }
        if let Some(l) = self.layer(doc) {
            self.paint().recompose(l, &self.cover, &touched);
        }
        dirty(&touched)
    }
    /// Vuelve a compartir los tiles que quedaron iguales y suelta los vacíos.
    fn tidy(&self, doc: &mut Document) {
        let tiles = self.touched_tiles();
        let Some(l) = self.layer(doc) else { return };
        for (tx, ty) in tiles {
            let Some(t) = l.tile(tx, ty) else { continue };
            let b = self.base.tile(tx, ty);
            if b.is_some_and(|b| Arc::ptr_eq(b, t) || b.pixels() == t.pixels()) {
                l.set_tile(tx, ty, b.cloned());
            } else if t.pixels().iter().all(|p| p[3] == 0) {
                l.set_tile(tx, ty, None);
            }
        }
    }
}

/// Muestra de un pincel para la lista: trazo en S sobre transparente, premultiplicado.
///
/// El difuminador y el desenfoque no pintan nada por sí solos, así que se muestran
/// pasando sobre unas franjas de `color`.
pub fn preview(brush: &BrushPreset, color: [u8; 3], w: u32, h: u32) -> Vec<[u8; 4]> {
    let (w, h) = (w.clamp(1, 4096) as i32, h.clamp(1, 4096) as i32);
    let mut doc = Document::new(w, h);
    let (wf, hf) = (w as f32, h as f32);
    let mut b = brush.clone();
    let stamps = matches!(b.tip, Tip::Star | Tip::Heart | Tip::Leaf | Tip::Spray);
    let local = matches!(b.mode, BrushMode::Smudge | BrushMode::Blur);
    // Se conserva la diferencia entre finos y gruesos, comprimida para que quepan.
    let k = if stamps || local { 0.46 } else { 0.42 };
    b.size = (b.size.max(0.5).sqrt() * hf / 26.0).clamp(1.6, (hf * k).max(1.6));
    b.scatter = b.scatter.min(0.5);
    if b.mode == BrushMode::Erase {
        b.mode = BrushMode::Paint;
    }
    b.opacity = b.opacity.max(0.35);
    if local {
        let bar = BrushPreset { size: (hf * 0.22).max(2.0), pressure_size: false, hardness: 1.0, ..Default::default() };
        let n = (wf / (hf * 0.5)).round().max(2.0) as i32;
        for i in 0..n {
            let x = wf * (i as f32 + 0.5) / n as f32;
            run(&mut doc, &bar, color, &[(x, hf * 0.22, 1.0), (x, hf * 0.78, 1.0)]);
        }
    }
    let m = (b.size * 0.5 * (1.0 + 2.0 * b.scatter) + 2.0).min(wf * 0.3);
    let amp = (hf * 0.5 - b.size * 0.5 * (1.0 + b.scatter) - 1.0).clamp(0.0, hf * 0.26);
    let n = 48;
    let pts: Vec<_> = (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let s = (t * std::f32::consts::TAU).sin();
            (m + (wf - 2.0 * m) * t, hf * 0.5 - amp * s, (0.12 + 0.95 * (t * std::f32::consts::PI).sin()).min(1.0))
        })
        .collect();
    run(&mut doc, &b, color, &pts);
    doc.active_layer().raster.read_region(IRect::new(0, 0, w, h))
}

fn run(doc: &mut Document, b: &BrushPreset, color: [u8; 3], pts: &[(f32, f32, f32)]) {
    let mut v = pts.iter().enumerate().map(|(i, &(x, y, pressure))| PenSample {
        x, y, pressure, time: i as f64 * 0.02, ..Default::default()
    });
    let Some(first) = v.next() else { return };
    let p = StrokeParams { brush: b.clone(), color, ..Default::default() };
    let (mut s, _) = Stroke::begin(doc, p, first);
    s.push(doc, &v.collect::<Vec<_>>());
    s.finish(doc);
}

const _: () = assert!(TILE as usize <= crate::paper::SIDE);
