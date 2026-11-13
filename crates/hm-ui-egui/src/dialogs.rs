//! La envoltura común de los modales de consulta y el recuento de la barra.

use eframe::egui;

use crate::icons::{self, icon_button};
use crate::settings::ToolbarStyle;

/// El texto del botón de avisos y si hay errores (cambia el icono: el estado
/// no se dice solo con color). Los informativos no cuentan.
pub(crate) fn warnings_badge(warnings: usize, errors: usize) -> (String, bool) {
    let total = warnings + errors;
    let text = if total == 0 {
        "Avisos".to_string()
    } else {
        format!("Avisos {total}")
    };
    (text, errors > 0)
}

/// Margen que el modal deja a cada lado de la ventana.
const SIDE_MARGIN: f32 = 40.0;

/// El ancho del modal: el pedido, o el de la ventana menos el margen si no
/// cabe. La ventana mínima es 900×600, así que nunca baja de ~820.
pub(crate) fn modal_width(requested: f32, window: f32) -> f32 {
    requested.min((window - 2.0 * SIDE_MARGIN).max(0.0))
}

/// Un modal con título, cierre con Esc o con el botón, y el cuerpo con
/// desplazamiento propio. Devuelve «cerrar».
pub(crate) fn modal(
    ctx: &egui::Context,
    id: &'static str,
    title: &str,
    width: f32,
    body: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut close = false;
    let response = egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_width(modal_width(width, ctx.content_rect().width()));
        ui.set_max_height(ctx.content_rect().height() * 0.7);
        ui.horizontal(|ui| {
            ui.heading(title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = icon_button(ui, icons::CLOSE, "Cerrar", ToolbarStyle::IconsOnly);
                if ui.add(button).on_hover_text("Cerrar (Esc)").clicked() {
                    close = true;
                }
            });
        });
        ui.separator();
        body(ui);
    });
    close || response.should_close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_modal_never_outgrows_the_window() {
        assert_eq!(modal_width(900.0, 1400.0), 900.0);
        assert_eq!(modal_width(900.0, 900.0), 820.0);
        assert_eq!(modal_width(760.0, 900.0), 760.0);
        assert_eq!(modal_width(900.0, 50.0), 0.0);
    }

    #[test]
    fn the_badge_counts_warnings_and_errors() {
        assert_eq!(warnings_badge(0, 0), ("Avisos".to_string(), false));
        assert_eq!(warnings_badge(3, 0), ("Avisos 3".to_string(), false));
        assert_eq!(warnings_badge(3, 2), ("Avisos 5".to_string(), true));
    }
}
