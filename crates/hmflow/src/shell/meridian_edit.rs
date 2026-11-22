//! Campos del corte meridional, compartidos por el croquis y su inspector.

use eframe::egui;
use egui::{Margin, RichText, Stroke};

use hm_project::{MeridianEdge, MeridianWall};

use crate::kit::tokens;
use crate::project::{MeridianExtent, MeridianForm, MeridianShape};

pub(crate) fn form_fields(ui: &mut egui::Ui, form: &mut MeridianForm) {
    let t = tokens::of(ui.ctx());
    field(
        ui,
        "Diámetro de cubo dH",
        "mm · vacío = 1D",
        &mut form.hub_diameter,
    );
    field(
        ui,
        "Borde de ataque en la tapa",
        "0–0,9 · vacío = ojo",
        &mut form.edge_shroud,
    );
    field(
        ui,
        "Borde de ataque en el cubo",
        "0–0,9 · vacío = criterio S",
        &mut form.edge_hub,
    );
    ui.horizontal(|ui| {
        ui.label(RichText::new("Acoplamiento").size(10.0).color(t.text));
        egui::ComboBox::from_id_salt("hmflow_meridian_extent")
            .selected_text(form.edge_extent.label())
            .show_ui(ui, |ui| {
                for candidate in MeridianExtent::ALL {
                    ui.selectable_value(&mut form.edge_extent, candidate, candidate.label());
                }
            });
    });
    field(
        ui,
        "Diferencia de los extremos",
        "mm · tapa − cubo",
        &mut form.edge_extent_delta,
    );
    ui.horizontal(|ui| {
        ui.label(RichText::new("Forma del borde").size(10.0).color(t.text));
        egui::ComboBox::from_id_salt("hmflow_meridian_shape")
            .selected_text(form.edge_shape.label())
            .show_ui(ui, |ui| {
                for candidate in MeridianShape::ALL {
                    ui.selectable_value(&mut form.edge_shape, candidate, candidate.label());
                }
            });
    });
    ui.add_space(6.0);
    egui::CollapsingHeader::new(RichText::new("Tapa delantera").size(10.5).color(t.text))
        .id_salt("hmflow_meridian_shroud")
        .show(ui, |ui| wall_fields(ui, &mut form.shroud));
    egui::CollapsingHeader::new(RichText::new("Tapa trasera").size(10.5).color(t.text))
        .id_salt("hmflow_meridian_hub")
        .show(ui, |ui| wall_fields(ui, &mut form.hub));
    egui::CollapsingHeader::new(
        RichText::new("Borde de ataque · Bézier")
            .size(10.5)
            .color(t.text),
    )
    .id_salt("hmflow_meridian_edge")
    .show(ui, |ui| edge_fields(ui, &mut form.edge));
}

fn wall_fields(ui: &mut egui::Ui, wall: &mut MeridianWall) {
    field(ui, "P2 · z", "mm · con el flujo", &mut wall.p2_z);
    field(ui, "P2 · r", "mm · radio", &mut wall.p2_r);
    field(
        ui,
        "Ángulo de inicio",
        "grados · −90 a 90",
        &mut wall.start_angle_deg,
    );
    field(ui, "Longitud de inicio", "mm", &mut wall.start_length);
    field(
        ui,
        "Ángulo final",
        "grados · −90 a 90",
        &mut wall.end_angle_deg,
    );
    field(ui, "Longitud final", "mm", &mut wall.end_length);
}

fn edge_fields(ui: &mut egui::Ui, edge: &mut MeridianEdge) {
    field(ui, "P2 a lo largo", "0–1 de la cuerda", &mut edge.p2_along);
    field(ui, "P2 separado", "mm · con signo", &mut edge.p2_offset);
    field(
        ui,
        "Ángulo de inicio",
        "grados · −90 a 90",
        &mut edge.start_angle_deg,
    );
    field(ui, "Longitud de inicio", "mm", &mut edge.start_length);
    field(
        ui,
        "Ángulo final",
        "grados · −90 a 90",
        &mut edge.end_angle_deg,
    );
    field(ui, "Longitud final", "mm", &mut edge.end_length);
}

fn field(ui: &mut egui::Ui, label: &str, hint: &str, value: &mut String) {
    let t = tokens::of(ui.ctx());
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(label).size(10.0).color(t.text));
            ui.label(RichText::new(hint).size(8.5).color(t.text_weak));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::Frame::new()
                .fill(t.panel_alt)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(4.0)
                .inner_margin(Margin::symmetric(6, 3))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .frame(egui::Frame::NONE)
                            .desired_width(132.0)
                            .hint_text("auto")
                            .font(egui::FontId::proportional(10.0)),
                    );
                });
        });
    });
    ui.add_space(3.0);
}
