//! Formulario de nuevo proyecto y modal del punto de diseño.

use std::sync::Arc;

use eframe::egui;
use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, FontFamily, FontId, Key, Margin, RichText, Stroke, StrokeKind, vec2};
use egui_phosphor::regular;

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show_panel(app: &mut App, ui: &mut egui::Ui, view: egui::Rect) {
    let Some(form) = app.state.form.as_mut() else {
        return;
    };
    let t = tokens::of(ui.ctx());
    let errors = &app.state.form_errors;
    let width = (view.width() - 32.0).min(660.0);
    let height = (view.height() - 24.0).min(468.0);
    let rect = egui::Rect::from_center_size(view.center(), vec2(width, height));
    let mut generate = false;
    let mut cancel = false;
    widgets::card(ui, rect, |ui| {
        egui::Frame::new().inner_margin(Margin::same(14)).show(ui, |ui| {
            let body_height = (ui.available_height() - 55.0).max(0.0);
            egui::ScrollArea::vertical()
                .id_salt("hmflow_new_project_scroll")
                .max_height(body_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.label(RichText::new("Nuevo proyecto").size(26.0).strong());
                    ui.label(RichText::new("Define las condiciones de operación de la bomba.").size(13.0).color(t.text_weak));
                    ui.add_space(14.0);
                    ui.label(RichText::new("Punto de operación").size(15.0).strong());
                    ui.add_space(5.0);
                    field_pair(ui,
                        |ui| { design_field(ui, "Caudal Q", "m³/h", "", &mut form.q); },
                        |ui| { design_field(ui, "Altura H", "m", "", &mut form.h); });
                    ui.add_space(8.0);
                    field_pair(ui,
                        |ui| { design_field(ui, "Velocidad n", "rpm", "", &mut form.n); },
                        |ui| { design_field(ui, "NPSHa", "m", "Opcional", &mut form.npsha)
                            .on_hover_text("Altura neta positiva de aspiración disponible. Puedes dejar el campo vacío."); });
                    ui.add_space(13.0);
                    ui.separator();
                    ui.add_space(7.0);
                    field_pair(ui, |ui| {
                        ui.label(RichText::new("Fluido").size(15.0).strong());
                        ui.label(RichText::new("Agua líquida").size(13.0).color(t.text_weak));
                    }, |ui| { design_field(ui, "Temperatura", "°C", "", &mut form.temperature)
                        .on_hover_text("Temperatura del agua entre 0 y 150 °C."); });
                    if !errors.is_empty() {
                        ui.add_space(9.0);
                        ui.label(RichText::new("Revisa los datos del proyecto").strong().color(t.error));
                        for error in errors {
                            ui.label(RichText::new(error).size(13.0).color(t.error));
                        }
                    }
                });
            ui.separator();
            ui.add_space(7.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                generate = ui.add(egui::Button::new(RichText::new("Generar diseño").size(14.0).strong().color(t.on_accent))
                    .fill(t.accent).min_size(vec2(150.0, 34.0)).corner_radius(6.0)).clicked();
                cancel = ui.add(egui::Button::new(RichText::new("Cancelar").size(13.0).color(t.text_weak))
                    .frame(false).min_size(vec2(86.0, 34.0))).clicked();
            });
        });
    });
    if generate {
        app.generate();
    } else if cancel {
        app.state.close_form();
    }
}

fn design_field(
    ui: &mut egui::Ui,
    label: &str,
    unit: &str,
    hint: &str,
    value: &mut String,
) -> egui::Response {
    let t = tokens::of(ui.ctx());
    let label_id = ui
        .horizontal(|ui| {
            let id = ui.label(RichText::new(label).size(13.0)).id;
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(unit).size(12.0).color(t.text_weak));
            });
            id
        })
        .inner;
    ui.add(
        egui::TextEdit::singleline(value)
            .desired_width(f32::INFINITY)
            .hint_text(hint)
            .font(FontId::proportional(15.0))
            .margin(Margin::symmetric(9, 7)),
    )
    .labelled_by(label_id)
}

