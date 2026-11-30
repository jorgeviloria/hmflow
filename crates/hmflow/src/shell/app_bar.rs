//! Barra de aplicación superior.

use eframe::egui;
use egui::{Color32, RichText, vec2};
use egui_phosphor::regular;

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    let dark = ui.ctx().theme() == egui::Theme::Dark;
    egui::Panel::top("hmflow_app_bar")
        .exact_size(44.0)
        .show_separator_line(!dark)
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
                    app.command("Inicio");
                }
                let bar_visuals = ui.visuals().clone();
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                ui.visuals_mut().widgets.hovered.weak_bg_fill = if dark {
                    Color32::from_white_alpha(22)
                } else {
                    Color32::from_black_alpha(14)
                };
                ui.visuals_mut().widgets.active.weak_bg_fill = if dark {
                    Color32::from_white_alpha(30)
                } else {
                    Color32::from_black_alpha(22)
                };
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
                            match label {
                                "Nuevo" => app.command("Nuevo"),
                                "Abrir…" => app.command("Abrir…"),
                                "Guardar" => app.command("Guardar"),
                                _ => app.command(label),
                            }
                            ui.close();
                        }
                    }
                });
                *ui.visuals_mut() = bar_visuals;
                if app.state.project.is_some() {
                    if widgets::bar_icon(ui, regular::FLOPPY_DISK, "Guardar").clicked() {
                        app.command("Guardar");
                    }
                    if widgets::bar_icon(ui, regular::ARROW_COUNTER_CLOCKWISE, "Deshacer").clicked()
                    {
                        app.undo();
                    }
                    if widgets::bar_icon(ui, regular::ARROW_CLOCKWISE, "Rehacer").clicked() {
                        app.redo();
                    }
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(if dark {
                            Color32::from_white_alpha(7)
                        } else {
                            t.panel_alt
                        })
                        .stroke(egui::Stroke::new(
                            1.0,
                            if dark {
                                Color32::from_white_alpha(16)
                            } else {
                                t.border
                            },
                        ))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(12, 4))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{}{}",
                                    app.state.project_name(),
                                    if app.state.dirty() { " ●" } else { "" }
                                ))
                                .size(10.5)
                                .color(t.text_on_dark),
                            );
                        });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !app.state.start && !app.state.form_for_new && app.state.project.is_some() {
                        let generate = ui.add(
                            egui::Button::new(
                                RichText::new("Generar diseño").strong().color(t.on_accent),
                            )
                            .fill(t.accent)
                            .corner_radius(6.0)
                            .min_size(vec2(142.0, 26.0)),
                        );
                        if generate.clicked() {
                            app.primary_generate();
                        }
                    }
                    if widgets::bar_icon(ui, regular::MAGNIFYING_GLASS, "Buscar (⌘K)").clicked() {
                        app.command("Buscar");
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
                        app.state
                            .say("Los ajustes de tema están en el icono del sol.");
                    }
                    if widgets::bar_icon(ui, regular::QUESTION, "Ayuda").clicked() {
                        app.state
                            .say("⌘K busca comandos. El punto y el rodete se editan en modales.");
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
