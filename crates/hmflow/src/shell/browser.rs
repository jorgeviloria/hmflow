//! Browser flotante: árbol del modelo.

use eframe::egui;
use egui::{RichText, Sense, pos2, vec2};
use egui_phosphor::regular;

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, view: egui::Rect) {
    let t = tokens::of(ui.ctx());
    let height = (view.height() - 16.0).min(520.0);
    let rect = egui::Rect::from_min_size(
        pos2(view.left() + 8.0, view.top() + 8.0),
        vec2(272.0, height),
    );
    widgets::card(ui, rect, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Modelo").size(11.0).strong().color(t.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button(ui, regular::X, "Cerrar árbol").clicked() {
                    app.state.browser_open = false;
                }
                ui.label(
                    RichText::new(if app.state.project.is_some() {
                        "superficies"
                    } else {
                        "vacío"
                    })
                    .size(8.5)
                    .color(t.text_weak),
                );
            });
        });
        ui.add_space(6.0);
        let root_label = app.state.project_name().to_string();
        let has_project = app.state.project.is_some();
        let (root_clicked, _) = tree_row(
            ui,
            Row {
                depth: 0,
                icon: regular::FAN,
                label: &root_label,
                count: "",
                ready: has_project,
                eye: None,
            },
        );
        if root_clicked {
            app.command("Punto");
        }
        egui::ScrollArea::vertical()
            .id_salt("hmflow_browser_scroll")
            .max_height((rect.height() - 104.0).max(80.0))
            .show(ui, |ui| {
                let impeller_eye = if app.state.show_impeller {
                    regular::EYE
                } else {
                    regular::EYE_SLASH
                };
                let warnings = app
                    .state
                    .project
                    .as_ref()
                    .map_or(0, |project| project.warning_count());
                let warning_count = warnings.to_string();
                let rows = [
                    (regular::GAUGE, "Punto de diseño", "Punto", "", None),
                    (
                        regular::FAN,
                        "Rodete",
                        "Álabes",
                        if has_project { "1" } else { "0" },
                        Some(impeller_eye),
                    ),
                    (
                        regular::COMPASS,
                        "Álabe β(r)",
                        "Álabe β(r)",
                        if has_project { "edit" } else { "0" },
                        None,
                    ),
                    (
                        regular::SPIRAL,
                        "Voluta",
                        "Resultados",
                        if has_project { "calc" } else { "0" },
                        None,
                    ),
                    (
                        regular::CHART_LINE,
                        "Curvas",
                        "Curvas",
                        if has_project { "4" } else { "0" },
                        None,
                    ),
                    (
                        regular::BEZIER_CURVE,
                        "Geometría 2D",
                        "Geometría 2D",
                        if has_project { "2" } else { "0" },
                        None,
                    ),
                    (
                        regular::WARNING,
                        "Diagnósticos",
                        "Diagnósticos",
                        if has_project {
                            warning_count.as_str()
                        } else {
                            "0"
                        },
                        None,
                    ),
                    (
                        regular::FILE_TEXT,
                        "Resultados",
                        "Resultados",
                        if has_project { "1" } else { "0" },
                        None,
                    ),
                ];
                for (icon, label, command, count, eye) in rows {
                    let (row_clicked, eye_clicked) = tree_row(
                        ui,
                        Row {
                            depth: 1,
                            icon,
                            label,
                            count,
                            ready: has_project,
                            eye,
                        },
                    );
                    if eye_clicked {
                        app.state.show_impeller = !app.state.show_impeller;
                    } else if row_clicked {
                        app.command(command);
                    }
                }
                if ghost_row(ui, "+ Editar punto…") {
                    app.command("Punto");
                }
                if ghost_row(ui, "+ Fijar álabes…") {
                    app.command("Álabes");
                }
            });
        ui.add_space(4.0);
        ui.separator();
        if ui
            .add(
                egui::Button::new(widgets::icon_text(
                    regular::FILE_PLUS,
                    "Nuevo proyecto…",
                    9.5,
                    t.text,
                ))
                .frame(false),
            )
            .clicked()
        {
            app.state.open_new_project();
        }
    });
}

struct Row<'a> {
    depth: usize,
    icon: &'a str,
    label: &'a str,
    count: &'a str,
    ready: bool,
    eye: Option<&'a str>,
}

fn tree_row(ui: &mut egui::Ui, row: Row<'_>) -> (bool, bool) {
    let Row {
        depth,
        icon,
        label,
        count,
        ready,
        eye,
    } = row;
    let t = tokens::of(ui.ctx());
    let root = depth == 0;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), if root { 30.0 } else { 27.0 }),
        Sense::click(),
    );
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 5.0, t.panel_alt.gamma_multiply(0.7));
    }
    let x = rect.left() + 2.0 + depth as f32 * 14.0;
    ui.painter().text(
        pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        if ready {
            regular::CHECK_CIRCLE
        } else {
            regular::CIRCLE
        },
        egui::FontId::new(
            11.0,
            egui::FontFamily::Name(std::sync::Arc::from("phosphor")),
        ),
        if ready { t.ok } else { t.text_weak },
    );
    ui.painter().text(
        pos2(x + 17.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        icon,
        egui::FontId::new(
            if root { 14.0 } else { 11.5 },
            egui::FontFamily::Name(std::sync::Arc::from("phosphor")),
        ),
        if root { t.accent } else { t.text_weak },
    );
    ui.painter().text(
        pos2(x + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(
            if root { 12.0 } else { 11.0 },
            egui::FontFamily::Proportional,
        ),
        t.text,
    );
    if !count.is_empty() {
        ui.painter().text(
            pos2(
                rect.right() - if eye.is_some() { 34.0 } else { 10.0 },
                rect.center().y,
            ),
            egui::Align2::RIGHT_CENTER,
            count,
            egui::FontId::proportional(8.5),
            t.text_weak,
        );
    }
    let mut eye_clicked = false;
    if let Some(icon) = eye {
        let eye_rect = egui::Rect::from_center_size(
            pos2(rect.right() - 13.0, rect.center().y),
            vec2(16.0, 16.0),
        );
        let eye = ui.interact(
            eye_rect,
            ui.scope_id().with(("hmflow_eye", label)),
            Sense::click(),
        );
        ui.painter().text(
            eye_rect.center(),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::new(
                10.0,
                egui::FontFamily::Name(std::sync::Arc::from("phosphor")),
            ),
            t.text_weak,
        );
        eye_clicked = eye.clicked();
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if eye_clicked {
        (false, true)
    } else {
        (response.clicked(), false)
    }
}

fn ghost_row(ui: &mut egui::Ui, label: &str) -> bool {
    let t = tokens::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 5.0, t.accent.gamma_multiply(0.12));
    }
    ui.painter().text(
        pos2(rect.left() + 36.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(10.0),
        t.accent,
    );
    response.clicked()
}
