//! Visor 3D: cámara, rejilla, gizmo y barras flotantes.

pub(crate) mod camera;
mod grid;
mod renderer;

pub(crate) fn install(
    rs: &egui_wgpu::RenderState,
    depth_format: egui_wgpu::wgpu::TextureFormat,
) -> bool {
    renderer::install(rs, depth_format)
}

use std::sync::Arc;

use eframe::egui;
use eframe::egui_wgpu;
use egui::{Align2, FontId, Rect, RichText, Sense, pos2, vec2};
use egui_phosphor::regular;

use crate::kit::{self, tokens};
use crate::mesh::ImpellerMesh;
use camera::Camera;

pub(crate) struct View<'a> {
    pub mesh: Option<&'a Arc<ImpellerMesh>>,
    pub generation: u64,
    pub grid: bool,
    pub overlays: bool,
    pub empty: bool,
}

pub(crate) fn show(ui: &mut egui::Ui, rect: Rect, camera: &mut Camera, view: View<'_>) {
    background(ui, rect);
    let response = ui.interact(
        rect,
        ui.scope_id().with("hmflow_viewport3d"),
        Sense::click_and_drag(),
    );
    if response.dragged_by(egui::PointerButton::Primary) {
        camera.orbit(response.drag_delta());
    }
    if response.dragged_by(egui::PointerButton::Secondary)
        || response.dragged_by(egui::PointerButton::Middle)
    {
        camera.pan(response.drag_delta(), rect.aspect_ratio());
    }
    if response.hovered() {
        let scroll = ui.input(|input| input.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            camera.zoom(scroll);
        }
    }
    if response.double_clicked() {
        camera.fit();
    }

    if view.grid {
        let aspect = rect.width().max(1.0) / rect.height().max(1.0);
        let eye = camera.eye();
        let callback = renderer::SceneCallback {
            view_proj: camera.view_proj(aspect).to_cols_array_2d(),
            camera: eye.to_array(),
            mesh: view.mesh.cloned(),
            generation: view.generation,
        };
        ui.painter()
            .add(egui_wgpu::Callback::new_paint_callback(rect, callback));
    }

    if view.overlays {
        selection_bar(ui, rect);
        orientation_gizmo(ui, rect, camera, view.mesh);
        navigation_bar(ui, rect, camera, view.mesh);
        if view.empty {
            empty_state(ui, rect);
        }
    } else {
        orientation_gizmo(ui, rect, camera, view.mesh);
    }
}

fn background(ui: &egui::Ui, rect: Rect) {
    let top = egui::Color32::from_rgb(30, 36, 44);
    let bottom = egui::Color32::from_rgb(14, 18, 23);
    let bands = 40;
    for index in 0..bands {
        let f = index as f32 / bands as f32;
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * f) as u8;
        let color = egui::Color32::from_rgb(
            mix(top.r(), bottom.r()),
            mix(top.g(), bottom.g()),
            mix(top.b(), bottom.b()),
        );
        let band = Rect::from_min_max(
            pos2(rect.left(), rect.top() + rect.height() * f),
            pos2(
                rect.right(),
                rect.top() + rect.height() * ((index + 1) as f32 / bands as f32),
            ),
        );
        ui.painter().rect_filled(band, 0.0, color);
    }
}

fn selection_bar(ui: &mut egui::Ui, view: Rect) {
    let t = tokens::of(ui.ctx());
    let width = 320.0;
    let rect = Rect::from_min_size(
        pos2(view.center().x - width / 2.0, view.top() + 10.0),
        vec2(width, 28.0),
    );
    kit::widgets::floating(ui, rect, |ui| {
        ui.label(RichText::new("Seleccionar:").size(9.5).color(t.text_weak));
        ui.label(RichText::new("componente ▾").size(10.0));
        ui.separator();
        ui.label(RichText::new("☐ Caja").size(9.5).color(t.text_weak));
    });
}

