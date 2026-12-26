use crate::{Document, TILE};
use std::collections::VecDeque;
use std::sync::Arc;

/// Deshacer y rehacer por copias del documento; los tiles sin cambios se comparten.
/// Uso: `push(&doc)` **antes** de cada cambio.
pub struct History {
    /// Cada paso con los bytes que solo él conserva: lo que cambió el paso siguiente.
    undo: VecDeque<(Document, usize)>,
    redo: Vec<Document>,
    limit: usize,
    max_bytes: usize,
}

/// Bytes de `a` que no comparte con `b`.
fn own_bytes(a: &Document, b: &Document) -> usize {
    let mut tiles = 0;
    for (i, l) in a.layers.iter().enumerate() {
        let r = &l.raster;
        let other = b.layers.get(i).filter(|o| o.id == l.id).or_else(|| b.layers.iter().find(|o| o.id == l.id));
        let other = other.map(|o| &o.raster).filter(|o| (o.width(), o.height()) == (r.width(), r.height()));
        for ty in 0..r.tiles_y() {
            for tx in 0..r.tiles_x() {
                let Some(t) = r.tile(tx, ty) else { continue };
                if !other.and_then(|o| o.tile(tx, ty)).is_some_and(|o| Arc::ptr_eq(o, t)) {
                    tiles += 1;
                }
            }
        }
    }
    let mask = a.selection.as_ref().filter(|m| !b.selection.as_ref().is_some_and(|o| Arc::ptr_eq(&o.data, &m.data)));
    tiles * (TILE * TILE * 4) as usize + mask.map_or(0, |m| m.data.len())
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self::with_budget(limit, usize::MAX)
    }
    /// Además olvida los pasos más viejos cuando entre todos pasan de `max_bytes`. El
    /// último siempre se conserva.
    pub fn with_budget(limit: usize, max_bytes: usize) -> Self {
        Self { undo: VecDeque::new(), redo: vec![], limit: limit.max(1), max_bytes }
    }
    pub fn push(&mut self, before: &Document) {
        if let Some((d, bytes)) = self.undo.back_mut() {
            *bytes = own_bytes(d, before);
        }
        self.undo.push_back((before.clone(), 0));
        let mut total: usize = self.undo.iter().map(|s| s.1).sum();
        while self.undo.len() > self.limit || (total > self.max_bytes && self.undo.len() > 1) {
            total -= self.undo.pop_front().map_or(0, |s| s.1);
        }
        self.redo.clear();
    }
    /// Descarta el último `push` (la acción no cambió nada).
    pub fn discard_last(&mut self) {
        self.undo.pop_back();
    }
    pub fn undo(&mut self, doc: &mut Document) -> bool {
        let Some((d, _)) = self.undo.pop_back() else { return false };
        self.redo.push(std::mem::replace(doc, d));
        true
    }
    pub fn redo(&mut self, doc: &mut Document) -> bool {
        let Some(d) = self.redo.pop() else { return false };
        let old = std::mem::replace(doc, d);
        let bytes = own_bytes(&old, doc);
        self.undo.push_back((old, bytes));
        true
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}
