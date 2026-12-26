use crate::paint::{Out, paint};
use crate::path::{self, Edge, P};
use crate::dist;
use ab_glyph::{Font, FontRef, OutlineCurve};
use trazo_core::{Blend, Document, IRect, blend_px, premul};

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub color: [u8; 3],
    /// Tamaño de letra en píxeles.
    pub size: f32,
    /// Contorno opcional: color y grosor.
    pub outline: Option<([u8; 3], f32)>,
    /// 0 izquierda, 1 centro, 2 derecha.
    pub align: u8,
}

fn flatten_curve(out: &mut Vec<Edge>, n: usize, f: impl Fn(f32) -> P) {
    let mut a = f(0.0);
    for i in 1..=n {
        let b = f(i as f32 / n as f32);
        out.push((a, b));
        a = b;
    }
}

/// Dibuja texto (con saltos de línea) en la capa activa; `font` son los bytes TTF/OTF.
/// `at` es el borde superior del primer renglón y, según la alineación, su extremo
/// izquierdo, su centro o su extremo derecho.
pub fn draw_text(doc: &mut Document, text: &str, at: (f32, f32), st: &TextStyle, font: &[u8]) -> Result<IRect, String> {
    let font = FontRef::try_from_slice(font).map_err(|_| "No se pudo leer la fuente.".to_string())?;
    let em = font.units_per_em().filter(|v| *v > 0.0).ok_or("La fuente no indica su tamaño.")?;
    if !(st.size > 0.0 && st.size.is_finite() && at.0.is_finite() && at.1.is_finite()) {
        return Ok(IRect::EMPTY);
    }
    let k = st.size / em;
    let line = (font.ascent_unscaled() - font.descent_unscaled() + font.line_gap_unscaled()) * k;
    let mut edges: Vec<Edge> = vec![];
    for (row, s) in text.lines().enumerate() {
        let mut pen = 0.0;
        let mut prev = None;
        let mut glyphs = vec![];
        for c in s.chars() {
            if c == '\t' {
                pen += 4.0 * font.h_advance_unscaled(font.glyph_id(' '));
                prev = None;
                continue;
            }
            if c.is_control() {
                continue;
            }
            let id = font.glyph_id(c);
            if let Some(p) = prev {
                pen += font.kern_unscaled(p, id);
            }
            glyphs.push((id, pen));
            pen += font.h_advance_unscaled(id);
            prev = Some(id);
        }
        let x0 = at.0 - pen * k * match st.align { 0 => 0.0, 1 => 0.5, _ => 1.0 };
        let y0 = at.1 + font.ascent_unscaled() * k + row as f32 * line;
        for (id, pen) in glyphs {
            let Some(o) = font.outline(id) else { continue };
            let p = |q: ab_glyph::Point| -> P { (x0 + (pen + q.x) * k, y0 - q.y * k) };
            let steps = |len: f32| ((len.sqrt() * 1.5).ceil() as usize).clamp(3, 64);
            let len = |a: P, b: P| (a.0 - b.0).hypot(a.1 - b.1);
            for c in &o.curves {
                match c {
                    OutlineCurve::Line(a, b) => edges.push((p(*a), p(*b))),
                    OutlineCurve::Quad(a, b, c) => {
                        let (a, b, c) = (p(*a), p(*b), p(*c));
                        let f = |a: f32, b: f32, c: f32, t: f32| (1.0 - t) * ((1.0 - t) * a + 2.0 * t * b) + t * t * c;
                        flatten_curve(&mut edges, steps(len(a, b) + len(b, c)), |t| (f(a.0, b.0, c.0, t), f(a.1, b.1, c.1, t)));
                    }
                    OutlineCurve::Cubic(a, b, c, d) => {
                        let (a, b, c, d) = (p(*a), p(*b), p(*c), p(*d));
                        let f = |a: f32, b: f32, c: f32, d: f32, t: f32| {
                            let u = 1.0 - t;
                            u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                        };
                        flatten_curve(&mut edges, steps(len(a, b) + len(b, c) + len(c, d)), |t| {
                            (f(a.0, b.0, c.0, d.0, t), f(a.1, b.1, c.1, d.1, t))
                        });
                    }
                }
            }
        }
    }
    let outline = st.outline.filter(|o| o.1 > 0.0 && o.1.is_finite()).map(|(c, w)| (c, w.min(500.0)));
    let pad = outline.map_or(0, |o| o.1.ceil() as i32 + 1);
    // El margen deja que el contorno de una letra cortada por el borde se vea dentro.
    let cover = path::fill(&edges, doc.bounds().expand(pad));
    if cover.r.is_empty() {
        return Ok(IRect::EMPTY);
    }
    let Some((oc, ow)) = outline else {
        return Ok(paint(doc, cover.r, |x, y, _| Out::Over(premul(st.color, cover.get(x, y)))));
    };
    let r = cover.r.expand(pad);
    let (w, h) = (r.width() as usize, r.height() as usize);
    let own: Vec<u8> = (0..w * h).map(|i| cover.get(r.x0 + (i % w) as i32, r.y0 + (i / w) as i32)).collect();
    let border = path::Cover { r, data: dist::grow(w, h, &own, ow) };
    Ok(paint(doc, r, |x, y, _| {
        Out::Over(blend_px(Blend::Normal, premul(oc, border.get(x, y)), premul(st.color, cover.get(x, y))))
    }))
}
