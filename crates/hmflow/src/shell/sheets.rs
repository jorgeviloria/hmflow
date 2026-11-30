//! Modales de parámetros. El visor no se mueve: las superficies siguen detrás.

use std::sync::Arc;

use eframe::egui;
use egui::{Align, Color32, FontFamily, Margin, RichText, Stroke, vec2};
use egui_phosphor::regular;

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    if app.state.impeller_open {
        show_impeller(app, ctx);
    } else if app.state.results_open {
        show_results(app, ctx);
    }
}

fn show_impeller(app: &mut App, ctx: &egui::Context) {
    let t = tokens::of(ctx);
    let summary = app.state.project.as_ref().map(|project| {
        let result = &project.analysis.result;
        format!(
            "Ahora: Z {} · β2 {:.1}° · D2 {:.0} mm · b2 {:.1} mm",
            result.selection.blade_count,
            result.selection.beta2_deg,
            result.d2.si * 1000.0,
            result.b2.si * 1000.0
        )
    });
    let errors = app.state.impeller_errors.clone();
    let mut blades = app.state.impeller_blades.clone();
    let mut beta = app.state.impeller_beta.clone();
    let mut apply = false;
    let mut automatic = false;
    let mut close = false;

    modal(ctx, "hmflow_impeller_modal", 440.0, |ui| {
        header(
            ui,
            "Rodete",
            "Vacío significa que lo elige el motor. Al aceptar, las superficies se regeneran.",
            &mut close,
        );
        if let Some(summary) = &summary {
            ui.label(RichText::new(summary).size(10.0).color(t.text));
            ui.add_space(8.0);
        }
        field(
            ui,
            "Número de álabes Z",
            "3–12 · vacío = automático",
            &mut blades,
        );
        field(ui, "Ángulo de salida β2", "grados · 15–45", &mut beta);
        if !errors.is_empty() {
            for error in &errors {
                ui.label(RichText::new(error).size(9.5).color(t.error));
            }
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new(RichText::new("Automático").size(10.5).color(t.text))
                        .fill(t.panel_alt)
                        .stroke(Stroke::new(1.0, t.border))
                        .corner_radius(6.0)
                        .min_size(vec2(104.0, 30.0)),
                )
                .clicked()
            {
                automatic = true;
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Regenerar").strong().color(Color32::WHITE),
                        )
                        .fill(t.accent)
                        .corner_radius(6.0)
                        .min_size(vec2(110.0, 30.0)),
                    )
                    .clicked()
                {
                    apply = true;
                }
            });
        });
    });

    app.state.impeller_blades = blades;
    app.state.impeller_beta = beta;
    if close {
        app.state.impeller_open = false;
    } else if automatic {
        app.state.impeller_blades.clear();
        app.state.impeller_beta.clear();
        app.state.apply_impeller_locks("", "");
    } else if apply {
        let blades = app.state.impeller_blades.clone();
        let beta = app.state.impeller_beta.clone();
        app.state.apply_impeller_locks(&blades, &beta);
    }
}

fn show_results(app: &mut App, ctx: &egui::Context) {
    let t = tokens::of(ctx);
    let lines = app.state.project.as_ref().map(|project| {
        let result = &project.analysis.result;
        let throat = result
            .model_volute
            .as_ref()
            .map(|volute| format!("{:.0} mm", volute.throat_diameter.si * 1000.0))
            .unwrap_or_else(|| "—".to_string());
        let mut rows = vec![
            format!(
                "D2 {:.0} mm · Z {} · β2 {:.1}° · b2 {:.1} mm",
                result.d2.si * 1000.0,
                result.selection.blade_count,
                result.selection.beta2_deg,
                result.b2.si * 1000.0
            ),
            format!(
                "η {:.1} % · NPSHr {:.2} m · P eje {:.1} kW",
                result.eta * 100.0,
                result.npshr_design.si,
                result.p_shaft.si / 1000.0
            ),
            format!(
                "Voluta calculada · ancho {:.0} mm · garganta {throat}",
                result.volute.width.si * 1000.0
            ),
            format!("{} triángulos de superficie", project.triangles),
        ];
        for warning in project.warnings().into_iter().take(4) {
            rows.push(warning);
        }
        rows
    });
    let mut close = false;
    let mut point = false;
    let mut impeller = false;
    let mut curves = false;

    modal(ctx, "hmflow_results_modal", 460.0, |ui| {
        header(
            ui,
            "Resultados",
            "La voluta ya sale del cálculo. Su superficie todavía no está en el visor.",
            &mut close,
        );
        if let Some(lines) = &lines {
            for line in lines {
                ui.label(RichText::new(line).size(11.0).color(t.text));
                ui.add_space(3.0);
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .button(RichText::new("Editar punto").size(11.0))
                .clicked()
            {
                point = true;
            }
            if ui
                .button(RichText::new("Ajustar rodete").size(11.0))
                .clicked()
            {
                impeller = true;
            }
            if ui.button(RichText::new("Ver curvas").size(11.0)).clicked() {
                curves = true;
            }
        });
    });

    if close {
        app.state.results_open = false;
    } else if point {
        app.state.open_point_modal();
    } else if impeller {
        app.state.open_impeller();
    } else if curves {
        app.state.open_curves();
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

fn header(ui: &mut egui::Ui, title: &str, subtitle: &str, close: &mut bool) {
    let t = tokens::of(ui.ctx());
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(title)
                    .size(20.0)
                    .family(FontFamily::Name(Arc::from("InterSemiBold")))
                    .color(t.text),
            );
            ui.label(RichText::new(subtitle).size(10.0).color(t.text_weak));
        });
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if widgets::icon_button(ui, regular::X, "Cerrar").clicked() {
                *close = true;
            }
        });
    });
    ui.add_space(10.0);
}

fn field(ui: &mut egui::Ui, label: &str, unit: &str, value: &mut String) {
    let t = tokens::of(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(10.0).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(unit).size(8.0).color(t.text_weak));
        });
    });
    ui.add(
        egui::TextEdit::singleline(value)
            .desired_width(f32::INFINITY)
            .font(egui::FontId::proportional(13.0)),
    );
    ui.add_space(8.0);
}
