//! Comparador de alternativas de aspiración del rodete.

use eframe::egui::{self, Align2, FontId, Margin, RichText, Sense, Stroke, pos2, vec2};
use hm_design::CURVE_RANGE;
use hm_engine::Analysis;

use crate::app::App;
use crate::aspiration::{AspirationReview, Evaluation, Limits};
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    let Some(review) = app.state.aspiration.as_mut() else {
        return;
    };
    let t = tokens::of(ctx);
    let mut close = false;
    let mut apply = false;
    let mut compare_custom = false;
    let frame = egui::Frame::new()
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(12.0)
        .inner_margin(Margin::same(20));
    egui::Modal::new(egui::Id::unique("hmflow_aspiration_modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 56.0).clamp(340.0, 870.0));
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Diseño de aspiración")
                            .size(22.0)
                            .strong()
                            .color(t.text),
                    );
                    let input = &review.baseline.input;
                    ui.label(
                        RichText::new(format!(
                            "Qd {:.1} m³/h  ·  H {:.1} m  ·  {:.0} rpm",
                            input.q.si * 3600.0,
                            input.h.si,
                            input.n.si * 60.0,
                        ))
                        .size(11.0)
                        .color(t.text_weak),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    close = widgets::icon_button(ui, egui_phosphor::regular::X, "Cerrar").clicked();
                });
            });
            ui.add_space(10.0);
            scenario(ui, review);
            ui.add_space(7.0);
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("aspiration_body")
                .max_height((ctx.content_rect().height() - 236.0).clamp(185.0, 525.0))
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    compare_custom = custom(ui, review);
                    ui.add_space(5.0);
                    match review.limits() {
                        Ok(limits) => comparison(ui, review, limits, t),
                        Err(error) => {
                            ui.label(RichText::new(error).color(t.error));
                        }
                    }
                });
            ui.add_space(5.0);
            ui.separator();
            ui.add_space(4.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_apply =
                    review.limits().is_ok() && review.selected().is_some_and(|c| c.project.is_ok());
                let button = egui::Button::new(
                    RichText::new("Aplicar alternativa")
                        .strong()
                        .color(t.background),
                )
                .fill(t.accent)
                .stroke(Stroke::NONE)
                .corner_radius(6.0)
                .min_size(vec2(144.0, 32.0));
                apply = ui.add_enabled(can_apply, button).clicked();
                close |= ui
                    .add(
                        egui::Button::new("Cerrar")
                            .frame(false)
                            .min_size(vec2(72.0, 32.0)),
                    )
                    .clicked();
            });
        });
    if close {
        app.state.aspiration = None;
    } else if apply {
        if app.state.apply_aspiration() {
            app.frame_project();
        }
    } else if compare_custom && let Some(workspace) = &app.state.project {
        review.evaluate_custom(workspace);
    }
}

fn scenario(ui: &mut egui::Ui, review: &mut AspirationReview) {
    ui.horizontal_wrapped(|ui| {
        ui.label("NPSHa (m)");
        ui.add(egui::TextEdit::singleline(&mut review.available).desired_width(65.0).hint_text("Opcional"))
            .on_hover_text("NPSH disponible supuesto constante en el intervalo. Editarlo aquí solo cambia la comparación.");
        ui.add_space(6.0);
        ui.label("NPSH₃ máx. (m)");
        ui.add(egui::TextEdit::singleline(&mut review.target).desired_width(65.0).hint_text("Opcional"))
            .on_hover_text("Objetivo para el mayor NPSH₃ de la alternativa en el intervalo.");
        ui.add_space(6.0);
        ui.label("Margen adicional");
        ui.add(egui::DragValue::new(&mut review.minimum_margin).range(0.0..=f64::INFINITY).speed(0.05).suffix(" m"))
            .on_hover_text("Reserva mínima por encima del NPSHa necesario según Gülich.");
        ui.add_space(6.0);
        ui.label("Caudal");
        let allowed = (100.0 * CURVE_RANGE.0)..=(100.0 * CURVE_RANGE.1);
        ui.add(egui::DragValue::new(&mut review.from).range(allowed.clone()).speed(0.5).suffix(" %"));
        ui.label("a");
        ui.add(egui::DragValue::new(&mut review.to).range(allowed).speed(0.5).suffix(" % de Qd"));
    });
}

