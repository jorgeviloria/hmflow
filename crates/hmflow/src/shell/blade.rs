//! Editor del álabe: β por fibra, tramo plano y metal.

use eframe::egui;
use egui::{Color32, FontId, Margin, RichText, Sense, Stroke, pos2, vec2};

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    if !app.state.blade_open {
        return;
    }
    let t = tokens::of(ctx);
    let Some(workspace) = &app.state.project else {
        app.state.blade_open = false;
        return;
    };
    let result = &workspace.analysis.result;
    let summary = format!(
        "Z {} · β2 {:.1}° · D2 {:.0} mm",
        result.selection.blade_count,
        result.selection.beta2_deg,
        result.d2.si * 1000.0
    );
    let mut edits = app.state.blade_edits.clone();
    let errors = app.state.blade_errors.clone();
    let preview = app.state.blade_preview.clone().unwrap_or_default();
    let mut close = false;
    let mut reset = false;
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
    egui::Modal::new(egui::Id::unique("hmflow_blade_modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(780.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Álabe β(r)")
                            .size(20.0)
                            .family(egui::FontFamily::Name(std::sync::Arc::from(
                                "InterSemiBold",
                            )))
                            .color(t.text),
                    );
                    ui.label(RichText::new(summary).size(10.0).color(t.text_weak));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, egui_phosphor::regular::X, "Cerrar").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            chart(ui, vec2(ui.available_width(), 190.0), &preview, t);
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .id_salt("hmflow_blade_scroll")
                .max_height(300.0)
                .show(ui, |ui| {
                    section(ui, "Desviación de β · vista media", t);
                    field_pair(
                        ui,
                        ("Manija 1", "grados · vacío = recta", &mut edits.beta_bow1),
                        ("Manija 2", "grados · vacío = recta", &mut edits.beta_bow2),
                    );
                    section(ui, "Desviación propia por fibra", t);
                    field_pair(
                        ui,
                        ("Cubo 1", "grados · vacío = media", &mut edits.beta_bow1_hub),
                        ("Cubo 2", "grados · vacío = media", &mut edits.beta_bow2_hub),
                    );
                    field_pair(
                        ui,
                        (
                            "Tapa 1",
                            "grados · vacío = media",
                            &mut edits.beta_bow1_shroud,
                        ),
                        (
                            "Tapa 2",
                            "grados · vacío = media",
                            &mut edits.beta_bow2_shroud,
                        ),
                    );
                    section(ui, "Tramo plano", t);
                    field_pair(
                        ui,
                        ("En el ataque", "fracción 0–1", &mut edits.beta_hold1),
                        ("En la salida", "fracción 0–1", &mut edits.beta_hold2),
                    );
                    section(ui, "Metal", t);
                    field_pair(
                        ui,
                        (
                            "Espesor en el cubo",
                            "mm · vacío = nominal",
                            &mut edits.thickness_hub,
                        ),
                        (
                            "Espesor en la tapa",
                            "mm · vacío = nominal",
                            &mut edits.thickness_shroud,
                        ),
                    );
                    field_pair(
                        ui,
                        (
                            "Desmoldeo",
                            "grados · vacío = sin desmoldeo",
                            &mut edits.draft_angle,
                        ),
                        (
                            "Radio de salida del cubo",
                            "mm · solo nq > 40",
                            &mut edits.outlet_hub_radius,
                        ),
                    );
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Abscisa de β").size(10.0).color(t.text));
                        egui::ComboBox::from_id_salt("hmflow_blade_abscissa")
                            .selected_text(abscissa_label(&edits.beta_abscissa))
                            .show_ui(ui, |ui| {
                                for (value, label) in [
                                    ("", "Automática"),
                                    ("radius", "Radio"),
                                    ("arc", "Arco meridional"),
                                    ("conformal", "Conforme m"),
                                ] {
                                    ui.selectable_value(
                                        &mut edits.beta_abscissa,
                                        value.to_string(),
                                        label,
                                    );
                                }
                            });
                    });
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
                        egui::Button::new(
                            RichText::new("Volver a automático")
                                .size(10.0)
                                .color(t.text),
                        )
                        .fill(t.panel_alt)
                        .stroke(Stroke::new(1.0, t.border))
                        .corner_radius(6.0)
                        .min_size(vec2(148.0, 30.0)),
                    )
                    .clicked()
                {
                    reset = true;
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("Vista previa").size(10.0).color(t.text))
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
            ui.add_space(2.0);
            ui.label(
                RichText::new(
                    "La vista previa calcula el 1D con estas cajas. Aplicar escribe el .hmf y \
                     regenera las superficies; deshacer lo revierte.",
                )
                .size(8.5)
                .color(t.text_weak),
            );
        });

    app.state.blade_edits = edits;
    if close {
        app.state.blade_open = false;
    } else if reset {
        app.state.reset_blade();
    } else if preview_clicked {
        app.state.preview_blade();
    } else if apply {
        app.state.apply_blade();
    }
}

