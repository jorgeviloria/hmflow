//! Geometría pura de una gráfica de la hoja (E9): marco, rangos de ejes,
//! marcas y proyección de los puntos. La comparten el pintor de egui de la
//! vista previa y el generador de SVG del HTML; no pinta nada ni usa
//! `egui_plot`.
// Las tareas 4 a 7 de E9 lo van usando; hasta entonces hay piezas sin usar.
#![allow(dead_code)]

use eframe::egui::Color32;

use crate::chart::{self, Series};
use crate::report_doc::ChartSpec;

/// El rectángulo de una gráfica y lo que queda de márgenes para los ejes.
/// Las unidades son las del que pinta: puntos en egui, unidades del `viewBox`
/// en SVG.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    pub width: f32,
    pub height: f32,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Frame {
    /// Una gráfica de la cuadrícula 2×2 de la hoja: proporción 4:3, con sitio
    /// a la izquierda para los números y el rótulo del eje Y y abajo para los
    /// del eje X.
    pub(crate) fn sheet(width: f32) -> Frame {
        Frame {
            width,
            height: width * 0.75,
            left: width * 0.14,
            right: width * 0.03,
            top: width * 0.05,
            bottom: width * 0.13,
        }
    }

    /// El trazado: `[x0, y0, x1, y1]`.
    pub(crate) fn plot(&self) -> [f32; 4] {
        [
            self.left,
            self.top,
            self.width - self.right,
            self.height - self.bottom,
        ]
    }
}

/// Una marca de eje: su valor, dónde cae en el marco y su texto.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tick {
    pub value: f64,
    pub pos: f32,
    pub label: String,
}

/// Una serie ya proyectada: puntos en coordenadas del marco.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Line {
    pub name: String,
    pub color: Color32,
    pub dashed: bool,
    pub width: f32,
    pub points: Vec<[f32; 2]>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Geometry {
    pub x_range: (f64, f64),
    pub y_range: (f64, f64),
    pub x_ticks: Vec<Tick>,
    pub y_ticks: Vec<Tick>,
    pub lines: Vec<Line>,
    pub design_point: Option<[f32; 2]>,
}

/// Cuántas marcas se piden por eje (el paso sale 1, 2 o 5 × 10ⁿ).
const TICKS: usize = 5;
/// Holgura sobre el máximo de Y para que la curva no toque el marco.
const Y_HEADROOM: f64 = 1.1;

/// El texto de una marca: hasta tres decimales, sin ceros ni punto de sobra.
fn tick_label(value: f64) -> String {
    let text = chart::format_value(value, 3);
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text.as_str()
    };
    if text == "-0" { "0" } else { text }.to_string()
}

/// Los rangos de los ejes a partir de los puntos finitos (y del punto de
/// diseño). Sin puntos, `(0, 1)` en los dos. Y arranca en 0 si ningún valor es
/// negativo y acaba un 10 % por encima del máximo.
fn ranges(points: &[[f64; 2]]) -> ((f64, f64), (f64, f64)) {
    if points.is_empty() {
        return ((0.0, 1.0), (0.0, 1.0));
    }
    let fold = |index: usize| {
        points
            .iter()
            .map(|p| p[index])
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| {
                (low.min(v), high.max(v))
            })
    };
    let (x_low, mut x_high) = fold(0);
    if x_high <= x_low {
        x_high = x_low + 1.0;
    }
    let (y_min, y_max) = fold(1);
    let y_low = if y_min >= 0.0 { 0.0 } else { y_min };
    let mut y_high = if y_max > 0.0 {
        y_max * Y_HEADROOM
    } else {
        y_max
    };
    if y_high <= y_low {
        y_high = y_low + 1.0;
    }
    ((x_low, x_high), (y_low, y_high))
}