fn custom(ui: &mut egui::Ui, review: &mut AspirationReview) -> bool {
    egui::CollapsingHeader::new("Alternativa personalizada")
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Ojo D₁");
                ui.add(
                    egui::DragValue::new(&mut review.eye)
                        .speed(0.1)
                        .suffix(" mm")
                        .max_decimals(3),
                );
                ui.label("Incidencia i₁");
                let (min, max) = hm_design::INCIDENCE_RANGE_DEG;
                ui.add(
                    egui::DragValue::new(&mut review.incidence)
                        .range(min..=max)
                        .speed(0.1)
                        .suffix("°"),
                );
                ui.button("Comparar").clicked()
            })
            .inner
        })
        .body_returned
        .unwrap_or(false)
}

fn comparison(
    ui: &mut egui::Ui,
    review: &mut AspirationReview,
    limits: Limits,
    t: &tokens::Tokens,
) {
    let analyses: Vec<_> = std::iter::once(Some(review.baseline.as_ref()))
        .chain(
            review
                .candidates
                .iter()
                .map(|candidate| candidate.project.as_ref().ok().map(|p| p.analysis.as_ref())),
        )
        .collect();
    let evaluations: Vec<_> = analyses
        .iter()
        .map(|analysis| analysis.map(|a| Evaluation::new(a, limits)))
        .collect();
    egui::ScrollArea::horizontal()
        .id_salt("aspiration_table_scroll")
        .show(ui, |ui| {
            egui::Grid::new("aspiration_table")
                .striped(true)
                .spacing([13.0, 7.0])
                .show(ui, |ui| {
                    for heading in [
                        "Alternativa",
                        "D₁ (mm)",
                        "i₁",
                        "NPSH₃ nominal",
                        "NPSH₃ pico",
                        "NPSHa mín.",
                        "Margen",
                        "ηd",
                        "Objetivo",
                    ] {
                        ui.label(RichText::new(heading).strong().size(11.0).color(t.text));
                    }
                    ui.end_row();
                    for (index, (analysis, evaluation)) in
                        analyses.iter().zip(&evaluations).enumerate()
                    {
                        let label = if index == 0 {
                            "Actual"
                        } else {
                            review.candidates[index - 1].label
                        };
                        ui.selectable_value(&mut review.selected, index, label);
                        if let (Some(analysis), Some(evaluation)) = (analysis, evaluation) {
                            row(ui, analysis, evaluation, limits, t);
                        } else {
                            ui.label(RichText::new("Inviable").color(t.error));
                        }
                        ui.end_row();
                    }
                });
        });
    if let Some(candidate) = review.selected()
        && let Err(errors) = &candidate.project
    {
        for error in errors {
            ui.label(RichText::new(error).size(11.0).color(t.error));
        }
    }
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut review.show_required, true, "NPSHa necesario");
        ui.selectable_value(&mut review.show_required, false, "NPSH₃ estimado");
    });
    let baseline = evaluations[0].as_ref().expect("hay proyecto actual");
    let selected = (review.selected != 0)
        .then(|| {
            Some((
                review.selected()?.label,
                evaluations.get(review.selected)?.as_ref()?,
            ))
        })
        .flatten();
    chart(
        ui,
        baseline,
        selected,
        limits,
        review.baseline.input.q.si * 3600.0,
        review.show_required,
        t,
    );
    ui.label(RichText::new(
        "Margen = NPSHa disponible − NPSHa necesario según Gülich. El modelo de NPSH₃ nominal usa coeficientes fijos."
    ).size(10.5).color(t.text_weak));
}

fn row(ui: &mut egui::Ui, analysis: &Analysis, e: &Evaluation, limits: Limits, t: &tokens::Tokens) {
    let result = &analysis.result;
    ui.label(format!("{:.2}", result.d1.si * 1000.0));
    ui.label(format!(
        "{:.1}°",
        result.inlet_shroud.incidence.to_degrees()
    ));
    ui.label(format!("{:.2} m", result.npshr_design.si))
        .on_hover_text("Estimación nominal que usa el motor al dimensionar el ojo.");
    ui.label(format!("{:.2} m", e.max_npsh3));
    ui.label(format!("{:.2} m", e.worst.required))
        .on_hover_text(format!(
            "Peor punto a {:.1} m³/h",
            e.worst.ratio * analysis.input.q.si * 3600.0
        ));
    if let Some(margin) = e.margin(limits) {
        ui.label(
            RichText::new(format!("{margin:+.2} m")).color(if margin < 0.0 {
                t.error
            } else {
                t.ok
            }),
        );
    } else {
        ui.label("—");
    }
    ui.label(format!("{:.1} %", result.eta * 100.0));
    match e.meets(limits) {
        Some(true) => {
            ui.label(RichText::new("Cumple").color(t.ok));
        }
        Some(false) => {
            ui.label(RichText::new("Fuera").color(t.error));
        }
        None => {
            ui.label("—");
        }
    }
}

