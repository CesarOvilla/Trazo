mod common;
use common::*;
use trazo_core::*;
use trazo_tools::*;

fn area(d: &Document) -> f64 {
    all(d).iter().map(|p| p[3] as f64 / 255.0).sum()
}
fn draw(s: Shape, stroke: Option<f32>) -> Document {
    let mut d = doc();
    draw_shape(&mut d, s, (240.0, 160.0), (40.0, 40.0), &ShapeStyle { stroke, ..solid([10, 20, 30]) });
    check(&d);
    d
}

#[test]
fn rellenas_y_con_linea() {
    let pi = std::f64::consts::PI;
    for (s, a) in [(Shape::Rect, 24000.0), (Shape::Ellipse, pi * 6000.0), (Shape::Polygon { sides: 4 }, 12000.0), (Shape::Polygon { sides: 3 }, 12000.0)] {
        assert!((area(&draw(s, None)) - a).abs() < 12.0, "{s:?} {}", area(&draw(s, None)));
    }
    for s in [Shape::Polygon { sides: 7 }, Shape::Star { points: 5 }, Shape::Ellipse, Shape::Rect] {
        assert_eq!(mask_from_layer(&draw(s, None)).bounds(), IRect::new(40, 40, 240, 160), "{s:?} toca la caja");
    }
    let r = draw(Shape::Rect, Some(6.0));
    assert_eq!(area(&r), 206.0 * 126.0 - 194.0 * 114.0);
    assert_eq!((at(&r, 37, 37), at(&r, 36, 36), at(&r, 140, 100)), ([10, 20, 30, 255], [0; 4], [0; 4]));
    // Más grueso que la figura: queda maciza, sin agujeros.
    let r = draw(Shape::Star { points: 5 }, Some(150.0));
    assert_eq!(at(&r, 140, 100)[3], 255);
    let l = draw(Shape::Line, Some(8.0));
    assert!((area(&l) - (200f64.hypot(120.0) * 8.0 + pi * 16.0)).abs() < 3.0);
    let mut d = doc();
    assert!(!draw_shape(&mut d, Shape::Line, (9.0, 9.0), (9.0, 9.0), &BLACK).is_empty(), "un clic deja un punto");
    assert!(draw_shape(&mut d, Shape::Star { points: 0 }, (50.0, 9.0), (50.0, 9.0), &solid([0; 3])).is_empty());
    draw_shape(&mut d, Shape::Ellipse, (-1e5, -1e5), (1e5, 1e5), &solid([0; 3]));
    assert_eq!((at(&d, 0, 0)[3], at(&d, 300, 202)[3]), (255, 255));
}

#[test]
fn degradados() {
    let mut d = doc();
    draw_gradient(&mut d, (0.0, 0.0), (301.0, 0.0), [255, 0, 0, 255], [0, 0, 0, 0], false);
    check(&d);
    assert!(at(&d, 0, 100)[3] >= 253 && at(&d, 300, 202)[3] <= 2);
    for x in 0..280 {
        let p = at(&d, x, 50);
        assert!(p[0] == p[3], "sin tonos oscuros: {p:?}");
        assert!((p[3] as f32 - 255.0 * (1.0 - (x as f32 + 0.5) / 301.0)).abs() <= 1.0);
    }
    let mut d = doc();
    draw_gradient(&mut d, (150.0, 100.0), (150.0, 50.0), [255; 4], [0, 0, 255, 255], true);
    assert_eq!((at(&d, 220, 100), at(&d, 0, 0)), ([0, 0, 255, 255], [0, 0, 255, 255]));
    assert!((at(&d, 175, 100)[0] as i32 - 127).abs() <= 4);
    assert!(draw_gradient(&mut d, (5.0, 5.0), (5.0, 5.0), [0; 4], [255; 4], true).is_empty());
}

/// Fuente del sistema; sin ella (otra plataforma) la prueba no aplica.
fn font() -> Option<Vec<u8>> {
    ["/System/Library/Fonts/Supplemental/Arial.ttf", "C:\\Windows\\Fonts\\arial.ttf"].iter().find_map(|p| std::fs::read(p).ok())
}

#[test]
fn texto() {
    let st = TextStyle { color: [255, 0, 0], size: 40.0, outline: None, align: 0 };
    assert!(draw_text(&mut doc(), "a", (0.0, 0.0), &st, b"no es una fuente").is_err());
    let Some(font) = font() else { return };
    let run = |t: &str, x: f32, st: &TextStyle| {
        let mut d = doc();
        let z = draw_text(&mut d, t, (x, 10.0), st, &font).unwrap();
        check(&d);
        (d, z)
    };
    let (_, l) = run("Hola", 150.0, &st);
    let (_, c) = run("Hola", 150.0, &TextStyle { align: 1, ..st.clone() });
    let (_, r) = run("Hola", 150.0, &TextStyle { align: 2, ..st.clone() });
    assert!(l.x0 >= 150 && r.x1 <= 151 && ((c.x0 + c.x1) / 2 - 150).abs() <= 3, "{l:?} {c:?} {r:?}");
    // La mayúscula de Arial mide 0.716 del tamaño.
    assert!((run("H", 20.0, &st).1.height() - 29).abs() <= 1);
    let (n, a, eñe) = (run("n", 20.0, &st).1, run("á", 20.0, &st).1, run("ñ", 20.0, &st).1);
    assert!(a.y0 < n.y0 - 4 && eñe.y0 < n.y0 - 4);
    assert!(run("n\nn", 20.0, &st).1.height() > n.height() + 40);
    let (d, o) = run("I", 50.0, &TextStyle { outline: Some(([0, 0, 255], 4.0)), ..st.clone() });
    let i = run("I", 50.0, &st).1;
    assert_eq!((o.x0, o.x1), (i.x0 - 4, i.x1 + 4));
    assert_eq!(at(&d, (i.x0 + i.x1) / 2, 40), [255, 0, 0, 255]);
    assert_eq!(at(&d, i.x0 - 2, 35), [0, 0, 255, 255]);
    assert!(run("", 0.0, &st).1.is_empty() && run("   \n", 0.0, &st).1.is_empty());
    assert!(run("Hola", 5000.0, &st).1.is_empty());
}