pub(crate) fn show_modal(app: &mut App, ctx: &egui::Context) {
    if !app.state.point_modal {
        return;
    }
    if ctx.input(|input| input.key_pressed(Key::Escape)) {
        app.state.close_form();
        return;
    }
    let Some(mut form) = app.state.form.take() else {
        app.state.point_modal = false;
        return;
    };
    let errors = app.state.form_errors.clone();
    let metrics = app.state.metrics();
    let warnings = app.state.warnings().into_iter().take(3).collect::<Vec<_>>();
    let t = tokens::of(ctx);
    let mut generate = false;
    let mut cancel = false;

    let frame = egui::Frame::new()
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(12.0)
        .inner_margin(Margin::same(20))
        .shadow(egui::epaint::Shadow {
            offset: [0, 18],
            blur: 42,
            spread: 0,
            color: Color32::from_black_alpha(150),
        });
    egui::Modal::new(egui::Id::unique("hmflow_point_modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(468.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Punto de diseño")
                            .size(20.0)
                            .family(FontFamily::Name(Arc::from("InterSemiBold")))
                            .color(t.text),
                    );
                    ui.label(
                        RichText::new("Edita el punto y el motor recalcula la bomba completa.")
                            .size(10.0)
                            .color(t.text_weak),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, regular::X, "Cerrar").clicked() {
                        cancel = true;
                    }
                });
            });
            ui.add_space(10.0);
            if !metrics.is_empty() {
                metrics_row(ui, &metrics);
                ui.add_space(12.0);
            }
            ui.separator();
            ui.add_space(10.0);
            field_pair(
                ui,
                |ui| field(ui, "Caudal Q", "m³/h", &mut form.q),
                |ui| field(ui, "Altura H", "m", &mut form.h),
            );
            field_pair(
                ui,
                |ui| field(ui, "Velocidad n", "rpm", &mut form.n),
                |ui| field(ui, "NPSHa", "m · opcional", &mut form.npsha),
            );
            field(ui, "Temperatura del agua", "°C", &mut form.temperature);
            if !errors.is_empty() {
                error_card(ui, &errors);
                ui.add_space(6.0);
            }
            if !warnings.is_empty() {
                warning_card(ui, &warnings);
                ui.add_space(6.0);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("ψ, φ y β2 según Gülich; ηv y NPSH3 del motor auditado.")
                        .size(8.5)
                        .color(t.text_weak),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let recompute =
                        egui::Button::new(RichText::new("Recalcular").strong().color(t.on_accent))
                            .fill(t.accent)
                            .corner_radius(6.0)
                            .min_size(vec2(116.0, 30.0));
                    if ui.add(recompute).clicked() {
                        generate = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Cancelar").size(10.5).color(t.text))
                                .fill(t.panel_alt)
                                .stroke(Stroke::new(1.0, t.border))
                                .corner_radius(6.0)
                                .min_size(vec2(92.0, 30.0)),
                        )
                        .clicked()
                    {
                        cancel = true;
                    }
                });
            });
        });

    app.state.form = Some(form);
    app.state.form_errors = errors;
    if generate {
        app.generate();
    } else if cancel {
        app.state.close_form();
    }
}

fn field(ui: &mut egui::Ui, label: &str, unit: &str, value: &mut String) {
    let t = tokens::of(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(9.5).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(unit).size(8.0).color(t.text_weak));
        });
    });
    let frame = egui::Frame::new()
        .fill(t.panel_alt)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(6.0)
        .inner_margin(Margin::symmetric(8, 5));
    let response = frame.show(ui, |ui| {
        let width = ui.available_width();
        ui.add(
            egui::TextEdit::singleline(value)
                .frame(egui::Frame::NONE)
                .desired_width(width)
                .font(FontId::new(12.5, FontFamily::Proportional))
                .margin(Margin::same(0)),
        )
    });
    if response.inner.has_focus() {
        ui.painter().rect_stroke(
            response.response.rect,
            6.0,
            Stroke::new(1.0, t.accent),
            StrokeKind::Inside,
        );
    }
    ui.add_space(5.0);
}

fn field_pair(
    ui: &mut egui::Ui,
    left: impl FnOnce(&mut egui::Ui),
    right: impl FnOnce(&mut egui::Ui),
) {
    ui.spacing_mut().item_spacing.x = 14.0;
    ui.columns(2, |columns| {
        left(&mut columns[0]);
        right(&mut columns[1]);
    });
}

fn metrics_row(ui: &mut egui::Ui, metrics: &[(String, String)]) {
    let t = tokens::of(ui.ctx());
    egui::Frame::new()
        .fill(t.background)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            for row in metrics.chunks(3) {
                ui.columns(3, |columns| {
                    for (index, (label, value)) in row.iter().enumerate() {
                        let ui = &mut columns[index];
                        ui.label(RichText::new(label).size(8.0).color(t.text_weak));
                        let mut job = LayoutJob::default();
                        job.append(
                            value,
                            0.0,
                            TextFormat {
                                font_id: FontId::new(
                                    13.5,
                                    FontFamily::Name(Arc::from("InterSemiBold")),
                                ),
                                color: t.text,
                                ..Default::default()
                            },
                        );
                        ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
                    }
                });
                ui.add_space(8.0);
            }
        });
}

fn error_card(ui: &mut egui::Ui, errors: &[String]) {
    let t = tokens::of(ui.ctx());
    egui::Frame::new()
        .fill(t.error.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, t.error.gamma_multiply(0.55)))
        .corner_radius(6.0)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            for error in errors {
                ui.label(RichText::new(error).size(9.0).color(t.error));
            }
        });
}

fn warning_card(ui: &mut egui::Ui, warnings: &[String]) {
    let t = tokens::of(ui.ctx());
    egui::Frame::new()
        .fill(t.warn.gamma_multiply(0.10))
        .stroke(Stroke::new(1.0, t.warn.gamma_multiply(0.45)))
        .corner_radius(6.0)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.label(
                RichText::new(if warnings.len() == 1 {
                    "1 aviso del motor".to_string()
                } else {
                    format!("{} avisos del motor", warnings.len())
                })
                .size(8.5)
                .color(t.warn),
            );
            for warning in warnings {
                ui.label(RichText::new(warning).size(8.0).color(t.warn));
            }
        });
}
