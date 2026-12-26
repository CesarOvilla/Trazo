//! Coste por lectura en un lienzo de 2048×2048: `cargo run --release -p trazo-brush --example medir`
use std::time::Instant;
use trazo_brush::*;
use trazo_core::Document;

fn main() {
    println!("{:<18}{:>6}{:>12}{:>12}{:>12}{:>12}", "pincel", "px", "media µs", "p99 µs", "máx µs", "final µs");
    let base = builtin_presets();
    let mut list: Vec<(BrushPreset, f32, Guide)> = vec![];
    for b in &base {
        list.push((b.clone(), 60.0, Guide::None));
        list.push((b.clone(), 300.0, Guide::None));
    }
    list.push((base[0].clone(), 60.0, Guide::Kaleidoscope { cx: 1024.0, cy: 1024.0, n: 8, mirror: true }));
    for (mut b, size, guide) in list {
        b.size = size;
        let mut doc = Document::new(2048, 2048);
        // Capa llena: el peor caso para copiar tiles y mezclar.
        let full = vec![[90, 60, 30, 200]; 2048 * 2048];
        doc.active_layer_mut().raster = trazo_core::Raster::from_pixels(2048, 2048, &full);
        // 1200 lecturas a 300/s: unos 9 px por lectura, un garabato rápido.
        let s: Vec<PenSample> = (0..1200)
            .map(|i| {
                let t = i as f32 / 300.0;
                PenSample {
                    x: 1024.0 + 800.0 * (t * 3.1).sin(), y: 1024.0 + 800.0 * (t * 2.3).cos(),
                    pressure: 0.6 + 0.4 * (t * 5.0).sin(), time: t as f64, ..Default::default()
                }
            })
            .collect();
        let p = StrokeParams { brush: b.clone(), color: [30, 90, 200], stabilizer: 3, guide, ..Default::default() };
        let (mut k, _) = Stroke::begin(&mut doc, p, s[0]);
        let mut us: Vec<f64> = s[1..]
            .iter()
            .map(|s| {
                let t = Instant::now();
                k.push(&mut doc, std::slice::from_ref(s));
                t.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        let t = Instant::now();
        k.finish(&mut doc);
        let end = t.elapsed().as_secs_f64() * 1e6;
        us.sort_by(f64::total_cmp);
        let name = if guide == Guide::None { b.id } else { format!("{} ×16", b.id) };
        println!(
            "{name:<18}{size:>6}{:>12.0}{:>12.0}{:>12.0}{end:>12.0}",
            us.iter().sum::<f64>() / us.len() as f64, us[us.len() * 99 / 100], us[us.len() - 1],
        );
    }
}
