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
        navigation_bar(ui, rect, camera, view.mesh);
        if view.empty {
            empty_state(ui, rect);
        }
    }
}

pub(crate) fn gizmo(
    ui: &mut egui::Ui,
    view: Rect,
    camera: &mut Camera,
    mesh: Option<&Arc<ImpellerMesh>>,
) {
    orientation_gizmo(ui, view, camera, mesh);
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
    let radius = 50.0;
    let center = pos2(view.right() - 68.0, view.top() + 64.0);
    let disc = Rect::from_center_size(center, vec2(radius * 2.0, radius * 2.0));
    kit::widgets::shadow(ui, disc, radius);
    let painter = ui.painter();
    painter.circle_filled(center, radius, t.panel.gamma_multiply(0.96));
    painter.circle_stroke(center, radius, egui::Stroke::new(1.0, t.border));
    painter.circle_stroke(
        center,
        radius - 7.0,
        egui::Stroke::new(
            1.0,
            egui::Color32::from_rgba_unmultiplied(t.border.r(), t.border.g(), t.border.b(), 160),
        ),
    );

    let (forward, _, _) = camera.view_basis();
    let specs = [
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
    let mut axes: Vec<AxisDraw> = specs
        .into_iter()
        .map(|(label, color, axis, yaw, pitch)| {
            let flat = camera.axis_on_screen(axis);
            AxisDraw {
                label,
                color,
                yaw,
                pitch,
                flat,
                depth: axis.dot(forward),
            }
        })
        .collect();
    axes.sort_by(|a, b| a.depth.total_cmp(&b.depth));

    let reach = 30.0;
    let mut snap = None;
    for axis in &axes {
        let length = axis.flat.length();
        if length < 0.18 {
            let near = axis.depth > 0.0;
            let ring = if near { 7.5 } else { 4.2 };
            painter.circle_stroke(center, ring, egui::Stroke::new(1.7, axis.color));
            if near {
                painter.circle_filled(center, 3.4, axis.color);
            }
            let label_at = center + vec2(0.0, if near { -16.0 } else { 16.0 });
            painter.text(
                label_at,
                Align2::CENTER_CENTER,
                axis.label,
                FontId::proportional(10.0),
                axis.color,
            );
            let hit = Rect::from_center_size(center, vec2(18.0, 18.0));
            if ui
                .interact(
                    hit,
                    ui.scope_id().with(("hmflow_axis", axis.label)),
                    Sense::click(),
                )
                .clicked()
            {
                snap = Some((axis.yaw, axis.pitch));
            }
            continue;
        }
        let dir = axis.flat / length;
        let tip = center + axis.flat * reach;
        let tail = center - axis.flat * (reach * 0.42);
        let shaft = egui::Stroke::new(1.8, axis.color);
        let tail_color = egui::Color32::from_rgba_unmultiplied(
            axis.color.r(),
            axis.color.g(),
            axis.color.b(),
            120,
        );
        let tail_stroke = egui::Stroke::new(1.15, tail_color);
        if axis.depth > 0.0 {
            painter.line_segment([center, tail], tail_stroke);
            painter.line_segment([center, tip], shaft);
        } else {
            painter.line_segment([center, tip], shaft);
            painter.line_segment([center, tail], tail_stroke);
        }
        painter.circle_filled(tip, 5.4, axis.color);
        painter.circle_stroke(
            tip,
            5.4,
            egui::Stroke::new(1.0, egui::Color32::from_black_alpha(70)),
        );
        painter.text(
            tip + dir * 12.0,
            Align2::CENTER_CENTER,
            axis.label,
            FontId::proportional(10.0),
            axis.color,
        );
        let hit = Rect::from_center_size(tip, vec2(18.0, 18.0));
        if ui
            .interact(
                hit,
                ui.scope_id().with(("hmflow_axis", axis.label)),
                Sense::click(),
            )
            .clicked()
        {
            snap = Some((axis.yaw, axis.pitch));
        }
    }
    painter.circle_filled(center, 2.3, t.text_weak);

    let home = center + vec2(0.0, radius - 15.0);
    let home_rect = Rect::from_center_size(home, vec2(18.0, 16.0));
    let home_hit = ui.interact(
        home_rect,
        ui.scope_id().with("hmflow_gizmo_home"),
        Sense::click(),
    );
    let home_color = if home_hit.hovered() { t.accent } else { t.text };
    home_mark(painter, home, home_color);
    if let Some((yaw, pitch)) = snap {
        camera.yaw = yaw;
        camera.pitch = pitch;
    }
    if home_hit.clicked() {
        match mesh {
            Some(mesh) => camera.frame(mesh.center, mesh.radius),
            None => camera.home(),
        }
    }
}

struct AxisDraw {
    label: &'static str,
    color: egui::Color32,
    yaw: f32,
    pitch: f32,
    flat: egui::Vec2,
    depth: f32,
}

fn home_mark(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.35, color);
    let body = Rect::from_center_size(center + vec2(0.0, 1.6), vec2(8.0, 5.6));
    painter.rect_stroke(body, 0.8, stroke, egui::StrokeKind::Middle);
    painter.add(egui::epaint::PathShape::closed_line(
        vec![
            egui::pos2(body.left() - 1.3, body.top() + 0.4),
            egui::pos2(center.x, body.top() - 5.2),
            egui::pos2(body.right() + 1.3, body.top() + 0.4),
        ],
        egui::epaint::PathStroke::new(1.35, color),
    ));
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
