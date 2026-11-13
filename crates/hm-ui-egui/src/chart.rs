//! Núcleo común de las gráficas (E6): series, títulos de eje, marcas de
//! rejilla, colocación de rótulos, lectura interpolada y CSV. Sin `egui_plot`:
//! todo esto se prueba sin interfaz.
// Las tareas 3 a 7 de E6 lo van usando; hasta entonces hay piezas sin usar.
#![allow(dead_code)]

use std::hash::Hash;

use eframe::egui::{self, Color32, RichText};
use egui_plot::{GridMark, Line, LineStyle, Plot, PlotPoint, PlotPoints, PlotUi, Points, Text};

use hm_units::{Unit, parse_unit};

use crate::settings::UnitPrefs;
use crate::theme::Palette;
use crate::unit_field::Magnitude;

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
    /// Si se rellena el área bajo la curva hasta esa `y`.
    pub fill: Option<f64>,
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
            fill: None,
        }
    }

    pub(crate) fn dashed(mut self) -> Self {
        self.dashed = true;
        self
    }

    /// Rellena, con poca opacidad, el área entre la curva y `y`.
    pub(crate) fn filled(mut self, y: f64) -> Self {
        self.fill = Some(y);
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

/// Cuántas marcas mayores se piden por eje (el paso sale 1, 2 o 5 × 10ⁿ).
const GRID_MARKS: usize = 6;
/// Opacidad del relleno bajo una curva.
const FILL_ALPHA: f32 = 0.07;
/// Separación mínima entre rótulos sobre las curvas, en píxeles.
const LABEL_GAP_PX: f32 = 14.0;

/// Una unidad de pantalla: la que Configuración prefiere para una magnitud.
/// Pasa de SI a esa unidad y da el nombre que va en el título del eje.
pub(crate) struct Conv {
    pub label: &'static str,
    unit: Option<Unit>,
}

impl Conv {
    /// La unidad preferida de `magnitude`, o la de fábrica si las preferencias
    /// no la conocen.
    pub(crate) fn of(magnitude: Magnitude, prefs: &UnitPrefs) -> Self {
        let choices = magnitude.units();
        let choice = prefs
            .get(magnitude)
            .and_then(|symbol| choices.iter().find(|c| c.symbol == symbol))
            .or_else(|| choices.first());
        Self {
            label: choice.map_or("", |c| c.label),
            unit: choice.and_then(|c| parse_unit(c.symbol).ok()),
        }
    }

    /// El valor SI pasado a la unidad de pantalla (sin cambio si no hay unidad).
    pub(crate) fn show(&self, si: f64) -> f64 {
        self.unit.as_ref().map_or(si, |unit| unit.from_si(si))
    }
}

/// Cómo se dibuja una gráfica.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Style {
    pub x: AxisTitle,
    pub y: AxisTitle,
    /// Miniatura: sin ejes ni rejilla.
    pub compact: bool,
    /// Lado, si la gráfica es cuadrada.
    pub square: Option<f32>,
}

impl Style {
    pub(crate) fn new(x: AxisTitle, y: AxisTitle) -> Self {
        Self {
            x,
            y,
            compact: false,
            square: None,
        }
    }

    pub(crate) fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    pub(crate) fn square(mut self, side: f32) -> Self {
        self.square = Some(side);
        self
    }

    pub(crate) fn show_axes(&self) -> [bool; 2] {
        [!self.compact; 2]
    }

    pub(crate) fn show_grid(&self) -> bool {
        !self.compact
    }
}

/// Marcas mayores de un eje con el paso de cada una (el que `egui_plot` usa
/// para el grosor de la línea).
pub(crate) fn grid_marks(bounds: (f64, f64), approx_count: usize) -> Vec<(f64, f64)> {
    let marks = major_marks(bounds, approx_count);
    let step = match marks.as_slice() {
        [first, second, ..] => second - first,
        _ => (bounds.1 - bounds.0).abs().max(f64::MIN_POSITIVE),
    };
    marks.into_iter().map(|value| (value, step)).collect()
}

/// Los desplazamientos de `place_labels`, o `None` si los rótulos no caben en
/// la gráfica (entonces no se pinta ninguno).
pub(crate) fn label_layout(
    anchors: &[LabelAnchor],
    plot_height_px: f32,
    min_gap_px: f32,
) -> Option<Vec<f32>> {
    if anchors.len() as f32 * min_gap_px > plot_height_px {
        return None;
    }
    Some(place_labels(anchors, plot_height_px, min_gap_px))
}

/// El color del texto de un rótulo: el de su curva si se lee sobre el papel
/// (3:1, como cualquier trazo del tema); si no (los grises de apoyo, a 1,8:1),
/// el del texto atenuado.
pub(crate) fn label_color(color: Color32, palette: &Palette) -> Color32 {
    if crate::theme::contrast_ratio(color, palette.paper) >= 3.0 {
        color
    } else {
        palette.text_weak
    }
}

