//! La columna de iconos del visor: encuadrar, corte, medir, perspectiva,
//! imagen y ventana aparte. Solo la lista y su estado son lógica propia; el
//! pintado sigue el patrón de la columna del meridiano.

use eframe::egui;

use crate::icons::{self, COLUMN_MARGIN, COLUMN_PAD, TOOL_GAP, TOOL_SIZE, column_height};
use crate::settings::ToolbarStyle;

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

/// Ayuda de las herramientas que aún no funcionan (salen deshabilitadas).
const LATER: &str = "Llega en una tarea posterior de E5";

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
            Tool::Cut | Tool::Measure | Tool::Image | Tool::Window => LATER,
        }
    }

    /// Si la herramienta ya está implementada (se irán activando una a una).
    fn implemented(self) -> bool {
        matches!(self, Tool::Fit | Tool::Perspective)
    }
}

/// Lo que decide qué iconos están habilitados y cuáles encendidos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ToolState {
    pub has_scene: bool,
    pub perspective: bool,
    pub cut_on: bool,
    pub measuring: bool,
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
                Tool::Window => state.window_available,
                _ => state.has_scene,
            };
        let selected = match tool {
            Tool::Cut => state.cut_on,
            Tool::Measure => state.measuring,
            Tool::Perspective => state.perspective,
            _ => false,
        };
        (tool, enabled, selected)
    })
    .collect()
}

/// Cuántas herramientas hay.
const COUNT: usize = 6;

/// Dónde cae la barra de iconos dentro del área del visor: flotante, abajo y
/// centrada, en horizontal.
pub(crate) fn column_rect(area: egui::Rect) -> egui::Rect {
    let size = egui::vec2(column_height(COUNT), TOOL_SIZE + 2.0 * COLUMN_PAD);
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

/// Pinta la columna y devuelve la herramienta pulsada, si hay.
pub(crate) fn icon_column(
    ui: &mut egui::Ui,
    column: egui::Rect,
    tools: &[(Tool, bool, bool)],
) -> Option<Tool> {
    let mut pressed = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
        egui::Frame::NONE
            .fill(ui.visuals().window_fill)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(6.0)
            .inner_margin(COLUMN_PAD)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = TOOL_GAP;
                ui.horizontal(|ui| {
                    for &(tool, enabled, selected) in tools {
                        let button = icons::icon_button(
                            ui,
                            tool.icon(),
                            tool.label(),
                            ToolbarStyle::IconsOnly,
                        )
                        .min_size(egui::vec2(TOOL_SIZE, TOOL_SIZE))
                        .selected(selected);
                        let response = ui.add_enabled(enabled, button);
                        if response
                            .on_hover_text(tool.help())
                            .on_disabled_hover_text(tool.help())
                            .clicked()
                        {
                            pressed = Some(tool);
                        }
                    }
                });
            });
    });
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
