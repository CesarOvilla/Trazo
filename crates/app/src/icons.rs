//! Íconos propios: trazos sobre una cuadrícula de 24, dibujados con el painter.
//! Lenguaje: `M x y`, `L x y…`, `C` (cúbica), `Z` (cierra) y `O x y r` (círculo).
use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, epaint::PathStroke, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Brush, Eraser, Tools, Sliders, Hide, Show, Undo, Redo, Layers, Gallery, Select, Steady, Ruler, View,
    Transform, Wand, Lasso, Filter, Smudge, Blur, Bucket, Shapes, Gradient, Text, Picker, Canvas,
    Plus, Minus, Close, Check, More, Trash, Copy, Merge, Lock, Clip, Alpha, Grip, Rename, Import, Export,
    Sun, Moon, FlipH, FlipV, RotateL, RotateR, Fit, Keyboard, Restore, Left, Right, Down, Save, Star, Line, Rect,
    Ellipse, Polygon, Radial, Circle, Mirror, Kaleido, None, Film,
}

impl Icon {
    fn path(self) -> &'static str {
        use Icon::*;
        match self {
            Brush => "M 20.5 3.5 L 11.5 12.5 M 20.5 3.5 C 21.5 5.5 17.5 11 14 15 L 11.5 12.5 M 14 15 L 9 10 M 9.6 13.2 C 6 12.5 5 15.5 5 17.5 C 5 19 4 20 3 20.4 C 7 21.5 12 20.5 11.8 15.5",
            Eraser => "M 14.5 4 L 20.5 10 L 11 19.5 L 7.5 19.5 L 3.5 15.5 Z M 9 9.5 L 15 15.5 M 11 19.5 L 20.5 19.5",
            Tools => "M 4 4 L 10 4 L 10 10 L 4 10 Z M 14 14 L 20 14 L 20 20 L 14 20 Z O 17 7 3.2 M 7 13.6 L 10.6 20 L 3.4 20 Z",
            Sliders => "M 3.5 7 L 12.5 7 M 18.5 7 L 20.5 7 O 15.5 7 2.6 M 3.5 17 L 5.5 17 M 11.5 17 L 20.5 17 O 8.5 17 2.6",
            Hide => "M 4 9 L 4 4 L 9 4 M 15 4 L 20 4 L 20 9 M 20 15 L 20 20 L 15 20 M 9 20 L 4 20 L 4 15",
            Show => "M 9 4 L 9 9 L 4 9 M 20 9 L 15 9 L 15 4 M 15 20 L 15 15 L 20 15 M 4 15 L 9 15 L 9 20",
            Undo => "M 8.5 4.5 L 4 9 L 8.5 13.5 M 4 9 L 14.5 9 C 18 9 20.3 11.4 20.3 14.4 C 20.3 17.4 18 19.6 14.5 19.6 L 9 19.6",
            Redo => "M 15.5 4.5 L 20 9 L 15.5 13.5 M 20 9 L 9.5 9 C 6 9 3.7 11.4 3.7 14.4 C 3.7 17.4 6 19.6 9.5 19.6 L 15 19.6",
            Layers => "M 12 3.5 L 21 8.5 L 12 13.5 L 3 8.5 Z M 3 12.5 L 12 17.5 L 21 12.5 M 3 16.3 L 12 21.3 L 21 16.3",
            Gallery => "M 3.5 5 L 20.5 5 L 20.5 19 L 3.5 19 Z M 3.5 16 L 9 10.5 L 14 15.5 L 16.5 13 L 20.5 17 O 15.5 9 1.5",
            Select => "M 4 7 L 4 4 L 7 4 M 10.5 4 L 13.5 4 M 17 4 L 20 4 L 20 7 M 20 10.5 L 20 13.5 M 20 17 L 20 20 L 17 20 M 13.5 20 L 10.5 20 M 7 20 L 4 20 L 4 17 M 4 13.5 L 4 10.5",
            Steady => "M 3 9 L 5.5 5 L 8 10 L 10.5 5 L 13 10 L 15.5 5 L 18 10 L 20.5 6 M 3 18 C 8 14.5 15 14.5 21 18",
            Ruler => "M 3 15.5 L 15.5 3 L 21 8.5 L 8.5 21 Z M 7 11.5 L 9.3 13.8 M 10 8.5 L 11.8 10.3 M 13 5.5 L 15.3 7.8",
            View => "O 10.5 10.5 6.8 M 15.6 15.6 L 21 21 M 7.8 10.5 L 13.2 10.5 M 10.5 7.8 L 10.5 13.2",
            Transform => "M 12 3 L 12 21 M 3 12 L 21 12 M 9.5 5.5 L 12 3 L 14.5 5.5 M 9.5 18.5 L 12 21 L 14.5 18.5 M 5.5 9.5 L 3 12 L 5.5 14.5 M 18.5 9.5 L 21 12 L 18.5 14.5",
            Wand => "M 4 20 L 13.5 10.5 M 17.5 2.5 L 17.5 6 M 17.5 10 L 17.5 13.5 M 12 8 L 15.5 8 M 19.5 8 L 23 8 M 9 3 L 9 5.6 M 7.7 4.3 L 10.3 4.3",
            Lasso => "M 8 16 C 4 15 2.5 12.5 2.8 10 C 3.3 6 7.5 3.8 12.5 3.8 C 17.5 3.8 21.3 6.5 21.2 10 C 21 14 16.5 16.5 11.5 16.3 O 9.5 16.5 1.8 M 8.3 18 C 7.5 19.5 6.5 20.5 4.5 21",
            Filter => "O 9 9 5.5 O 15 9 5.5 O 12 14.8 5.5",
            Smudge => "M 4 19 C 5 12 9 16 10.5 11 C 11.5 7.5 14.5 8.5 15 5.5 M 9 20 C 10 15.5 13 18 14.5 14 C 15.5 11 18.5 12 19 8.5 M 14.5 20 C 15.5 18 18 18.5 20 15",
            Blur => "M 12 3 C 15.5 8 18 11 18 14.5 C 18 18 15.4 20.5 12 20.5 C 8.6 20.5 6 18 6 14.5 C 6 11 8.5 8 12 3 Z M 9 14.8 C 9.2 16.5 10.3 17.4 12 17.6",
            Bucket => "M 10.5 4 L 19 12.5 L 11.5 20 C 10.7 20.7 9.7 20.7 9 20 L 3.8 14.8 C 3 14 3 13 3.8 12.2 Z M 3.5 13.5 L 18 13.5 M 8 2 L 12.5 6.2 M 21 15.5 C 22.3 17.6 22.6 18.4 22.5 19 C 22.3 20.6 19.7 20.6 19.5 19 C 19.4 18.4 19.7 17.6 21 15.5 Z",
            Shapes => "M 3.5 11 L 12.5 11 L 12.5 20 L 3.5 20 Z O 15.5 8.5 5.2",
            Gradient => "M 3.5 5 L 20.5 5 L 20.5 19 L 3.5 19 Z M 7 5 L 7 19 M 10 5 L 10 19 M 13.8 5 L 13.8 8 M 13.8 10.5 L 13.8 13.5 M 13.8 16 L 13.8 19 M 17.3 8 L 17.3 9 M 17.3 15 L 17.3 16",
            Text => "M 5 7.5 L 5 4.5 L 19 4.5 L 19 7.5 M 12 4.5 L 12 19.5 M 9 19.5 L 15 19.5",
            Picker => "M 13.5 6.5 L 17.5 10.5 M 12 8 L 16 12 L 8 20 L 4 20 L 4 16 Z M 14.8 7.8 L 17 5.2 C 18 4 19.3 4 20 4.6 C 20.6 5.2 20.6 6.4 19.4 7.4 L 16.8 9.6",
            Canvas => "M 6.5 2.5 L 6.5 17.5 L 21.5 17.5 M 2.5 6.5 L 17.5 6.5 L 17.5 21.5",
            Plus => "M 12 4.5 L 12 19.5 M 4.5 12 L 19.5 12",
            Minus => "M 4.5 12 L 19.5 12",
            Close => "M 5.5 5.5 L 18.5 18.5 M 18.5 5.5 L 5.5 18.5",
            Check => "M 4.5 12.5 L 10 18 L 20 6.5",
            More => "O 5 12 1 O 12 12 1 O 19 12 1",
            Trash => "M 4 6.5 L 20 6.5 M 9 6.5 L 9.5 3.5 L 14.5 3.5 L 15 6.5 M 6 6.5 L 7 20.5 L 17 20.5 L 18 6.5 M 10 10.5 L 10.3 16.5 M 14 10.5 L 13.7 16.5",
            Copy => "M 8.5 8.5 L 20 8.5 L 20 20 L 8.5 20 Z M 5 15.5 L 4 15.5 L 4 4 L 15.5 4 L 15.5 5",
            Merge => "M 4 4.5 L 20 4.5 M 12 7.5 L 12 15 M 8.5 11.8 L 12 15.3 L 15.5 11.8 M 4 19.5 L 20 19.5",
            Lock => "M 5.5 10.5 L 18.5 10.5 L 18.5 20.5 L 5.5 20.5 Z M 8 10.5 L 8 7.5 C 8 5 9.6 3.4 12 3.4 C 14.4 3.4 16 5 16 7.5 L 16 10.5 M 12 14 L 12 17",
            Clip => "M 8 4 L 20 4 L 20 12 L 8 12 Z M 4 5 L 4 17 L 11 17 M 8.3 13.8 L 11.5 17 L 8.3 20.2",
            Alpha => "M 4 4 L 20 4 L 20 20 L 4 20 Z M 4 12 L 20 12 M 12 4 L 12 20 M 6 9.5 L 9.5 6 M 14.5 18 L 18 14.5",
            Grip => "M 5 8 L 19 8 M 5 12 L 19 12 M 5 16 L 19 16",
            Rename => "M 4 20 L 4.8 15.8 L 16 4.6 L 19.4 8 L 8.2 19.2 Z M 13.5 7.1 L 16.9 10.5",
            Import => "M 12 3.5 L 12 14.5 M 7.5 10.2 L 12 14.7 L 16.5 10.2 M 4 15 L 4 20 L 20 20 L 20 15",
            Export => "M 12 15 L 12 3.8 M 7.5 8.2 L 12 3.7 L 16.5 8.2 M 4 15 L 4 20 L 20 20 L 20 15",
            Sun => "O 12 12 4 M 12 2.5 L 12 4.8 M 12 19.2 L 12 21.5 M 2.5 12 L 4.8 12 M 19.2 12 L 21.5 12 M 5.3 5.3 L 6.9 6.9 M 17.1 17.1 L 18.7 18.7 M 5.3 18.7 L 6.9 17.1 M 17.1 6.9 L 18.7 5.3",
            Moon => "M 19.5 14.5 C 13 17 7 11 9.5 4.5 C 5.5 6 3.5 9.5 4 13 C 4.6 17 7.8 20 12 20 C 15.5 20 18.4 17.8 19.5 14.5 Z",
            FlipH => "M 12 3 L 12 21 M 9 6.5 L 3 17.5 L 9 17.5 Z M 15 6.5 L 21 17.5 L 15 17.5 Z",
            FlipV => "M 3 12 L 21 12 M 6.5 9 L 17.5 3 L 17.5 9 Z M 6.5 15 L 17.5 21 L 17.5 15 Z",
            RotateL => "M 5 4 L 5 9 L 10 9 M 5.3 8.8 C 7 5.8 9.6 4.5 12.5 4.5 C 16.8 4.5 20 7.8 20 12 C 20 16.2 16.8 19.5 12.5 19.5 C 9.3 19.5 6.5 17.7 5.2 14.8",
            RotateR => "M 19 4 L 19 9 L 14 9 M 18.7 8.8 C 17 5.8 14.4 4.5 11.5 4.5 C 7.2 4.5 4 7.8 4 12 C 4 16.2 7.2 19.5 11.5 19.5 C 14.7 19.5 17.5 17.7 18.8 14.8",
            Fit => "M 4 8 L 4 4 L 8 4 M 16 4 L 20 4 L 20 8 M 20 16 L 20 20 L 16 20 M 8 20 L 4 20 L 4 16 M 8.5 8.5 L 15.5 8.5 L 15.5 15.5 L 8.5 15.5 Z",
            Keyboard => "M 2.5 6 L 21.5 6 L 21.5 18 L 2.5 18 Z M 6 10 L 6.6 10 M 9.7 10 L 10.3 10 M 13.7 10 L 14.3 10 M 17.4 10 L 18 10 M 7.5 14.2 L 16.5 14.2",
            Restore => "M 4 12 C 4 7.5 7.5 4 12 4 C 16.5 4 20 7.5 20 12 C 20 16.5 16.5 20 12 20 C 9 20 6.6 18.6 5.2 16.4 M 2 9.5 L 4 12.2 L 6.8 10.3 M 12 8 L 12 12.3 L 15 14",
            Left => "M 15 5 L 8 12 L 15 19",
            Right => "M 9 5 L 16 12 L 9 19",
            Down => "M 5 9 L 12 16 L 19 9",
            Save => "M 4 4 L 16.5 4 L 20 7.5 L 20 20 L 4 20 Z M 8 4 L 8 9 L 15 9 L 15 4 M 7.5 20 L 7.5 13.5 L 16.5 13.5 L 16.5 20",
            Star => "M 12 3 L 14.7 9 L 21.2 9.6 L 16.3 13.9 L 17.8 20.4 L 12 17 L 6.2 20.4 L 7.7 13.9 L 2.8 9.6 L 9.3 9 Z",
            Line => "M 4 20 L 20 4",
            Rect => "M 3.5 6 L 20.5 6 L 20.5 18 L 3.5 18 Z",
            Ellipse => "M 12 5.5 C 17 5.5 21 8.4 21 12 C 21 15.6 17 18.5 12 18.5 C 7 18.5 3 15.6 3 12 C 3 8.4 7 5.5 12 5.5 Z",
            Polygon => "M 12 3.2 L 20.8 9.6 L 17.4 20 L 6.6 20 L 3.2 9.6 Z",
            Radial => "M 12 12 L 12 2.5 M 12 12 L 21 8 M 12 12 L 20 19.5 M 12 12 L 4 19.5 M 12 12 L 3 8",
            Circle => "O 12 12 8.5 O 12 12 3.8",
            Mirror => "M 12 2.5 L 12 5 M 12 8 L 12 10.7 M 12 13.5 L 12 16 M 12 19 L 12 21.5 M 8.5 7 C 3 8 3 16 8.5 17 M 15.5 7 C 21 8 21 16 15.5 17",
            Kaleido => "M 12 12 C 7.5 9.5 8.5 4 12 3 C 15.5 4 16.5 9.5 12 12 M 12 12 C 16.4 9.4 20.6 13 19.8 16.5 C 17.2 19 11.9 17.2 12 12 M 12 12 C 12 17.2 6.8 19 4.2 16.5 C 3.4 13 7.6 9.4 12 12",
            None => "O 12 12 8.5 M 6 18 L 18 6",
            Film => "M 3.5 5 L 20.5 5 L 20.5 19 L 3.5 19 Z M 7.5 5 L 7.5 19 M 16.5 5 L 16.5 19 M 3.5 9.7 L 7.5 9.7 M 3.5 14.3 L 7.5 14.3 M 16.5 9.7 L 20.5 9.7 M 16.5 14.3 L 20.5 14.3",
        }
    }
}

