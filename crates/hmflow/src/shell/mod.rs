//! Shell de la aplicación: barra, ribbon, visor, browser, pie e historial.

mod app_bar;
mod blade;
mod browser;
mod curves;
mod diagnostics;
mod dialogs;
mod footer;
mod form;
mod geometry;
mod history;
mod meridian_edit;
mod palette;
mod report;
mod ribbon;
mod sheets;
mod sketch;
mod spec;
mod start;
mod summary;

use eframe::egui;

use crate::app::App;
use crate::kit::tokens;
use crate::viewport3d;

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    ui.painter().rect_filled(ui.max_rect(), 0.0, t.background);
    if app.state.sketch_open {
        app_bar::show(app, ui);
        sketch::show(app, ui);
        dialogs::show(app, ui.ctx());
        palette::show(app, ui.ctx());
        return;
    }
    history::show(app, ui);
    footer::show(app, ui);
    app_bar::show(app, ui);
    ribbon::show(app, ui);
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(t.viewport))
        .show(ui, |ui| {
            let rect = ui.max_rect();
            viewport3d::show(
                ui,
                rect,
                &mut app.camera,
                viewport3d::View {
                    mesh: if app.state.start || app.state.form_for_new || !app.state.show_impeller {
                        None
                    } else {
                        app.state.project.as_ref().map(|project| &project.mesh)
                    },
                    generation: app.state.mesh_generation,
                    grid: !app.state.start,
                    overlays: !app.state.start,
                    empty: (app.state.project.is_none() || app.state.form_for_new)
                        && !app.state.start,
                },
            );
            if app.state.start {
                start::show(app, ui, rect);
            } else if app.state.form.is_some() && !app.state.point_modal {
                form::show_panel(app, ui, rect);
            }
            if app.state.browser_open {
                browser::show(app, ui, rect);
            }
            spec::show(app, ui, rect);
            let mesh = if app.state.start || app.state.form_for_new || !app.state.show_impeller {
                None
            } else {
                app.state.project.as_ref().map(|project| &project.mesh)
            };
            viewport3d::gizmo(ui, rect, &mut app.camera, mesh);
        });
    form::show_modal(app, ui.ctx());
    sheets::show(app, ui.ctx());
    blade::show(app, ui.ctx());
    curves::show(app, ui.ctx());
    diagnostics::show(app, ui.ctx());
    report::show(app, ui.ctx());
    geometry::show(app, ui.ctx());
    summary::show(app, ui.ctx());
    dialogs::show(app, ui.ctx());
    palette::show(app, ui.ctx());
}