fn chart(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    curves: &[(String, Vec<[f64; 2]>)],
    t: &tokens::Tokens,
) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, t.panel_alt);
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 44.0, rect.top() + 12.0),
        pos2(rect.right() - 12.0, rect.bottom() - 22.0),
    );
    if curves.is_empty() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Sin vista previa",
            FontId::proportional(11.0),
            t.text_weak,
        );
        return;
    }
    let mut x_min = f64::INFINITY;
    let mut x_max = f64::NEG_INFINITY;
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    for (_, points) in curves {
        for point in points {
            x_min = x_min.min(point[0]);
            x_max = x_max.max(point[0]);
            y_min = y_min.min(point[1]);
            y_max = y_max.max(point[1]);
        }
    }
    if !x_min.is_finite() || !y_min.is_finite() {
        return;
    }
    if (y_max - y_min).abs() < 1.0e-6 {
        y_min -= 1.0;
        y_max += 1.0;
    }
    let pad = (y_max - y_min) * 0.1;
    y_min -= pad;
    y_max += pad;
    let map_x =
        |value: f64| plot.left() as f64 + (value - x_min) / (x_max - x_min) * plot.width() as f64;
    let map_y = |value: f64| {
        plot.bottom() as f64 - (value - y_min) / (y_max - y_min) * plot.height() as f64
    };
    for index in 0..=3 {
        let fraction = index as f32 / 3.0;
        let x = plot.left() + plot.width() * fraction;
        let y = plot.top() + plot.height() * fraction;
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0, t.grid),
        );
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, t.grid),
        );
        let value = y_max - (y_max - y_min) * fraction as f64;
        painter.text(
            pos2(plot.left() - 6.0, y),
            egui::Align2::RIGHT_CENTER,
            format!("{value:.1}"),
            FontId::proportional(8.0),
            t.text_weak,
        );
    }
    for index in 0..=2 {
        let fraction = index as f64 / 2.0;
        let value = x_min + (x_max - x_min) * fraction;
        painter.text(
            pos2(map_x(value) as f32, plot.bottom() + 5.0),
            egui::Align2::CENTER_TOP,
            format!("{value:.0}"),
            FontId::proportional(8.0),
            t.text_weak,
        );
    }
    for (label, points) in curves {
        if points.len() < 2 {
            continue;
        }
        let color = curve_color(label, t);
        let line: Vec<egui::Pos2> = points
            .iter()
            .map(|point| pos2(map_x(point[0]) as f32, map_y(point[1]) as f32))
            .collect();
        painter.add(egui::Shape::line(line, Stroke::new(1.6, color)));
    }
    painter.text(
        pos2(plot.left() + 6.0, plot.top() + 6.0),
        egui::Align2::LEFT_TOP,
        "β (°)",
        FontId::proportional(9.0),
        t.text_weak,
    );
    painter.text(
        pos2(plot.right() - 6.0, plot.bottom() - 6.0),
        egui::Align2::RIGHT_BOTTOM,
        "r (mm)",
        FontId::proportional(9.0),
        t.text_weak,
    );
    let mut x = plot.left();
    for (label, points) in curves {
        if points.is_empty() {
            continue;
        }
        let color = curve_color(label, t);
        painter.text(
            pos2(x, rect.top() + 4.0),
            egui::Align2::LEFT_TOP,
            format!("■ {label}"),
            FontId::proportional(8.5),
            color,
        );
        x += 74.0;
    }
}

fn curve_color(label: &str, t: &tokens::Tokens) -> Color32 {
    match label {
        "Cubo" => t.copper,
        "Tapa" => t.text_weak,
        _ => t.accent,
    }
}

fn abscissa_label(value: &str) -> &'static str {
    match value.trim() {
        "radius" => "Radio",
        "arc" => "Arco meridional",
        "conformal" => "Conforme m",
        _ => "Automática",
    }
}

fn section(ui: &mut egui::Ui, title: &str, t: &tokens::Tokens) {
    ui.add_space(4.0);
    ui.label(
        RichText::new(title)
            .size(10.5)
            .family(egui::FontFamily::Name(std::sync::Arc::from(
                "InterSemiBold",
            )))
            .color(t.accent),
    );
    ui.add_space(2.0);
}

fn field_pair(
    ui: &mut egui::Ui,
    left: (&str, &str, &mut String),
    right: (&str, &str, &mut String),
) {
    ui.columns(2, |columns| {
        field(&mut columns[0], left.0, left.1, left.2);
        field(&mut columns[1], right.0, right.1, right.2);
    });
    ui.add_space(2.0);
}

fn field(ui: &mut egui::Ui, label: &str, hint: &str, value: &mut String) {
    let t = tokens::of(ui.ctx());
    ui.label(RichText::new(label).size(9.5).color(t.text));
    egui::Frame::new()
        .fill(t.panel_alt)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(4.0)
        .inner_margin(Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(value)
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .hint_text("auto")
                    .font(egui::FontId::proportional(10.0)),
            );
        });
    ui.label(RichText::new(hint).size(8.0).color(t.text_weak));
}
