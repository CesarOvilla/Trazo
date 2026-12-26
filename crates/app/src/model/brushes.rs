//! Pinceles de fábrica, ajustes que ella les hace y pinceles propios.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use trazo_brush::{BrushMode, BrushPreset};

pub const OWN_CATEGORY: &str = "Mis pinceles";

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BrushStore {
    #[serde(skip, default = "trazo_brush::builtin_presets")]
    builtin: Vec<BrushPreset>,
    /// Pinceles guardados por ella, tal como los guardó.
    own: Vec<BrushPreset>,
    /// Ajustes sobre cualquiera de los anteriores; borrarlos es volver a fábrica.
    tweaks: BTreeMap<String, BrushPreset>,
    /// Elegido para pintar, borrar, difuminar y desenfocar.
    selected: [String; 4],
    next_own: u32,
}

impl Default for BrushStore {
    fn default() -> Self {
        Self {
            builtin: trazo_brush::builtin_presets(),
            own: vec![],
            tweaks: BTreeMap::new(),
            selected: Default::default(),
            next_own: 1,
        }
    }
}

fn slot(m: BrushMode) -> usize {
    match m {
        BrushMode::Paint => 0,
        BrushMode::Erase => 1,
        BrushMode::Smudge => 2,
        BrushMode::Blur => 3,
    }
}

/// Reserva por si no hubiera ninguno de fábrica con ese modo.
fn fallback(m: BrushMode) -> BrushPreset {
    let (id, name, size) = match m {
        BrushMode::Paint => ("base-pincel", "Pincel", 12.0),
        BrushMode::Erase => ("base-goma", "Goma", 40.0),
        BrushMode::Smudge => ("base-difuminar", "Difuminar", 40.0),
        BrushMode::Blur => ("base-desenfocar", "Desenfocar", 40.0),
    };
    BrushPreset { id: id.into(), name: name.into(), category: "Básicos".into(), size, mode: m, ..Default::default() }
}

impl BrushStore {
    fn originals(&self, m: BrushMode) -> Vec<&BrushPreset> {
        self.own.iter().chain(&self.builtin).filter(|b| b.mode == m).collect()
    }
    fn tweaked(&self, b: &BrushPreset) -> BrushPreset {
        self.tweaks.get(&b.id).unwrap_or(b).clone()
    }
    /// Pinceles de un modo con sus ajustes, agrupados por categoría en orden.
    pub fn groups(&self, m: BrushMode) -> Vec<(String, Vec<BrushPreset>)> {
        let mut out: Vec<(String, Vec<BrushPreset>)> = vec![];
        for b in self.originals(m) {
            let b = self.tweaked(b);
            match out.iter_mut().find(|(c, _)| *c == b.category) {
                Some((_, v)) => v.push(b),
                None => out.push((b.category.clone(), vec![b])),
            }
        }
        if out.is_empty() {
            let f = fallback(m);
            out.push((f.category.clone(), vec![self.tweaked(&f)]));
        }
        out
    }
    pub fn current(&self, m: BrushMode) -> BrushPreset {
        let all = self.originals(m);
        let b = all.iter().find(|b| b.id == self.selected[slot(m)]).or(all.first());
        match b {
            Some(b) => self.tweaked(b),
            None => self.tweaked(&fallback(m)),
        }
    }
    pub fn select(&mut self, m: BrushMode, id: &str) {
        self.selected[slot(m)] = id.into();
    }
    /// Cambia los ajustes del pincel elegido.
    pub fn edit(&mut self, m: BrushMode, f: impl FnOnce(&mut BrushPreset)) {
        let old = self.current(m);
        let mut b = old.clone();
        f(&mut b);
        b.size = b.size.clamp(MIN_SIZE, MAX_SIZE);
        if b != old {
            self.tweaks.insert(b.id.clone(), b);
        }
    }
    pub fn is_tweaked(&self, m: BrushMode) -> bool {
        let id = self.current(m).id;
        let base = self.originals(m).into_iter().find(|b| b.id == id).cloned().unwrap_or_else(|| fallback(m));
        self.tweaks.get(&id).is_some_and(|t| *t != base)
    }
    pub fn reset(&mut self, m: BrushMode) {
        let id = self.current(m).id;
        self.tweaks.remove(&id);
    }
    /// Guarda los ajustes actuales como pincel propio y lo elige.
    pub fn save_as(&mut self, m: BrushMode, name: &str) {
        let mut b = self.current(m);
        self.next_own = self.next_own.max(1);
        while self.own.iter().any(|o| o.id == format!("propio-{}", self.next_own)) {
            self.next_own += 1;
        }
        b.id = format!("propio-{}", self.next_own);
        b.name = match name.trim() {
            "" => format!("Mi pincel {}", self.next_own),
            n => n.into(),
        };
        b.category = OWN_CATEGORY.into();
        self.next_own += 1;
        self.select(m, &b.id);
        self.own.push(b);
    }
    pub fn is_own(&self, id: &str) -> bool {
        self.own.iter().any(|b| b.id == id)
    }
    pub fn delete_own(&mut self, id: &str) {
        self.own.retain(|b| b.id != id);
        self.tweaks.remove(id);
    }
}

pub const MIN_SIZE: f32 = 1.0;
pub const MAX_SIZE: f32 = 500.0;
