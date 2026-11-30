//! Shell de la aplicación: barra, ribbon, visor, browser, pie e historial.

mod app_bar;
mod aspiration;
pub(crate) mod blade;
mod blade_edges;
mod blade_flow;
mod browser;
mod curves;
mod diagnostics;
mod dialogs;
mod footer;
mod form;
mod geometry;
mod history;
mod material;
mod meridian_edit;
mod palette;
mod report;
mod ribbon;
mod sheets;
mod sketch;
mod spec;
mod start;
mod summary;

use std::time::Instant;

use eframe::egui;
use egui::{RichText, pos2, vec2};
use hm_cad_solidcore::DisplayQuality;

use crate::app::App;
use crate::kit::{tokens, widgets};
use crate::viewport3d;
use crate::viewport3d::visibility::{ClipAxis, ShadingMode};

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    ui.painter().rect_filled(ui.max_rect(), 0.0, t.background);
    if app.state.material_editor.is_some() {
        app_bar::show(app, ui);
        material::show(app, ui);
        dialogs::show(app, ui.ctx());
        return;
    }
    if app.state.sketch_open {
        app_bar::show(app, ui);
        sketch::show(app, ui);
        dialogs::show(app, ui.ctx());
        palette::show(app, ui.ctx());
        return;
    }
    let empty_workspace = app.state.start || app.state.project.is_none();
    if empty_workspace {
        app_bar::show(app, ui);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.background))
            .show(ui, |ui| {
                let _occluders = crate::kit::widgets::begin_viewport_frame(ui.ctx());
                let rect = ui.max_rect();
                if app.state.start {
                    start::show(app, ui, rect);
                } else if app.state.form.is_some() && !app.state.point_modal {
                    form::show_panel(app, ui, rect);
                }
            });
        form::show_modal(app, ui.ctx());
        dialogs::show(app, ui.ctx());
        palette::show(app, ui.ctx());
        return;
    }
    footer::show(app, ui);
    app_bar::show(app, ui);
    ribbon::show(app, ui);
    // Panel lateral acoplado del editor de álabes junto al visor 3D principal (Fase 6).
    blade::show(app, ui);
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(t.viewport))
        .show(ui, |ui| {
            let occluders = crate::kit::widgets::begin_viewport_frame(ui.ctx());
            let rect = ui.max_rect();
            let hidden = app.state.start || app.state.form_for_new || !app.state.show_impeller;
            // Bloque B.1: mientras el editor de álabes está abierto, el visor 3D principal
            // muestra la vista previa en vivo (`blade_preview.live_scene` y `mesh`) sin mini-visor duplicado.
            let live_preview = if !hidden && app.state.blade_open {
                app.state.blade_preview.as_ref()
            } else {
                None
            };
            let cad_scene = if hidden {
                None
            } else if let Some(preview) = live_preview {
                Some(preview.live_scene.clone())
            } else {
                app.state.cad_scene.clone()
            };
            let mesh = if hidden {
                None
            } else if let Some(preview) = live_preview {
                Some(&preview.mesh)
            } else {
                app.state.project.as_ref().map(|project| &project.mesh)
            };
            let active_fiber = live_preview.and_then(|preview| {
                preview
                    .mesh
                    .blade_line(app.state.blade_fiber)
                    .map(|points| viewport3d::FiberOverlay {
                        points,
                        station: app.state.blade_station,
                        color: t.accent,
                    })
            });
            if let Some(proj) = app.state.pending_projection.take() {
                app.camera.projection = proj;
            }
            let outcome = viewport3d::show(
                ui,
                rect,
                &mut app.camera,
                viewport3d::View {
                    mesh,
                    cad_scene: cad_scene.as_ref(),
                    cad_view_mode: app.state.cad_view_mode,
                    visibility: Some(&app.state.visibility),
                    clip_plane: app.state.clip_plane,
                    shading: app.state.shading,
                    passage_envelope: app.state.passage_envelope,
                    shroud_opacity: app.state.shroud_opacity,
                    show_fibers: app.state.show_fibers,
                    show_meridian: app.state.show_meridian,
                    show_isocurves: app.state.show_isocurves,
                    show_span_profiles: app.state.show_span_profiles,
                    show_triangulation: app.state.show_triangulation,
                    show_bbox: app.state.show_bbox,
                    show_axes: app.state.show_axes,
                    show_grid: app.state.show_grid,
                    spin_z: app.state.spin_z,
                    occluders: &occluders,
                    edge_width: app.state.edge_width,
                    point_size: app.state.point_size,
                    orbit_pivot: app.state.orbit_pivot,
                    selected_entity: app.state.selected_entity,
                    hovered_entity: app.state.hovered_entity,
                    cad_building: app.state.cad_building(),
                    show_perf: app.state.perf.visible,
                    clip_panel_open: app.state.clip_panel_open,
                    visual_panel_open: app.state.visual_panel_open,
                    gpu_uploads: Some(app.state.perf.gpu_uploads.clone()),
                    grid: !app.state.start,
                    overlays: !app.state.start,
                    fiber: active_fiber,
                    edge_guides: None,
                    blade_only: false,
                    empty: (app.state.project.is_none() || app.state.form_for_new)
                        && !app.state.start,
                },
            );
            app.state.hovered_entity = outcome.hovered_entity;
            if let Some(pivot) = outcome.set_orbit_pivot {
                app.state.orbit_pivot = Some((pivot, Instant::now()));
            }
            if let Some(entity) = outcome.clicked_entity {
                app.state.select_entity(Some(entity));
            } else if outcome.cleared_selection {
                app.state.select_entity(None);
            }
            if let Some(mode) = outcome.set_view_mode {
                app.state.set_cad_view_mode(mode);
                if let Some(scene) = &cad_scene {
                    match mode {
                        viewport3d::scene::CadViewMode::FullImpeller => {
                            app.camera.frame_keeping_angles(scene.center, scene.radius);
                        }
                        viewport3d::scene::CadViewMode::SinglePassage(index) => {
                            if let Some((center, radius)) = scene.passage_bounds(index) {
                                app.camera.frame_keeping_angles(center, radius);
                            }
                        }
                        viewport3d::scene::CadViewMode::IsolatedBlade(index) => {
                            if let Some((center, radius)) = scene.blade_bounds(index) {
                                app.camera.frame_keeping_angles(center, radius);
                            }
                        }
                    }
                }
            }
            if outcome.toggle_fibers {
                app.state.perf.mark_tree_action();
                app.state.show_fibers = !app.state.show_fibers;
            }
            if outcome.toggle_shroud_transparent {
                app.state.toggle_shroud_transparent();
            }
            if outcome.apply_transparent_preset {
                app.state.toggle_transparent_shroud_with_fibers();
            }
            if outcome.toggle_perf {
                app.state.perf.visible = !app.state.perf.visible;
            }
            if outcome.toggle_clip_panel {
                app.state.clip_panel_open = !app.state.clip_panel_open;
                if app.state.clip_panel_open {
                    app.state.visual_panel_open = false;
                }
            }
            if outcome.toggle_visual_panel {
                app.state.visual_panel_open = !app.state.visual_panel_open;
                if app.state.visual_panel_open {
                    app.state.clip_panel_open = false;
                }
            }
            app.state.perf.finish_frame(outcome.orbiting);
            if !app.state.start && !app.state.blade_open && app.state.form.is_none() {
                if app.state.clip_panel_open {
                    show_clip_panel(app, ui, rect);
                } else if app.state.visual_panel_open {
                    show_visual_panel(app, ui, rect);
                }
            }
            if app.state.start {
                start::show(app, ui, rect);
            } else if app.state.form.is_some() && !app.state.point_modal {
                form::show_panel(app, ui, rect);
            }
            if app.state.browser_open && !app.state.blade_open {
                browser::show(app, ui, rect);
            }
            if !app.state.blade_open {
                spec::show(app, ui, rect);
            }
            let mesh = if app.state.start || app.state.form_for_new || !app.state.show_impeller {
                None
            } else {
                app.state.project.as_ref().map(|project| &project.mesh)
            };
            viewport3d::gizmo(ui, rect, &mut app.camera, cad_scene.as_ref(), mesh);
        });
    form::show_modal(app, ui.ctx());
    sheets::show(app, ui.ctx());
    curves::show(app, ui.ctx());
    aspiration::show(app, ui.ctx());
    diagnostics::show(app, ui.ctx());
    report::show(app, ui.ctx());
    geometry::show(app, ui.ctx());
    summary::show(app, ui.ctx());
    dialogs::show(app, ui.ctx());
    palette::show(app, ui.ctx());
}

