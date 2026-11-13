//! Las herramientas de los pasos del álabe: una columna de iconos que flota
//! sobre la gráfica, como la del meridiano. Aquí vive qué herramientas hay y
//! cuándo están habilitadas; pintarlas es de `icons::tool_column`.

use eframe::egui;

use crate::blade_development::BladeChart;
use crate::icons::{self, ToolSpec};
use hm_design::blade_setup::{BladeFamily, BladeShape};

/// Lo que ocupan las etiquetas del eje vertical, a la izquierda del lienzo.
pub(crate) const AXIS_LABELS: f32 = 48.0;

/// Lo que se reserva debajo del trazado de β (estado, lectura y desviaciones)
/// mientras esas líneas no pasan al lienzo.
pub(crate) const BELOW_PLOT: f32 = 100.0;

/// El alto mínimo de un trazado: cabe la columna de cinco iconos con sus
/// márgenes.
const MIN_PLOT_HEIGHT: f32 = 5.0 * icons::TOOL_SIZE
    + 4.0 * icons::TOOL_GAP
    + 2.0 * icons::COLUMN_PAD
    + 2.0 * icons::COLUMN_MARGIN;

/// La parte del ancho de la gráfica que se deja libre por la izquierda para
/// que la columna no tape la primera manija.
const LEFT_ROOM: f64 = 0.10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BladeTool {
    Undo,
    Redo,
    Straighten,
    Shape,
    Help,
    BackToGulich,
    Edges,
}

impl BladeTool {
    fn icon(self) -> &'static str {
        match self {
            BladeTool::Undo => icons::UNDO,
            BladeTool::Redo => icons::REDO,
            BladeTool::Straighten => icons::STRAIGHTEN,
            BladeTool::Shape => icons::SHAPE,
            BladeTool::Help => icons::HELP,
            BladeTool::BackToGulich => icons::BACK_TO_GULICH,
            BladeTool::Edges => icons::EDGES,
        }
    }

    fn label(self) -> &'static str {
        match self {
            BladeTool::Undo => "Deshacer",
            BladeTool::Redo => "Rehacer",
            BladeTool::Straighten => "Volver a recta",
            BladeTool::Shape => "Forma y líneas de corriente",
            BladeTool::Help => "Ayuda",
            BladeTool::BackToGulich => "Volver a Gülich",
            BladeTool::Edges => "Espesor, entrada y salida",
        }
    }

    fn help(self) -> &'static str {
        match self {
            BladeTool::Undo => "Deshacer (Ctrl+Z)",
            BladeTool::Redo => "Rehacer (Mayús+Ctrl+Z)",
            BladeTool::Straighten => {
                "Volver a recta: pone a cero las desviaciones; los extremos no se tocan."
            }
            BladeTool::Shape => {
                "Forma y líneas de corriente: la forma del álabe, cuántas líneas y las \
                 desviaciones, en una ventana"
            }
            BladeTool::Help => "Ayuda de la gráfica",
            BladeTool::BackToGulich => {
                "Volver a Gülich: borra los nodos guardados; la curva vuelve a seguir al diseño."
            }
            BladeTool::Edges => {
                "Espesor, entrada y salida: «cubo = tapa» y la forma de los bordes, en una \
                 ventana"
            }
        }
    }
}

fn specs(list: &[(BladeTool, bool)]) -> Vec<(BladeTool, ToolSpec)> {
    list.iter()
        .map(|&(tool, enabled)| {
            (
                tool,
                ToolSpec {
                    icon: tool.icon(),
                    label: tool.label(),
                    help: tool.help(),
                    enabled,
                    selected: false,
                },
            )
        })
        .collect()
}

/// Las herramientas de la pestaña β(r), con su estado.
pub(crate) fn beta_tools(
    can_undo: bool,
    can_redo: bool,
    has_bow: bool,
) -> Vec<(BladeTool, ToolSpec)> {
    specs(&[
        (BladeTool::Undo, can_undo),
        (BladeTool::Redo, can_redo),
        (BladeTool::Straighten, has_bow),
        (BladeTool::Shape, true),
        // `with_help` la enciende con el texto de la pestaña.
        (BladeTool::Help, false),
    ])
}

/// Las herramientas de Espesor y bordes y de Perfil.
pub(crate) fn edge_tools(
    can_undo: bool,
    can_redo: bool,
    thickness_edited: bool,
) -> Vec<(BladeTool, ToolSpec)> {
    specs(&[
        (BladeTool::Undo, can_undo),
        (BladeTool::Redo, can_redo),
        (BladeTool::BackToGulich, thickness_edited),
        // `with_help` enciende la ayuda con el texto de la pestaña.
        (BladeTool::Edges, true),
        (BladeTool::Help, false),
    ])
}

