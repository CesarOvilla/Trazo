//! Lo que no depende de Windows: fases del trazo, elección entre Ink y Wintab y
//! conversiones. Es público solo para las pruebas.
use crate::{Backend, PenEvent, PenPhase};

/// Lectura cruda de la pluma, todavía sin fase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lectura {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub contact: bool,
    pub barrel: bool,
    pub eraser: bool,
    pub time: f64,
}

/// Convierte lecturas en eventos con fase, siempre bien formados: cada `Down` tiene su
/// `Up`, el `Leave` nunca llega con la punta apoyada y el tiempo no retrocede.
#[derive(Default)]
struct Trazador {
    contact: bool,
    ultima: Option<Lectura>,
}

impl Trazador {
    fn emitir(phase: PenPhase, l: &Lectura, out: &mut Vec<PenEvent>) {
        out.push(PenEvent {
            phase,
            x: l.x,
            y: l.y,
            pressure: if matches!(phase, PenPhase::Down | PenPhase::Move) { l.pressure } else { 0.0 },
            tilt_x: l.tilt_x,
            tilt_y: l.tilt_y,
            barrel: l.barrel,
            eraser: l.eraser,
            time: l.time,
        });
    }

    fn lectura(&mut self, mut l: Lectura, out: &mut Vec<PenEvent>) {
        if let Some(u) = &self.ultima {
            l.time = l.time.max(u.time);
        }
        let fase = match (self.contact, l.contact) {
            (false, true) => PenPhase::Down,
            (true, true) => PenPhase::Move,
            (true, false) => PenPhase::Up,
            (false, false) => PenPhase::Hover,
        };
        self.contact = l.contact;
        self.ultima = Some(l);
        Self::emitir(fase, &l, out);
    }

    fn levantar(&mut self, out: &mut Vec<PenEvent>) {
        if let (true, Some(l)) = (self.contact, self.ultima) {
            Self::emitir(PenPhase::Up, &l, out);
        }
        self.contact = false;
    }

    fn salir(&mut self, out: &mut Vec<PenEvent>) {
        self.levantar(out);
        if let Some(l) = self.ultima.take() {
            Self::emitir(PenPhase::Leave, &l, out);
        }
    }
}

/// Cuánto debe durar un contacto sin presión para saber que no es la punta sino un botón.
/// Un roce muy suave puede empezar con alguna lectura en cero.
const CONTACTO_SIN_PRESION: f64 = 0.06;

/// Sin el driver de Huion, el botón de arriba de su pluma llega a Windows Ink como la punta
/// apoyada con presión 0, aunque la pluma esté en el aire. Aquí ese contacto no pinta, y
/// apoyar la punta con el botón apretado borra.
#[derive(Default)]
struct BotonDePunta {
    cero_desde: Option<f64>,
    trazando: bool,
    apretado: bool,
}

impl BotonDePunta {
    fn filtrar(&mut self, mut l: Lectura) -> Lectura {
        if !l.contact {
            *self = Self::default();
            return l;
        }
        if l.pressure > 0.0 {
            self.cero_desde = None;
            self.trazando = true;
        } else {
            let desde = *self.cero_desde.get_or_insert(l.time);
            if l.time - desde >= CONTACTO_SIN_PRESION {
                self.trazando = false;
                self.apretado = true;
            }
            l.contact = self.trazando;
        }
        l.eraser |= self.apretado;
        l
    }
}

/// Con la pluma apoyada según Wintab, cuánto se espera a que aparezca por Ink antes de dar
/// Wintab por bueno. Solo retrasa el primer trazo de la sesión.
pub const ESPERA_INICIAL: f64 = 0.05;
/// Lo mismo cuando Ink ya funcionó antes (la usuaria cambió la casilla del driver).
const ESPERA_TRAS_INK: f64 = 0.3;
/// Silencio de Ink necesario para que Wintab pueda tomar el relevo.
const SILENCIO_INK: f64 = 1.0;
/// Un clic de ratón tan cercano a un paquete Wintab lo produjo la pluma.
const CLIC_DE_PLUMA: f64 = 0.25;
/// Si tras ese clic no hay presión en este plazo, era el ratón de verdad.
const PLAZO_PRESION: f64 = 0.15;

/// Decide qué vía manda para que nunca lleguen eventos por las dos. Ink gana siempre.
pub struct Arbitro {
    out: Vec<PenEvent>,
    trazador: Trazador,
    boton: BotonDePunta,
    backend: Backend,
    ultimo_ink: f64,
    ultimo_wt: f64,
    ultimo_contacto_wt: f64,
    contacto_wt: bool,
    /// El trazo Wintab en curso empezó sobre el lienzo y no lo reclamó Ink.
    trazo_valido: bool,
    espera: Vec<Lectura>,
    espera_desde: Option<f64>,
    puntero_pluma: bool,
    clic: Option<f64>,
}

