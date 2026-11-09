//! Iconos de contorno (Phosphor) para la cinta y las barras.
// Se quita al estrenarlos en la cinta (tarea 4 de B1).
#![allow(dead_code)]

use eframe::egui;
use egui_phosphor::regular;

pub(crate) const NEW: &str = regular::FILE_PLUS;
pub(crate) const OPEN: &str = regular::FOLDER_OPEN;
pub(crate) const SAVE: &str = regular::FLOPPY_DISK;
pub(crate) const SAVE_AS: &str = regular::FLOPPY_DISK_BACK;
pub(crate) const EXPORT: &str = regular::EXPORT;
pub(crate) const UNDO: &str = regular::ARROW_COUNTER_CLOCKWISE;
pub(crate) const REDO: &str = regular::ARROW_CLOCKWISE;
pub(crate) const THEME_SYSTEM: &str = regular::CIRCLE_HALF;
pub(crate) const THEME_LIGHT: &str = regular::SUN;
pub(crate) const THEME_DARK: &str = regular::MOON;
pub(crate) const RESELECT: &str = regular::ARROWS_CLOCKWISE;
pub(crate) const OK: &str = regular::CHECK_CIRCLE;
pub(crate) const WARNING: &str = regular::WARNING;
pub(crate) const ERROR: &str = regular::X_CIRCLE;
pub(crate) const INFO: &str = regular::INFO;

/// Registra la fuente de iconos como respaldo del texto proporcional.
pub(crate) fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [&str; 15] = [
        NEW,
        OPEN,
        SAVE,
        SAVE_AS,
        EXPORT,
        UNDO,
        REDO,
        THEME_SYSTEM,
        THEME_LIGHT,
        THEME_DARK,
        RESELECT,
        OK,
        WARNING,
        ERROR,
        INFO,
    ];

    #[test]
    fn icons_are_non_empty_and_distinct() {
        for (index, icon) in ALL.iter().enumerate() {
            assert!(!icon.is_empty());
            assert!(!ALL[..index].contains(icon), "icono repetido: {icon:?}");
        }
    }

    #[test]
    fn installing_the_font_lets_a_frame_lay_out_an_icon() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        let mut width = 0.0;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = ui.painter().layout_no_wrap(
                SAVE.to_string(),
                egui::FontId::proportional(20.0),
                ui.visuals().text_color(),
            );
            width = galley.size().x;
        });
        output.textures_delta.clear();
        assert!(width > 0.0, "el icono no ocupa espacio");
    }
}