/// Como `label_layout`, pero dejando sitio al texto: un rótulo de debajo de su
/// ancla ocupa `min_gap_px` hacia abajo y uno de encima, hacia arriba, así que
/// ninguna ancla puede estar a menos de un renglón de los bordes.
pub(crate) fn frame_layout(
    anchors: &[LabelAnchor],
    plot_height_px: f32,
    min_gap_px: f32,
) -> Option<Vec<f32>> {
    let shifted: Vec<LabelAnchor> = anchors
        .iter()
        .map(|a| LabelAnchor {
            y_px: a.y_px - min_gap_px,
        })
        .collect();
    label_layout(&shifted, plot_height_px - 2.0 * min_gap_px, min_gap_px)
}

/// Una `Plot` con el aspecto común: rejilla mayor tenue, títulos de eje con
/// «símbolo, unidad», sin leyenda y sin zoom, arrastre ni desplazamiento (el
/// llamador reactiva lo que necesite).
pub(crate) fn plot(
    id: impl Hash + std::fmt::Debug,
    style: &Style,
    palette: &Palette,
) -> Plot<'static> {
    let mut plot = Plot::new(id)
        .allow_zoom(false)
        .allow_drag(false)
        .allow_scroll(false)
        .allow_boxed_zoom(false)
        .allow_double_click_reset(false)
        .show_axes(style.show_axes())
        .show_grid(style.show_grid());
    // Sacando una imagen no hay cursor ni lectura bajo el puntero.
    if crate::chart_export::capturing() {
        plot = plot.show_x(false).show_y(false);
    }
    if let Some(side) = style.square {
        plot = plot.width(side).height(side);
    }
    if !style.compact {
        let spacer = |input: egui_plot::GridInput| {
            grid_marks(input.bounds, GRID_MARKS)
                .into_iter()
                .map(|(value, step_size)| GridMark { value, step_size })
                .collect()
        };
        plot = plot
            .x_axis_label(style.x.text())
            .y_axis_label(style.y.text())
            .x_grid_spacer(spacer)
            .y_grid_spacer(spacer)
            .grid_color(palette.chart_grid);
        plot = plot.cursor_color(palette.text_weak);
    }
    plot
}

/// El rótulo de una marca de eje con los decimales que pide su paso: 0,5 sale
/// «0.5» y no «0» (el de egui_plot redondea el paso).
pub(crate) fn step_text(value: f64, step: f64) -> String {
    let decimals = if step.is_finite() && step > 0.0 {
        (-step.log10()).ceil().clamp(0.0, 6.0) as usize
    } else {
        0
    };
    format!("{value:.decimals$}")
}

/// Para `Plot::x_axis_formatter` y `y_axis_formatter`.
pub(crate) fn step_formatter(
    mark: egui_plot::GridMark,
    _range: &std::ops::RangeInclusive<f64>,
) -> String {
    step_text(mark.value, mark.step_size)
}

/// Pinta una `Plot` con el fondo, el marco y los ejes de las gráficas: se
/// ajustan en un ámbito del `Ui` para no tocar el resto de la aplicación.
pub(crate) trait ShowChart<'a> {
    fn show_chart<R>(
        self,
        ui: &mut egui::Ui,
        build: impl FnOnce(&mut PlotUi<'a>) -> R + 'a,
    ) -> egui_plot::PlotResponse<R>;
}

impl<'a> ShowChart<'a> for Plot<'a> {
    fn show_chart<R>(
        self,
        ui: &mut egui::Ui,
        build: impl FnOnce(&mut PlotUi<'a>) -> R + 'a,
    ) -> egui_plot::PlotResponse<R> {
        let palette = crate::theme::palette(ui.ctx());
        ui.scope(|ui| {
            let visuals = ui.visuals_mut();
            visuals.extreme_bg_color = palette.chart_bg;
            visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, palette.chart_axis);
            self.show(ui, build)
        })
        .inner
    }
}

