//! Campos del corte meridional, compartidos por el croquis y su inspector.

use eframe::egui;
use egui::{Margin, RichText, Stroke};

use hm_design::meridian::MeridionalModel;
use hm_project::{MeridianEdge, MeridianWall};

use crate::kit::tokens;
use crate::project::{MeridianExtent, MeridianForm, MeridianShape};

pub(crate) fn form_fields(
    ui: &mut egui::Ui,
    form: &mut MeridianForm,
    model: Option<&MeridionalModel>,
) {
    let t = tokens::of(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(RichText::new("Edición del canal").size(10.0).color(t.text));
        egui::ComboBox::from_id_salt("hmflow_meridian_mode")
            .selected_text(if form.centerline.enabled {
                "Línea central y ley de áreas"
            } else {
                "Paredes de cubo y tapa"
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut form.centerline.enabled,
                    false,
                    "Paredes de cubo y tapa",
                );
                ui.selectable_value(
                    &mut form.centerline.enabled,
                    true,
                    "Línea central y ley de áreas",
                );
            });
    });
    let d1i_ref = model.map(|m| format!("{:.1}", m.params.d1i));
    field_ref(
        ui,
        "Diámetro de cubo dH",
        "mm",
        d1i_ref,
        &mut form.hub_diameter,
    );
    let ze_ref = model.map(|m| format!("{:.1}", m.params.auto_z_e));
    field_ref(
        ui,
        "Longitud axial zE",
        "mm",
        ze_ref,
        &mut form.axial_length,
    );
    if form.centerline.enabled {
        field(
            ui,
            "Desplazamiento axial Δz",
            "mm · a mitad del canal",
            &mut form.centerline.offset_z,
        );
        field(
            ui,
            "Desplazamiento radial Δr",
            "mm · a mitad del canal",
            &mut form.centerline.offset_r,
        );
        let stations = model
            .filter(|model| model.params.centerline.is_some())
            .map(|model| model.channel_from(0.0, 0.0));
        for (i, value) in form.centerline.area_percent.iter_mut().enumerate() {
            let label = format!("Área al {} % del canal base", 25 * (i + 1));
            let hint = stations.as_ref().map_or_else(
                || "% · base = 100".to_string(),
                |stations| {
                    let area = stations[(stations.len() - 1) * (i + 1) / 4].area;
                    format!("% · base {area:.0} mm²")
                },
            );
            field_ref(ui, &label, &hint, Some("100".to_string()), value);
        }
    }
    let shroud_ref = model.map(|m| format!("{:.2}", m.params.auto_edge_shroud));
    field_ref(
        ui,
        "Borde de ataque en la tapa",
        "fracción 0–0,9",
        shroud_ref,
        &mut form.edge_shroud,
    );
    let hub_ref = model.map(|m| format!("{:.2}", m.params.edge_hub));
    field_ref(
        ui,
        "Borde de ataque en el cubo",
        "fracción 0–0,9",
        hub_ref,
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
    if !form.centerline.enabled {
        egui::CollapsingHeader::new(RichText::new("Tapa delantera").size(10.5).color(t.text))
            .id_salt("hmflow_meridian_shroud")
            .show(ui, |ui| {
                wall_fields(ui, &mut form.shroud, model.map(|m| &m.params.shroud));
            });
        egui::CollapsingHeader::new(RichText::new("Tapa trasera").size(10.5).color(t.text))
            .id_salt("hmflow_meridian_hub")
            .show(ui, |ui| {
                wall_fields(ui, &mut form.hub, model.map(|m| &m.params.hub));
            });
    }
    egui::CollapsingHeader::new(
        RichText::new("Borde de ataque · Bézier")
            .size(10.5)
            .color(t.text),
    )
    .id_salt("hmflow_meridian_edge")
    .show(ui, |ui| edge_fields(ui, &mut form.edge));
}

fn wall_fields(
    ui: &mut egui::Ui,
    wall: &mut MeridianWall,
    shape: Option<&hm_design::meridian::WallShape>,
) {
    field_ref(
        ui,
        "P2 · z",
        "mm · con el flujo",
        shape.map(|s| format!("{:.1}", s.points[2][0])),
        &mut wall.p2_z,
    );
    field_ref(
        ui,
        "P2 · r",
        "mm · radio",
        shape.map(|s| format!("{:.1}", s.points[2][1])),
        &mut wall.p2_r,
    );
    field_ref(
        ui,
        "Ángulo de inicio",
        "grados · −90 a 90",
        shape.map(|s| format!("{:.1}", s.start_angle)),
        &mut wall.start_angle_deg,
    );
    field_ref(
        ui,
        "Longitud de inicio",
        "mm",
        shape.map(|s| format!("{:.1}", s.start_length)),
        &mut wall.start_length,
    );
    field_ref(
        ui,
        "Ángulo final",
        "grados · −90 a 90",
        shape.map(|s| format!("{:.1}", s.end_angle)),
        &mut wall.end_angle_deg,
    );
    field_ref(
        ui,
        "Longitud final",
        "mm",
        shape.map(|s| format!("{:.1}", s.end_length)),
        &mut wall.end_length,
    );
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
    field_ref(ui, label, hint, None, value);
}

fn field_ref(
    ui: &mut egui::Ui,
    label: &str,
    hint: &str,
    reference: Option<String>,
    value: &mut String,
) {
    let t = tokens::of(ui.ctx());
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(label).size(10.0).color(t.text));
            ui.label(RichText::new(hint).size(8.5).color(t.text_weak));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if value.trim().is_empty()
                && let Some(ref_val) = &reference
            {
                if ui
                    .add(
                        egui::Button::new(RichText::new("=").size(9.5).color(t.accent))
                            .fill(t.panel_alt)
                            .stroke(Stroke::new(1.0, t.border))
                            .corner_radius(4.0)
                            .min_size(egui::vec2(20.0, 20.0)),
                    )
                    .on_hover_text(format!("Usar valor calculado ({ref_val}) para editarlo"))
                    .clicked()
                {
                    *value = ref_val.clone();
                }
            }
            let placeholder = reference.as_deref().unwrap_or("");
            let width = if value.trim().is_empty() && reference.is_some() {
                106.0
            } else {
                132.0
            };
            egui::Frame::new()
                .fill(t.panel_alt)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(4.0)
                .inner_margin(Margin::symmetric(6, 3))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .frame(egui::Frame::NONE)
                            .desired_width(width)
                            .hint_text(placeholder)
                            .font(egui::FontId::proportional(10.0)),
                    );
                });
        });
    });
    ui.add_space(3.0);
}
