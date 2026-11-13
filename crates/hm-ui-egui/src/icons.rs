//! Iconos Phosphor de la barra superior y su botón.

use eframe::egui;
use egui_phosphor::regular;

use crate::settings::ToolbarStyle;

pub(crate) const NEW: &str = regular::FILE_PLUS;
pub(crate) const OPEN: &str = regular::FOLDER_OPEN;
pub(crate) const SAVE: &str = regular::FLOPPY_DISK;
pub(crate) const EXPORT: &str = regular::EXPORT;
pub(crate) const SETTINGS: &str = regular::GEAR;
pub(crate) const CLOSE: &str = regular::X;
pub(crate) const WARNINGS: &str = regular::WARNING;
pub(crate) const ERRORS: &str = regular::WARNING_OCTAGON;
pub(crate) const FORMULAS: &str = regular::BOOK_OPEN_TEXT;
pub(crate) const STEP_DONE: &str = regular::CHECK_CIRCLE;
pub(crate) const STEP_REVIEW: &str = regular::ARROWS_CLOCKWISE;
pub(crate) const STEP_PENDING: &str = regular::CIRCLE_DASHED;
pub(crate) const UNDO: &str = regular::ARROW_U_UP_LEFT;
pub(crate) const REDO: &str = regular::ARROW_U_UP_RIGHT;
pub(crate) const FIT: &str = regular::CORNERS_OUT;
pub(crate) const STREAMLINES: &str = regular::WAVES;
pub(crate) const EDIT_COTAS: &str = regular::SLIDERS_HORIZONTAL;
pub(crate) const RESET_ALL: &str = regular::ERASER;

/// Por debajo de este ancho de barra, los botones pasan solos a solo icono.
pub(crate) const BAR_TEXT_MIN_WIDTH: f32 = 1100.0;

pub(crate) fn effective_style(wanted: ToolbarStyle, bar_width: f32) -> ToolbarStyle {
    if bar_width < BAR_TEXT_MIN_WIDTH {
        ToolbarStyle::IconsOnly
    } else {
        wanted
    }
}

/// Botón de la barra: el icono a 1,4× el cuerpo del estilo de `ui`, y el texto
/// solo con `IconsAndText`.
pub(crate) fn icon_button<'a>(
    ui: &egui::Ui,
    icon: &'static str,
    text: &'a str,
    style: ToolbarStyle,
) -> egui::Button<'a> {
    let body = egui::TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().text_color();
    let icon_font = egui::FontId::new(body.size * 1.4, egui::FontFamily::Proportional);
    let mut job = egui::text::LayoutJob::default();
    job.append(icon, 0.0, egui::TextFormat::simple(icon_font, color));
    if style == ToolbarStyle::IconsAndText {
        job.append(
            text,
            6.0,
            egui::TextFormat {
                valign: egui::Align::Center,
                ..egui::TextFormat::simple(body, color)
            },
        );
    }
    egui::Button::new(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_non_empty_and_distinct() {
        let all = [
            NEW,
            OPEN,
            SAVE,
            EXPORT,
            SETTINGS,
            CLOSE,
            WARNINGS,
            ERRORS,
            FORMULAS,
            STEP_DONE,
            STEP_REVIEW,
            STEP_PENDING,
            UNDO,
            REDO,
            FIT,
            STREAMLINES,
            EDIT_COTAS,
            RESET_ALL,
        ];
        for (index, icon) in all.iter().enumerate() {
            assert!(!icon.is_empty());
            assert!(!all[..index].contains(icon), "icono repetido: {icon:?}");
        }
    }

    #[test]
    fn narrow_bar_drops_the_texts() {
        use ToolbarStyle::*;
        assert_eq!(effective_style(IconsAndText, 900.0), IconsOnly);
        assert_eq!(effective_style(IconsAndText, 1360.0), IconsAndText);
        assert_eq!(effective_style(IconsOnly, 1360.0), IconsOnly);
    }
}
