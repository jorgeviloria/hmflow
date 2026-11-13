//! Núcleo común de las gráficas (E6): series, títulos de eje, marcas de
//! rejilla, colocación de rótulos, lectura interpolada y CSV. Sin `egui_plot`:
//! todo esto se prueba sin interfaz.
// Las tareas 3 a 7 de E6 lo van usando; hasta entonces hay piezas sin usar.
#![allow(dead_code)]

use eframe::egui::Color32;

/// Una curva de una gráfica.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Series {
    pub name: String,
    pub points: Vec<[f64; 2]>,
    pub color: Color32,
    pub dashed: bool,
    pub width: f32,
    /// ¿Lleva rótulo sobre la curva?
    pub label: bool,
}

impl Series {
    pub(crate) fn new(name: impl Into<String>, points: Vec<[f64; 2]>, color: Color32) -> Self {
        Self {
            name: name.into(),
            points,
            color,
            dashed: false,
            width: 2.0,
            label: true,
        }
    }

    pub(crate) fn dashed(mut self) -> Self {
        self.dashed = true;
        self
    }

    pub(crate) fn unlabeled(mut self) -> Self {
        self.label = false;
        self
    }

    /// Los puntos sin NaN ni infinitos.
    pub(crate) fn finite(&self) -> Vec<[f64; 2]> {
        self.points
            .iter()
            .copied()
            .filter(|p| p[0].is_finite() && p[1].is_finite())
            .collect()
    }
}

/// Título de un eje: «símbolo, unidad».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AxisTitle {
    pub symbol: &'static str,
    pub unit: &'static str,
}

impl AxisTitle {
    pub(crate) fn text(&self) -> String {
        if self.unit.is_empty() {
            self.symbol.to_string()
        } else {
            format!("{}, {}", self.symbol, self.unit)
        }
    }
}

/// Dónde querría ir un rótulo, en píxeles desde el borde de arriba.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LabelAnchor {
    pub y_px: f32,
}

/// Marcas «redondas» (1, 2 o 5 × 10ⁿ) dentro de `range`, unas `approx_count`.
/// Rango de ancho cero: la única marca. Rango no finito o invertido: ninguna.
pub(crate) fn major_marks(range: (f64, f64), approx_count: usize) -> Vec<f64> {
    const MAX_MARKS: i64 = 1000;
    let (low, high) = range;
    if approx_count == 0 || !low.is_finite() || !high.is_finite() || high < low {
        return Vec::new();
    }
    if high == low {
        return vec![low];
    }
    let raw = (high - low) / approx_count as f64;
    let magnitude = 10f64.powf(raw.log10().floor());
    let normalised = raw / magnitude;
    let step = magnitude
        * if normalised <= 1.0 {
            1.0
        } else if normalised <= 2.0 {
            2.0
        } else if normalised <= 5.0 {
            5.0
        } else {
            10.0
        };
    if !step.is_finite() || step <= 0.0 {
        return Vec::new();
    }
    // Un pequeño margen para que 0.6 de más o de menos no pierda la última.
    let first = (low / step - 1e-9).ceil() as i64;
    let last = (high / step + 1e-9).floor() as i64;
    if last - first > MAX_MARKS {
        return Vec::new();
    }
    (first..=last).map(|k| k as f64 * step).collect()
}

