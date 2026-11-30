//! Curvas de prestaciones: cuatro mini-gráficas con la misma Q.

use eframe::egui;
use egui::{Align, Color32, FontFamily, FontId, Margin, Pos2, RichText, Sense, Stroke, pos2, vec2};

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    if !app.state.curves_open {
        return;
    }
    let t = tokens::of(ctx);
    let Some(workspace) = &app.state.project else {
        app.state.curves_open = false;
        return;
    };
    let curves = workspace.curves();
    let design_q = workspace.design_flow();
    let q: Vec<f64> = curves.iter().map(|point| point.q.value()).collect();
    let h: Vec<f64> = curves.iter().map(|point| point.h.value()).collect();
    let eta: Vec<f64> = curves.iter().map(|point| point.eta * 100.0).collect();
    let npshr: Vec<f64> = curves.iter().map(|point| point.npshr.value()).collect();
    let power: Vec<f64> = curves.iter().map(|point| point.p_shaft.value()).collect();
    let count = curves.len();
    let mut close = false;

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
    egui::Modal::new(egui::Id::unique("hmflow_curves_modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(860.0);
            header(ui, count, &mut close);
            ui.add_space(10.0);
            let width = (ui.available_width() - 12.0) / 2.0;
            let height = 224.0;
            egui::Grid::new("hmflow_curves_grid")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    let size = vec2(width, height);
                    chart(
                        ui,
                        size,
                        &q,
                        Series {
                            title: "H(Q)",
                            unit: "m",
                            color: t.copper,
                            y: &h,
                        },
                        design_q,
                    );
                    chart(
                        ui,
                        size,
                        &q,
                        Series {
                            title: "η(Q)",
                            unit: "%",
                            color: t.ok,
                            y: &eta,
                        },
                        design_q,
                    );
                    ui.end_row();
                    chart(
                        ui,
                        size,
                        &q,
                        Series {
                            title: "NPSHr(Q)",
                            unit: "m",
                            color: t.axis_z,
                            y: &npshr,
                        },
                        design_q,
                    );
                    chart(
                        ui,
                        size,
                        &q,
                        Series {
                            title: "P(Q)",
                            unit: "kW",
                            color: t.accent,
                            y: &power,
                        },
                        design_q,
                    );
                    ui.end_row();
                });
            ui.add_space(8.0);
            ui.label(
                RichText::new(
                    "Curva preliminar del 1D: H(Q) es la parábola anclada al punto de diseño. \
                     Rango 0,3–1,3 Qd; no se extrapola.",
                )
                .size(9.0)
                .color(t.text_weak),
            );
        });

    if close {
        app.state.curves_open = false;
    }
}

fn header(ui: &mut egui::Ui, count: usize, close: &mut bool) {
    let t = tokens::of(ui.ctx());
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Curvas")
                    .size(20.0)
                    .family(FontFamily::Name(std::sync::Arc::from("InterSemiBold")))
                    .color(t.text),
            );
            ui.label(
                RichText::new(format!("Prestaciones del proyecto · {count} puntos · agua"))
                    .size(10.0)
                    .color(t.text_weak),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if widgets::icon_button(ui, egui_phosphor::regular::X, "Cerrar").clicked() {
                *close = true;
            }
        });
    });
}

struct Series<'a> {
    title: &'a str,
    unit: &'a str,
    color: Color32,
    y: &'a [f64],
}

fn chart(ui: &mut egui::Ui, size: egui::Vec2, q: &[f64], series: Series<'_>, design_q: f64) {
    let Series {
        title,
        unit,
        color,
        y,
    } = series;
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let t = tokens::of(ui.ctx());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, t.panel_alt);

    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 42.0, rect.top() + 28.0),
        pos2(rect.right() - 12.0, rect.bottom() - 22.0),
    );
    if q.len() < 2 || y.len() != q.len() {
        return;
    }
    let (x_min, x_max) = (q[0], q[q.len() - 1]);
    let mut y_min = y.iter().copied().fold(f64::INFINITY, f64::min);
    let mut y_max = y.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !y_min.is_finite() || !y_max.is_finite() {
        return;
    }
    if (y_max - y_min).abs() < 1.0e-9 {
        y_min -= 1.0;
        y_max += 1.0;
    }
    let pad = (y_max - y_min) * 0.08;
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
        let y_line = plot.top() + plot.height() * fraction;
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0, t.grid),
        );
        painter.line_segment(
            [pos2(plot.left(), y_line), pos2(plot.right(), y_line)],
            Stroke::new(1.0, t.grid),
        );
        let value = y_max - (y_max - y_min) * fraction as f64;
        painter.text(
            pos2(plot.left() - 6.0, y_line),
            egui::Align2::RIGHT_CENTER,
            number(value, y_max - y_min),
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

    let line: Vec<Pos2> = q
        .iter()
        .zip(y)
        .map(|(q, y)| pos2(map_x(*q) as f32, map_y(*y) as f32))
        .collect();
    painter.add(egui::Shape::line(line, Stroke::new(1.8, color)));

    if (x_min..=x_max).contains(&design_q) {
        let x = map_x(design_q) as f32;
        let mut y = plot.top();
        while y < plot.bottom() {
            let end = (y + 4.0).min(plot.bottom());
            painter.line_segment(
                [pos2(x, y), pos2(x, end)],
                Stroke::new(1.0, t.text_weak.gamma_multiply(0.55)),
            );
            y += 8.0;
        }
    }

    let nearest = q
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (*a - design_q)
                .abs()
                .partial_cmp(&(*b - design_q).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(index, _)| index);
    let mut readout = None;
    if let Some(index) = nearest {
        let point = pos2(map_x(q[index]) as f32, map_y(y[index]) as f32);
        painter.circle_filled(point, 3.2, color);
        readout = Some((q[index], y[index]));
    }
    if let Some(hover) = response.hover_pos()
        && plot.contains(hover)
    {
        let value = x_min + (hover.x - plot.left()) as f64 / plot.width() as f64 * (x_max - x_min);
        let index = q
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                (*a - value)
                    .abs()
                    .partial_cmp(&(*b - value).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(index, _)| index);
        if let Some(index) = index {
            let point = pos2(map_x(q[index]) as f32, map_y(y[index]) as f32);
            painter.line_segment(
                [pos2(point.x, plot.top()), pos2(point.x, plot.bottom())],
                Stroke::new(1.0, t.text_weak.gamma_multiply(0.7)),
            );
            painter.circle_stroke(point, 4.0, Stroke::new(1.2, t.text));
            readout = Some((q[index], y[index]));
        }
    }

    painter.text(
        pos2(rect.left() + 12.0, rect.top() + 8.0),
        egui::Align2::LEFT_TOP,
        title,
        FontId::new(
            10.5,
            FontFamily::Name(std::sync::Arc::from("InterSemiBold")),
        ),
        t.text,
    );
    painter.text(
        pos2(rect.right() - 12.0, rect.top() + 8.0),
        egui::Align2::RIGHT_TOP,
        unit,
        FontId::proportional(8.5),
        t.text_weak,
    );
    if let Some((q_value, y_value)) = readout {
        painter.text(
            pos2(rect.right() - 12.0, rect.top() + 20.0),
            egui::Align2::RIGHT_TOP,
            format!("Q {q_value:.0} · {} {unit}", number(y_value, y_max - y_min)),
            FontId::proportional(8.5),
            t.text_weak,
        );
    }
}

fn number(value: f64, range: f64) -> String {
    if range >= 100.0 {
        format!("{value:.0}")
    } else if range >= 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    }
}
