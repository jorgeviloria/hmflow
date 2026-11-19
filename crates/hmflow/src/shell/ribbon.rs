//! Cinta de comandos: workspace, pestañas y paneles.

use eframe::egui;
use egui::{RichText, Stroke};
use egui_phosphor::regular;

use crate::app::App;
use crate::catalogue::{self, Workspace};
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    egui::Panel::top("hmflow_ribbon")
        .exact_size(118.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(t.panel)
                .stroke(Stroke::new(1.0, t.border))
                .inner_margin(egui::Margin::symmetric(8, 4)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                workspace_card(app, ui);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        for tab in app.state.workspace.tabs() {
                            let selected = app.state.tab == *tab;
                            if ui
                                .selectable_label(selected, RichText::new(tab.label()).size(10.5))
                                .clicked()
                            {
                                app.state.select_tab(*tab);
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let more = ui.menu_button(
                                RichText::new(regular::DOTS_THREE).size(16.0).family(
                                    egui::FontFamily::Name(std::sync::Arc::from("phosphor")),
                                ),
                                |ui| {
                                    for panel in catalogue::panels(app.state.tab) {
                                        ui.label(RichText::new(panel.title).size(9.0).strong());
                                        for button in panel.buttons {
                                            if ui
                                                .button(widgets::icon_text(
                                                    button.icon,
                                                    button.label,
                                                    11.0,
                                                    ui.visuals().text_color(),
                                                ))
                                                .clicked()
                                            {
                                                app.state.say(format!("{} · Fase 2", button.label));
                                                ui.close();
                                            }
                                        }
                                        ui.separator();
                                    }
                                },
                            );
                            more.response.on_hover_text("Más comandos");
                        });
                    });
                    ui.add_space(2.0);
                    ui.separator();
                    egui::ScrollArea::horizontal()
                        .id_salt("hmflow_ribbon_panels")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .max_height(60.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for (index, panel) in
                                    catalogue::panels(app.state.tab).iter().enumerate()
                                {
                                    if index > 0 {
                                        ui.separator();
                                    }
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            for button in panel.buttons {
                                                if widgets::ribbon_button(
                                                    ui,
                                                    button.icon,
                                                    button.label,
                                                    true,
                                                )
                                                .clicked()
                                                {
                                                    app.state
                                                        .say(format!("{} · Fase 2", button.label));
                                                }
                                            }
                                        });
                                        ui.label(
                                            RichText::new(panel.title).size(8.0).color(t.text_weak),
                                        );
                                    });
                                    ui.add_space(4.0);
                                }
                            });
                        });
                });
            });
        });
}

fn workspace_card(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    egui::Frame::new()
        .fill(t.background)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(82.0);
            ui.set_height(88.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(regular::FAN)
                        .size(24.0)
                        .family(egui::FontFamily::Name(std::sync::Arc::from("phosphor")))
                        .color(t.accent),
                );
                ui.label(
                    RichText::new(app.state.workspace.label())
                        .size(10.0)
                        .strong(),
                );
                ui.menu_button(
                    RichText::new("Workspace ⌄").size(8.0).color(t.text_weak),
                    |ui| {
                        for workspace in Workspace::ALL {
                            if ui
                                .selectable_label(
                                    workspace == app.state.workspace,
                                    workspace.label(),
                                )
                                .clicked()
                            {
                                app.state.select_workspace(workspace);
                                ui.close();
                            }
                        }
                    },
                );
            });
        });
}