/// Desplazamientos verticales (en píxeles) para que los rótulos de `anchors`
/// no se monten: separados al menos `min_gap_px`, en el mismo orden y dentro
/// de `0..=plot_height_px`. Un ancla no finita no se mueve.
pub(crate) fn place_labels(
    anchors: &[LabelAnchor],
    plot_height_px: f32,
    min_gap_px: f32,
) -> Vec<f32> {
    let mut offsets = vec![0.0; anchors.len()];
    let mut order: Vec<usize> = (0..anchors.len())
        .filter(|&i| anchors[i].y_px.is_finite())
        .collect();
    order.sort_by(|&a, &b| anchors[a].y_px.total_cmp(&anchors[b].y_px));
    let mut placed: Vec<f32> = order.iter().map(|&i| anchors[i].y_px).collect();
    // Hacia abajo: cada uno, al menos `min_gap_px` por debajo del anterior.
    for k in 0..placed.len() {
        placed[k] = placed[k].max(0.0);
        if k > 0 {
            placed[k] = placed[k].max(placed[k - 1] + min_gap_px);
        }
    }
    // Si se pasó del fondo, se sube de abajo arriba.
    let mut limit = plot_height_px.max(0.0);
    for k in (0..placed.len()).rev() {
        placed[k] = placed[k].min(limit);
        limit = placed[k] - min_gap_px;
    }
    for (k, &i) in order.iter().enumerate() {
        offsets[i] = placed[k] - anchors[i].y_px;
    }
    offsets
}

/// El valor de cada serie en `x`, por interpolación lineal entre sus nodos;
/// `None` fuera de su rango o si no tiene puntos.
pub(crate) fn reading_at(series: &[Series], x: f64) -> Vec<(String, Option<f64>)> {
    series
        .iter()
        .map(|s| (s.name.clone(), value_at(&s.finite(), x)))
        .collect()
}

fn value_at(points: &[[f64; 2]], x: f64) -> Option<f64> {
    if !x.is_finite() {
        return None;
    }
    if let [only] = points {
        return (only[0] == x).then_some(only[1]);
    }
    points.windows(2).find_map(|pair| {
        let (a, b) = (pair[0], pair[1]);
        if x < a[0].min(b[0]) || x > a[0].max(b[0]) {
            return None;
        }
        if a[0] == b[0] {
            return Some(a[1]);
        }
        Some(a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]))
    })
}

/// Las series como CSV (coma como separador, punto decimal). Con la misma X en
/// todas, una tabla con una columna por serie; si no, un bloque por serie,
/// separados por una línea en blanco. Los títulos van entre comillas porque
/// llevan coma («H, m»). Sin NaN: los puntos no finitos se omiten.
pub(crate) fn to_csv(series: &[Series], x_title: &AxisTitle, y_titles: &[AxisTitle]) -> String {
    let quoted = |text: &str| format!("\"{}\"", text.replace('"', "\"\""));
    let y_name = |i: usize| match y_titles.get(i) {
        Some(title) => title.text(),
        None => series[i].name.clone(),
    };
    let columns: Vec<Vec<[f64; 2]>> = series.iter().map(Series::finite).collect();
    let xs = |points: &Vec<[f64; 2]>| points.iter().map(|p| p[0]).collect::<Vec<f64>>();
    let same_x = columns.windows(2).all(|pair| xs(&pair[0]) == xs(&pair[1]));
    if series.is_empty() {
        return format!("{}\n", quoted(&x_title.text()));
    }
    if same_x {
        let mut header = vec![quoted(&x_title.text())];
        header.extend((0..series.len()).map(|i| quoted(&y_name(i))));
        let mut out = header.join(",") + "\n";
        for row in 0..columns[0].len() {
            let mut cells = vec![columns[0][row][0].to_string()];
            cells.extend(columns.iter().map(|c| c[row][1].to_string()));
            out += &(cells.join(",") + "\n");
        }
        return out;
    }
    let blocks: Vec<String> = columns
        .iter()
        .enumerate()
        .map(|(i, points)| {
            let mut out = format!("{},{}\n", quoted(&x_title.text()), quoted(&y_name(i)));
            for p in points {
                out += &format!("{},{}\n", p[0], p[1]);
            }
            out
        })
        .collect();
    blocks.join("\n")
}

