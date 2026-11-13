//! Pestaña Curvas: H, NPSH, η y P apiladas sobre el mismo eje Q, con el cursor
//! compartido y la lectura en una línea arriba (E6).

use eframe::egui;
use egui::Color32;
use egui_plot::{Line, PlotPoint, PlotPoints, Points, Polygon, Text, VLine};
use hm_engine::PREFERRED_OPERATING_REGION;

use crate::chart::{self, AxisTitle, Conv, Series, ShowChart, Style};
use crate::chart_export::{self, Exportable};
use crate::model::Outcome;
use crate::settings::UnitPrefs;
use crate::theme::{self, Palette};
use crate::unit_field::Magnitude;

pub(super) fn line(name: &str, points: Vec<[f64; 2]>, color: Color32) -> Line<'static> {
    Line::new(name.to_string(), PlotPoints::from(points))
        .color(color)
        .width(2.0)
}

const NO_AXIS: AxisTitle = AxisTitle {
    symbol: "",
    unit: "",
};
/// Los ejes Y de η y de P: el rendimiento en % y la potencia en kW.
pub(crate) const ETA_AXIS: AxisTitle = AxisTitle {
    symbol: "η",
    unit: "%",
};
pub(crate) const POWER_AXIS: AxisTitle = AxisTitle {
    symbol: "P",
    unit: "kW",
};
/// Ancho mínimo del eje Y de las gráficas apiladas: el mismo en las cuatro, o
/// el eje Q enlazado no cae en el mismo sitio y el cursor compartido miente.
const Y_AXIS_WIDTH: f32 = 64.0;

/// Las curvas de prestaciones, ya en las unidades de la gráfica (las
/// preferidas de Configuración para Q, H y NPSH; η en % y P en kW), una lista
/// de series por gráfica.
pub(crate) struct Performance {
    pub head: Vec<Series>,
    pub npsh: Vec<Series>,
    pub eta: Vec<Series>,
    pub power: Vec<Series>,
    /// Punto de diseño: Qd y Hd, en las unidades de los ejes.
    pub design: [f64; 2],
    pub q_title: AxisTitle,
    pub h_title: AxisTitle,
    pub npsh_title: AxisTitle,
}

/// Una línea horizontal que cubre el eje Q de la curva (vacía si no hay curva).
fn flat(name: &str, q: Option<(f64, f64)>, value: f64, color: Color32) -> Series {
    let points = q.map_or_else(Vec::new, |(a, b)| vec![[a, value], [b, value]]);
    let mut series = Series::new(name, points, color).dashed();
    series.width = 1.5;
    series
}

pub(crate) fn performance_series(
    outcome: &Outcome,
    palette: &Palette,
    prefs: &UnitPrefs,
) -> Performance {
    let (flow, head, column_unit) = (
        Conv::of(Magnitude::Flow, prefs),
        Conv::of(Magnitude::Head, prefs),
        Conv::of(Magnitude::Column, prefs),
    );
    let curve = &outcome.curve;
    let q = |index: usize| flow.show(curve[index].q.si);
    let column = |value: &dyn Fn(usize) -> f64| -> Vec<[f64; 2]> {
        (0..curve.len()).map(|i| [q(i), value(i)]).collect()
    };
    let q_range = (!curve.is_empty()).then(|| (q(0), q(curve.len() - 1)));
    let npsha = outcome
        .input
        .npsha
        .as_ref()
        .map(|npsha| column_unit.show(npsha.si));
    let motor = outcome
        .mechanics
        .as_ref()
        .ok()
        .and_then(|mech| mech.motor_rating)
        .map(|rating| rating / 1000.0);

    let mut npsh = vec![
        Series::new(
            "NPSHr",
            column(&|i| column_unit.show(curve[i].npshr.si)),
            palette.npsh_r,
        )
        .filled(0.0),
    ];
    if let Some(value) = npsha {
        npsh.push(flat("NPSHa", q_range, value, palette.npsh_a));
    }
    let mut power = vec![
        Series::new(
            "P eje",
            column(&|i| curve[i].p_shaft.si / 1000.0),
            palette.power,
        )
        .filled(0.0),
    ];
    if let Some(value) = motor {
        power.push(flat("Motor IEC", q_range, value, palette.motor_limit));
    }
    Performance {
        head: vec![
            Series::new("H", column(&|i| head.show(curve[i].h.si)), palette.head).filled(0.0),
        ],
        npsh,
        eta: vec![
            Series::new("η", column(&|i| curve[i].eta * 100.0), palette.efficiency).filled(0.0),
        ],
        power,
        design: [flow.show(outcome.input.q.si), head.show(outcome.input.h.si)],
        q_title: AxisTitle {
            symbol: "Q",
            unit: flow.label,
        },
        h_title: AxisTitle {
            symbol: "H",
            unit: head.label,
        },
        npsh_title: AxisTitle {
            symbol: "NPSH",
            unit: column_unit.label,
        },
    }
}

