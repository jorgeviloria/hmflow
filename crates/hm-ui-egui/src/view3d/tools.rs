//! La columna de iconos del visor: encuadrar, corte, medir, perspectiva,
//! imagen y ventana aparte. Solo la lista y su estado son lógica propia; el
//! pintado sigue el patrón de la columna del meridiano.

use eframe::egui;

use crate::icons::{self, COLUMN_MARGIN, COLUMN_PAD, TOOL_GAP, TOOL_SIZE, column_height};

/// Las herramientas de la barra, de izquierda a derecha (el orden del spec).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    Fit,
    Cut,
    Measure,
    Perspective,
    Image,
    Window,
}

impl Tool {
    pub(crate) fn icon(self) -> &'static str {
        match self {
            Tool::Fit => icons::FIT,
            Tool::Cut => icons::CUT,
            Tool::Measure => icons::MEASURE,
            Tool::Perspective => icons::PERSPECTIVE,
            Tool::Image => icons::IMAGE,
            Tool::Window => icons::WINDOW,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Tool::Fit => "Encuadrar",
            Tool::Cut => "Corte",
            Tool::Measure => "Medir",
            Tool::Perspective => "Perspectiva",
            Tool::Image => "Imagen",
            Tool::Window => "Ventana aparte",
        }
    }

    pub(crate) fn help(self) -> &'static str {
        match self {
            Tool::Fit => "Encuadrar las piezas visibles",
            Tool::Perspective => "Perspectiva o vista ortográfica",
            Tool::Measure => "Medir la distancia entre dos puntos de la superficie (Esc borra)",
            Tool::Cut => "Cortar con un plano meridional o axial",
            Tool::Image => "Guardar la vista como imagen PNG",
            Tool::Window => "Sacar el visor a una ventana aparte (o traerlo de vuelta)",
        }
    }

    /// Si la herramienta ya está implementada (se irán activando una a una).
    fn implemented(self) -> bool {
        matches!(
            self,
            Tool::Fit | Tool::Perspective | Tool::Measure | Tool::Cut | Tool::Image | Tool::Window
        )
    }
}

/// Lo que decide qué iconos están habilitados y cuáles encendidos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ToolState {
    pub has_scene: bool,
    pub perspective: bool,
    pub cut_on: bool,
    pub measuring: bool,
    /// El visor está en su ventana aparte.
    pub windowed: bool,
    pub window_available: bool,
}

/// Cada herramienta con si está habilitada y si está encendida.
pub(crate) fn tools(state: &ToolState) -> Vec<(Tool, bool, bool)> {
    [
        Tool::Fit,
        Tool::Cut,
        Tool::Measure,
        Tool::Perspective,
        Tool::Image,
        Tool::Window,
    ]
    .into_iter()
    .map(|tool| {
        let enabled = tool.implemented()
            && match tool {
                Tool::Perspective => true,
                Tool::Window => state.window_available && state.has_scene,
                _ => state.has_scene,
            };
        let selected = match tool {
            Tool::Cut => state.cut_on,
            Tool::Measure => state.measuring,
            Tool::Perspective => state.perspective,
            Tool::Window => state.windowed,
            _ => false,
        };
        (tool, enabled, selected)
    })
    .collect()
}

/// Cuántas herramientas hay.
const COUNT: usize = 6;
/// Espacio del separador entre las herramientas y el botón de piezas.
const SEPARATOR: f32 = 8.0;

/// El hueco que la barra deja a la derecha para el botón de piezas.
pub(crate) fn pieces_slot(column: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_size(
        egui::pos2(
            column.max.x - COLUMN_PAD - TOOL_SIZE,
            column.min.y + COLUMN_PAD,
        ),
        egui::vec2(TOOL_SIZE, TOOL_SIZE),
    )
}

/// Dónde cae la barra de iconos dentro del área del visor: flotante, abajo y
/// centrada, en horizontal.
pub(crate) fn column_rect(area: egui::Rect) -> egui::Rect {
    // Seis herramientas, un separador y el hueco del botón de piezas.
    let size = egui::vec2(
        column_height(COUNT + 1) + SEPARATOR + TOOL_GAP,
        TOOL_SIZE + 2.0 * COLUMN_PAD,
    );
    egui::Rect::from_min_size(
        egui::pos2(
            area.center().x - 0.5 * size.x,
            area.max.y - COLUMN_MARGIN - size.y,
        ),
        size,
    )
}

/// Dónde guarda egui, por fotograma, el rectángulo de la columna.
pub(crate) fn column_id() -> egui::Id {
    egui::Id::unique("view3d_icon_column")
}