fn orientation_gizmo(
    ui: &mut egui::Ui,
    view: Rect,
    camera: &mut Camera,
    mesh: Option<&Arc<ImpellerMesh>>,
) {
    let t = tokens::of(ui.ctx());
    let center = pos2(view.right() - 78.0, view.top() + 92.0);
    let painter = ui.painter();
    painter.circle_filled(center, 46.0, t.panel.gamma_multiply(0.94));
    painter.circle_stroke(center, 46.0, egui::Stroke::new(1.0, t.border));

    let forward = (camera.target - camera.eye()).normalize_or_zero();
    let mut right = forward.cross(glam::Vec3::Z);
    if right.length_squared() < 1.0e-4 {
        right = glam::Vec3::Y;
    }
    let right = right.normalize();
    let up = right.cross(forward).normalize_or_zero();
    let project = |axis: glam::Vec3| {
        let flat = vec2(axis.dot(right), -axis.dot(up));
        if flat.length() < 0.08 {
            vec2(0.0, -1.0)
        } else {
            flat.normalized()
        }
    };

    let axes = [
        ("X", t.axis_x, glam::Vec3::X, 0.0, 0.0),
        ("Y", t.axis_y, glam::Vec3::Y, 90.0_f32.to_radians(), 0.0),
        (
            "Z",
            t.axis_z,
            glam::Vec3::Z,
            camera.yaw,
            72.0_f32.to_radians(),
        ),
    ];
    for (label, color, axis, yaw, pitch) in axes {
        let direction = project(axis);
        let end = center + direction * 28.0;
        painter.line_segment([center, end], egui::Stroke::new(1.7, color));
        painter.circle_filled(end, 5.5, color);
        painter.text(
            end + direction * 11.0,
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(9.0),
            color,
        );
        let hit = Rect::from_center_size(end, vec2(16.0, 16.0));
        if ui
            .interact(
                hit,
                ui.scope_id().with(("hmflow_axis", label)),
                Sense::click(),
            )
            .clicked()
        {
            camera.yaw = yaw;
            camera.pitch = pitch;
        }
    }

    let home = pos2(center.x, center.y - 64.0);
    let home_rect = Rect::from_center_size(home, vec2(22.0, 22.0));
    let home_hit = ui.interact(
        home_rect,
        ui.scope_id().with("hmflow_gizmo_home"),
        Sense::click(),
    );
    painter.circle_filled(
        home,
        11.0,
        if home_hit.hovered() {
            t.accent
        } else {
            t.panel_alt
        },
    );
    painter.text(
        home,
        Align2::CENTER_CENTER,
        regular::HOUSE,
        FontId::new(
            11.0,
            egui::FontFamily::Name(std::sync::Arc::from("phosphor")),
        ),
        if home_hit.hovered() {
            egui::Color32::WHITE
        } else {
            t.text
        },
    );
    if home_hit.clicked() {
        match mesh {
            Some(mesh) => camera.frame(mesh.center, mesh.radius),
            None => camera.home(),
        }
    }
}

fn navigation_bar(
    ui: &mut egui::Ui,
    view: Rect,
    camera: &mut Camera,
    mesh: Option<&Arc<ImpellerMesh>>,
) {
    let t = tokens::of(ui.ctx());
    let width = 270.0;
    let rect = Rect::from_min_size(
        pos2(view.center().x - width / 2.0, view.bottom() - 42.0),
        vec2(width, 30.0),
    );
    kit::widgets::floating(ui, rect, |ui| {
        let _ = kit::widgets::icon_button(ui, regular::HAND, "Orbitar");
        let _ = kit::widgets::icon_button(ui, regular::MAGNIFYING_GLASS, "Zoom");
        if kit::widgets::icon_button(ui, regular::CORNERS_OUT, "Encuadrar").clicked() {
            match mesh {
                Some(mesh) => camera.frame(mesh.center, mesh.radius),
                None => camera.fit(),
            }
        }
        if kit::widgets::icon_button(ui, regular::HOUSE, "Vista home").clicked() {
            match mesh {
                Some(mesh) => camera.frame(mesh.center, mesh.radius),
                None => camera.home(),
            }
        }
        ui.separator();
        ui.label(RichText::new("Estilo ▾").size(9.0).color(t.text_weak));
    });
}

fn empty_state(ui: &mut egui::Ui, view: Rect) {
    let t = tokens::of(ui.ctx());
    let center = view.center() + vec2(0.0, 10.0);
    ui.painter().text(
        center - vec2(0.0, 12.0),
        Align2::CENTER_CENTER,
        "Sin geometría",
        FontId::proportional(19.0),
        t.text,
    );
    ui.painter().text(
        center + vec2(0.0, 16.0),
        Align2::CENTER_CENTER,
        "Crea un proyecto o abre uno para empezar.",
        FontId::proportional(10.5),
        t.text_weak,
    );
    ui.painter().text(
        center + vec2(0.0, 42.0),
        Align2::CENTER_CENTER,
        "Usa «Nuevo proyecto» o abre un archivo.",
        FontId::proportional(9.0),
        t.text_weak,
    );
}