/// El alto del trazado: lo que queda, menos lo que se reserva debajo, con un
/// mínimo.
pub(crate) fn plot_height(available: f32, reserved: f32) -> f32 {
    (available - reserved).max(MIN_PLOT_HEIGHT)
}

/// El aviso de las formas 2D en el espesor y el perfil, centrado en el lienzo.
pub(crate) fn stage3_notice(ui: &mut egui::Ui) {
    let area = ui.available_rect_before_wrap();
    let palette = crate::theme::palette(ui.ctx());
    let font = egui::TextStyle::Heading.resolve(ui.style());
    ui.painter().text(
        area.center(),
        egui::Align2::CENTER_CENTER,
        "El espesor y el perfil de las formas 2D llegan en la etapa 3",
        font,
        palette.text_weak,
    );
}

/// Dónde guarda egui, por fotograma, el rectángulo de la columna, para que un
/// arrastre que empieza bajo ella no agarre una manija.
pub(crate) fn column_id() -> egui::Id {
    egui::Id::unique("blade_icon_column")
}

/// El límite izquierdo de una gráfica con sitio para la columna.
pub(crate) fn with_left_room(x0: f64, x1: f64) -> f64 {
    let span = (x1 - x0).abs();
    if span.is_finite() && span > 0.0 {
        x0.min(x1) - LEFT_ROOM * span
    } else {
        x0
    }
}

/// Las herramientas de una pestaña y dónde se anota la que se pulsó: lo que
/// las gráficas necesitan para pintar su columna.
pub(crate) struct Column<'a> {
    tools: &'a [(BladeTool, ToolSpec)],
    pressed: &'a mut Option<BladeTool>,
    /// El texto de ayuda fijado sobre el lienzo, si se pidió.
    help: Option<&'static str>,
}

impl<'a> Column<'a> {
    pub(crate) fn new(
        tools: &'a [(BladeTool, ToolSpec)],
        pressed: &'a mut Option<BladeTool>,
    ) -> Self {
        Self {
            tools,
            pressed,
            help: None,
        }
    }

    /// Con la ayuda fijada sobre el lienzo.
    pub(crate) fn with_help(mut self, help: Option<&'static str>) -> Self {
        self.help = help;
        self
    }

    /// Pinta la columna sobre el trazado que empieza en `origin` y ocupa
    /// `size`, y anota la herramienta pulsada.
    pub(crate) fn paint(&mut self, ui: &mut egui::Ui, origin: egui::Pos2, size: egui::Vec2) {
        *self.pressed = paint_column(ui, origin, size, self.tools).or(*self.pressed);
        if let Some(text) = self.help {
            help_overlay(ui, egui::Rect::from_min_size(origin, size), text);
        }
    }
}

/// El texto de ayuda de la gráfica de cada pestaña. Con una forma 2D, el
/// espesor y el perfil dicen que llegan en la etapa 3.
pub(crate) fn help_text(chart: BladeChart, shape: BladeShape) -> &'static str {
    let three_d = shape.family() == BladeFamily::ThreeD;
    match (chart, three_d) {
        (BladeChart::Beta, true) => {
            "β(x) de cada línea de corriente, en grados; x es la fracción de la longitud \
             meridional del álabe. Gruesas: cubo y tapa; sus manijas naranjas dan la forma. \
             Azules: la entrada de la tapa mueve la incidencia y la salida fija β2."
        }
        (BladeChart::Beta, false) => {
            "β(r) del álabe, en grados. Gris: la recta del 1D. Naranjas: dan la forma. \
             Azules: los extremos; β1 mueve la incidencia y β2 se fija a mano (vacía su \
             caja para volver a Euler)."
        }
        (BladeChart::Thickness, true) => {
            "e(x) en mm; x es la fracción de la longitud meridional del álabe. Arrastra los \
             nodos: el espesor no baja del mínimo de fundición, 3 mm (1,5 mm en la salida). \
             Doble clic en una cota para escribirla; clic derecho para añadir o quitar nodos."
        }
        (BladeChart::Profile, true) => {
            "Perfil: el álabe con su espesor en el plano conforme, donde los ángulos son los \
             verdaderos. A trazos, la línea media. Con nariz, arrastra Lp en la línea de unión \
             y, en el afilado, la punta y la asimetría; con la salida con forma, su longitud \
             y, en el limado, el espesor final. Clic derecho sobre la nariz o la salida cambia \
             el tipo."
        }
        (BladeChart::Thickness | BladeChart::Profile, false) => {
            "El espesor y el perfil de las formas 2D llegan en la etapa 3."
        }
    }
}

fn help_id() -> egui::Id {
    egui::Id::unique("blade_help_open")
}