/// La lectura de la franja: con cursor, Q y el valor interpolado de cada
/// curva en ese Q (las que no llegan hasta ahí no se dicen); sin cursor, el
/// punto de diseño.
pub(super) fn strip_text(perf: &Performance, cursor: Option<f64>) -> String {
    let x = cursor.unwrap_or(perf.design[0]);
    let mut parts = vec![format!(
        "Q = {} {}",
        chart::format_value(x, 1),
        perf.q_title.unit
    )];
    for (index, (group, unit)) in [
        (&perf.head, perf.h_title.unit),
        (&perf.npsh, perf.npsh_title.unit),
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
    let prefs = UnitPrefs::current(ui.ctx());
    let perf = performance_series(outcome, palette, &prefs);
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
    // Qd y el cursor forzado: un trazo fino y gris, no negro.
    let qd_color = palette.text_weak;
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
        plot_ui.vline(VLine::new("", q_design).color(qd_color).width(1.2));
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
    // Cuadrícula de 2×2 que llena la pestaña, sin desplazamiento ni zoom:
    // H y NPSH arriba, η y P abajo. El alto de una `Plot` incluye los números
    // de su eje X; las de la fila de abajo, además, el título del eje Q: se le
    // suma esa fila para que los cuatro trazados salgan del mismo alto.
    let gap = ui.spacing().item_spacing.y;
    let title_row = ui.text_style_height(&egui::TextStyle::Body) + gap;
    let row_height = ((total - gap - title_row - 4.0) / 2.0).max(60.0);
    let y_titles = [perf.h_title, perf.npsh_title, ETA_AXIS, POWER_AXIS];
    let stack: [(&str, &[Series]); 4] = [
        ("head", &perf.head),
        ("npsh", &perf.npsh),
        ("efficiency", &perf.eta),
        ("power", &perf.power),
    ];
    let mut draw = |ui: &mut egui::Ui, index: usize| {
        let (id, series) = stack[index];
        let y_title = y_titles[index];
        let bottom = index >= 2;
        let style = Style::new(if bottom { perf.q_title } else { NO_AXIS }, y_title);
        let shown = chart::plot(id, &style, palette)
            .height(if bottom {
                row_height + title_row
            } else {
                row_height
            })
            .y_axis_min_width(Y_AXIS_WIDTH)
            .link_axis(group, [true, false])
            .link_cursor(group, [true, false])
            .include_y(0.0)
            .show_chart(ui, |plot_ui| {
                marks(plot_ui, tops[index], index == 0);
                chart::draw_series(plot_ui, series);
                if index == 0 {
                    chart::design_point(
                        plot_ui,
                        perf.design,
                        &format!(
                            "Qd = {} {} · H = {} {}",
                            chart::format_value(perf.design[0], 1),
                            perf.q_title.unit,
                            chart::format_value(perf.design[1], 1),
                            perf.h_title.unit
                        ),
                        palette.head,
                    );
                }
                // En las otras tres, el punto de la curva en Qd (sin rótulo: el
                // valor está en la franja de arriba).
                if index > 0
                    && let Some(first) = series.first()
                    && let Some(y) =
                        chart::reading_at(std::slice::from_ref(first), perf.design[0])[0].1
                {
                    plot_ui.points(
                        Points::new("", vec![[perf.design[0], y]])
                            .radius(4.5)
                            .color(first.color),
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
            x: perf.q_title,
            ys: vec![y_title; series.len()],
            series: series.to_vec(),
            x_label_drawn: bottom,
        });
    };
    for row in 0..2 {
        ui.columns(2, |columns| {
            for (column, ui) in columns.iter_mut().enumerate() {
                draw(ui, row * 2 + column);
            }
        });
    }
    ui.data_mut(|d| d.insert_temp(cursor_id, hover_now));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Basis, Inputs, compute};
    use crate::settings::UnitPrefs;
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
        let perf = performance_series(&outcome, &LIGHT, &UnitPrefs::default());
        let first = &outcome.curve[0];
        let [q, h] = perf.head[0].points[0];
        assert!((q - first.q.si * 3600.0).abs() < 1e-6 && (h - first.h.si).abs() < 1e-9);
        assert_eq!(perf.eta[0].points[0][1], first.eta * 100.0);
        assert_eq!(perf.power[0].points[0][1], first.p_shaft.si / 1000.0);
        assert_eq!(perf.q_title.text(), "Q, m³/h");
    }

    #[test]
    fn npsh_is_not_on_the_head_series() {
        let perf = performance_series(&outcome("15 m"), &LIGHT, &UnitPrefs::default());
        assert_eq!(names(&perf.head), ["H"]);
        assert_eq!(names(&perf.npsh), ["NPSHr", "NPSHa"]);
        // La línea de NPSHa es horizontal y cubre todo el eje Q.
        let npsha = &perf.npsh[1].points;
        assert_eq!(npsha.len(), 2);
        assert_eq!(npsha[0][1], npsha[1][1]);
    }

    #[test]
    fn without_npsha_there_is_no_horizontal_line() {
        let perf = performance_series(&outcome(""), &LIGHT, &UnitPrefs::default());
        assert_eq!(names(&perf.npsh), ["NPSHr"]);
    }

    #[test]
    fn an_empty_curve_gives_empty_series_not_a_panic() {
        let mut empty = outcome("15 m");
        empty.curve.clear();
        let perf = performance_series(&empty, &LIGHT, &UnitPrefs::default());
        assert!(perf.head[0].points.is_empty());
        assert!(perf.npsh.iter().all(|s| s.points.is_empty()));
        // La franja tampoco falla: dice el punto de diseño sin curvas.
        assert!(!strip_text(&perf, None).contains("NaN"));
    }

    #[test]
    fn design_point_is_qd_and_hd() {
        let outcome = outcome("15 m");
        let perf = performance_series(&outcome, &LIGHT, &UnitPrefs::default());
        assert_eq!(
            perf.design,
            [outcome.input.q.si * 3600.0, outcome.input.h.si]
        );
    }

    #[test]
    fn the_reading_strip_without_a_cursor_shows_the_design_point() {
        let perf = performance_series(&outcome("15 m"), &LIGHT, &UnitPrefs::default());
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
        let perf = performance_series(&outcome, &LIGHT, &UnitPrefs::default());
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
    fn the_curves_follow_the_preferred_units() {
        let outcome = outcome("15 m");
        let prefs = UnitPrefs {
            flow: "gpm",
            head: "ft",
            column: "ft",
            ..UnitPrefs::default()
        };
        let perf = performance_series(&outcome, &LIGHT, &prefs);
        // El proyecto de prueba pide 1060 gpm y 83 m.
        assert!((perf.design[0] - 1060.0).abs() < 1.0, "{:?}", perf.design);
        assert!(
            (perf.design[1] - 83.0 * 3.280_84).abs() < 0.5,
            "{:?}",
            perf.design
        );
        assert_eq!(perf.q_title.text(), "Q, gpm");
        assert_eq!(perf.h_title.text(), "H, ft");
        assert_eq!(perf.npsh_title.text(), "NPSH, ft");
        // NPSHa (15 m) en pies.
        let npsha = perf.npsh[1].points[0][1];
        assert!((npsha - 15.0 * 3.280_84).abs() < 0.01, "{npsha}");
        // La franja usa las mismas unidades.
        let text = strip_text(&perf, None);
        assert!(text.contains("gpm") && text.contains(" ft"), "{text}");
    }

    #[test]
    fn the_main_curves_are_filled_to_zero_and_the_limits_are_not() {
        let perf = performance_series(&outcome("15 m"), &LIGHT, &UnitPrefs::default());
        for group in [&perf.head, &perf.npsh, &perf.eta, &perf.power] {
            assert_eq!(group[0].fill, Some(0.0), "{}", group[0].name);
            // NPSHa y el motor son límites: líneas a trazos, sin relleno.
            assert!(group[1..].iter().all(|s| s.fill.is_none() && s.dashed));
        }
    }

    #[test]
    fn the_forced_cursor_env_parses_a_fraction() {
        assert_eq!(chart::parse_cursor("0.6"), Some(0.6));
        assert_eq!(chart::parse_cursor("2"), None);
        assert_eq!(chart::parse_cursor("menu:1"), None);
        assert_eq!(chart::parse_cursor("NaN"), None);
    }
}