/// Una baldosa de icono de lado [`TOOL_SIZE`] en `rect`, sin pasar por el
/// layout de egui (medida exacta, para que la barra no se desajuste).
pub(crate) fn tile(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    icon: &str,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    let id = ui.scope_id().with(("view3d_tile", icon));
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    let visuals = ui.visuals();
    let fill = if selected {
        visuals.widgets.active.bg_fill
    } else if enabled && response.hovered() {
        visuals.widgets.hovered.bg_fill
    } else {
        visuals.widgets.inactive.weak_bg_fill
    };
    let ink = if enabled {
        visuals.text_color()
    } else {
        visuals.weak_text_color()
    };
    let font_size = egui::TextStyle::Body.resolve(ui.style()).size * 1.4;
    ui.painter().rect_filled(rect, 4.0, fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(font_size),
        ink,
    );
    response
}

/// Pinta la barra y devuelve la herramienta pulsada, si hay.
pub(crate) fn icon_column(
    ui: &mut egui::Ui,
    column: egui::Rect,
    tools: &[(Tool, bool, bool)],
) -> Option<Tool> {
    let mut pressed = None;
    ui.painter().rect(
        column,
        6.0,
        ui.visuals().window_fill,
        ui.visuals().widgets.noninteractive.bg_stroke,
        egui::StrokeKind::Inside,
    );
    for (index, &(tool, enabled, selected)) in tools.iter().enumerate() {
        let min = egui::pos2(
            column.min.x + COLUMN_PAD + index as f32 * (TOOL_SIZE + TOOL_GAP),
            column.min.y + COLUMN_PAD,
        );
        let rect = egui::Rect::from_min_size(min, egui::vec2(TOOL_SIZE, TOOL_SIZE));
        let response = tile(ui, rect, tool.icon(), selected, enabled);
        let clicked = response
            .on_hover_ui(|ui| {
                ui.strong(tool.label());
                ui.label(tool.help());
            })
            .clicked();
        if clicked {
            pressed = Some(tool);
        }
    }
    // Línea fina entre las herramientas y el botón de piezas.
    let slot = pieces_slot(column);
    let x = slot.min.x - TOOL_GAP - 0.5 * SEPARATOR;
    ui.painter().line_segment(
        [
            egui::pos2(x, column.min.y + COLUMN_PAD + 4.0),
            egui::pos2(x, column.max.y - COLUMN_PAD - 4.0),
        ],
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    pressed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> ToolState {
        ToolState {
            has_scene: true,
            perspective: true,
            cut_on: false,
            measuring: false,
            windowed: false,
            window_available: false,
        }
    }

    fn entry(list: &[(Tool, bool, bool)], tool: Tool) -> (bool, bool) {
        let found = list.iter().find(|entry| entry.0 == tool).unwrap();
        (found.1, found.2)
    }

    #[test]
    fn the_column_lists_the_six_tools_in_the_spec_order() {
        let order: Vec<Tool> = tools(&state()).iter().map(|entry| entry.0).collect();
        assert_eq!(
            order,
            [
                Tool::Fit,
                Tool::Cut,
                Tool::Measure,
                Tool::Perspective,
                Tool::Image,
                Tool::Window
            ]
        );
    }

    #[test]
    fn without_a_scene_only_perspective_stays_enabled() {
        let list = tools(&ToolState {
            has_scene: false,
            window_available: true,
            ..state()
        });
        for (tool, enabled, _) in list {
            assert_eq!(enabled, tool == Tool::Perspective, "{tool:?}");
        }
    }

    #[test]
    fn selected_follows_the_state() {
        let list = tools(&ToolState {
            perspective: false,
            cut_on: true,
            measuring: true,
            ..state()
        });
        assert!(entry(&list, Tool::Cut).1);
        assert!(entry(&list, Tool::Measure).1);
        assert!(!entry(&list, Tool::Perspective).1);
        assert!(entry(&tools(&state()), Tool::Perspective).1);
    }

    #[test]
    fn window_is_disabled_when_unavailable() {
        let list = tools(&ToolState {
            window_available: false,
            ..state()
        });
        assert!(!entry(&list, Tool::Window).0);
    }

    #[test]
    fn the_column_fits_the_six_icons() {
        let area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 600.0));
        let column = column_rect(area);
        assert!(column.width() >= COUNT as f32 * TOOL_SIZE);
        assert!((column.center().x - area.center().x).abs() < 1e-3);
        assert!(area.contains_rect(column));
    }

    #[test]
    fn a_drag_that_starts_in_the_column_does_not_orbit() {
        let area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 600.0));
        let column = column_rect(area);
        assert!(icons::blocked_by_column(column.center(), Some(column)));
        assert!(!icons::blocked_by_column(
            egui::pos2(700.0, 400.0),
            Some(column)
        ));
        assert!(!icons::blocked_by_column(column.center(), None));
    }
}