/// Dibuja las series y, si caben, el rótulo de cada una junto a su último
/// punto, del color de la curva, sin montarse con los demás.
pub(crate) fn draw_series(plot_ui: &mut PlotUi<'_>, series: &[Series]) {
    for s in series {
        let points = s.finite();
        if points.is_empty() {
            continue;
        }
        let mut line = Line::new(s.name.clone(), PlotPoints::from(points))
            .color(s.color)
            .width(s.width);
        if s.dashed {
            line = line.style(LineStyle::dashed_loose());
        }
        if let Some(y) = s.fill {
            line = line.fill(y as f32).fill_alpha(FILL_ALPHA);
        }
        plot_ui.line(line);
    }
    let palette = crate::theme::palette(plot_ui.ctx());
    let transform = *plot_ui.transform();
    let frame = *transform.frame();
    let at = |p: [f64; 2]| transform.position_from_point(&PlotPoint::new(p[0], p[1]));
    // Cada rótulo va junto al último punto, del lado donde la curva no pasa.
    let labelled: Vec<(&Series, egui::Pos2, bool)> = series
        .iter()
        .filter(|s| s.label)
        .filter_map(|s| {
            let points = s.finite();
            let end = at(*points.last()?);
            Some((
                s,
                end,
                label_below(&points.iter().map(|&p| at(p)).collect::<Vec<_>>()),
            ))
        })
        .collect();
    let anchors: Vec<LabelAnchor> = labelled
        .iter()
        .map(|(_, end, below)| LabelAnchor {
            y_px: end.y - frame.top()
                + if *below {
                    LABEL_GAP_PX / 2.0
                } else {
                    -LABEL_GAP_PX / 2.0
                },
        })
        .collect();
    let Some(offsets) = frame_layout(&anchors, frame.height(), LABEL_GAP_PX) else {
        return;
    };
    for ((s, end, below), offset) in labelled.iter().zip(offsets) {
        // Un poco a la izquierda del punto: así no queda bajo su marcador.
        let mut pos = *end;
        pos.x -= LABEL_GAP_PX / 2.0;
        pos.y += offset;
        let align = if *below {
            egui::Align2::RIGHT_TOP
        } else {
            egui::Align2::RIGHT_BOTTOM
        };
        plot_ui.text(
            Text::new(
                "",
                transform.value_from_position(pos),
                RichText::new(format!("{} ", s.name))
                    .small()
                    .color(label_color(s.color, palette)),
            )
            .anchor(align),
        );
    }
}

/// ¿Va el rótulo bajo el final de la curva? Sí si la curva llega bajando (en
/// pantalla): entonces lo de arriba a la izquierda es la propia curva. Mira
/// el punto más cercano que está al menos 20 px atrás.
pub(crate) fn label_below(screen: &[egui::Pos2]) -> bool {
    let Some(end) = screen.last() else {
        return false;
    };
    screen
        .iter()
        .rev()
        .find(|p| (**p - *end).length() >= 20.0)
        .is_some_and(|before| before.y < end.y)
}

/// El punto de diseño: un círculo y, junto a él, su valor.
pub(crate) fn design_point(plot_ui: &mut PlotUi<'_>, at: [f64; 2], text: &str, color: Color32) {
    if !at[0].is_finite() || !at[1].is_finite() {
        return;
    }
    plot_ui.points(Points::new("", vec![at]).radius(5.0).color(color));
    plot_ui.text(
        Text::new(
            "",
            PlotPoint::new(at[0], at[1]),
            RichText::new(format!(" {text}")).small().color(color),
        )
        .anchor(egui::Align2::LEFT_BOTTOM),
    );
}

/// `HMF_CURSOR=0.6` (solo para capturas; `HMF_CHART` ya es de las gráficas del
/// álabe): fracción 0..=1 del eje Q donde se deja el cursor.
pub(crate) fn parse_cursor(value: &str) -> Option<f64> {
    let fraction: f64 = value.parse().ok()?;
    (0.0..=1.0).contains(&fraction).then_some(fraction)
}

pub(crate) fn forced_cursor() -> Option<f64> {
    std::env::var("HMF_CURSOR")
        .ok()
        .as_deref()
        .and_then(parse_cursor)
}

/// Dónde guarda egui la X bajo el puntero de las gráficas apiladas.
pub(crate) fn shared_cursor_id() -> egui::Id {
    egui::Id::NULL.with("chart_shared_cursor")
}

