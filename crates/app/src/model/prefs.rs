//! Preferencias que se recuerdan entre sesiones.
use super::{brushes::BrushStore, editor::Tool};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use trazo_tools::{FillOptions, Shape};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub dark: bool,
    pub color: [u8; 3],
    pub recent: Vec<[u8; 3]>,
    pub palette: Vec<[u8; 3]>,
    pub brushes: BrushStore,
    pub stabilizer: u8,
    pub fill: FillOptions,
    pub fill_opacity: f32,
    pub shape: Shape,
    pub shape_filled: bool,
    pub shape_width: f32,
    pub shape_opacity: f32,
    pub gradient_radial: bool,
    pub gradient_to_transparent: bool,
    pub gradient_opacity: f32,
    pub color_open: bool,
    pub layers_open: bool,
    /// Vista previa: abierta, en grande, y su lugar desde la esquina de arriba a la derecha.
    pub mini_open: bool,
    pub mini_big: bool,
    pub mini_at: (f32, f32),
    /// Pistas ya vistas de la primera vez.
    pub hints_done: bool,
    /// Última versión de Trazo que se abrió.
    pub version: String,
    pub tool: Tool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            dark: false,
            color: [34, 40, 49],
            recent: vec![],
            palette: vec![
                [34, 40, 49], [122, 74, 52], [217, 140, 99], [250, 214, 184], [214, 58, 73], [240, 122, 158],
                [246, 178, 60], [98, 160, 92], [44, 122, 134], [86, 156, 214], [112, 92, 176], [255, 255, 255],
            ],
            brushes: BrushStore::default(),
            stabilizer: 3,
            fill: FillOptions::default(),
            fill_opacity: 1.0,
            shape: Shape::Rect,
            shape_filled: false,
            shape_width: 8.0,
            shape_opacity: 1.0,
            gradient_radial: false,
            gradient_to_transparent: true,
            gradient_opacity: 1.0,
            color_open: true,
            layers_open: true,
            mini_open: true,
            mini_big: false,
            mini_at: (10.0, 80.0),
            hints_done: false,
            version: String::new(),
            tool: Tool::Brush,
        }
    }
}

pub const MAX_RECENT: usize = 12;
pub const MAX_PALETTE: usize = 48;

impl Prefs {
    /// El color recién usado pasa al frente de los recientes, sin repetirse.
    pub fn use_color(&mut self) {
        let c = self.color;
        self.recent.retain(|r| *r != c);
        self.recent.insert(0, c);
        self.recent.truncate(MAX_RECENT);
    }
    pub fn add_to_palette(&mut self) {
        if !self.palette.contains(&self.color) && self.palette.len() < MAX_PALETTE {
            self.palette.push(self.color);
        }
    }

    /// Un archivo dañado no impide abrir la app: se aparta y se empieza de cero.
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            let _ = std::fs::rename(path, path.with_extension("dañado.json"));
            Self::default()
        })
    }
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let fail = |e: std::io::Error| format!("No se pudieron guardar tus ajustes: {e}");
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(fail)?;
        }
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("tmp");
        // Sin sincronizar, un corte de luz podría dejar el archivo vacío.
        let mut f = std::fs::File::create(&tmp).map_err(fail)?;
        std::io::Write::write_all(&mut f, text.as_bytes()).and_then(|()| f.sync_all()).map_err(fail)?;
        drop(f);
        std::fs::rename(&tmp, path).map_err(fail)
    }
}

/// Carpeta de ajustes y registros. `TRAZO_DATOS` la cambia para pruebas.
pub fn data_dir() -> PathBuf {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = var("TRAZO_DATOS") {
        return d;
    }
    let base = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    base.unwrap_or_else(std::env::temp_dir).join("Trazo")
}