/// El número con `decimals` decimales; «—» si no es finito.
pub(crate) fn format_value(value: f64, decimals: usize) -> String {
    if value.is_finite() {
        format!("{value:.decimals$}")
    } else {
        "—".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color32 = crate::theme::LIGHT.head;

    fn s(name: &str, points: &[[f64; 2]]) -> Series {
        Series::new(name, points.to_vec(), RED)
    }

    const Q: AxisTitle = AxisTitle {
        symbol: "Q",
        unit: "m³/h",
    };
    const H: AxisTitle = AxisTitle {
        symbol: "H",
        unit: "m",
    };

    #[test]
    fn axis_title_joins_symbol_and_unit() {
        assert_eq!(Q.text(), "Q, m³/h");
        assert_eq!(H.text(), "H, m");
    }

    #[test]
    fn axis_title_without_unit_is_just_the_symbol() {
        let ratio = AxisTitle {
            symbol: "M/Mmax",
            unit: "",
        };
        assert_eq!(ratio.text(), "M/Mmax");
    }

    #[test]
    fn major_marks_are_one_two_five_steps() {
        assert_eq!(
            major_marks((0.0, 100.0), 5),
            vec![0.0, 20.0, 40.0, 60.0, 80.0, 100.0]
        );
        assert_eq!(major_marks((0.0, 1.0), 4), vec![0.0, 0.5, 1.0]);
        // Un rango que no empieza en una marca: solo las que caen dentro.
        assert_eq!(major_marks((3.0, 47.0), 5), vec![10.0, 20.0, 30.0, 40.0]);
    }

    #[test]
    fn major_marks_on_a_zero_range_do_not_loop() {
        assert_eq!(major_marks((5.0, 5.0), 5), vec![5.0]);
        assert!(major_marks((0.0, 10.0), 0).is_empty());
    }

    #[test]
    fn major_marks_on_nan_range_are_empty() {
        assert!(major_marks((f64::NAN, 1.0), 5).is_empty());
        assert!(major_marks((0.0, f64::INFINITY), 5).is_empty());
        assert!(major_marks((10.0, 0.0), 5).is_empty());
    }

    #[test]
    fn series_finite_drops_nan_points() {
        let series = s(
            "a",
            &[
                [0.0, 1.0],
                [1.0, f64::NAN],
                [f64::INFINITY, 2.0],
                [3.0, 4.0],
            ],
        );
        assert_eq!(series.finite(), vec![[0.0, 1.0], [3.0, 4.0]]);
    }

    #[test]
    fn series_builders_set_their_flags() {
        let plain = s("a", &[]);
        assert!(plain.label && !plain.dashed && plain.width > 0.0);
        assert!(plain.clone().dashed().dashed);
        assert!(!plain.unlabeled().label);
    }

    #[test]
    fn labels_that_collide_are_pushed_apart_and_keep_order() {
        let anchors = [
            LabelAnchor { y_px: 50.0 },
            LabelAnchor { y_px: 52.0 },
            LabelAnchor { y_px: 53.0 },
        ];
        let offsets = place_labels(&anchors, 200.0, 14.0);
        let placed: Vec<f32> = anchors
            .iter()
            .zip(&offsets)
            .map(|(a, o)| a.y_px + o)
            .collect();
        assert!(placed[1] - placed[0] >= 14.0 - 1e-3);
        assert!(placed[2] - placed[1] >= 14.0 - 1e-3);
        assert!(placed[0] < placed[1] && placed[1] < placed[2]);
    }

    #[test]
    fn labels_stay_inside_the_plot_height() {
        let anchors = [LabelAnchor { y_px: 99.0 }; 4];
        let offsets = place_labels(&anchors, 100.0, 10.0);
        for (anchor, offset) in anchors.iter().zip(&offsets) {
            let y = anchor.y_px + offset;
            assert!((0.0..=100.0).contains(&y), "y = {y}");
        }
        let mut placed: Vec<f32> = offsets.iter().map(|o| 99.0 + o).collect();
        placed.sort_by(f32::total_cmp);
        assert!(placed.windows(2).all(|w| w[1] - w[0] >= 10.0 - 1e-3));
    }

    #[test]
    fn a_single_label_is_not_moved() {
        assert_eq!(
            place_labels(&[LabelAnchor { y_px: 40.0 }], 100.0, 14.0),
            vec![0.0]
        );
        assert!(place_labels(&[], 100.0, 14.0).is_empty());
    }

    #[test]
    fn labels_with_a_nan_anchor_do_not_move() {
        let anchors = [LabelAnchor { y_px: f32::NAN }, LabelAnchor { y_px: 30.0 }];
        let offsets = place_labels(&anchors, 100.0, 14.0);
        assert_eq!(offsets[0], 0.0);
        assert!(offsets.iter().all(|o| o.is_finite()));
    }

    #[test]
    fn reading_interpolates_between_nodes() {
        let series = [s("H", &[[0.0, 10.0], [10.0, 20.0]])];
        assert_eq!(
            reading_at(&series, 5.0),
            vec![("H".to_string(), Some(15.0))]
        );
        assert_eq!(reading_at(&series, 10.0)[0].1, Some(20.0));
    }

    #[test]
    fn reading_outside_the_range_is_none() {
        let series = [s("H", &[[0.0, 10.0], [10.0, 20.0]])];
        assert_eq!(reading_at(&series, -1.0)[0].1, None);
        assert_eq!(reading_at(&series, 11.0)[0].1, None);
        assert_eq!(reading_at(&series, f64::NAN)[0].1, None);
    }

    #[test]
    fn reading_of_an_empty_series_is_none() {
        let series = [s("H", &[]), s("P", &[[1.0, 2.0]])];
        let readings = reading_at(&series, 1.0);
        assert_eq!(readings[0].1, None);
        // Un solo punto: solo se lee justo en él.
        assert_eq!(readings[1].1, Some(2.0));
        assert_eq!(reading_at(&series, 1.5)[1].1, None);
    }

    #[test]
    fn csv_has_a_header_with_units_and_no_nan() {
        let series = [s("H", &[[0.0, 10.0], [1.0, f64::NAN], [2.0, 30.0]])];
        let csv = to_csv(&series, &Q, &[H]);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "\"Q, m³/h\",\"H, m\"");
        assert_eq!(&lines[1..], ["0,10", "2,30"]);
        assert!(!csv.contains("NaN"));
    }

    #[test]
    fn csv_of_series_with_the_same_x_is_one_table() {
        let series = [
            s("H", &[[0.0, 10.0], [1.0, 20.0]]),
            s("P", &[[0.0, 1.5], [1.0, 2.5]]),
        ];
        let csv = to_csv(
            &series,
            &Q,
            &[
                H,
                AxisTitle {
                    symbol: "P",
                    unit: "kW",
                },
            ],
        );
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "\"Q, m³/h\",\"H, m\",\"P, kW\"");
        assert_eq!(&lines[1..], ["0,10,1.5", "1,20,2.5"]);
    }

    #[test]
    fn csv_of_series_with_different_x_makes_blocks() {
        let series = [s("H", &[[0.0, 10.0]]), s("P", &[[5.0, 1.0], [6.0, 2.0]])];
        let csv = to_csv(
            &series,
            &Q,
            &[
                H,
                AxisTitle {
                    symbol: "P",
                    unit: "kW",
                },
            ],
        );
        let blocks: Vec<&str> = csv.split("\n\n").collect();
        assert_eq!(blocks.len(), 2);
        assert!(blocks[0].contains("\"H, m\"") && blocks[0].contains("0,10"));
        assert!(blocks[1].contains("\"P, kW\"") && blocks[1].contains("6,2"));
    }

    #[test]
    fn csv_uses_the_series_name_when_there_is_no_title() {
        let series = [s("Motor, IEC", &[[0.0, 1.0]])];
        let csv = to_csv(&series, &Q, &[]);
        assert_eq!(csv.lines().next().unwrap(), "\"Q, m³/h\",\"Motor, IEC\"");
    }

    #[test]
    fn format_value_of_nan_is_a_dash() {
        assert_eq!(format_value(f64::NAN, 1), "—");
        assert_eq!(format_value(f64::INFINITY, 1), "—");
        assert_eq!(format_value(31.234, 1), "31.2");
        assert_eq!(format_value(7.0, 0), "7");
    }
}
