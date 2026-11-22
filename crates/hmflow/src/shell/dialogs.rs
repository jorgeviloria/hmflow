//! Avisos de archivo y confirmación de cambios sin guardar.

use eframe::egui;
use egui::{Color32, Margin, RichText, Stroke, vec2};

use crate::app::App;
use crate::kit::tokens;

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    pending(app, ctx);
    error(app, ctx);
}

fn error(app: &mut App, ctx: &egui::Context) {
    let Some(error) = app.state.error.take() else {
        return;
    };
    let t = tokens::of(ctx);
    let mut close = false;
    modal(ctx, "hmflow_error_modal", 520.0, |ui| {
        ui.label(
            RichText::new(&error.title)
                .size(18.0)
                .strong()
                .color(t.text),
        );
        ui.add_space(4.0);
        ui.label(RichText::new(&error.message).size(10.5).color(t.text_weak));
        if !error.diagnostics.is_empty() {
            ui.add_space(10.0);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .id_salt("hmflow_error_scroll")
                .show(ui, |ui| {
                    for diagnostic in &error.diagnostics {
                        let color = match diagnostic.severity {
                            hm_core::Severity::Info => t.text_weak,
                            hm_core::Severity::Warning => t.warn,
                            hm_core::Severity::Error | hm_core::Severity::Blocking => t.error,
                        };
                        ui.label(
                            RichText::new(format!("{} · {}", diagnostic.code, diagnostic.message))
                                .size(10.0)
                                .color(color),
                        );
                        if let Some(hint) = &diagnostic.hint {
                            ui.label(RichText::new(hint).size(9.0).color(t.text_weak));
                        }
                        ui.add_space(3.0);
                    }
                });
        }
        ui.add_space(12.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new(RichText::new("Cerrar").strong().color(Color32::WHITE))
                        .fill(t.accent)
                        .corner_radius(6.0)
                        .min_size(vec2(96.0, 30.0)),
                )
                .clicked()
            {
                close = true;
            }
        });
    });
    if !close {
        app.state.error = Some(error);
    }
}

fn pending(app: &mut App, ctx: &egui::Context) {
    let Some(action) = app.state.pending.clone() else {
        return;
    };
    let t = tokens::of(ctx);
    let mut save = false;
    let mut discard = false;
    let mut cancel = false;
    let detail = match action {
        crate::state::Pending::Open | crate::state::Pending::OpenPath(_) => {
            "Abrir otro proyecto descarta el actual."
        }
        crate::state::Pending::Sample(_) => "Cargar un ejemplo descarta el proyecto actual.",
        crate::state::Pending::Quit => "Cerrar la ventana descarta el proyecto actual.",
    };
    modal(ctx, "hmflow_pending_modal", 480.0, |ui| {
        ui.label(
            RichText::new("Cambios sin guardar")
                .size(18.0)
                .strong()
                .color(t.text),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("{detail} Puedes guardarlo antes de continuar."))
                .size(10.5)
                .color(t.text_weak),
        );
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new("Guardar y continuar")
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(t.accent)
                    .corner_radius(6.0)
                    .min_size(vec2(160.0, 30.0)),
                )
                .clicked()
            {
                save = true;
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("Descartar").size(10.5).color(t.error))
                        .fill(t.panel_alt)
                        .stroke(Stroke::new(1.0, t.border))
                        .corner_radius(6.0)
                        .min_size(vec2(96.0, 30.0)),
                )
                .clicked()
            {
                discard = true;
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
                cancel = true;
            }
        });
    });
    if save {
        app.state.save_then_pending(ctx);
    } else if discard {
        app.state.continue_pending(ctx);
    } else if cancel {
        app.state.cancel_pending();
    }
}

fn modal(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    let t = tokens::of(ctx);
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
    egui::Modal::new(egui::Id::unique(id))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width);
            add(ui);
        });
}
