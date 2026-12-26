//! PNG para revisar a ojo: `cargo run -p trazo-tools --example muestras -- carpeta [fuente.ttf]`.
use trazo_core::{Document, IRect, Px, flatten};
use trazo_tools::*;

const BLACK: ShapeStyle = ShapeStyle { color: [0; 3], opacity: 1.0, stroke: Some(4.0) };

fn save(dir: &str, name: &str, docs: &[Document], cols: usize, zoom: usize) {
    let (w, h) = (docs[0].width() as usize, docs[0].height() as usize);
    let rows = docs.len().div_ceil(cols);
    let (cw, ch) = (w * zoom + 4, h * zoom + 4);
    let mut img = image::RgbImage::from_pixel((cw * cols) as u32, (ch * rows) as u32, image::Rgb([255, 0, 255]));
    for (i, d) in docs.iter().enumerate() {
        let px = flatten(d);
        for y in 0..h * zoom {
            for x in 0..w * zoom {
                let p = px[y / zoom * w + x / zoom];
                let bg = if (x / 8 + y / 8) % 2 == 0 { 200 } else { 230 };
                let c = p.map(|v| (v as u32 + bg * (255 - p[3] as u32) / 255).min(255) as u8);
                img.put_pixel((i % cols * cw + x) as u32, (i / cols * ch + y) as u32, image::Rgb([c[0], c[1], c[2]]));
            }
        }
    }
    let path = format!("{dir}/{name}.png");
    match img.save(&path) {
        Ok(()) => println!("{path}"),
        Err(e) => eprintln!("{path}: {e}"),
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().unwrap_or_else(|| ".".into());
    let font = std::fs::read(args.next().unwrap_or_else(|| "/System/Library/Fonts/Supplemental/Georgia.ttf".into())).ok();

    // Bote: borde de cerca, en la misma capa, debajo, sobre blanco opaco y con hueco.
    let o = FillOptions::default();
    let mut fills = vec![];
    for case in 0..6 {
        let mut d = Document::new(100, 100);
        if case == 1 {
            d.add_layer();
        }
        if case == 2 {
            fill_selection(&mut d, [255; 3], 1.0);
        }
        let st = ShapeStyle { stroke: Some(if case == 4 { 1.0 } else { 3.0 }), ..BLACK };
        if case == 3 || case == 5 {
            for (a, b) in [((20.0, 80.0), (50.0, 12.0)), ((50.0, 12.0), (62.0, 40.0)), ((66.0, 48.0), (80.0, 80.0)), ((80.0, 80.0), (20.0, 80.0))] {
                draw_shape(&mut d, Shape::Line, a, b, &st);
            }
        } else {
            draw_shape(&mut d, Shape::Star { points: 5 }, (12.0, 12.0), (88.0, 88.0), &st);
        }
        if case == 1 {
            d.active = 0;
        }
        bucket_fill(&mut d, 50, 60, [255, 150, 0], 1.0, &FillOptions { gap: if case == 3 { 12 } else { 0 }, ..o });
        if case != 5 {
            bucket_fill(&mut d, 5, 5, [40, 150, 255], 1.0, &FillOptions { gap: if case == 3 { 12 } else { 0 }, ..o });
        }
        fills.push(d);
    }
    save(&dir, "bote", &fills, 3, 4);

    // Escena común para filtros y transformaciones.
    let mut scene = Document::new(260, 200);
    scene.background = None;
    draw_gradient(&mut scene, (40.0, 0.0), (220.0, 0.0), [255, 90, 60, 255], [255, 220, 90, 255], false);
    scene.selection = Some(invert_mask(&rect_mask(260, 200, IRect::new(40, 25, 220, 175), true)));
    clear_selection(&mut scene);
    scene.selection = None;
    draw_shape(&mut scene, Shape::Ellipse, (40.0, 25.0), (220.0, 175.0), &BLACK);
    draw_shape(&mut scene, Shape::Star { points: 5 }, (90.0, 50.0), (170.0, 130.0), &ShapeStyle { stroke: None, color: [40, 80, 200], opacity: 1.0 });
    draw_gradient_box(&mut scene);
    let mut v = vec![scene.clone()];
    for f in Filter::defaults() {
        let mut d = scene.clone();
        apply_filter(&mut d, &f);
        v.push(d);
    }
    save(&dir, "filtros", &v, 5, 1);
    let pick = |i: usize| v[i].clone();
    save(&dir, "filtros_cerca", &[pick(14), pick(15), pick(17), pick(10)], 2, 3);

    let f = Floating::lift(&mut scene).expect("hay pintura");
    let mut v = vec![];
    for fast in [false, true] {
        let mut d = scene.clone();
        f.render(&mut d, &[0.76, 0.44, -0.44, 0.76, 75.0, -33.0], fast);
        v.push(d.clone());
        f.render(&mut d, &[0.3, 0.0, 0.0, 0.3, 90.0, 70.0], fast);
        v.push(d.clone());
        f.render_quad(&mut d, &[(90.0, 20.0), (180.0, 40.0), (250.0, 190.0), (5.0, 170.0)], fast);
        v.push(d.clone());
        f.render_quad(&mut d, &[(20.0, 20.0), (240.0, 20.0), (120.0, 90.0), (30.0, 190.0)], fast);
        v.push(d);
    }
    let checker: Vec<Px> = (0..160 * 160).map(|i| if (i % 160 / 10 + i / 1600) % 2 == 0 { [20, 20, 20, 255] } else { [255; 4] }).collect();
    let mut d = Document::new(260, 200);
    Floating::from_image(&d, 160, 160, checker).render_quad(&mut d, &[(100.0, 20.0), (160.0, 20.0), (255.0, 190.0), (5.0, 190.0)], false);
    v.push(d);
    save(&dir, "transformar", &v, 3, 2);

    let mut v = vec![];
    for stroke in [None, Some(6.0)] {
        for s in [Shape::Line, Shape::Rect, Shape::Ellipse, Shape::Polygon { sides: 6 }, Shape::Star { points: 5 }] {
            let mut d = Document::new(120, 100);
            draw_shape(&mut d, s, (15.0, 15.0), (105.0, 85.0), &ShapeStyle { stroke, color: [120, 30, 160], opacity: 1.0 });
            v.push(d);
        }
    }
    save(&dir, "figuras", &v, 5, 3);

    if let Some(font) = font {
        let mut d = Document::new(460, 330);
        let mut put = |t: &str, at, st: TextStyle| {
            if let Err(e) = draw_text(&mut d, t, at, &st, &font) {
                eprintln!("{e}");
            }
        };
        let st = TextStyle { color: [30, 30, 30], size: 30.0, outline: None, align: 0 };
        put("¡Canción, ñandú!\nÁÉÍÓÚ üö", (10.0, 5.0), st.clone());
        put("centro\nde varios renglones", (230.0, 95.0), TextStyle { size: 18.0, align: 1, ..st.clone() });
        put("derecha\nWAVA To", (450.0, 5.0), TextStyle { align: 2, ..st.clone() });
        put("¿Gatitos?", (230.0, 160.0), TextStyle { size: 90.0, align: 1, color: [255, 220, 60], outline: Some(([60, 20, 90], 7.0)) });
        put("letra chica de 11 píxeles: áéíóú", (10.0, 295.0), TextStyle { size: 11.0, ..st });
        save(&dir, "texto", &[d], 1, 2);
    }
}

/// Mancha suave, para ver cómo tratan los filtros lo traslúcido.
fn draw_gradient_box(d: &mut Document) {
    draw_gradient(d, (205.0, 160.0), (240.0, 160.0), [0, 0, 0, 230], [0, 0, 0, 0], true);
}
