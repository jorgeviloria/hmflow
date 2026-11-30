//! Ficha flotante con los parámetros que generaron el rodete.

use std::sync::Arc;

use eframe::egui;
use egui::text::{LayoutJob, TextFormat};
use egui::{Align, FontFamily, FontId, RichText, pos2, vec2};

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &App, ui: &mut egui::Ui, view: egui::Rect) {
    if app.state.start || app.state.form.is_some() {
        return;
    }
    let Some(project) = &app.state.project else {
        return;
    };
    if let Some(rotor) = project.special_rotor() {
        let t = tokens::of(ui.ctx());
        let rect = egui::Rect::from_min_size(
            pos2(view.right() - 308.0, view.bottom() - 157.0),
            vec2(292.0, 99.0),
        );
        widgets::card(ui, rect, |ui| {
            ui.strong(rotor.law.family().label());
            ui.weak(rotor.law.family().shape_label());
            ui.add_space(7.0);
            ui.columns(3, |columns| {
                cell(
                    &mut columns[0],
                    "Ø exterior",
                    &format!("{:.2} mm", rotor.diameter_mm),
                );
                cell(&mut columns[1], "Álabes", &rotor.blade_count.to_string());
                cell(
                    &mut columns[2],
                    "Espesor",
                    &format!("{:.2} mm", rotor.thickness_mm),
                );
            });
            ui.label(
                RichText::new("Dimensionamiento manual")
                    .size(8.0)
                    .color(t.text_weak),
            );
        });
        return;
    }
    let result = &project.analysis.result;
    let geometry = project.analysis.geometry.as_ref().ok();
    let t = tokens::of(ui.ctx());
    let width = 292.0;
    let height = 128.0;
    let rect = egui::Rect::from_min_size(
        pos2(view.right() - width - 16.0, view.bottom() - height - 58.0),
        vec2(width, height),
    );
    widgets::card(ui, rect, |ui| {
        let cad_info = app
            .state
            .cad_scene
            .as_ref()
            .and_then(|scene| scene.cad_metrics().map(|m| (scene.triangle_count, m)));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(egui_phosphor::regular::FAN)
                    .size(13.0)
                    .family(FontFamily::Name(Arc::from("phosphor")))
                    .color(t.accent),
            );
            ui.label(
                RichText::new(if cad_info.is_some() {
                    "Impulsor CAD (SolidCore)"
                } else {
                    "Superficies del rodete"
                })
                .size(10.5)
                .family(FontFamily::Name(Arc::from("InterSemiBold")))
                .color(t.text),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let tri_text = match cad_info {
                    Some((tris, _)) => format!("{tris} triángulos CAD"),
                    None => format!("{} triángulos de superficie", project.triangles),
                };
                ui.label(RichText::new(tri_text).size(7.5).color(t.text_weak));
            });
        });
        let subtitle = match cad_info {
            Some((_, (metrics, cad_ms, tess_ms))) => format!(
                "Eje Z · Ø {:.2} mm · eje Ø {:.1} mm · CAD {:.0} ms · tes {:.1} ms",
                metrics.diameter_mm, metrics.bore_diameter_mm, cad_ms, tess_ms
            ),
            None => "Superficies hidráulicas derivadas del punto de diseño".to_string(),
        };
        ui.label(RichText::new(subtitle).size(8.0).color(t.text_weak));
        ui.add_space(6.0);
        ui.columns(3, |columns| {
            cell(
                &mut columns[0],
                "D2",
                &format!("{:.0} mm", result.d2.si * 1000.0),
            );
            cell(
                &mut columns[1],
                "D1",
                &format!("{:.0} mm", result.d1.si * 1000.0),
            );
            cell(
                &mut columns[2],
                "b2",
                &format!("{:.1} mm", result.b2.si * 1000.0),
            );
        });
        ui.add_space(3.0);
        ui.columns(3, |columns| {
            cell(
                &mut columns[0],
                "Z",
                &format!("{}", result.selection.blade_count),
            );
            cell(
                &mut columns[1],
                "β2",
                &format!("{:.1}°", result.selection.beta2_deg),
            );
            cell(
                &mut columns[2],
                "φ",
                &geometry
                    .map(|geometry| format!("{:.0}°", geometry.impeller.wrap_angle.to_degrees()))
                    .unwrap_or_else(|| "—".to_string()),
            );
        });
        ui.add_space(5.0);
        ui.separator();
        ui.add_space(2.0);
        ui.columns(3, |columns| {
            cell(
                &mut columns[0],
                "Cubo",
                &format!("Ø{:.0} mm", project.hub_diameter_mm),
            );
            cell(
                &mut columns[1],
                "Álabe",
                &format!("{:.1} mm", project.blade_thickness_mm),
            );
            cell(
                &mut columns[2],
                "Tapa",
                &format!("{:.1} mm", project.shroud_thickness_mm),
            );
        });
    });

    if app.state.perf.visible {
        show_perf_card(app, ui, rect);
    }
}

