//! Carril de pasos (a la izquierda) y fila de pestañas del paso elegido.
//!
//! El estado de un paso lo dicen icono, texto del tooltip y color: nunca solo
//! el color.

use eframe::egui;
use egui::{Color32, FontId, Sense};

use crate::App;
use crate::diagnostics;
use crate::fonts::{self, Weight};
use crate::icons;
use crate::steps::{self, Health, Pane, Step};
use crate::theme::{self, Palette};
use crate::workspace::Status;

/// Ancho del carril, del spec.
pub(crate) const RAIL_WIDTH: f32 = 218.0;

/// Ancho de la vista a partir del cual «3D al lado» va a la derecha de las
/// pestañas; por debajo, a continuación.
const WIDE: f32 = 560.0;

pub(crate) fn status_icon(status: Status) -> &'static str {
    match status {
        Status::Done => icons::STEP_DONE,
        Status::Review => icons::STEP_REVIEW,
        Status::Error => icons::ERRORS,
        Status::Pending => icons::STEP_PENDING,
    }
}

pub(crate) fn status_label(status: Status) -> &'static str {
    match status {
        Status::Done => "Hecho",
        Status::Review => "Por revisar",
        Status::Error => "Con error",
        Status::Pending => "Pendiente",
    }
}

fn status_color(p: &Palette, status: Status) -> Color32 {
    match status {
        Status::Done => p.status_done,
        Status::Review => p.status_review,
        Status::Error => p.status_error,
        Status::Pending => p.status_pending,
    }
}

/// El estado calculado de un paso. Con las cajas en error los resultados son
/// de las entradas anteriores: ningún paso cuenta como hecho.
pub(super) fn health(app: &App, step: Step) -> Health {
    let live = app.outcome.as_ref().filter(|_| app.errors.is_empty());
    steps::step_health(step, live, &app.errors, diagnostics::current(app))
}

fn status_of(app: &App, step: Step) -> Status {
    app.workspace.status(step, health(app, step))
}

fn tooltip(app: &App, step: Step, status: Status) -> String {
    let (warnings, errors) = steps::step_counts(step, diagnostics::current(app));
    let mut text = format!("{}: {}", step.title(), status_label(status));
    if errors > 0 {
        text.push_str(&format!(" · {errors} errores"));
    }
    if warnings > 0 {
        text.push_str(&format!(" · {warnings} avisos"));
    }
    text
}

/// El carril. Devuelve el paso pulsado.
pub(super) fn rail(ui: &mut egui::Ui, app: &App) -> Option<Step> {
    let p = theme::palette(ui.ctx());
    let frame = egui::Frame::new()
        .fill(p.rail_bg)
        .inner_margin(egui::Margin::symmetric(6, 8));
    let mut picked = None;
    egui::Panel::left("steps")
        .exact_size(RAIL_WIDTH)
        .resizable(false)
        .frame(frame)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for step in Step::ALL {
                    if row(ui, app, step, p).clicked() {
                        picked = Some(step);
                    }
                }
            });
        });
    picked
}

/// Una fila: icono de estado, «n · título» y la línea de valores clave.
fn row(ui: &mut egui::Ui, app: &App, step: Step, p: &Palette) -> egui::Response {
    const ICON_W: f32 = 26.0;
    let status = status_of(app, step);
    let selected = app.workspace.step() == step;
    let pad = egui::vec2(8.0, 6.0);
    let width = ui.available_width();
    let text_w = width - 2.0 * pad.x - ICON_W;
    let body = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::TextStyle::Small.resolve(ui.style());
    let summary = steps::step_summary(step, &app.session.inputs, app.outcome.as_ref());
    // El texto tenue no llega a AA sobre la fila elegida: ahí va el normal.
    let summary_color = if selected { p.text } else { p.text_weak };
    let painter = ui.painter();
    let title = painter.layout(
        format!("{} · {}", step.number(), step.title()),
        FontId::new(body.size, fonts::family(Weight::Semibold)),
        p.text,
        text_w,
    );
    let summary = painter.layout(summary, small, summary_color, text_w);
    let icon = painter.layout_no_wrap(
        status_icon(status).to_string(),
        FontId::new(body.size * 1.3, egui::FontFamily::Proportional),
        status_color(p, status),
    );
    let height = 2.0 * pad.y + title.size().y + 2.0 + summary.size().y;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 6.0, p.rail_selected_bg);
        let bar = egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height()));
        painter.rect_filled(bar, 2.0, p.accent);
    } else if response.hovered() {
        painter.rect_filled(rect, 6.0, p.rail_selected_bg.gamma_multiply(0.5));
    }
    painter.galley(rect.min + pad, icon, p.text);
    let text_x = rect.left() + pad.x + ICON_W;
    painter.galley(
        egui::pos2(text_x, rect.top() + pad.y),
        title.clone(),
        p.text,
    );
    painter.galley(
        egui::pos2(text_x, rect.top() + pad.y + title.size().y + 2.0),
        summary,
        summary_color,
    );
    response.on_hover_text(tooltip(app, step, status))
}

/// La fila de pestañas del paso. Con `side_3d` (pasos 3 a 5, fuera de la
/// pestaña 3D) lleva el botón «3D al lado». Devuelve la pestaña pulsada.
pub(super) fn pane_row(
    ui: &mut egui::Ui,
    step: Step,
    active: Pane,
    side_3d: Option<&mut bool>,
) -> Option<Pane> {
    let side_3d = side_3d.filter(|_| step.side_3d() && active != Pane::Model3d);
    let wide = ui.available_width() >= WIDE;
    let mut picked = None;
    if wide {
        ui.horizontal(|ui| tabs(ui, step, active, side_3d, wide, &mut picked));
    } else {
        ui.horizontal_wrapped(|ui| tabs(ui, step, active, side_3d, wide, &mut picked));
    }
    picked
}

fn tabs(
    ui: &mut egui::Ui,
    step: Step,
    active: Pane,
    side_3d: Option<&mut bool>,
    wide: bool,
    picked: &mut Option<Pane>,
) {
    for &pane in step.panes() {
        if ui.selectable_label(active == pane, pane.label()).clicked() && pane != active {
            *picked = Some(pane);
        }
    }
    let Some(open) = side_3d else {
        return;
    };
    let toggle = |ui: &mut egui::Ui, open: &mut bool| {
        ui.toggle_value(open, "3D al lado")
            .on_hover_text("Visor 3D en un panel a la derecha");
    };
    if wide {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            toggle(ui, open);
        });
    } else {
        toggle(ui, open);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Status; 4] = [Status::Done, Status::Review, Status::Error, Status::Pending];

    #[test]
    fn status_icons_and_labels_are_distinct() {
        for (index, status) in ALL.iter().enumerate() {
            for other in &ALL[..index] {
                assert_ne!(status_icon(*status), status_icon(*other));
                assert_ne!(status_label(*status), status_label(*other));
            }
        }
    }

    #[test]
    fn rail_leaves_room_for_the_centre_at_900() {
        // El centro necesita al menos lo que b70e3ca le da a 900 px con letra
        // Grande: aquí se fija como mínimo la fila de pestañas más larga.
        const { assert!(900.0 - RAIL_WIDTH >= 640.0) };
        const { assert!(WIDE <= 900.0 - RAIL_WIDTH) };
    }

    #[test]
    fn rail_width_is_the_one_of_the_spec() {
        assert_eq!(RAIL_WIDTH.to_bits(), 218.0f32.to_bits());
    }
}
