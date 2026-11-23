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
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(egui_phosphor::regular::FAN)
                    .size(13.0)
                    .family(FontFamily::Name(Arc::from("phosphor")))
                    .color(t.accent),
            );
            ui.label(
                RichText::new("Superficies del rodete")
                    .size(10.5)
                    .family(FontFamily::Name(Arc::from("InterSemiBold")))
                    .color(t.text),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} triángulos de superficie", project.triangles))
                        .size(7.5)
                        .color(t.text_weak),
                );
            });
        });
        ui.label(
            RichText::new("Superficies hidráulicas derivadas del punto de diseño")
                .size(8.0)
                .color(t.text_weak),
        );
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
