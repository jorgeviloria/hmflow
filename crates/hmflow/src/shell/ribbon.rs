//! Cinta de comandos: workspace, pestañas y paneles.

use eframe::egui;
use egui::{RichText, Stroke};

use crate::app::App;
use crate::catalogue::{self, Panel, Tab, Workspace};
use crate::kit::{glyphs, tokens, widgets};
use crate::state::State;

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
                        let meridian = (app.state.sketch_open
                            || app.state.material_editor.is_some())
                        .then_some(Tab::Meridiano);
                        for tab in app.state.workspace.tabs().iter().copied().chain(meridian) {
                            let selected = app.state.tab == tab;
                            if ui
                                .selectable_label(selected, RichText::new(tab.label()).size(10.5))
                                .clicked()
                            {
                                app.state.select_tab(tab);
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
                                for panel in active_panels(&app.state) {
                                    ui.label(RichText::new(panel.title).size(9.0).strong());
                                    for button in panel.buttons {
                                        let option = egui::Button::selectable(
                                            command_selected(&app.state, button.label),
                                            widgets::icon_text(
                                                button.icon,
                                                button.label,
                                                11.0,
                                                ui.visuals().text_color(),
                                            ),
                                        );
                                        if ui
                                            .add_enabled(
                                                command_enabled(&app.state, button.label),
                                                option,
                                            )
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
                                for (index, panel) in active_panels(&app.state).enumerate() {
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
                                                    command_enabled(&app.state, button.label),
                                                    command_selected(&app.state, button.label),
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

fn active_panels(state: &State) -> impl Iterator<Item = &'static Panel> + use<> {
    let is_meridian = state.tab == Tab::Meridiano;
    let panels = if let (true, Some(editor)) = (is_meridian, &state.material_editor) {
        catalogue::material_panels(editor.view_3d)
    } else {
        catalogue::panels(state.tab)
    };
    is_meridian
        .then_some(&catalogue::MERIDIAN_VIEWS)
        .into_iter()
        .chain(panels)
}

fn command_enabled(state: &State, label: &str) -> bool {
    label != "Aplicar material"
        || state
            .material_editor
            .as_ref()
            .is_some_and(|editor| editor.error.is_none())
}

fn command_selected(state: &State, label: &str) -> bool {
    match label {
        "Canal hidráulico" => state.sketch_open,
        "Rejilla" => state.sketch_grid,
        "Material 2D" => state
            .material_editor
            .as_ref()
            .is_some_and(|editor| !editor.view_3d),
        "Material 3D" => state
            .material_editor
            .as_ref()
            .is_some_and(|editor| editor.view_3d),
        "Ajuste · 1 mm" => state
            .material_editor
            .as_ref()
            .is_some_and(|editor| editor.snap),
        "En corte" => state
            .material_editor
            .as_ref()
            .is_some_and(|editor| editor.cutaway),
        _ => false,
    }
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

#[cfg(test)]
#[test]
fn meridian_ribbon_commands_keep_the_editor_and_apply_to_the_next_view() {
    let mut app = App::new();
    assert!(app.state.generate_sample(crate::design::SAMPLES[0].2));
    app.command("Editar meridiano");
    assert!(app.state.sketch_open);
    assert_eq!(app.state.tab, Tab::Meridiano);

    let grid = app.state.sketch_grid;
    app.command("Rejilla");
    assert_ne!(app.state.sketch_grid, grid);
    app.state.sketch_need_fit = false;
    app.command("Ajustar");
    assert!(app.state.sketch_need_fit);

    let initial_diameter = app.state.meridian_form.hub_diameter.clone();
    app.state.meridian_form.hub_diameter = "inválido".into();
    app.state.select_tab(Tab::Rodete);
    app.command("Editar meridiano");
    assert_eq!(app.state.tab, Tab::Meridiano);
    assert_eq!(app.state.meridian_form.hub_diameter, "inválido");

    app.command("Curvas");
    assert!(app.state.sketch_open);
    assert!(!app.state.curves_open);
    app.state.error = None;
    app.command("Aplicar y ver 3D");
    assert!(app.state.sketch_open);
    assert!(!app.state.meridian_errors.is_empty());

    app.command("Cancelar croquis");
    assert!(!app.state.sketch_open);
    assert_eq!(app.state.tab, Tab::Rodete);
    app.command("Editar meridiano");
    assert_eq!(app.state.meridian_form.hub_diameter, initial_diameter);
    app.command("Aplicar e ir a álabes");
    assert!(!app.state.sketch_open);
    assert!(app.state.blade_open);
}

#[cfg(test)]
#[test]
fn material_views_share_the_meridian_ribbon_and_keep_the_material_draft() {
    use hm_design::material::MaterialField;

    let mut app = App::new();
    assert!(app.state.generate_sample(crate::design::SAMPLES[0].2));
    app.command("Editar meridiano");
    assert!(command_selected(&app.state, "Canal hidráulico"));

    app.command("Material 2D");
    assert_eq!(app.state.tab, Tab::Meridiano);
    assert!(!app.state.sketch_open);
    assert!(command_selected(&app.state, "Material 2D"));
    assert!(
        active_panels(&app.state)
            .flat_map(|panel| panel.buttons)
            .any(|button| button.label == "Aplicar material")
    );
    *app.state
        .material_editor
        .as_mut()
        .unwrap()
        .field(MaterialField::HubThickness) = "5.25".into();

    app.command("Material 3D");
    assert!(command_selected(&app.state, "Material 3D"));
    app.command("En corte");
    assert!(command_selected(&app.state, "En corte"));
    app.command("Material 2D");
    assert_eq!(
        app.state
            .material_editor
            .as_mut()
            .unwrap()
            .field(MaterialField::HubThickness),
        "5.25"
    );

    app.command("Canal hidráulico");
    assert!(app.state.material_editor.is_some());
    assert!(app.state.error.is_some());
    app.state.error = None;

    app.command("Aplicar material");
    assert!(app.state.material_editor.is_none());
    assert!(app.state.sketch_open);
    assert_eq!(app.state.tab, Tab::Meridiano);
    assert!(
        app.state
            .project
            .as_ref()
            .unwrap()
            .project
            .impeller_material
            .is_some()
    );

    app.command("Material 2D");
    app.command("Cancelar material");
    assert!(app.state.material_editor.is_none());
    assert!(app.state.sketch_open);
}
