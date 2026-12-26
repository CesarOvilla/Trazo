#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use trazo_core::{Blend, Document, Layer, Px};

pub struct Dir(pub PathBuf);
impl Dir {
    pub fn new(name: &str) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "trazo-{name}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
    pub fn join(&self, s: &str) -> PathBuf {
        self.0.join(s)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        // `TRAZO_KEEP=1` conserva los archivos para revisarlos con otras herramientas.
        if std::env::var_os("TRAZO_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// Píxel premultiplicado pseudoaleatorio pero válido.
pub fn px(i: u32) -> Px {
    let h = i.wrapping_mul(2_654_435_761);
    let a = (h >> 24) as u8;
    let c = |s: u32| (((h >> s) & 255) as u8).min(a);
    [c(0), c(8), c(16), a]
}

/// 300×200 con varias capas y todas las propiedades cambiadas.
pub fn sample_doc() -> Document {
    let mut d = Document::new(300, 200);
    d.dpi = 144;
    d.background = Some([10, 200, 30]);
    d.layers[0].name = "Boceto ✏️ ñandú".into();
    for y in 0..200 {
        for x in 0..150 {
            d.layers[0].raster.set(x, y, px((y * 300 + x) as u32));
        }
    }
    d.add_layer();
    let l: &mut Layer = d.active_layer_mut();
    l.name = "Sombras".into();
    l.blend = Blend::Multiply;
    l.opacity = 128.0 / 255.0;
    l.clip = true;
    l.alpha_lock = true;
    for y in 60..140 {
        for x in 100..290 {
            l.raster.set(x, y, [40, 20, 90, 200]);
        }
    }
    d.add_layer();
    let l = d.active_layer_mut();
    l.visible = false;
    l.locked = true;
    l.blend = Blend::Add;
    l.raster.set(299, 199, [255, 255, 255, 255]);
    d.add_layer(); // vacía
    d.active = 1;
    d
}

pub fn assert_same(a: &Document, b: &Document) {
    assert_eq!((a.width(), a.height(), a.dpi, a.background), (b.width(), b.height(), b.dpi, b.background));
    assert_eq!(a.active, b.active);
    assert_eq!(a.layers.len(), b.layers.len());
    for (x, y) in a.layers.iter().zip(&b.layers) {
        assert_eq!(x.name, y.name);
        assert_eq!((x.id, x.visible, x.blend, x.clip), (y.id, y.visible, y.blend, y.clip));
        assert_eq!((x.alpha_lock, x.locked, x.trace), (y.alpha_lock, y.locked, y.trace));
        assert!((x.opacity - y.opacity).abs() < 1e-6, "{} {}", x.opacity, y.opacity);
        assert!(x.raster.read_region(x.raster.bounds()) == y.raster.read_region(y.raster.bounds()), "píxeles de {}", x.name);
    }
}

pub fn read(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap()
}
