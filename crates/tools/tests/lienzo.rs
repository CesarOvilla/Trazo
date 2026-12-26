mod common;
use common::*;
use trazo_core::*;
use trazo_tools::*;

fn dos_capas() -> Document {
    let mut d = painted();
    d.add_layer();
    d.active_layer_mut().raster.set(300, 0, [0, 0, 255, 255]);
    d.selection = Some(rect_mask(301, 203, IRect::new(0, 0, 9, 9), false));
    d
}
fn same(a: &Document, b: &Document) -> bool {
    (a.width(), a.height()) == (b.width(), b.height())
        && a.layers.iter().zip(&b.layers).all(|(a, b)| a.raster.read_region(a.raster.bounds()) == b.raster.read_region(b.raster.bounds()))
}

#[test]
fn voltear_y_girar_todas_las_capas() {
    let base = dos_capas();
    let go = |ops: &[CanvasOp]| {
        let mut d = base.clone();
        ops.iter().for_each(|o| canvas_op(&mut d, *o));
        check(&d);
        assert!(d.selection.is_none());
        d
    };
    use CanvasOp::*;
    assert_eq!(at(&go(&[FlipH]), 0, 0), [0, 0, 255, 255]);
    assert_eq!(at(&go(&[FlipV]), 300, 202), [0, 0, 255, 255]);
    let g = go(&[RotateCw]);
    assert_eq!((g.width(), g.height()), (203, 301));
    assert_eq!(at(&g, 202, 300), [0, 0, 255, 255]);
    assert_eq!(at(&go(&[RotateCcw]), 0, 0), [0, 0, 255, 255]);
    for ops in [[FlipH, FlipH], [FlipV, FlipV], [RotateCw, RotateCcw]] {
        assert!(same(&go(&ops), &base));
    }
    assert!(same(&go(&[RotateCw, RotateCw]), &go(&[FlipH, FlipV])));
}

#[test]
fn recortar_y_redimensionar() {
    let base = dos_capas();
    let mut d = base.clone();
    canvas_op(&mut d, CanvasOp::Crop(IRect::new(-20, -10, 310, 100)));
    assert_eq!((d.width(), d.height()), (330, 110));
    assert_eq!((at(&d, 320, 10), at(&d, 19, 9)), ([0, 0, 255, 255], [0; 4]));
    check(&d);
    canvas_op(&mut d, CanvasOp::Crop(IRect::EMPTY));
    canvas_op(&mut d, CanvasOp::Resize { w: 0, h: 5 });
    assert_eq!(d.width(), 330);

    for (w, h) in [(150, 101), (600, 407), (37, 900), (1, 1)] {
        let mut d = Document::new(301, 203);
        fill_selection(&mut d, [200, 100, 50], 1.0);
        canvas_op(&mut d, CanvasOp::Resize { w, h });
        check(&d);
        assert!(all(&d).iter().all(|p| *p == [200, 100, 50, 255]), "color plano intacto en {w}x{h}");
    }
    // Líneas de 1 px al reducir: gris parejo, no líneas perdidas.
    let mut d = Document::new(400, 400);
    let v: Vec<Px> = (0..160000).map(|i| if i % 2 == 0 { [0, 0, 0, 255] } else { [255; 4] }).collect();
    d.active_layer_mut().raster = Raster::from_pixels(400, 400, &v);
    canvas_op(&mut d, CanvasOp::Resize { w: 130, h: 130 });
    for x in 5..125 {
        assert!((at(&d, x, 60)[0] as i32 - 128).abs() < 14, "{:?}", at(&d, x, 60));
    }
}

#[test]
fn voltear_capa() {
    let base = dos_capas();
    let mut d = base.clone();
    d.selection = None;
    d.active = 0;
    let z = flip_layer(&mut d, true);
    assert!(!z.is_empty());
    for (x, y) in [(0, 0), (128, 127), (300, 202), (77, 50)] {
        assert_eq!(at(&d, x, y), base.layers[0].raster.get(300 - x, y));
    }
    assert!(d.layers[1].raster.diff(&base.layers[1].raster).is_empty());
    flip_layer(&mut d, true);
    flip_layer(&mut d, false);
    assert_eq!(at(&d, 40, 0), base.layers[0].raster.get(40, 202));
    // Con selección gira sobre su centro y no toca lo demás.
    let mut d = doc();
    draw_shape(&mut d, Shape::Rect, (100.0, 50.0), (120.0, 60.0), &solid([1, 2, 3]));
    d.selection = Some(rect_mask(301, 203, IRect::new(100, 50, 160, 90), false));
    flip_layer(&mut d, true);
    assert_eq!(mask_from_layer(&d).bounds(), IRect::new(140, 50, 160, 60));
}
