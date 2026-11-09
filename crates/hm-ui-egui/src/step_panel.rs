//! Panel de pasos del proceso: icono de estado, título y valores a mano.

use eframe::egui;
use egui::{Color32, RichText};

use crate::App;
use crate::inputs::{error_of, text_box};
use crate::model::Field;
use crate::steps::{Health, Step, step_state, step_summary, step_tooltip};

pub(super) fn step_panel(ui: &mut egui::Ui, app: &mut App) {
    egui::Panel::left("steps")
        .resizable(false)
        .exact_size(230.0)
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("Proceso de diseño").strong());
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            for (index, step) in Step::ALL.into_iter().enumerate() {
                step_row(ui, app, step, index, index + 1 == Step::ALL.len());
            }
            ui.add_space(10.0);
            ui.separator();
            design_point_line(ui, app);
        });
}

const ROW_HEIGHT: f32 = 46.0;
const MARK_X: f32 = 20.0;
const MARK_RADIUS: f32 = 10.0;

/// Una fila del proceso: círculo de estado unido a los vecinos por una
/// línea, título con su número y, debajo, lo esencial del paso.
fn step_row(ui: &mut egui::Ui, app: &mut App, step: Step, index: usize, last: bool) {
    let state = step_state(
        step,
        &app.session.inputs,
        &app.errors,
        app.step_diagnostics(),
    );
    let summary = step_summary(step, &app.session.inputs, app.outcome.as_ref());
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ROW_HEIGHT),
        egui::Sense::click(),
    );
    let selected = app.step == step;
    let visuals = ui.visuals();
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 6.0, visuals.selection.bg_fill);
    } else if response.hovered() {
        painter.rect_filled(rect, 6.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let color = health_color(ui, state.health);
    let copper = crate::theme::palette(ui.ctx()).copper;
    let center = egui::pos2(rect.left() + MARK_X, rect.center().y);
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    if index > 0 {
        painter.line_segment(
            [
                egui::pos2(center.x, rect.top()),
                egui::pos2(center.x, center.y - MARK_RADIUS),
            ],
            line,
        );
    }
    if !last {
        painter.line_segment(
            [
                egui::pos2(center.x, center.y + MARK_RADIUS),
                egui::pos2(center.x, rect.bottom()),
            ],
            line,
        );
    }
    painter.circle(
        center,
        MARK_RADIUS,
        color.gamma_multiply(0.18),
        egui::Stroke::new(1.5, color),
    );
    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        health_icon(state.health),
        egui::TextStyle::Small.resolve(ui.style()),
        color,
    );
    let text_x = rect.left() + MARK_X + MARK_RADIUS + 10.0;
    let title_font = egui::TextStyle::Body.resolve(ui.style());
    let weak = ui.visuals().weak_text_color();
    let title_color = ui.visuals().text_color();
    let title = painter.text(
        egui::pos2(text_x, rect.top() + 6.0),
        egui::Align2::LEFT_TOP,
        format!("{}  {}", index + 1, step.title()),
        title_font,
        title_color,
    );
    if !state.manual.is_empty() {
        painter.text(
            egui::pos2(title.right() + 6.0, title.center().y),
            egui::Align2::LEFT_CENTER,
            "●",
            egui::TextStyle::Small.resolve(ui.style()),
            copper,
        );
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        summary,
        egui::TextStyle::Small.resolve(ui.style()),
        weak,
    );
    job.wrap.max_width = rect.right() - text_x - 6.0;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = painter.layout_job(job);
    painter.galley(egui::pos2(text_x, rect.top() + 26.0), galley, weak);
    if response
        .on_hover_text(step_tooltip(step, &state))
        .clicked()
    {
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