impl Default for Arbitro {
    fn default() -> Self {
        Self {
            out: vec![],
            trazador: Trazador::default(),
            boton: BotonDePunta::default(),
            backend: Backend::None,
            ultimo_ink: f64::NEG_INFINITY,
            ultimo_wt: f64::NEG_INFINITY,
            ultimo_contacto_wt: f64::NEG_INFINITY,
            contacto_wt: false,
            trazo_valido: false,
            espera: vec![],
            espera_desde: None,
            puntero_pluma: false,
            clic: None,
        }
    }
}

impl Arbitro {
    pub fn backend(&self) -> Backend {
        self.backend
    }

    pub fn drain(&mut self, now: f64) -> Vec<PenEvent> {
        self.confirmar_espera(now);
        std::mem::take(&mut self.out)
    }

    pub fn hay_eventos(&self) -> bool {
        !self.out.is_empty()
    }

    pub fn esperando(&self) -> bool {
        self.espera_desde.is_some()
    }

    /// Ink dio señales de vida, aunque no sea sobre el área cliente.
    pub fn ink_presente(&mut self, now: f64) {
        self.ultimo_ink = now;
        self.trazo_valido = false;
        self.espera.clear();
        self.espera_desde = None;
        self.puntero_pluma = true;
        self.clic = None;
    }

    pub fn ink(&mut self, l: Lectura, now: f64) {
        self.ink_presente(now);
        if self.backend != Backend::Ink {
            self.trazador.salir(&mut self.out);
            self.backend = Backend::Ink;
        }
        let l = self.boton.filtrar(l);
        self.trazador.lectura(l, &mut self.out);
    }

    pub fn ink_levantar(&mut self) {
        self.boton = BotonDePunta::default();
        if self.backend == Backend::Ink {
            self.trazador.levantar(&mut self.out);
        }
    }

    pub fn ink_salir(&mut self) {
        self.boton = BotonDePunta::default();
        if self.backend == Backend::Ink {
            self.trazador.salir(&mut self.out);
        }
    }

    /// `dentro`: el punto cae sobre el área cliente visible de nuestra ventana. Un contexto
    /// Wintab recibe la pluma de toda la pantalla mientras la ventana está activa.
    pub fn wintab(&mut self, l: Lectura, dentro: bool, now: f64) {
        self.ultimo_wt = now;
        let empieza = l.contact && !self.contacto_wt;
        self.contacto_wt = l.contact;
        if empieza {
            self.trazo_valido = dentro;
            let callado = now - self.ultimo_ink > SILENCIO_INK;
            if dentro && callado && self.backend != Backend::Wintab && self.espera_desde.is_none() {
                self.espera_desde = Some(now);
            }
        }
        if l.contact && self.trazo_valido {
            self.ultimo_contacto_wt = now;
            if self.backend == Backend::Wintab || self.esperando() {
                self.puntero_pluma = true;
            }
        }
        if self.esperando() {
            if self.trazo_valido || !l.contact {
                self.espera.push(l);
            }
            self.confirmar_espera(now);
        } else if self.backend == Backend::Wintab {
            self.wintab_directo(l, dentro);
        }
    }

    fn wintab_directo(&mut self, l: Lectura, dentro: bool) {
        // Un trazo que empezó dentro sigue siendo nuestro aunque salga de la ventana.
        let nuestro = if l.contact { self.trazo_valido } else { dentro || self.trazador.contact };
        if nuestro {
            self.trazador.lectura(l, &mut self.out);
        }
        if !l.contact && !dentro {
            self.trazador.salir(&mut self.out);
        }
    }

    pub fn confirmar_espera(&mut self, now: f64) {
        let Some(desde) = self.espera_desde else { return };
        let plazo = if self.backend == Backend::Ink { ESPERA_TRAS_INK } else { ESPERA_INICIAL };
        if now - desde < plazo {
            return;
        }
        self.espera_desde = None;
        self.trazador.salir(&mut self.out);
        self.backend = Backend::Wintab;
        for l in std::mem::take(&mut self.espera) {
            self.trazador.lectura(l, &mut self.out);
        }
    }

    pub fn wintab_salir(&mut self, now: f64) {
        self.contacto_wt = false;
        if self.esperando() {
            // El toque retenido se entregará completo; solo hay que cerrarlo.
            if let Some(mut l) = self.espera.last().copied().filter(|l| l.contact) {
                l.contact = false;
                l.time = l.time.max(now);
                self.espera.push(l);
            }
        } else if self.backend == Backend::Wintab {
            self.trazador.salir(&mut self.out);
        }
    }

    /// Se pulsó un botón del ratón. winit no deja que Windows convierta la pluma Ink en
    /// ratón, así que con Ink todo clic es del ratón real; con Wintab puede ser la pluma.
    pub fn boton_raton(&mut self, now: f64) {
        self.puntero_pluma =
            self.esperando() || (self.backend != Backend::Ink && now - self.ultimo_wt < CLIC_DE_PLUMA);
        self.clic = self.puntero_pluma.then_some(now);
    }

