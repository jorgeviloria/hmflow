//! Cinta de comandos: workspace, pestañas y paneles.

use eframe::egui;
use egui::{RichText, Stroke};

use crate::app::App;
use crate::catalogue::{self, Workspace};
use crate::kit::{glyphs, tokens, widgets};

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    egui::Panel::top("hmflow_ribbon")
        .exact_size(124.0)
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
                            let more = egui::containers::menu::MenuButton::from_button(
                                egui::Button::new(
                                    RichText::new("···").size(16.0).color(t.text_weak),
                                )
                                .frame_when_inactive(false),
                            )
                            .ui(ui, |ui| {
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
                                            app.command(button.label);
                                            ui.close();
                                        }
                                    }
                                    ui.separator();
                                }
                            });
                            more.0.on_hover_text("Más comandos");
                        });
                    });
                    ui.add_space(2.0);
                    ui.separator();
                    egui::ScrollArea::horizontal()
                        .id_salt("hmflow_ribbon_panels")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .max_height(68.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let tab = app.state.tab;
                                for (index, panel) in catalogue::panels(tab).iter().enumerate() {
                                    if index > 0 {
                                        ribbon_split(ui);
                                    }
                                    ui.vertical(|ui| {
                                        let mut bounds: Option<egui::Rect> = None;
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 2.0;
                                            for button in panel.buttons {
                                                let mark = glyphs::Mark::resolve(button.label, tab);
                                                let response = widgets::ribbon_button(
                                                    ui,
                                                    button.label,
                                                    mark,
                                                    true,
                                                );
                                                bounds =
                                                    Some(bounds.map_or(response.rect, |rect| {
                                                        rect.union(response.rect)
                                                    }));
                                                if response.clicked() {
                                                    app.command(button.label);
                                                }
                                            }
                                        });
                                        if let Some(bounds) = bounds {
                                            let (slot, _) = ui.allocate_exact_size(
                                                egui::vec2(bounds.width(), 13.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().text(
                                                egui::pos2(bounds.center().x, slot.center().y),
                                                egui::Align2::CENTER_CENTER,
                                                panel.title,
                                                egui::FontId::proportional(8.5),
                                                t.text_weak,
                                            );
                                        }
                                    });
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
            ui.set_width(86.0);
            ui.set_height(92.0);
            ui.vertical_centered(|ui| {
                let width = ui.available_width();
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::hover());
                let icon = egui::Rect::from_center_size(rect.center(), egui::vec2(28.0, 28.0));
                glyphs::paint(ui.painter(), icon, glyphs::Mark::Blades, t.accent);
                ui.label(
                    RichText::new(app.state.workspace.label())
                        .size(10.0)
                        .strong(),
                );
                ui.menu_button(
                    RichText::new("Espacio ▾").size(8.0).color(t.text_weak),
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

fn ribbon_split(ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 48.0), egui::Sense::hover());
    let x = rect.center().x;
    let mid = rect.center().y;
    ui.painter().line_segment(
        [egui::pos2(x, mid - 14.0), egui::pos2(x, mid + 10.0)],
        Stroke::new(1.0, t.border),
    );
}