fn show_clip_panel(app: &mut App, ui: &mut egui::Ui, view: egui::Rect) {
    let t = tokens::of(ui.ctx());
    let width = 310.0;
    let height = if app.state.clip_plane.axis == ClipAxis::Free {
        178.0
    } else {
        136.0
    };
    let rect = egui::Rect::from_min_size(
        pos2(view.center().x - width * 0.5, view.bottom() - height - 52.0),
        vec2(width, height),
    );
    let bounds = app
        .state
        .cad_scene
        .as_ref()
        .map_or([glam::Vec3::splat(-100.0), glam::Vec3::splat(100.0)], |s| {
            s.bounds
        });
    widgets::card(ui, rect, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Plano de corte")
                    .size(10.0)
                    .strong()
                    .color(t.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(RichText::new("×").size(10.0)).clicked() {
                    app.state.clip_panel_open = false;
                }
                if ui
                    .checkbox(
                        &mut app.state.clip_plane.enabled,
                        RichText::new("Activo").size(9.0),
                    )
                    .changed()
                {
                    app.state.perf.mark_tree_action();
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Eje:").size(9.0).color(t.text_weak));
            for axis in ClipAxis::ALL {
                if ui
                    .selectable_label(
                        app.state.clip_plane.axis == axis,
                        RichText::new(axis.label()).size(9.0),
                    )
                    .clicked()
                {
                    app.state.perf.mark_tree_action();
                    app.state.clip_plane.axis = axis;
                    app.state.clip_plane.enabled = true;
                }
            }
        });
        ui.add_space(3.0);
        let pos_mm = app.state.clip_plane.position_mm(bounds);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Posición").size(9.0).color(t.text_weak));
            let slider = egui::Slider::new(&mut app.state.clip_plane.fraction, 0.0..=1.0)
                .show_value(false)
                .step_by(0.005);
            if ui.add_sized([148.0, 16.0], slider).changed() {
                app.state.clip_plane.enabled = true;
            }
            ui.label(
                RichText::new(format!("{pos_mm:.1} mm"))
                    .size(8.5)
                    .color(t.text),
            );
        });
        if app.state.clip_plane.axis == ClipAxis::Free {
            let n = app.state.clip_plane.free_normal.normalize_or_zero();
            let mut az = n.y.atan2(n.x).to_degrees();
            let mut el = n.z.clamp(-1.0, 1.0).asin().to_degrees();
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Azimut").size(8.5).color(t.text_weak));
                changed |= ui
                    .add_sized(
                        [90.0, 14.0],
                        egui::Slider::new(&mut az, -180.0..=180.0).suffix("°"),
                    )
                    .changed();
                ui.label(RichText::new("Elev.").size(8.5).color(t.text_weak));
                changed |= ui
                    .add_sized(
                        [74.0, 14.0],
                        egui::Slider::new(&mut el, -89.0..=89.0).suffix("°"),
                    )
                    .changed();
            });
            if changed {
                let (sa, ca) = az.to_radians().sin_cos();
                let (se, ce) = el.to_radians().sin_cos();
                app.state.clip_plane.free_normal = glam::Vec3::new(ce * ca, ce * sa, se);
                app.state.clip_plane.enabled = true;
            }
        }
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            if ui
                .selectable_label(
                    app.state.clip_plane.inverted,
                    RichText::new("Invertir lado").size(9.0),
                )
                .clicked()
            {
                app.state.perf.mark_tree_action();
                app.state.clip_plane.inverted = !app.state.clip_plane.inverted;
            }
            ui.checkbox(
                &mut app.state.clip_plane.show_plane,
                RichText::new("Mostrar plano").size(9.0),
            );
        });
    });
}

