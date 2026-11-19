//! Browser flotante: árbol del modelo.

use eframe::egui;
use egui::{RichText, Sense, pos2, vec2};
use egui_phosphor::regular;

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, view: egui::Rect) {
    let t = tokens::of(ui.ctx());
    let rect = egui::Rect::from_min_size(
        pos2(view.left() + 8.0, view.top() + 8.0),
        vec2(300.0, view.height() - 16.0),
    );
    widgets::card(ui, rect, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Browser").size(11.0).strong().color(t.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button(ui, regular::X, "Cerrar árbol").clicked() {
                    app.state.browser_open = false;
                }
                ui.label(
                    RichText::new(if app.state.project.is_some() {
                        "1 body"
                    } else {
                        "0 bodies"
                    })
                    .size(8.5)
                    .color(t.text_weak),
                );
            });
        });
        ui.add_space(6.0);
        let root_label = app.state.project_name().to_string();
        tree_row(
            app,
            ui,
            Row {
                depth: 0,
                icon: regular::CUBE,
                label: &root_label,
                count: "",
                root: true,
                eye: false,
            },
        );
        let has_project = app.state.project.is_some();
        egui::ScrollArea::vertical()
            .id_salt("hmflow_browser_scroll")
            .max_height((rect.height() - 104.0).max(80.0))
            .show(ui, |ui| {
                for (depth, icon, label, count) in [
                    (
                        1,
                        regular::CUBE,
                        "Geometry",
                        if has_project { "2" } else { "0" },
                    ),
                    (
                        1,
                        regular::GRID_FOUR,
                        "Mesh",
                        if has_project { "1" } else { "0" },
                    ),
                    (1, regular::CIRCLE, "Sets", "0"),
                    (
                        1,
                        regular::CIRCLE,
                        "Materials",
                        if has_project { "1" } else { "0" },
                    ),
                    (1, regular::RULER, "Steps", "0"),
                    (1, regular::ARROW_RIGHT, "Loads & BCs", "0"),
                    (1, regular::ARROW_BEND_UP_RIGHT, "Interactions", "0"),
                    (
                        1,
                        regular::CHART_LINE,
                        "Results",
                        if has_project { "1" } else { "0" },
                    ),
                ] {
                    tree_row(
                        app,
                        ui,
                        Row {
                            depth,
                            icon,
                            label,
                            count,
                            root: false,
                            eye: true,
                        },
                    );
                }
                for (depth, label) in [
                    (2, "+ Open design…"),
                    (2, "+ Generate mesh…"),
                    (2, "+ Add material…"),
                    (2, "+ Add step…"),
                    (2, "+ Add load…"),
                    (2, "+ Solve…"),
                ] {
                    ghost_row(ui, depth, label);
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
    root: bool,
    eye: bool,
}

fn tree_row(app: &mut App, ui: &mut egui::Ui, row: Row<'_>) {
    let Row {
        depth,
        icon,
        label,
        count,
        root,
        eye,
    } = row;
    let t = tokens::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), if root { 30.0 } else { 27.0 }),
        Sense::click(),
    );
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 5.0, t.panel_alt.gamma_multiply(0.7));
    }
    let x = rect.left() + 2.0 + depth as f32 * 15.0;
    let check_color = if root { t.ok } else { t.text_weak };
    ui.painter().text(
        pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        regular::CHECK_CIRCLE,
        egui::FontId::new(
            11.0,
            egui::FontFamily::Name(std::sync::Arc::from("phosphor")),
        ),
        check_color,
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
            pos2(rect.right() - 34.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            count,
            egui::FontId::proportional(8.5),
            t.text_weak,
        );
    }
    if eye {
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
            regular::EYE,
            egui::FontId::new(
                10.0,
                egui::FontFamily::Name(std::sync::Arc::from("phosphor")),
            ),
            t.text_weak,
        );
        if eye.clicked() {
            // La visibilidad real llega con la geometría.
        }
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.clicked() {
        if root {
            app.state.open_point_modal();
        } else {
            app.state.say(format!("{label} · Fase 2"));
        }
    }
}

fn ghost_row(ui: &mut egui::Ui, depth: usize, label: &str) {
    let t = tokens::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 5.0, t.panel_alt.gamma_multiply(0.5));
    }
    ui.painter().text(
        pos2(rect.left() + 36.0 + depth as f32 * 15.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(9.5),
        t.text_weak,
    );
    if response.clicked() {
        // Fase 1.
    }
}