    pub fn puntero_es_pluma(&self, now: f64) -> bool {
        let sin_presion = self
            .clic
            .is_some_and(|t| now - t > PLAZO_PRESION && self.ultimo_contacto_wt < t - CLIC_DE_PLUMA);
        self.puntero_pluma && !sin_presion
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Himétrico de la pluma a píxeles físicos de pantalla. Si no concuerda con el píxel que da
/// Windows (área activa recortada, rectángulos inválidos), manda el píxel entero.
pub fn himetrico_a_pantalla(him: (i32, i32), pixel: (i32, i32), disp: Rect, pant: Rect) -> (f64, f64) {
    let entero = (pixel.0 as f64, pixel.1 as f64);
    if disp.w <= 0.0 || disp.h <= 0.0 || pant.w <= 0.0 || pant.h <= 0.0 {
        return entero;
    }
    let x = pant.x + him.0 as f64 * pant.w / disp.w;
    let y = pant.y + him.1 as f64 * pant.h / disp.h;
    if (x - entero.0).abs() <= 2.0 && (y - entero.1).abs() <= 2.0 { (x, y) } else { entero }
}

pub fn presion_ink(valor: u32) -> f32 {
    (valor as f32 / 1024.0).clamp(0.0, 1.0)
}

/// Presión Wintab con el rango que declara el dispositivo.
pub fn presion_wintab(valor: u32, min: i32, max: i32) -> f32 {
    if max <= min {
        return 0.0;
    }
    ((valor as f64 - min as f64) / (max as f64 - min as f64)).clamp(0.0, 1.0) as f32
}

/// Paquete Wintab (cuentas de tableta, origen abajo a la izquierda) a pantalla.
///
/// El rectángulo de pantalla que declaran los drivers no siempre es el que usan para mover
/// el cursor (escala, varios monitores). Como el cursor de sistema sigue a la pluma, se
/// compara con él y se elige el candidato que mejor concuerda.
pub struct Mapa {
    ext: (f64, f64),
    candidatos: Vec<Rect>,
    error: Vec<f64>,
    vistas: u32,
    elegido: Option<usize>,
}

impl Mapa {
    /// El primer candidato es el que declara el driver.
    pub fn new(ext: (i32, i32), candidatos: Vec<Rect>) -> Self {
        let error = vec![0.0; candidatos.len()];
        let elegido = (!candidatos.is_empty()).then_some(0);
        Self { ext: (ext.0 as f64, ext.1 as f64), candidatos, error, vistas: 0, elegido }
    }

    fn con(&self, r: &Rect, x: i32, y: i32) -> (f64, f64) {
        (
            r.x + x as f64 / self.ext.0 * r.w,
            r.y + (1.0 - (y as f64 + 1.0) / self.ext.1) * r.h,
        )
    }

    /// Compara la lectura más reciente con el cursor. Llamar solo con la pluma en el aire:
    /// cambiar de candidato a mitad de un trazo lo partiría.
    pub fn observar(&mut self, x: i32, y: i32, cursor: (i32, i32)) {
        self.vistas += 1;
        for i in 0..self.candidatos.len() {
            let p = self.con(&self.candidatos[i], x, y);
            let e = (p.0 - cursor.0 as f64).hypot(p.1 - cursor.1 as f64);
            self.error[i] = if self.vistas == 1 { e } else { self.error[i] * 0.8 + e * 0.2 };
        }
        if self.vistas < 6 {
            return;
        }
        let Some(mejor) = (0..self.error.len()).min_by(|&a, &b| self.error[a].total_cmp(&self.error[b]))
        else {
            return;
        };
        let actual = self.elegido.map_or(f64::INFINITY, |i| self.error[i]);
        if self.error[mejor] > 80.0 {
            self.elegido = None;
        } else if actual > 24.0 && self.error[mejor] < actual / 3.0 {
            self.elegido = Some(mejor);
        }
    }

    /// Si ningún candidato concuerda, la posición del cursor (sin decimales, pero en su sitio).
    pub fn pantalla(&self, x: i32, y: i32, cursor: (i32, i32)) -> (f64, f64) {
        match self.elegido {
            Some(i) => self.con(&self.candidatos[i], x, y),
            None => (cursor.0 as f64, cursor.1 as f64),
        }
    }
}

/// Lleva el reloj en milisegundos de los paquetes Wintab a la base de `now()`. El origen de
/// ese reloj no está especificado: se toma el menor retraso observado como cero.
#[derive(Default)]
pub struct RelojPaquetes {
    desfase: Option<f64>,
}

impl RelojPaquetes {
    pub fn convertir(&mut self, ms: u32, llegada: f64) -> f64 {
        let t = ms as f64 / 1000.0;
        let nuevo = llegada - t;
        let d = match self.desfase {
            Some(d) if nuevo >= d && nuevo - d < 0.25 => d,
            _ => nuevo,
        };
        self.desfase = Some(d);
        t + d
    }
}
