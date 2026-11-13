//! Pestaña Curvas: H, NPSH, η y P apiladas sobre el mismo eje Q, con el cursor
//! compartido y la lectura en una línea arriba (E6).

use eframe::egui;
use egui::Color32;
use egui_plot::{Line, PlotPoint, PlotPoints, Polygon, Text, VLine};
use hm_engine::PREFERRED_OPERATING_REGION;

use crate::chart::{self, AxisTitle, Series, Style};
use crate::chart_export::{self, Exportable};
use crate::model::Outcome;
use crate::theme::{self, Palette};

pub(super) fn line(name: &str, points: Vec<[f64; 2]>, color: Color32) -> Line<'static> {
    Line::new(name.to_string(), PlotPoints::from(points))
        .color(color)
        .width(2.0)
}

const Q_AXIS: AxisTitle = AxisTitle {
    symbol: "Q",
    unit: "m³/h",
};
const NO_AXIS: AxisTitle = AxisTitle {
    symbol: "",
    unit: "",
};
/// Alto mínimo de cada gráfica apilada: con menos sitio, la pestaña se
/// desplaza en vez de aplastarlas.
/// Ancho mínimo del eje Y de las gráficas apiladas.
const Y_AXIS_WIDTH: f32 = 64.0;
const MIN_HEIGHTS: [f32; 4] = [170.0, 130.0, 130.0, 170.0];

/// Las curvas de prestaciones, ya en las unidades de la gráfica (Q en m³/h,
/// η en %, P en kW), una lista de series por gráfica.
pub(super) struct Performance {
    pub head: Vec<Series>,
    pub npsh: Vec<Series>,
    pub eta: Vec<Series>,
    pub power: Vec<Series>,
    /// Punto de diseño: Qd en m³/h y Hd en m.
    pub design: [f64; 2],
}

/// Una línea horizontal que cubre el eje Q de la curva (vacía si no hay curva).
fn flat(name: &str, q: Option<(f64, f64)>, value: f64, color: Color32) -> Series {
    let points = q.map_or_else(Vec::new, |(a, b)| vec![[a, value], [b, value]]);
    let mut series = Series::new(name, points, color).dashed();
    series.width = 1.5;
    series
}

pub(super) fn performance_series(outcome: &Outcome, palette: &Palette) -> Performance {
    let curve = &outcome.curve;
    let q = |index: usize| curve[index].q.si * 3600.0;
    let column = |value: &dyn Fn(usize) -> f64| -> Vec<[f64; 2]> {
        (0..curve.len()).map(|i| [q(i), value(i)]).collect()
    };
    let q_range = (!curve.is_empty()).then(|| (q(0), q(curve.len() - 1)));
    let npsha = outcome.input.npsha.as_ref().map(|npsha| npsha.si);
    let motor = outcome
        .mechanics
        .as_ref()
        .ok()
        .and_then(|mech| mech.motor_rating)
        .map(|rating| rating / 1000.0);

    let mut npsh = vec![Series::new(
        "NPSHr",
        column(&|i| curve[i].npshr.si),
        palette.npsh_r,
    )];
    if let Some(value) = npsha {
        npsh.push(flat("NPSHa", q_range, value, palette.npsh_a));
    }
    let mut power = vec![Series::new(
        "P eje",
        column(&|i| curve[i].p_shaft.si / 1000.0),
        palette.power,
    )];
    if let Some(value) = motor {
        power.push(flat("Motor IEC", q_range, value, palette.motor_limit));
    }
    Performance {
        head: vec![Series::new("H", column(&|i| curve[i].h.si), palette.head)],
        npsh,
        eta: vec![Series::new(
            "η",
            column(&|i| curve[i].eta * 100.0),
            palette.efficiency,
        )],
        power,
        design: [outcome.input.q.si * 3600.0, outcome.input.h.si],
    }
}

/// La lectura de la franja: con cursor, Q y el valor interpolado de cada
/// curva en ese Q (las que no llegan hasta ahí no se dicen); sin cursor, el
/// punto de diseño.
pub(super) fn strip_text(perf: &Performance, cursor: Option<f64>) -> String {
    let x = cursor.unwrap_or(perf.design[0]);
    let mut parts = vec![format!("Q = {} m³/h", chart::format_value(x, 1))];
    for (index, (group, unit)) in [
        (&perf.head, "m"),
        (&perf.npsh, "m"),
        (&perf.eta, "%"),
        (&perf.power, "kW"),
    ]
    .into_iter()
    .enumerate()
    {
        let Some(first) = group.first() else {
            continue;
        };
        let mut value = chart::reading_at(std::slice::from_ref(first), x)[0].1;
        if cursor.is_none() && index == 0 {
            // En el punto de diseño, la H pedida, no la de la curva.
            value = Some(perf.design[1]);
        }
        if let Some(value) = value {
            parts.push(format!(
                "{} = {} {unit}",
                first.name,
                chart::format_value(value, 1)
            ));
        }
    }
    let text = parts.join(" · ");
    if cursor.is_none() {
        format!("Punto de diseño · {text}")
    } else {
        text
    }
}