pub(crate) fn layout(spec: &ChartSpec, frame: &Frame) -> Geometry {
    let finite: Vec<(&Series, Vec<[f64; 2]>)> = spec
        .series
        .iter()
        .map(|series| (series, series.finite()))
        .collect();
    let design = spec
        .design_point
        .filter(|p| p[0].is_finite() && p[1].is_finite());
    let all: Vec<[f64; 2]> = finite
        .iter()
        .flat_map(|(_, points)| points.iter().copied())
        .chain(design)
        .collect();
    let (x_range, y_range) = ranges(&all);
    let [x0, y0, x1, y1] = frame.plot();
    let along = |value: f64, range: (f64, f64), from: f32, to: f32| {
        from + ((value - range.0) / (range.1 - range.0)) as f32 * (to - from)
    };
    // Y crece hacia arriba: el mayor valor cae en `y0`, el menor en `y1`.
    let project = |p: [f64; 2]| [along(p[0], x_range, x0, x1), along(p[1], y_range, y1, y0)];
    let ticks = |range: (f64, f64), from: f32, to: f32| -> Vec<Tick> {
        chart::major_marks(range, TICKS)
            .into_iter()
            .map(|value| Tick {
                value,
                pos: along(value, range, from, to),
                label: tick_label(value),
            })
            .collect()
    };
    Geometry {
        x_range,
        y_range,
        x_ticks: ticks(x_range, x0, x1),
        y_ticks: ticks(y_range, y1, y0),
        lines: finite
            .into_iter()
            .filter(|(_, points)| !points.is_empty())
            .map(|(series, points)| Line {
                name: series.name.clone(),
                color: series.color,
                dashed: series.dashed,
                width: series.width,
                points: points.into_iter().map(project).collect(),
            })
            .collect(),
        design_point: design.map(project),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::AxisTitle;

    const Q: AxisTitle = AxisTitle {
        symbol: "Q",
        unit: "m³/h",
    };
    const H: AxisTitle = AxisTitle {
        symbol: "H",
        unit: "m",
    };

    fn spec(series: Vec<Series>, design_point: Option<[f64; 2]>) -> ChartSpec {
        ChartSpec {
            title: "H".to_string(),
            x: Q,
            y: H,
            series,
            design_point,
        }
    }

    fn curve(points: Vec<[f64; 2]>) -> Series {
        Series::new("H", points, Color32::PLACEHOLDER)
    }

    fn frame() -> Frame {
        Frame::sheet(400.0)
    }

    #[test]
    fn points_fall_inside_the_plot_rectangle() {
        let geometry = layout(
            &spec(
                vec![curve(vec![[70.0, 93.0], [190.0, 83.0], [310.0, 73.0]])],
                None,
            ),
            &frame(),
        );
        let [x0, y0, x1, y1] = frame().plot();
        for point in &geometry.lines[0].points {
            assert!(point[0] >= x0 - 1e-3 && point[0] <= x1 + 1e-3, "{point:?}");
            assert!(point[1] >= y0 - 1e-3 && point[1] <= y1 + 1e-3, "{point:?}");
        }
    }

    #[test]
    fn y_grows_upwards() {
        let geometry = layout(
            &spec(vec![curve(vec![[0.0, 10.0], [1.0, 50.0]])], None),
            &frame(),
        );
        let points = &geometry.lines[0].points;
        assert!(points[1][1] < points[0][1]);
        assert!(points[1][0] > points[0][0]);
    }

    #[test]
    fn the_y_axis_starts_at_zero_for_non_negative_data() {
        let geometry = layout(
            &spec(vec![curve(vec![[0.0, 40.0], [1.0, 80.0]])], None),
            &frame(),
        );
        assert_eq!(geometry.y_range.0, 0.0);
        assert!((geometry.y_range.1 - 88.0).abs() < 1e-9);
    }

    #[test]
    fn the_y_axis_follows_negative_data() {
        let geometry = layout(
            &spec(vec![curve(vec![[0.0, -5.0], [1.0, 20.0]])], None),
            &frame(),
        );
        assert_eq!(geometry.y_range.0, -5.0);
    }

    #[test]
    fn ticks_are_inside_the_range_and_labelled_without_trailing_noise() {
        let geometry = layout(
            &spec(vec![curve(vec![[70.0, 0.3], [310.0, 0.9]])], None),
            &frame(),
        );
        assert!(!geometry.x_ticks.is_empty() && !geometry.y_ticks.is_empty());
        for tick in &geometry.x_ticks {
            assert!(tick.value >= geometry.x_range.0 && tick.value <= geometry.x_range.1);
        }
        for tick in geometry.x_ticks.iter().chain(&geometry.y_ticks) {
            assert!(!tick.label.contains("000"), "{}", tick.label);
            assert!(!tick.label.ends_with('.'), "{}", tick.label);
            assert_ne!(tick.label, "-0");
        }
        assert!(geometry.y_ticks.iter().any(|t| t.label == "0.2"));
        assert!(geometry.x_ticks.iter().any(|t| t.label == "100"));
    }

    #[test]
    fn non_finite_points_are_dropped_and_never_reach_the_geometry() {
        let geometry = layout(
            &spec(
                vec![curve(vec![
                    [0.0, 1.0],
                    [f64::NAN, 2.0],
                    [2.0, f64::INFINITY],
                    [3.0, 4.0],
                ])],
                None,
            ),
            &frame(),
        );
        assert_eq!(geometry.lines[0].points.len(), 2);
        assert!(
            geometry
                .lines
                .iter()
                .flat_map(|line| &line.points)
                .all(|p| p[0].is_finite() && p[1].is_finite())
        );
        assert!(geometry.x_range.1.is_finite() && geometry.y_range.1.is_finite());
    }

    #[test]
    fn a_chart_without_points_has_default_ranges_and_no_lines() {
        let geometry = layout(&spec(vec![curve(vec![])], None), &frame());
        assert_eq!(geometry.x_range, (0.0, 1.0));
        assert_eq!(geometry.y_range, (0.0, 1.0));
        assert!(geometry.lines.is_empty());
        assert_eq!(geometry.design_point, None);
    }

    #[test]
    fn the_design_point_is_projected_with_the_same_transform() {
        let geometry = layout(
            &spec(
                vec![curve(vec![[0.0, 10.0], [100.0, 50.0]])],
                Some([100.0, 50.0]),
            ),
            &frame(),
        );
        assert_eq!(geometry.design_point, Some(geometry.lines[0].points[1]));
    }

    #[test]
    fn a_single_x_value_still_gives_a_usable_range() {
        let geometry = layout(
            &spec(vec![curve(vec![[5.0, 1.0], [5.0, 2.0]])], None),
            &frame(),
        );
        assert!(geometry.x_range.1 > geometry.x_range.0);
        assert!(
            geometry.lines[0]
                .points
                .iter()
                .all(|p| p[0].is_finite() && p[1].is_finite())
        );
    }
}
