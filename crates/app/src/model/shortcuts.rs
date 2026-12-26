//! Atajos de teclado: de tecla a acción.
use super::editor::Tool;
use eframe::egui::{Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Undo,
    Redo,
    Tool(Tool),
    Smaller,
    Bigger,
    Fit,
    ZoomIn,
    ZoomOut,
    MirrorView,
    ToggleUi,
    ToggleMini,
    SelectAll,
    Deselect,
    Save,
    Delete,
    Accept,
    Cancel,
}

/// Copiar, cortar y pegar no pasan por aquí: egui los entrega como eventos propios.
pub fn action_for(key: Key, m: Modifiers) -> Option<Action> {
    use Action::*;
    if m.command {
        return match key {
            Key::Z if m.shift => Some(Redo),
            Key::Z => Some(Undo),
            Key::Y => Some(Redo),
            Key::S => Some(Save),
            Key::A => Some(SelectAll),
            Key::D => Some(Deselect),
            Key::Num0 => Some(Fit),
            Key::Plus | Key::Equals => Some(ZoomIn),
            Key::Minus => Some(ZoomOut),
            _ => None,
        };
    }
    if m.alt {
        return None;
    }
    match key {
        Key::B => Some(Tool(self::Tool::Brush)),
        Key::E => Some(Tool(self::Tool::Eraser)),
        Key::I => Some(Tool(self::Tool::Picker)),
        Key::G => Some(Tool(self::Tool::Bucket)),
        Key::L => Some(Tool(self::Tool::Lasso)),
        Key::V => Some(Tool(self::Tool::Transform)),
        Key::H => Some(MirrorView),
        Key::Tab => Some(ToggleUi),
        Key::N => Some(ToggleMini),
        // En teclados en español la misma tecla da «{» y «}».
        Key::OpenBracket | Key::OpenCurlyBracket => Some(Smaller),
        Key::CloseBracket | Key::CloseCurlyBracket => Some(Bigger),
        Key::Delete | Key::Backspace => Some(Delete),
        Key::Enter => Some(Accept),
        Key::Escape => Some(Cancel),
        _ => None,
    }
}

/// Lista que se muestra en la app.
pub const HELP: &[(&str, &[(&str, &str)])] = &[
    ("Dibujar", &[
        ("B", "Pincel"),
        ("E", "Goma"),
        ("I  o mantener Alt", "Tomar un color del dibujo"),
        ("G", "Bote de pintura"),
        ("[  y  ]", "Más delgado o más grueso"),
        ("Ctrl + Z", "Deshacer"),
        ("Ctrl + Y", "Rehacer"),
        ("Pluma: botón de arriba", "Borrar mientras lo aprietas"),
        ("Pluma: botón de abajo", "Tomar un color del dibujo"),
    ]),
    ("Moverse", &[
        ("Espacio + arrastrar", "Mover el lienzo"),
        ("Rueda", "Acercar o alejar"),
        ("Shift + rueda", "Girar"),
        ("R + arrastrar", "Girar"),
        ("Ctrl + 0", "Ver el dibujo completo"),
        ("H", "Ver en espejo"),
        ("N", "Mostrar o quitar la vista previa"),
        ("Tab", "Ocultar o mostrar los botones"),
    ]),
    ("Seleccionar", &[
        ("L", "Lazo"),
        ("V", "Mover y transformar"),
        ("Ctrl + A", "Seleccionar todo"),
        ("Ctrl + D", "Quitar la selección"),
        ("Ctrl + C / X / V", "Copiar, cortar y pegar"),
        ("Supr", "Borrar lo seleccionado"),
        ("Ctrl + S", "Guardar ya"),
    ]),
];
