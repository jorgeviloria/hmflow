//! Las herramientas de los pasos del álabe: una columna de iconos que flota
//! sobre la gráfica, como la del meridiano. Aquí vive qué herramientas hay y
//! cuándo están habilitadas; pintarlas es de `icons::tool_column`.

use eframe::egui;

use crate::icons::{self, ToolSpec};

/// Lo que ocupan las etiquetas del eje vertical, a la izquierda del lienzo.
pub(crate) const AXIS_LABELS: f32 = 48.0;

/// Lo que se reserva debajo del trazado de β (estado, lectura y desviaciones)
/// mientras esas líneas no pasan al lienzo.
pub(crate) const BELOW_PLOT: f32 = 120.0;

/// El alto mínimo de un trazado.
const MIN_PLOT_HEIGHT: f32 = 160.0;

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
            BladeTool::Help => "Ayuda de la gráfica: llega en un paso posterior de esta etapa",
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
        // Se enciende en la tarea que le da su texto.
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
        // La ayuda se enciende en la tarea que le da su texto.
        (BladeTool::Edges, true),
        (BladeTool::Help, false),
    ])
}

/// El alto del trazado: lo que queda, menos lo que se reserva debajo, con un
/// mínimo.
pub(crate) fn plot_height(available: f32, reserved: f32) -> f32 {
    (available - reserved).max(MIN_PLOT_HEIGHT)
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
}

impl<'a> Column<'a> {
    pub(crate) fn new(
        tools: &'a [(BladeTool, ToolSpec)],
        pressed: &'a mut Option<BladeTool>,
    ) -> Self {
        Self { tools, pressed }
    }

    /// Pinta la columna sobre el trazado que empieza en `origin` y ocupa
    /// `size`, y anota la herramienta pulsada.
    pub(crate) fn paint(&mut self, ui: &mut egui::Ui, origin: egui::Pos2, size: egui::Vec2) {
        *self.pressed = paint_column(ui, origin, size, self.tools).or(*self.pressed);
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
