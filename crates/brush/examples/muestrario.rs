//! Muestrario visual: `cargo run --release -p trazo-brush --example muestrario -- salida.png [hoja]`
use std::f32::consts::{PI, TAU};
use trazo_brush::*;
use trazo_core::{Document, flatten};

type P = (f32, f32, f32);

fn stroke(d: &mut Document, b: &BrushPreset, color: [u8; 3], stab: u8, guide: Guide, pts: &[P]) {
    let v: Vec<PenSample> = pts
        .iter()
        .enumerate()
        .map(|(i, p)| PenSample { x: p.0, y: p.1, pressure: p.2, time: i as f64 / 300.0, ..Default::default() })
        .collect();
    let (mut s, _) = Stroke::begin(d, StrokeParams { brush: b.clone(), color, stabilizer: stab, guide, ..Default::default() }, v[0]);
    for c in v[1..].chunks(3) {
        s.push(d, c);
    }
    s.finish(d);
}
fn wave(x: f32, y: f32, w: f32, a: f32, pen: bool) -> Vec<P> {
    (0..=90)
        .map(|i| {
            let t = i as f32 / 90.0;
            let p = if pen { (t * PI).sin().max(0.02) } else { 1.0 };
            (x + w * t, y - a * (t * TAU).sin(), p)
        })
        .collect()
}
fn save(d: &Document, path: &str) {
    let px = flatten(d);
    let mut im = image::RgbaImage::new(d.width() as u32, d.height() as u32);
    for (o, p) in im.pixels_mut().zip(px) {
        o.0 = p;
    }
    im.save(path).expect("no se pudo guardar el PNG");
}
fn find(id: &str) -> BrushPreset {
    builtin_presets().into_iter().find(|b| b.id == id).expect("pincel")
}

fn all() -> Document {
    let mut d = Document::new(1500, 1690);
    let ink = [40, 60, 130];
    for (i, b) in builtin_presets().iter().enumerate() {
        let (c, r) = ((i % 3) as f32, (i / 3) as f32);
        let (x, y) = (c * 500.0 + 30.0, r * 187.0 + 60.0);
        if b.mode != BrushMode::Paint {
            for k in 0..9 {
                let col = [[220, 70, 90], [250, 190, 60], [60, 150, 200]][k % 3];
                let q = BrushPreset { size: 26.0, pressure_size: false, ..find("pluma-dura") };
                let xx = x + 15.0 + 50.0 * k as f32;
                stroke(&mut d, &q, col, 0, Guide::None, &[(xx, y - 40.0, 1.0), (xx, y + 105.0, 1.0)]);
            }
        }
        // Arriba con presión de pluma, abajo como ratón, y un toque suelto.
        stroke(&mut d, b, ink, 0, Guide::None, &wave(x, y, 330.0, 26.0, true));
        stroke(&mut d, b, ink, 0, Guide::None, &wave(x, y + 80.0, 330.0, 18.0, false));
        stroke(&mut d, b, ink, 0, Guide::None, &[(x + 405.0, y + 30.0, 1.0)]);
    }
    d
}

