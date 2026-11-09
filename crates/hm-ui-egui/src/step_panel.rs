//! Panel de pasos del proceso: icono de estado, título y valores a mano.

use eframe::egui;
use egui::{Color32, RichText};

use crate::App;
use crate::inputs::{error_of, text_box};
use crate::model::Field;
use crate::steps::{Health, Step, step_state, step_tooltip};

pub(super) fn step_panel(ui: &mut egui::Ui, app: &mut App) {
    egui::Panel::left("steps")
        .resizable(false)
        .exact_size(230.0)
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("Proceso de diseño").strong());
            ui.add_space(4.0);
            for step in Step::ALL {
                step_row(ui, app, step);
            }
            ui.add_space(8.0);
            ui.separator();
            design_point_line(ui, app);
        });
}

fn step_row(ui: &mut egui::Ui, app: &mut App, step: Step) {
    let state = step_state(
        step,
        &app.session.inputs,
        &app.errors,
        app.step_diagnostics(),
    );
    let color = health_color(ui, state.health);
    let copper = crate::theme::palette(ui.ctx()).copper;
    let mut title = egui::text::LayoutJob::default();
    let font = egui::TextStyle::Body.resolve(ui.style());
    title.append(
        health_icon(state.health),
        0.0,
        egui::TextFormat::simple(font.clone(), color),
    );
    title.append(
        &format!("  {}", step.title()),
        0.0,
        egui::TextFormat::simple(font.clone(), ui.visuals().text_color()),
    );
    if !state.manual.is_empty() {
        title.append(" ●", 0.0, egui::TextFormat::simple(font, copper));
    }
    let response = ui
        .with_layout(
            egui::Layout::top_down_justified(egui::Align::LEFT),
            |ui| ui.selectable_label(app.step == step, title),
        )
        .inner
        .on_hover_text(step_tooltip(step, &state));
    if response.clicked() {
        app.step = step;
    }
}

fn health_icon(health: Health) -> &'static str {
    match health {
        Health::Ok => "✓",
        Health::Warning => "!",
        Health::Error => "✗",
        Health::NoData => "–",
    }
}

fn health_color(ui: &egui::Ui, health: Health) -> Color32 {
    match health {
        Health::Ok => crate::theme::palette(ui.ctx()).ok,
        Health::Warning => ui.visuals().warn_fg_color,
        Health::Error => ui.visuals().error_fg_color,
        Health::NoData => ui.visuals().weak_text_color(),
    }
}

/// El título de la línea fija: lo escrito, o «—» si falta.
fn point_line_title(q: &str, h: &str, n: &str) -> String {
    let show = |text: &str| {
        let text = text.trim();
        if text.is_empty() { "—" } else { text }.to_string()
    };
    format!("Q {} · H {} · n {}", show(q), show(h), show(n))
}

/// Q, H y n siempre a mano, estés en el paso que estés. Recalcula por el
/// mismo camino que las cajas del primer paso.
fn design_point_line(ui: &mut egui::Ui, app: &mut App) {
    let inputs = &app.session.inputs;
    let title = point_line_title(&inputs.q, &inputs.h, &inputs.n);
    let errors = app.errors.clone();
    let mut changed = false;
    egui::CollapsingHeader::new(RichText::new(title).small())
        .id_salt("point_line")
        .default_open(false)
        .show(ui, |ui| {
            for (field, label, value) in [
                (Field::Q, "Q", &mut app.session.inputs.q),
                (Field::H, "H", &mut app.session.inputs.h),
                (Field::N, "n", &mut app.session.inputs.n),
            ] {
                // Otro id que el de las cajas del primer paso: las dos pueden
                // estar en pantalla a la vez.
                let id = format!("line_{label}");
                changed |= text_box(ui, label, value, "", error_of(&errors, field), &id);
            }
        });
    if changed {
        app.session.edited();
        app.recompute();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_line_title_shows_the_typed_values() {
        assert_eq!(
            point_line_title("1060 gpm", "83 m", "1750 rpm"),
            "Q 1060 gpm · H 83 m · n 1750 rpm"
        );
        assert_eq!(point_line_title("", " ", ""), "Q — · H — · n —");
    }
}