pub(super) fn curves(ui: &mut egui::Ui, outcome: &Outcome) {
    let palette = theme::palette(ui.ctx());
    let perf = performance_series(outcome, palette);
    let (por_low, por_high) = PREFERRED_OPERATING_REGION;
    let q_design = perf.design[0];
    let q_range = perf.head[0]
        .finite()
        .first()
        .zip(perf.head[0].finite().last())
        .map(|(a, b)| (a[0], b[0]));
    let forced = chart::forced_cursor()
        .zip(q_range)
        .map(|(fraction, (a, b))| a + fraction * (b - a));
    let cursor_id = chart::shared_cursor_id();
    // La franja va encima de las gráficas: usa el cursor del fotograma anterior.
    let previous: Option<f64> = ui.data(|d| d.get_temp::<Option<f64>>(cursor_id)).flatten();
    chart::reading_strip(ui, &strip_text(&perf, forced.or(previous)));

    let top_of = |series: &[Series], factor: f64| {
        series
            .iter()
            .flat_map(Series::finite)
            .map(|p| p[1])
            .fold(0.0, f64::max)
            * factor
    };
    let tops = [
        top_of(&perf.head, 1.1),
        top_of(&perf.npsh, 1.1),
        100.0,
        top_of(&perf.power, 1.2),
    ];
    let qd_color = ui.visuals().strong_text_color();
    let onset = outcome.result.recirculation_onset * q_design;
    // Región preferente, Qd y recirculación; solo la primera gráfica los nombra.
    let marks = |plot_ui: &mut egui_plot::PlotUi, top: f64, named: bool| {
        plot_ui.polygon(
            Polygon::new(
                "",
                PlotPoints::from(vec![
                    [por_low * q_design, 0.0],
                    [por_high * q_design, 0.0],
                    [por_high * q_design, top],
                    [por_low * q_design, top],
                ]),
            )
            .fill_color(palette.preferred_region)
            .stroke(egui::Stroke::new(0.0, palette.ok)),
        );
        plot_ui.vline(VLine::new("", q_design).color(qd_color).width(1.5));
        plot_ui.vline(
            VLine::new("", onset)
                .color(palette.recirculation)
                .style(egui_plot::LineStyle::dashed_dense()),
        );
        if named {
            let label = |text: &str, at: [f64; 2], color: Color32, anchor: egui::Align2| {
                Text::new(
                    "",
                    PlotPoint::new(at[0], at[1]),
                    egui::RichText::new(format!(" {text} "))
                        .small()
                        .color(color),
                )
                .anchor(anchor)
            };
            plot_ui.text(label(
                "recirculación",
                [onset, top],
                palette.recirculation,
                egui::Align2::RIGHT_TOP,
            ));
            // Al pie de la región: arriba choca con el rótulo del punto de diseño.
            plot_ui.text(label(
                "0,7–1,2·Qd",
                [por_high * q_design, 0.0],
                palette.ok,
                egui::Align2::RIGHT_BOTTOM,
            ));
        }
    };

    let group = ui.scope_id().with("q-axis");
    let total = ui.available_height();
    let mut hover_now: Option<f64> = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let gap = ui.spacing().item_spacing.y;
            // Los números del eje Q y su título no entran en la altura de la gráfica.
            let share = ((total - 3.0 * gap - 96.0) / 4.0).max(0.0);
            let stack: [(&str, AxisTitle, &[Series]); 4] = [
                (
                    "head",
                    AxisTitle {
                        symbol: "H",
                        unit: "m",
                    },
                    &perf.head,
                ),
                (
                    "npsh",
                    AxisTitle {
                        symbol: "NPSH",
                        unit: "m",
                    },
                    &perf.npsh,
                ),
                (
                    "efficiency",
                    AxisTitle {
                        symbol: "η",
                        unit: "%",
                    },
                    &perf.eta,
                ),
                (
                    "power",
                    AxisTitle {
                        symbol: "P",
                        unit: "kW",
                    },
                    &perf.power,
                ),
            ];
            for (index, (id, y_title, series)) in stack.into_iter().enumerate() {
                let last = index == 3;
                let style = Style::new(if last { Q_AXIS } else { NO_AXIS }, y_title);
                let shown = chart::plot(id, &style, palette)
                    .height(share.max(MIN_HEIGHTS[index]))
                    // El mismo ancho de eje Y en las cuatro: si no, el eje Q linkeado
                    // no cae en el mismo sitio y el cursor compartido miente.
                    .y_axis_min_width(Y_AXIS_WIDTH)
                    .allow_zoom(true)
                    .allow_drag(true)
                    .allow_double_click_reset(true)
                    .link_axis(group, [true, false])
                    .link_cursor(group, [true, false])
                    .include_y(0.0)
                    .show(ui, |plot_ui| {
                        marks(plot_ui, tops[index], index == 0);
                        chart::draw_series(plot_ui, series);
                        if index == 0 {
                            chart::design_point(
                                plot_ui,
                                perf.design,
                                &format!(
                                    "Qd = {} m³/h · H = {} m",
                                    chart::format_value(perf.design[0], 1),
                                    chart::format_value(perf.design[1], 1)
                                ),
                                palette.head,
                            );
                        }
                        if let Some(x) = forced {
                            plot_ui.vline(VLine::new("", x).color(qd_color).width(1.0));
                        }
                    });
                if let Some(pos) = shown.response.hover_pos() {
                    hover_now = Some(shown.transform.value_from_position(pos).x);
                }
                chart_export::context_menu(&shown.response, || Exportable {
                    title: format!("Prestaciones · {}", y_title.symbol),
                    x: Q_AXIS,
                    ys: vec![y_title; series.len()],
                    series: series.to_vec(),
                    x_label_drawn: last,
                });
            }
        });
    ui.data_mut(|d| d.insert_temp(cursor_id, hover_now));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Basis, Inputs, compute};
    use crate::theme::LIGHT;

    fn outcome(npsha: &str) -> Outcome {
        let inputs = Inputs {
            npsha: npsha.to_string(),
            ..Inputs::default()
        };
        compute(&inputs, &Basis::default()).unwrap()
    }

    fn names(series: &[Series]) -> Vec<&str> {
        series.iter().map(|s| s.name.as_str()).collect()
    }

    #[test]
    fn performance_series_converts_units() {
        let outcome = outcome("15 m");
        let perf = performance_series(&outcome, &LIGHT);
        let first = &outcome.curve[0];
        assert_eq!(perf.head[0].points[0], [first.q.si * 3600.0, first.h.si]);
        assert_eq!(perf.eta[0].points[0][1], first.eta * 100.0);
        assert_eq!(perf.power[0].points[0][1], first.p_shaft.si / 1000.0);
    }

    #[test]
    fn npsh_is_not_on_the_head_series() {
        let perf = performance_series(&outcome("15 m"), &LIGHT);
        assert_eq!(names(&perf.head), ["H"]);
        assert_eq!(names(&perf.npsh), ["NPSHr", "NPSHa"]);
        // La línea de NPSHa es horizontal y cubre todo el eje Q.
        let npsha = &perf.npsh[1].points;
        assert_eq!(npsha.len(), 2);
        assert_eq!(npsha[0][1], npsha[1][1]);
    }

    #[test]
    fn without_npsha_there_is_no_horizontal_line() {
        let perf = performance_series(&outcome(""), &LIGHT);
        assert_eq!(names(&perf.npsh), ["NPSHr"]);
    }

    #[test]
    fn an_empty_curve_gives_empty_series_not_a_panic() {
        let mut empty = outcome("15 m");
        empty.curve.clear();
        let perf = performance_series(&empty, &LIGHT);
        assert!(perf.head[0].points.is_empty());
        assert!(perf.npsh.iter().all(|s| s.points.is_empty()));
        // La franja tampoco falla: dice el punto de diseño sin curvas.
        assert!(!strip_text(&perf, None).contains("NaN"));
    }

    #[test]
    fn design_point_is_qd_and_hd() {
        let outcome = outcome("15 m");
        let perf = performance_series(&outcome, &LIGHT);
        assert_eq!(
            perf.design,
            [outcome.input.q.si * 3600.0, outcome.input.h.si]
        );
    }

    #[test]
    fn the_reading_strip_without_a_cursor_shows_the_design_point() {
        let perf = performance_series(&outcome("15 m"), &LIGHT);
        let text = strip_text(&perf, None);
        assert!(text.starts_with("Punto de diseño"), "{text}");
        assert!(
            text.contains(&format!("Q = {:.1} m³/h", perf.design[0])),
            "{text}"
        );
        assert!(
            text.contains(&format!("H = {:.1} m", perf.design[1])),
            "{text}"
        );
    }

    #[test]
    fn the_reading_at_a_cursor_interpolates_every_series() {
        let outcome = outcome("15 m");
        let perf = performance_series(&outcome, &LIGHT);
        let (a, b) = (&perf.head[0].points[0], &perf.head[0].points[1]);
        let x = (a[0] + b[0]) / 2.0;
        let text = strip_text(&perf, Some(x));
        assert!(text.starts_with(&format!("Q = {x:.1} m³/h")), "{text}");
        let half = (a[1] + b[1]) / 2.0;
        assert!(text.contains(&format!("H = {half:.1} m")), "{text}");
        for symbol in ["NPSHr", "η", "P"] {
            assert!(text.contains(symbol), "{symbol} en {text}");
        }
        // Fuera del rango de las curvas, solo se dice la Q.
        assert!(!strip_text(&perf, Some(-5.0)).contains("H ="));
    }

    #[test]
    fn the_forced_cursor_env_parses_a_fraction() {
        assert_eq!(chart::parse_cursor("0.6"), Some(0.6));
        assert_eq!(chart::parse_cursor("2"), None);
        assert_eq!(chart::parse_cursor("menu:1"), None);
        assert_eq!(chart::parse_cursor("NaN"), None);
    }
}