fn detail() -> Document {
    let mut d = Document::new(1500, 1300);
    let ink = [30, 30, 40];
    // Curva cerrada lenta, con las posiciones redondeadas a píxel como un ratón.
    let loops = |cx: f32, cy: f32, round: bool| -> Vec<P> {
        (0..700)
            .map(|i| {
                let t = i as f32 / 700.0;
                let (x, y) = (cx + 200.0 * t + 45.0 * (t * 25.0).cos(), cy + 45.0 * (t * 25.0).sin());
                if round { (x.round(), y.round(), 1.0) } else { (x, y, 0.3 + 0.6 * (t * 25.0).sin().abs()) }
            })
            .collect()
    };
    for (k, id) in ["pluma", "pluma-g", "plumilla-fina", "lapiz"].iter().enumerate() {
        let x = 60.0 + 360.0 * k as f32;
        stroke(&mut d, &find(id), ink, 0, Guide::None, &loops(x, 70.0, false));
        stroke(&mut d, &find(id), ink, 0, Guide::None, &loops(x, 190.0, true));
        // Pocas lecturas y lejanas: la curva la pone el motor.
        stroke(&mut d, &find(id), ink, 0, Guide::None, &[
            (x, 330.0, 0.2), (x + 60.0, 280.0, 0.9), (x + 130.0, 340.0, 1.0), (x + 200.0, 280.0, 0.8), (x + 270.0, 330.0, 0.1),
        ]);
    }
    // Temblor con estabilizador 0, 3, 6 y 10; debajo, el camino real de la mano.
    for (k, st) in [0u8, 3, 6, 10].iter().enumerate() {
        let x = 40.0 + 365.0 * k as f32;
        let pts: Vec<P> = (0..260)
            .map(|i| {
                let t = i as f32 / 259.0;
                let j = |s: f32| 3.0 * ((i as f32 * s).sin() + (i as f32 * s * 1.7).cos());
                (x + 290.0 * t + j(0.9), 460.0 - 60.0 * (t * 5.5).sin() + j(1.3), 0.9)
            })
            .collect();
        stroke(&mut d, &BrushPreset { size: 1.5, taper_in: 0.0, taper_out: 0.0, ..find("pluma-dura") }, [240, 90, 90], 0, Guide::None, &pts);
        stroke(&mut d, &BrushPreset { size: 6.0, ..find("pluma-dura") }, ink, *st, Guide::None, &pts);
    }
    // Simetrías y reglas.
    let petal: Vec<P> = (0..80).map(|i| i as f32 / 79.0).map(|t| (130.0 * t, -70.0 * (t * 4.0).sin(), (t * PI).sin())).collect();
    let at = |cx: f32, cy: f32| petal.iter().map(|p| (cx + p.0, cy + p.1, p.2)).collect::<Vec<_>>();
    let g = find("pluma-g");
    stroke(&mut d, &g, [160, 40, 90], 2, Guide::Mirror { cx: 180.0, cy: 700.0, angle: 90.0 }, &at(180.0, 700.0));
    stroke(&mut d, &g, [160, 40, 90], 2, Guide::Kaleidoscope { cx: 540.0, cy: 700.0, n: 6, mirror: true }, &at(540.0, 700.0));
    stroke(&mut d, &find("hojas"), [60, 130, 70], 0, Guide::Kaleidoscope { cx: 900.0, cy: 700.0, n: 5, mirror: false }, &at(900.0, 700.0));
    stroke(&mut d, &find("aerografo"), [90, 60, 180], 0, Guide::Kaleidoscope { cx: 1250.0, cy: 700.0, n: 4, mirror: true }, &at(1250.0, 700.0));
    let wob = |x: f32, y: f32| -> Vec<P> { (0..60).map(|i| (x + i as f32 * 3.0, y + 8.0 * (i as f32 * 0.4).sin(), 0.8)).collect() };
    for k in 0..5 {
        let y = 880.0 + k as f32 * 20.0;
        stroke(&mut d, &find("pluma"), ink, 0, Guide::Line { angle: 10.0 }, &wob(40.0, y));
        stroke(&mut d, &find("pluma"), ink, 0, Guide::Radial { cx: 600.0, cy: 930.0 }, &wob(330.0, y));
        let c: Vec<P> = (0..50).map(|i| i as f32 * 0.09).map(|t| (800.0 + (30.0 + 15.0 * k as f32) * t.cos() + 4.0 * (t * 9.0).sin(), 930.0 + (30.0 + 15.0 * k as f32) * t.sin(), 0.8)).collect();
        stroke(&mut d, &find("pluma"), ink, 0, Guide::Circle { cx: 800.0, cy: 930.0 }, &c);
    }
    // Cruces de un mismo trazo translúcido y mezcla húmeda sobre dos colores.
    for (k, id) in ["marcador", "acuarela", "acuarela-humeda", "oleo", "gouache"].iter().enumerate() {
        let x = 40.0 + 290.0 * k as f32;
        stroke(&mut d, &BrushPreset { size: 70.0, pressure_size: false, ..find("pluma-dura") }, [250, 200, 60], 0, Guide::None, &[(x, 1200.0, 1.0), (x + 100.0, 1200.0, 1.0)]);
        let eight: Vec<P> = (0..200).map(|i| i as f32 / 199.0 * TAU).map(|t| (x + 115.0 + 90.0 * t.sin(), 1120.0 + 80.0 * (2.0 * t).sin(), 0.8)).collect();
        stroke(&mut d, &find(id), [200, 40, 80], 0, Guide::None, &eight);
    }
    // Trazos grandes y rápidos.
    stroke(&mut d, &BrushPreset { size: 160.0, ..find("pluma-dura") }, [90, 120, 200], 0, Guide::None, &[(1080.0, 930.0, 1.0), (1250.0, 900.0, 1.0), (1380.0, 940.0, 1.0)]);
    d
}

fn previews() -> Document {
    let mut d = Document::new(1000, 720);
    for (i, b) in builtin_presets().iter().enumerate() {
        let (x, y) = ((i % 4) as i32 * 250 + 15, (i / 4) as i32 * 100 + 15);
        d.active_layer_mut().raster.write_region(trazo_core::IRect::new(x, y, x + 220, y + 64), &preview(b, [30, 30, 40], 220, 64));
    }
    d
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let out = a.get(1).map_or("muestrario.png", |s| s);
    let d = match a.get(2).map(|s| s.as_str()) {
        Some("detalle") => detail(),
        Some("vistas") => previews(),
        _ => all(),
    };
    save(&d, out);
}