/// Si la ayuda está fijada sobre el lienzo. Vive en la memoria de egui: no va
/// al proyecto. `HMF_HELP=1` la abre al arrancar, para capturas.
pub(crate) fn help_open(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(help_id()))
        .unwrap_or_else(|| std::env::var_os("HMF_HELP").is_some())
}

pub(crate) fn toggle_help(ctx: &egui::Context) {
    let open = help_open(ctx);
    ctx.data_mut(|data| data.insert_temp(help_id(), !open));
}

/// Enciende la herramienta de ayuda con su texto y su estado.
pub(crate) fn with_help(tools: &mut [(BladeTool, ToolSpec)], text: &'static str, open: bool) {
    for (tool, spec) in tools {
        if *tool == BladeTool::Help {
            spec.enabled = true;
            spec.selected = open;
            spec.help = text;
        }
    }
}

/// El texto de ayuda sobre el lienzo, a la derecha de la columna, sin marco.
fn help_overlay(ui: &egui::Ui, canvas: egui::Rect, text: &str) {
    let palette = crate::theme::palette(ui.ctx());
    let left =
        AXIS_LABELS + icons::COLUMN_MARGIN + icons::TOOL_SIZE + 2.0 * icons::COLUMN_PAD + 12.0;
    let width = (canvas.width() - left - 24.0).max(120.0);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = ui
        .painter()
        .layout(text.to_owned(), font, palette.text, width);
    let at = canvas.min + egui::vec2(left, icons::COLUMN_MARGIN + 6.0);
    let backing = egui::Rect::from_min_size(at, galley.size()).expand(6.0);
    ui.painter()
        .rect_filled(backing, 4.0, palette.chart_bg.gamma_multiply(0.9));
    ui.painter().galley(at, galley, palette.text);
}

/// Líneas de lectura sobre el lienzo, abajo a la izquierda, sin marco. Cada
/// línea lleva su color.
pub(crate) fn reading_overlay(
    ui: &egui::Ui,
    canvas: egui::Rect,
    lines: &[(String, egui::Color32)],
) {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let mut y = canvas.bottom() - icons::COLUMN_MARGIN;
    for (text, color) in lines.iter().rev() {
        let rect = ui.painter().text(
            egui::pos2(canvas.left() + icons::COLUMN_MARGIN, y),
            egui::Align2::LEFT_BOTTOM,
            text,
            font.clone(),
            *color,
        );
        y = rect.top() - 2.0;
    }
}

