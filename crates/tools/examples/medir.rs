//! Tiempos en 2048×2048: `cargo run --release -p trazo-tools --example medir`.
use std::time::Instant;
use trazo_core::{Document, IRect};
use trazo_tools::*;

fn time(name: &str, doc: &Document, mut f: impl FnMut(&mut Document)) {
    let mut t: Vec<f64> = (0..5)
        .map(|_| {
            let mut d = doc.clone();
            let t = Instant::now();
            f(&mut d);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    t.sort_by(f64::total_cmp);
    println!("{name:<34}{:>8.1} ms", t[2]);
}

fn main() {
    let n = 2048;
    let mut line = Document::new(n, n);
    let st = ShapeStyle { color: [0; 3], opacity: 1.0, stroke: Some(5.0) };
    for i in 0..12 {
        let k = 40.0 + i as f32 * 60.0;
        draw_shape(&mut line, Shape::Line, (k, 300.0), (k + 900.0, 1900.0), &st);
    }
    draw_shape(&mut line, Shape::Ellipse, (20.0, 20.0), (2028.0, 2028.0), &st);
    let o = FillOptions::default();
    time("bote", &line, |d| { bucket_fill(d, 1024, 60, [255, 0, 0], 1.0, &o); });
    time("bote, cerrar huecos 12", &line, |d| { bucket_fill(d, 1024, 60, [255, 0, 0], 1.0, &FillOptions { gap: 12, ..o }); });
    time("varita", &line, |d| { magic_wand(d, 1024, 60, &o); });

    let mut full = line.clone();
    draw_gradient(&mut full, (0.0, 0.0), (2048.0, 2048.0), [255, 80, 0, 255], [0, 80, 255, 90], false);
    for f in Filter::defaults() {
        time(f.label(), &full, |d| { apply_filter(d, &f); });
    }
    time("Desenfocar, radio 200", &full, |d| { apply_filter(d, &Filter::GaussianBlur { radius: 200.0 }); });
    time("Movimiento, distancia 300", &full, |d| { apply_filter(d, &Filter::MotionBlur { angle: 30.0, distance: 300.0 }); });

    let e = rect_mask(n, n, IRect::new(100, 100, 1900, 1900), true);
    time("crecer selección 20", &full, |_| { grow_mask(&e, 20.0); });
    time("levantar todo", &full, |d| { Floating::lift(d); });
    let f = Floating::lift(&mut full).expect("hay pintura");
    let m = [0.9, 0.3, -0.3, 0.9, 300.0, -100.0];
    let q = [(100.0, 100.0), (1900.0, 300.0), (1700.0, 1900.0), (50.0, 1500.0)];
    time("arrastrar (rápido)", &full, |d| { f.render(d, &m, true); });
    time("soltar (calidad)", &full, |d| { f.render(d, &m, false); });
    time("reducir a 1/4", &full, |d| { f.render(d, &[0.25, 0.0, 0.0, 0.25, 0.0, 0.0], false); });
    time("perspectiva (rápido)", &full, |d| { f.render_quad(d, &q, true); });
    time("perspectiva (calidad)", &full, |d| { f.render_quad(d, &q, false); });
    time("girar lienzo", &full, |d| canvas_op(d, CanvasOp::RotateCw));
    time("redimensionar a 3000", &full, |d| canvas_op(d, CanvasOp::Resize { w: 3000, h: 3000 }));
}
