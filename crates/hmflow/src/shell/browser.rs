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
        vec2(270.0, view.height() - 16.0),
    );
    widgets::card(ui, rect, |ui| {
        ui.horizontal(|ui| {
            widgets::section(ui, "Browser");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button(ui, regular::X, "Cerrar árbol").clicked() {
                    app.state.browser_open = false;
                }
                ui.label(RichText::new("0 bodies").size(8.0).color(t.text_weak));
            });
        });
        ui.add_space(4.0);
        row(ui, 0, regular::CUBE, "Bomba (sin título)", "", true);
        egui::ScrollArea::vertical()
            .id_salt("hmflow_browser_scroll")
            .max_height((rect.height() - 92.0).max(80.0))
            .show(ui, |ui| {
                for (icon, label) in [
                    (regular::CUBE, "Geometría"),
                    (regular::GRID_FOUR, "Malla"),
                    (regular::CIRCLE, "Materiales"),
                    (regular::ARROW_RIGHT, "Cargas"),
                    (regular::CHART_LINE, "Resultados"),
                ] {
                    row(ui, 1, icon, label, "0", false);
                }
            });
        ui.add_space(4.0);
        ui.separator();
        if ui
            .add(
                egui::Button::new(
                    RichText::new(format!("{}  Nuevo proyecto…", regular::FILE_PLUS)).size(9.5),
                )
                .frame(false),
            )
            .clicked()
        {
            app.state.say("Nuevo proyecto · Fase 1");
        }
    });
}

fn row(ui: &mut egui::Ui, depth: usize, icon: &str, label: &str, count: &str, root: bool) {
    let t = tokens::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 5.0, t.panel_alt.gamma_multiply(0.8));
    }
    let x = rect.left() + 4.0 + depth as f32 * 14.0;
    ui.painter().text(
        pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        icon,
        egui::FontId::proportional(12.0),
        if root { t.accent } else { t.text_weak },
    );
    ui.painter().text(
        pos2(x + 19.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(if root { 11.0 } else { 10.0 }),
        if root { t.text } else { t.text_weak },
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
    if !root {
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
            egui::FontId::proportional(10.0),
            t.text_weak,
        );
        if eye.clicked() {
            // La visibilidad real llega con la geometría.
        }
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.clicked() {
        // La selección real llega con la geometría.
    }
}