fn chart(
    ui: &mut egui::Ui,
    baseline: &Evaluation,
    selected: Option<(&str, &Evaluation)>,
    limits: Limits,
    design_flow: f64,
    required: bool,
    t: &tokens::Tokens,
) {
    let metric = |point: &crate::aspiration::Sample| {
        if required {
            point.required
        } else {
            point.npsh3
        }
    };
    let threshold = if required {
        limits.available.map(|value| {
            if limits.minimum_margin == 0.0 {
                ("NPSHa disponible", value)
            } else {
                ("NPSHa menos margen", value - limits.minimum_margin)
            }
        })
    } else {
        limits.target.map(|value| ("NPSH₃ máximo", value))
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 217.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, t.panel_alt);
    let plot = egui::Rect::from_min_max(
        rect.left_top() + vec2(50.0, 29.0),
        rect.right_bottom() - vec2(22.0, 36.0),
    );
    let range = baseline
        .samples
        .iter()
        .chain(
            selected
                .into_iter()
                .flat_map(|(_, evaluation)| &evaluation.samples),
        )
        .map(metric)
        .chain(threshold.map(|(_, value)| value))
        .fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], value| {
            [low.min(value), high.max(value)]
        });
    let padding = ((range[1] - range[0]) * 0.12).max(0.10);
    let min = if range[0] < 0.0 {
        range[0] - padding
    } else {
        (range[0] - padding).max(0.0)
    };
    let max = range[1] + padding;
    let [from, to] = limits.range;
    let map = |x: f64, y: f64| {
        pos2(
            plot.left() + ((x - from) / (to - from)) as f32 * plot.width(),
            plot.bottom() - ((y - min) / (max - min)) as f32 * plot.height(),
        )
    };
    let font = FontId::proportional(10.0);
    painter.text(
        rect.left_top() + vec2(13.0, 8.0),
        Align2::LEFT_TOP,
        "m",
        font.clone(),
        t.text_weak,
    );
    painter.text(
        rect.right_bottom() - vec2(12.0, 4.0),
        Align2::RIGHT_BOTTOM,
        "Caudal (m³/h)",
        font.clone(),
        t.text_weak,
    );
    for i in 0..=4 {
        let f = f64::from(i) * 0.25;
        let q = from + f * (to - from);
        let y = min + f * (max - min);
        let p = map(q, y);
        painter.line_segment(
            [pos2(p.x, plot.top()), pos2(p.x, plot.bottom())],
            Stroke::new(1.0, t.grid),
        );
        painter.line_segment(
            [pos2(plot.left(), p.y), pos2(plot.right(), p.y)],
            Stroke::new(1.0, t.grid),
        );
        painter.text(
            pos2(p.x, plot.bottom() + 5.0),
            Align2::CENTER_TOP,
            format!("{:.1}", q * design_flow),
            font.clone(),
            t.text_weak,
        );
        painter.text(
            pos2(plot.left() - 6.0, p.y),
            Align2::RIGHT_CENTER,
            format!("{y:.2}"),
            font.clone(),
            t.text_weak,
        );
    }
    let draw = |label: &str, color, y: Option<f64>, e: Option<&Evaluation>, x: &mut f32| {
        painter.line_segment(
            [
                pos2(*x, rect.top() + 14.0),
                pos2(*x + 12.0, rect.top() + 14.0),
            ],
            Stroke::new(2.0, color),
        );
        let text = painter.text(
            pos2(*x + 16.0, rect.top() + 14.0),
            Align2::LEFT_CENTER,
            label,
            font.clone(),
            t.text,
        );
        *x = text.right() + 14.0;
        if let Some(e) = e {
            painter.add(egui::Shape::line(
                e.samples.iter().map(|p| map(p.ratio, metric(p))).collect(),
                Stroke::new(2.0, color),
            ));
        } else if let Some(value) = y {
            painter.line_segment([map(from, value), map(to, value)], Stroke::new(1.3, color));
        }
    };
    let mut x = plot.left();
    draw("Actual", t.axis_z, None, Some(baseline), &mut x);
    if let Some((label, e)) = selected {
        draw(label, t.accent, None, Some(e), &mut x);
    }
    if let Some((label, value)) = threshold {
        draw(label, t.copper, Some(value), None, &mut x);
    }
}
