//! Estado de la app y sus acciones, sin interfaz: se puede probar sin abrir ventanas.
pub mod brushes;
pub mod editor;
pub mod prefs;
pub mod shortcuts;
pub mod studio;
pub mod transform;
pub mod view;

/// Lado máximo al crear o redimensionar un lienzo.
pub const MAX_SIDE: i32 = 4096;