fn show_visual_panel(app: &mut App, ui: &mut egui::Ui, view: egui::Rect) {
    let t = tokens::of(ui.ctx());
    let width = 340.0;
    let height = 186.0;
    let rect = egui::Rect::from_min_size(
        pos2(view.center().x - width * 0.5, view.bottom() - height - 52.0),
        vec2(width, height),
    );
    widgets::card(ui, rect, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Visualización (solo pantalla)")
                    .size(10.0)
                    .strong()
                    .color(t.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(RichText::new("×").size(10.0)).clicked() {
                    app.state.visual_panel_open = false;
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Modo:").size(8.5).color(t.text_weak));
            for mode in ShadingMode::ALL {
                if ui
                    .selectable_label(
                        app.state.shading == mode,
                        RichText::new(mode.label()).size(8.5),
                    )
                    .clicked()
                {
                    app.state.perf.mark_tree_action();
                    app.state.shading = mode;
                }
            }
        });
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Calidad:").size(8.5).color(t.text_weak));
            for q in [
                DisplayQuality::Coarse,
                DisplayQuality::Normal,
                DisplayQuality::Fine,
            ] {
                if ui
                    .selectable_label(
                        app.state.display_quality == q,
                        RichText::new(q.label()).size(8.5),
                    )
                    .on_hover_text("Retesela solo la malla de pantalla sin reconstruir el CAD")
                    .clicked()
                {
                    app.state.set_display_quality(q);
                }
            }
        });
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            if ui
                .selectable_label(
                    app.state.show_isocurves,
                    RichText::new("Isocurvas").size(8.5),
                )
                .clicked()
            {
                app.state.perf.mark_tree_action();
                app.state.show_isocurves = !app.state.show_isocurves;
            }
            if ui
                .selectable_label(
                    app.state.show_span_profiles,
                    RichText::new("Perfiles span").size(8.5),
                )
                .clicked()
            {
                app.state.perf.mark_tree_action();
                app.state.show_span_profiles = !app.state.show_span_profiles;
            }
            if ui
                .selectable_label(
                    app.state.show_triangulation,
                    RichText::new("Triangulación").size(8.5),
                )
                .clicked()
            {
                app.state.perf.mark_tree_action();
                app.state.show_triangulation = !app.state.show_triangulation;
            }
            if ui
                .selectable_label(
                    app.state.show_meridian,
                    RichText::new("Meridiano").size(8.5),
                )
                .clicked()
            {
                app.state.perf.mark_tree_action();
                app.state.show_meridian = !app.state.show_meridian;
            }
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            if ui
                .selectable_label(app.state.show_axes, RichText::new("Ejes").size(8.5))
                .on_hover_text("Mostrar u ocultar los ejes X, Y, Z en el origen")
                .clicked()
            {
                app.state.show_axes = !app.state.show_axes;
            }
            if ui
                .selectable_label(app.state.show_grid, RichText::new("Grilla").size(8.5))
                .on_hover_text("Mostrar u ocultar la rejilla de referencia")
                .clicked()
            {
                app.state.show_grid = !app.state.show_grid;
            }
            if ui
                .selectable_label(app.state.show_bbox, RichText::new("Caja y cotas").size(8.5))
                .clicked()
            {
                app.state.show_bbox = !app.state.show_bbox;
            }
            if ui
                .selectable_label(app.state.spin_z, RichText::new("Girar Z").size(8.5))
                .on_hover_text("Giro continuo alrededor del eje Z para inspección")
                .clicked()
            {
                app.state.spin_z = !app.state.spin_z;
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Grosor aristas").size(8.5).color(t.text_weak));
            ui.add_sized(
                [84.0, 14.0],
                egui::Slider::new(&mut app.state.edge_width, 0.5..=2.4).show_value(false),
            );
            ui.label(RichText::new("Puntos").size(8.5).color(t.text_weak));
            ui.add_sized(
                [70.0, 14.0],
                egui::Slider::new(&mut app.state.point_size, 2.0..=8.0).show_value(false),
            );
        });
    });
}
