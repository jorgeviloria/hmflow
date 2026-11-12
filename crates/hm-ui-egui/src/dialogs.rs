//! Modales provisionales de avisos y de fórmulas: el cuerpo de los paneles de
//! hoy dentro de un `egui::Modal`, hasta que E8 los rehaga con pestañas.

use eframe::egui;

use crate::App;
use crate::icons::{self, icon_button};
use crate::settings::ToolbarStyle;

const WIDTH: f32 = 640.0;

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

/// Un modal con título, cierre con Esc o con el botón, y el cuerpo con
/// desplazamiento propio. Devuelve «cerrar».
fn modal(
    ctx: &egui::Context,
    id: &'static str,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut close = false;
    let response = egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_width(WIDTH);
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

pub(crate) fn warnings_modal(ctx: &egui::Context, app: &App) -> bool {
    modal(ctx, "warnings_modal", "Avisos", |ui| {
        crate::diagnostics::diagnostics_body(ui, app);
    })
}

pub(crate) fn formulas_modal(ctx: &egui::Context, app: &App) -> bool {
    modal(
        ctx,
        "formulas_modal",
        "Fórmulas y fuentes (provisional)",
        |ui| crate::inspector::inspector_body(ui, app),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_badge_counts_warnings_and_errors() {
        assert_eq!(warnings_badge(0, 0), ("Avisos".to_string(), false));
        assert_eq!(warnings_badge(3, 0), ("Avisos 3".to_string(), false));
        assert_eq!(warnings_badge(3, 2), ("Avisos 5".to_string(), true));
    }
}
