//! Medición de fluidez: al terminar cada trazo de pluma escribe en la salida estándar el
//! tiempo entre cuadros y la edad de la última lectura al empezar a atenderla.
use trazo_input::{PenEvent, PenPhase, now};

#[derive(Default)]
pub struct Meter {
    last: Option<f64>,
    drawing: bool,
    gaps: Vec<f64>,
    ages: Vec<f64>,
    samples: usize,
}

impl Meter {
    pub fn frame(&mut self, events: &[PenEvent]) {
        let t = now();
        if self.drawing && let Some(l) = self.last {
            self.gaps.push((t - l) * 1000.0);
        }
        self.last = Some(t);
        if let Some(e) = events.last() {
            self.ages.push((t - e.time) * 1000.0);
        }
        self.samples += events.iter().filter(|e| matches!(e.phase, PenPhase::Down | PenPhase::Move)).count();
        for e in events {
            match e.phase {
                PenPhase::Down => self.drawing = true,
                PenPhase::Up if self.drawing => {
                    let p = |v: &mut Vec<f64>, q: f64| {
                        v.sort_by(f64::total_cmp);
                        v.get(((v.len() as f64 - 1.0) * q) as usize).copied().unwrap_or(0.0)
                    };
                    println!(
                        "trazo: {} lecturas, {} cuadros, entre cuadros p50 {:.1} p95 {:.1} máx {:.1} ms, edad p50 {:.1} p95 {:.1} ms",
                        self.samples, self.gaps.len(), p(&mut self.gaps, 0.5), p(&mut self.gaps, 0.95),
                        p(&mut self.gaps, 1.0), p(&mut self.ages, 0.5), p(&mut self.ages, 0.95)
                    );
                    *self = Self { last: self.last, ..Default::default() };
                }
                _ => {}
            }
        }
    }
}