fn show_perf_card(app: &App, ui: &mut egui::Ui, spec_rect: egui::Rect) {
    let t = tokens::of(ui.ctx());
    let height = 98.0;
    let perf_rect = egui::Rect::from_min_size(
        pos2(spec_rect.left(), spec_rect.top() - height - 8.0),
        vec2(spec_rect.width(), height),
    );
    let scene = app.state.cad_scene.as_deref();
    let uploads = app.state.perf.uploads();
    let orbit_p95 = app.state.perf.orbit_p95_ms();
    let tree_p95 = app.state.perf.tree_p95_ms();
    let tris = scene.map_or(0, |s| s.triangle_count);
    let edges = scene.map_or(0, |s| s.edge_segments.len());
    let fibers = scene.map_or(0, |s| s.fibers.len());
    let mem_kb = scene.map_or(0.0, |s| s.memory_bytes() as f64 / 1024.0);

    widgets::card(ui, perf_rect, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Rendimiento · caché caliente")
                    .size(9.5)
                    .strong()
                    .color(t.text),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("GPU cargas: {uploads}"))
                        .size(8.0)
                        .color(t.accent),
                );
            });
        });
        ui.add_space(4.0);
        ui.columns(2, |columns| {
            let orbit_text = orbit_p95.map_or_else(|| "—".to_string(), |ms| format!("{ms:.1} ms"));
            let tree_text = tree_p95.map_or_else(|| "—".to_string(), |ms| format!("{ms:.1} ms"));
            cell(&mut columns[0], "Órbita p95", &orbit_text);
            cell(&mut columns[1], "Árbol p95", &tree_text);
        });
        ui.add_space(3.0);
        ui.columns(3, |columns| {
            cell(&mut columns[0], "Tris", &tris.to_string());
            cell(&mut columns[1], "Aristas", &edges.to_string());
            cell(&mut columns[2], "RAM", &format!("{mem_kb:.0} KB"));
        });
        ui.add_space(3.0);
        ui.label(
            RichText::new(format!(
                "Meta ≤ 16.7 ms órbita · ≤ 50 ms árbol · {fibers} fibras · corona {}%",
                (app.state.shroud_opacity * 100.0).round() as u32
            ))
            .size(7.5)
            .color(t.text_weak),
        );
    });
}

fn cell(ui: &mut egui::Ui, label: &str, value: &str) {
    let t = tokens::of(ui.ctx());
    let mut job = LayoutJob::default();
    job.append(
        label,
        0.0,
        TextFormat {
            font_id: FontId::new(7.5, FontFamily::Proportional),
            color: t.text_weak,
            ..Default::default()
        },
    );
    job.append(
        "  ",
        0.0,
        TextFormat {
            font_id: FontId::new(7.5, FontFamily::Proportional),
            color: t.text_weak,
            ..Default::default()
        },
    );
    job.append(
        value,
        0.0,
        TextFormat {
            font_id: FontId::new(9.5, FontFamily::Name(Arc::from("InterSemiBold"))),
            color: t.text,
            ..Default::default()
        },
    );
    ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
}