/// Pinta la columna sobre el trazado que empieza en `origin` y ocupa `size`, y
/// devuelve la herramienta pulsada.
pub(crate) fn paint_column(
    ui: &mut egui::Ui,
    origin: egui::Pos2,
    size: egui::Vec2,
    tools: &[(BladeTool, ToolSpec)],
) -> Option<BladeTool> {
    let area = egui::Rect::from_min_size(origin, size);
    let rect = icons::tool_column_rect(area, tools.len(), AXIS_LABELS);
    ui.data_mut(|data| data.insert_temp(column_id(), rect));
    let specs: Vec<ToolSpec> = tools.iter().map(|(_, spec)| *spec).collect();
    icons::tool_column(ui, rect, &specs).map(|index| tools[index].0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(tools: &[(BladeTool, ToolSpec)]) -> Vec<(BladeTool, bool)> {
        tools
            .iter()
            .map(|(tool, spec)| (*tool, spec.enabled))
            .collect()
    }

    #[test]
    fn beta_tools_enable_follows_history_and_bows() {
        let none = beta_tools(false, false, false);
        assert_eq!(
            enabled(&none)[..3],
            [
                (BladeTool::Undo, false),
                (BladeTool::Redo, false),
                (BladeTool::Straighten, false)
            ]
        );
        let all = beta_tools(true, true, true);
        assert!(enabled(&all)[..3].iter().all(|(_, on)| *on));
        let undo_only = beta_tools(true, false, false);
        assert_eq!(
            enabled(&undo_only)[..3],
            [
                (BladeTool::Undo, true),
                (BladeTool::Redo, false),
                (BladeTool::Straighten, false)
            ]
        );
    }

    #[test]
    fn edge_tools_enable_follows_history_and_thickness_edits() {
        let none = edge_tools(false, false, false);
        assert_eq!(
            enabled(&none)[..3],
            [
                (BladeTool::Undo, false),
                (BladeTool::Redo, false),
                (BladeTool::BackToGulich, false)
            ]
        );
        let all = edge_tools(true, true, true);
        assert!(enabled(&all)[..3].iter().all(|(_, on)| *on));
        assert!(!edge_tools(true, true, false)[2].1.enabled);
    }

    #[test]
    fn edge_tools_have_distinct_icons_and_labels() {
        let tools = edge_tools(true, true, true);
        for (index, (_, spec)) in tools.iter().enumerate() {
            assert!(!spec.icon.is_empty() && !spec.help.is_empty());
            for (_, other) in &tools[..index] {
                assert_ne!(spec.icon, other.icon);
                assert_ne!(spec.label, other.label);
            }
        }
    }

    #[test]
    fn help_text_exists_for_every_chart_and_shape() {
        for chart in [BladeChart::Beta, BladeChart::Thickness, BladeChart::Profile] {
            for shape in BladeShape::ALL {
                assert!(!help_text(chart, shape).is_empty(), "{chart:?} {shape:?}");
            }
        }
    }

    #[test]
    fn two_d_thickness_and_profile_help_says_stage_3() {
        for chart in [BladeChart::Thickness, BladeChart::Profile] {
            assert!(help_text(chart, BladeShape::Free2D).contains("etapa 3"));
        }
    }

    #[test]
    fn help_toggle_is_not_saved_in_the_project() {
        // Vive en la memoria de egui; los `Inputs` no tienen dónde guardarla.
        let ctx = egui::Context::default();
        assert!(!help_open(&ctx));
        toggle_help(&ctx);
        assert!(help_open(&ctx));
        toggle_help(&ctx);
        assert!(!help_open(&ctx));
        let before = crate::model::Inputs::default();
        assert_eq!(before, crate::model::Inputs::default());
    }

    #[test]
    fn with_help_turns_on_only_the_help_tool() {
        let mut tools = beta_tools(false, false, false);
        assert!(!tools[4].1.enabled);
        with_help(&mut tools, "texto", true);
        assert!(tools[4].1.enabled && tools[4].1.selected);
        assert_eq!(tools[4].1.help, "texto");
        assert!(!tools[0].1.enabled && !tools[0].1.selected);
    }

    #[test]
    fn the_shape_tool_is_always_enabled() {
        for (can_undo, has_bow) in [(false, false), (true, true)] {
            let tools = beta_tools(can_undo, can_undo, has_bow);
            let shape = tools.iter().find(|(tool, _)| *tool == BladeTool::Shape);
            assert!(shape.is_some_and(|(_, spec)| spec.enabled));
        }
    }

    #[test]
    fn beta_tools_have_distinct_icons_and_labels() {
        let tools = beta_tools(true, true, true);
        for (index, (_, spec)) in tools.iter().enumerate() {
            assert!(!spec.icon.is_empty() && !spec.help.is_empty());
            for (_, other) in &tools[..index] {
                assert_ne!(spec.icon, other.icon);
                assert_ne!(spec.label, other.label);
            }
        }
    }

    #[test]
    fn the_minimum_plot_height_holds_the_five_icon_column() {
        let column = icons::column_height(5) + 2.0 * icons::COLUMN_MARGIN;
        assert!(MIN_PLOT_HEIGHT >= column, "{MIN_PLOT_HEIGHT} < {column}");
    }

    #[test]
    fn the_column_and_help_draw_in_a_narrow_canvas() {
        let tools = beta_tools(true, true, true);
        for width in [320.0_f32, 650.0, 1500.0] {
            egui::__run_test_ui(|ui| {
                let mut pressed = None;
                let mut column = Column::new(&tools, &mut pressed)
                    .with_help(Some(help_text(BladeChart::Beta, BladeShape::Free3D)));
                column.paint(
                    ui,
                    egui::Pos2::ZERO,
                    egui::vec2(width, MIN_PLOT_HEIGHT + 100.0),
                );
                reading_overlay(
                    ui,
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 300.0)),
                    &[("lectura".to_string(), crate::theme::palette(ui.ctx()).text)],
                );
            });
        }
    }

    #[test]
    fn the_stage_3_notice_draws() {
        egui::__run_test_ui(stage3_notice);
    }

    #[test]
    fn plot_height_never_goes_under_the_minimum() {
        assert_eq!(plot_height(100.0, 120.0), MIN_PLOT_HEIGHT);
        assert_eq!(plot_height(f32::NAN, 120.0), MIN_PLOT_HEIGHT);
    }

    #[test]
    fn plot_height_of_a_huge_window_is_what_is_left() {
        assert_eq!(plot_height(1000.0, 120.0), 880.0);
    }

    #[test]
    fn left_room_leaves_a_tenth_of_the_span() {
        assert!((with_left_room(0.0, 1.0) - -0.1).abs() < 1e-12);
        assert!((with_left_room(40.0, 105.0) - 33.5).abs() < 1e-9);
    }

    #[test]
    fn left_room_of_a_degenerate_range_is_the_start() {
        assert_eq!(with_left_room(5.0, 5.0), 5.0);
        assert_eq!(with_left_room(5.0, f64::NAN), 5.0);
    }
}
