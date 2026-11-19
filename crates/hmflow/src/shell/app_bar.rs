//! Barra de aplicación superior.

use eframe::egui;
use egui::{Color32, RichText, vec2};
use egui_phosphor::regular;

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    egui::Panel::top("hmflow_app_bar")
        .exact_size(42.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(t.app_bar)
                .inner_margin(egui::Margin::symmetric(10, 2)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new("◈").size(17.0).color(t.accent));
                ui.label(RichText::new("HMFlow").strong().color(t.text_on_dark));
                ui.add_space(4.0);
                if widgets::bar_icon(ui, regular::HOUSE, "Inicio").clicked() {
                    app.state.say("Inicio · Fase 1");
                }
                let bar_visuals = ui.visuals().clone();
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                ui.visuals_mut().widgets.hovered.weak_bg_fill = Color32::from_white_alpha(22);
                ui.visuals_mut().widgets.active.weak_bg_fill = Color32::from_white_alpha(30);
                ui.menu_button(RichText::new("Archivo").color(t.text_on_dark), |ui| {
                    for label in [
                        "Nuevo",
                        "Abrir…",
                        "Guardar",
                        "Guardar como…",
                        "Exportar informe…",
                        "Exportar geometría…",
                    ] {
                        if ui.button(label).clicked() {
                            app.state.say(format!("{label} · Fase 1"));
                            ui.close();
                        }
                    }
                });
                *ui.visuals_mut() = bar_visuals;
                if widgets::bar_icon(ui, regular::FLOPPY_DISK, "Guardar").clicked() {
                    app.state.say("Guardar · Fase 1");
                }
                if widgets::bar_icon(ui, regular::ARROW_COUNTER_CLOCKWISE, "Deshacer").clicked() {
                    app.state.say("Deshacer · Fase 1");
                }
                if widgets::bar_icon(ui, regular::ARROW_CLOCKWISE, "Rehacer").clicked() {
                    app.state.say("Rehacer · Fase 1");
                }
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(Color32::from_white_alpha(18))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 3))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Sin título")
                                .size(11.0)
                                .color(Color32::from_gray(225)),
                        );
                    });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let generate = ui.add(
                        egui::Button::new(
                            RichText::new(format!("{}  Generar diseño", regular::PLAY))
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(t.accent)
                        .corner_radius(6.0)
                        .min_size(vec2(142.0, 26.0)),
                    );
                    if generate.clicked() {
                        app.state.say("Generar diseño · Fase 1");
                    }
                    if widgets::bar_icon(ui, regular::MAGNIFYING_GLASS, "Buscar (S)").clicked() {
                        app.state.say("Buscador · Fase 2");
                    }
                    let theme_icon = if ui.ctx().theme() == egui::Theme::Dark {
                        regular::SUN
                    } else {
                        regular::MOON
                    };
                    if widgets::bar_icon(ui, theme_icon, "Tema").clicked() {
                        let next = match ui.ctx().theme() {
                            egui::Theme::Dark => egui::ThemePreference::Light,
                            egui::Theme::Light => egui::ThemePreference::Dark,
                        };
                        ui.ctx().set_theme(next);
                    }
                    if widgets::bar_icon(ui, regular::GEAR, "Ajustes").clicked() {
                        app.state.say("Ajustes · Fase 4");
                    }
                    if widgets::bar_icon(ui, regular::QUESTION, "Ayuda").clicked() {
                        app.state.say("Ayuda · Fase 4");
                    }
                    ui.label(
                        RichText::new("v0.1.0")
                            .size(9.5)
                            .color(Color32::from_gray(145)),
                    );
                });
            });
        });
}