/// La lectura de una línea sobre las gráficas apiladas, sin marco.
pub(crate) fn reading_strip(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).strong());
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
    fn marks_use_the_decimals_of_their_step() {
        assert_eq!(step_text(0.5, 0.5), "0.5");
        assert_eq!(step_text(0.2, 0.2), "0.2");
        assert_eq!(step_text(1.0, 1.0), "1");
        assert_eq!(step_text(50.0, 50.0), "50");
        assert_eq!(step_text(0.25, 0.05), "0.25");
        assert_eq!(step_text(3.0, f64::NAN), "3");
        assert_eq!(step_text(3.0, 0.0), "3");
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

    #[test]
    fn compact_style_hides_axes_and_grid() {
        let full = Style::new(Q, H);
        assert_eq!((full.show_axes(), full.show_grid()), ([true, true], true));
        let small = Style::new(Q, H).compact();
        assert_eq!(
            (small.show_axes(), small.show_grid()),
            ([false, false], false)
        );
        assert_eq!(Style::new(Q, H).square(240.0).square, Some(240.0));
    }

    #[test]
    fn grid_marks_carry_their_step() {
        let marks = grid_marks((0.0, 100.0), 5);
        assert_eq!(
            marks,
            vec![
                (0.0, 20.0),
                (20.0, 20.0),
                (40.0, 20.0),
                (60.0, 20.0),
                (80.0, 20.0),
                (100.0, 20.0)
            ]
        );
        assert!(grid_marks((f64::NAN, 1.0), 5).is_empty());
        // Una sola marca: su paso es el ancho del rango, no cero.
        assert!(grid_marks((5.0, 5.0), 5).iter().all(|m| m.1 > 0.0));
    }

    #[test]
    fn label_text_is_always_readable_on_the_paper() {
        use crate::theme::{DARK, LIGHT, contrast_ratio};
        for p in [&LIGHT, &DARK] {
            for color in [
                p.head,
                p.power,
                p.npsh_r,
                p.efficiency,
                p.hub,
                p.shroud,
                p.blade,
                p.reference,
                p.construction,
            ] {
                let used = label_color(color, p);
                assert!(contrast_ratio(used, p.paper) >= 3.0, "{used:?}");
            }
            // Los colores con contraste de sobra no se cambian.
            assert_eq!(label_color(p.head, p), p.head);
            // Un color que no se lee sobre el papel pasa al texto atenuado, que llega a AA.
            assert_eq!(label_color(p.paper, p), p.text_weak);
            assert!(contrast_ratio(p.text_weak, p.paper) >= 4.5);
        }
    }

    #[test]
    fn display_units_follow_the_preferences() {
        let defaults = UnitPrefs::default();
        let flow = Conv::of(Magnitude::Flow, &defaults);
        assert_eq!(flow.label, "m³/h");
        // 1 m³/s son 3600 m³/h.
        assert!((flow.show(1.0) - 3600.0).abs() < 1e-6);
        let prefs = UnitPrefs {
            flow: "gpm",
            head: "ft",
            ..UnitPrefs::default()
        };
        let gpm = Conv::of(Magnitude::Flow, &prefs);
        assert_eq!(gpm.label, "gpm");
        assert!((gpm.show(1.0 / 3600.0) - 4.402_867).abs() < 1e-3);
        let feet = Conv::of(Magnitude::Head, &prefs);
        assert_eq!(feet.label, "ft");
        assert!((feet.show(1.0) - 3.280_84).abs() < 1e-4);
        // Una magnitud sin selector no convierte ni rotula.
        let none = Conv::of(Magnitude::Fraction, &prefs);
        assert_eq!((none.label, none.show(5.0)), ("", 5.0));
    }

    #[test]
    fn a_filled_series_remembers_where_it_is_filled_to() {
        let plain = Series::new("a", vec![], crate::theme::LIGHT.head);
        assert_eq!(plain.fill, None);
        assert_eq!(plain.filled(0.0).fill, Some(0.0));
    }

    #[test]
    fn a_label_goes_below_a_curve_that_arrives_falling() {
        let p = eframe::egui::pos2;
        // En pantalla, y crece hacia abajo: la curva viene de arriba.
        assert!(label_below(&[p(0.0, 10.0), p(50.0, 40.0)]));
        assert!(!label_below(&[p(0.0, 40.0), p(50.0, 10.0)]));
        // Un solo punto o todos muy juntos: arriba, como por defecto.
        assert!(!label_below(&[p(0.0, 0.0)]));
        assert!(!label_below(&[p(0.0, 0.0), p(1.0, 1.0)]));
        assert!(!label_below(&[]));
    }

    #[test]
    fn labels_keep_a_line_clear_of_both_edges() {
        let anchors = [
            LabelAnchor { y_px: 195.0 },
            LabelAnchor { y_px: 196.0 },
            LabelAnchor { y_px: 2.0 },
        ];
        let offsets = frame_layout(&anchors, 200.0, 14.0).unwrap();
        for (anchor, offset) in anchors.iter().zip(&offsets) {
            let y = anchor.y_px + offset;
            assert!((14.0..=186.0).contains(&y), "y = {y}");
        }
    }

    #[test]
    fn a_label_is_dropped_when_the_plot_is_too_small() {
        let anchors = [LabelAnchor { y_px: 5.0 }; 3];
        assert_eq!(label_layout(&anchors, 20.0, 14.0), None);
        assert_eq!(
            label_layout(&anchors, 200.0, 14.0).map(|o| o.len()),
            Some(3)
        );
        assert_eq!(label_layout(&[], 10.0, 14.0), Some(Vec::new()));
    }
}
