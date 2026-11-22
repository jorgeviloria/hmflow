//! Editor del corte meridional: cubo y borde de ataque.

use eframe::egui;
use egui::{Color32, Margin, RichText, Stroke, vec2};

use hm_project::{MeridianEdge, MeridianWall};

use crate::app::App;
use crate::kit::{tokens, widgets};
use crate::project::{MeridianExtent, MeridianShape};

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    if !app.state.meridian_open {
        return;
    }
    let t = tokens::of(ctx);
    if app.state.project.is_none() {
        app.state.meridian_open = false;
        return;
    }
    let mut form = app.state.meridian_form.clone();
    let errors = app.state.meridian_errors.clone();
    let preview = app
        .state
        .meridian_preview
        .clone()
        .or_else(|| app.state.meridian.clone());
    let mut close = false;
    let mut preview_clicked = false;
    let mut apply = false;

    let frame = egui::Frame::new()
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(12.0)
        .inner_margin(Margin::same(18))
        .shadow(egui::epaint::Shadow {
            offset: [0, 18],
            blur: 42,
            spread: 0,
            color: Color32::from_black_alpha(150),
        });
    egui::Modal::new(egui::Id::unique("hmflow_meridian_modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(720.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Meridiano")
                            .size(20.0)
                            .family(egui::FontFamily::Name(std::sync::Arc::from(
                                "InterSemiBold",
                            )))
                            .color(t.text),
                    );
                    ui.label(
                        RichText::new(
                            "Cubo y borde de ataque. Las tapas y los recortes esperan a la \
                             edición en la vista 2D.",
                        )
                        .size(10.0)
                        .color(t.text_weak),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, egui_phosphor::regular::X, "Cerrar").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(8.0);
            if let Some(model) = &preview {
                super::geometry::canvas(
                    ui,
                    vec2(ui.available_width(), 280.0),
                    &model.curves,
                    "z (mm)",
                    "r (mm)",
                    t,
                );
            } else {
                ui.label(
                    RichText::new("Sin vista previa. Corrige las cajas y vuelve a intentarlo.")
                        .size(10.5)
                        .color(t.text_weak),
                );
            }
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .id_salt("hmflow_meridian_scroll")
                .max_height(260.0)
                .show(ui, |ui| {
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
                                    ui.selectable_value(
                                        &mut form.edge_extent,
                                        candidate,
                                        candidate.label(),
                                    );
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
                                    ui.selectable_value(
                                        &mut form.edge_shape,
                                        candidate,
                                        candidate.label(),
                                    );
                                }
                            });
                    });
                    ui.add_space(6.0);
                    egui::CollapsingHeader::new(
                        RichText::new("Tapa delantera").size(10.5).color(t.text),
                    )
                    .id_salt("hmflow_meridian_shroud")
                    .show(ui, |ui| wall_fields(ui, &mut form.shroud));
                    egui::CollapsingHeader::new(
                        RichText::new("Tapa trasera").size(10.5).color(t.text),
                    )
                    .id_salt("hmflow_meridian_hub")
                    .show(ui, |ui| wall_fields(ui, &mut form.hub));
                    egui::CollapsingHeader::new(
                        RichText::new("Borde de ataque · Bézier")
                            .size(10.5)
                            .color(t.text),
                    )
                    .id_salt("hmflow_meridian_edge")
                    .show(ui, |ui| edge_fields(ui, &mut form.edge));
                });
            if !errors.is_empty() {
                ui.add_space(4.0);
                for error in &errors {
                    ui.label(RichText::new(error).size(9.5).color(t.error));
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Vista previa").size(10.5).color(t.text))
                            .fill(t.panel_alt)
                            .stroke(Stroke::new(1.0, t.border))
                            .corner_radius(6.0)
                            .min_size(vec2(116.0, 30.0)),
                    )
                    .clicked()
                {
                    preview_clicked = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Aplicar").strong().color(Color32::WHITE),
                            )
                            .fill(t.accent)
                            .corner_radius(6.0)
                            .min_size(vec2(108.0, 30.0)),
                        )
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Cancelar").size(10.5).color(t.text))
                                .fill(t.panel_alt)
                                .stroke(Stroke::new(1.0, t.border))
                                .corner_radius(6.0)
                                .min_size(vec2(96.0, 30.0)),
                        )
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
        });

    app.state.meridian_form = form;
    if close {
        app.state.meridian_open = false;
    } else if preview_clicked {
        app.state.preview_meridian();
    } else if apply {
        app.state.apply_meridian();
    }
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
                            .desired_width(150.0)
                            .hint_text("auto")
                            .font(egui::FontId::proportional(10.0)),
                    );
                });
        });
    });
    ui.add_space(3.0);
}
