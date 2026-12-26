#![allow(dead_code)]
use trazo_core::*;
use trazo_tools::*;

pub const BLACK: ShapeStyle = ShapeStyle { color: [0; 3], opacity: 1.0, stroke: Some(4.0) };
pub fn solid(color: [u8; 3]) -> ShapeStyle {
    ShapeStyle { color, opacity: 1.0, stroke: None }
}
/// Tamaño que no es múltiplo de 128.
pub fn doc() -> Document {
    Document::new(301, 203)
}
pub fn at(d: &Document, x: i32, y: i32) -> Px {
    d.active_layer().raster.get(x, y)
}
pub fn all(d: &Document) -> Vec<Px> {
    d.active_layer().raster.read_region(d.bounds())
}
/// Dibujo variado con bordes suaves y transparencias que toca los bordes del lienzo.
pub fn painted() -> Document {
    let mut d = doc();
    draw_gradient(&mut d, (0.0, 0.0), (301.0, 203.0), [250, 40, 10, 255], [10, 90, 240, 60], false);
    clear_ring(&mut d);
    draw_shape(&mut d, Shape::Star { points: 5 }, (120.0, 40.0), (290.0, 190.0), &solid([20, 200, 90]));
    d
}
fn clear_ring(d: &mut Document) {
    d.selection = Some(rect_mask(301, 203, IRect::new(10, 20, 150, 130), true));
    clear_selection(d);
    d.selection = None;
}
/// Ningún color supera su alfa y no hay nada pintado fuera del lienzo.
pub fn check(d: &Document) {
    for l in &d.layers {
        let r = &l.raster;
        for (tx, ty) in r.tiles_in(r.bounds()) {
            let Some(t) = r.tile(tx, ty) else { continue };
            for (i, p) in t.pixels().iter().enumerate() {
                assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3], "{p:?}");
                let (x, y) = (tx * TILE + i as i32 % TILE, ty * TILE + i as i32 / TILE);
                assert!(p[3] == 0 || r.bounds().contains(x, y));
            }
        }
    }
}