/// Convierte el dibujo en polilíneas: puntos y si está cerrada.
fn parse(d: &str) -> Vec<(Vec<Pos2>, bool)> {
    let mut out: Vec<(Vec<Pos2>, bool)> = vec![];
    let mut cmd = ' ';
    let mut nums: Vec<f32> = vec![];
    for tok in d.split_ascii_whitespace() {
        match tok.parse::<f32>() {
            Ok(v) => nums.push(v),
            Err(_) => {
                cmd = tok.chars().next().unwrap_or(' ');
                nums.clear();
                if cmd == 'Z'
                    && let Some(l) = out.last_mut()
                {
                    l.1 = true;
                }
                continue;
            }
        }
        match (cmd, nums.len()) {
            ('M', 2) => out.push((vec![pos2(nums[0], nums[1])], false)),
            ('L', 2) => {
                if let Some(l) = out.last_mut() {
                    l.0.push(pos2(nums[0], nums[1]));
                }
            }
            ('C', 6) => {
                if let Some(l) = out.last_mut() {
                    let a = *l.0.last().unwrap_or(&Pos2::ZERO);
                    let p = [a, pos2(nums[0], nums[1]), pos2(nums[2], nums[3]), pos2(nums[4], nums[5])];
                    for i in 1..=10 {
                        let t = i as f32 / 10.0;
                        let u = 1.0 - t;
                        let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                        let q = (0..4).fold(vec2(0.0, 0.0), |s, k| s + p[k].to_vec2() * w[k]);
                        l.0.push(q.to_pos2());
                    }
                }
            }
            ('O', 3) => {
                let pts = (0..28).map(|i| {
                    let t = i as f32 / 28.0 * std::f32::consts::TAU;
                    pos2(nums[0] + nums[2] * t.cos(), nums[1] + nums[2] * t.sin())
                });
                out.push((pts.collect(), true));
            }
            _ => continue,
        }
        nums.clear();
    }
    out
}

pub fn paint(p: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let k = size / 24.0;
    let width = (1.7 * k).max(1.3);
    let rect = Rect::from_center_size(center, vec2(size, size));
    for (pts, closed) in parse(icon.path()) {
        let pts: Vec<Pos2> = pts.iter().map(|q| rect.min + q.to_vec2() * k).collect();
        if closed {
            p.add(Shape::closed_line(pts, PathStroke::new(width, color)));
        } else {
            // Puntas redondas, que egui no hace por su cuenta.
            for e in [pts.first(), pts.last()].into_iter().flatten() {
                p.circle_filled(*e, width / 2.0, color);
            }
            p.add(Shape::line(pts, Stroke::new(width, color)));
        }
    }
}
