//! Carril de pasos (a la izquierda) y fila de pestañas del paso elegido.
//!
//! El estado de un paso lo dicen icono, texto del tooltip y color: nunca solo
//! el color.

use eframe::egui;
use egui::{Color32, FontId, Sense};

use crate::App;
use crate::diagnostics;
use crate::fonts::{self, Weight};
use crate::icons;
use crate::steps::{self, Health, Pane, Step};
use crate::theme::{self, Palette};
use crate::workspace::Status;

/// Ancho del carril, del spec.
pub(crate) const RAIL_WIDTH: f32 = 218.0;

/// Alto de un segmento de la píldora de pestañas, con el mismo aire que las
/// baldosas de la barra del visor.
const SEGMENT_H: f32 = icons::TOOL_SIZE;
/// Relleno horizontal de cada segmento, hueco entre ellos y separador antes
/// de «3D al lado».
const SEGMENT_PAD: f32 = 12.0;
const SEGMENT_GAP: f32 = 4.0;
const SEPARATOR: f32 = 10.0;
/// Lo que hay que dejar libre arriba para que la píldora no tape el
/// contenido de una pestaña que no es un lienzo: su alto, el margen de
/// arriba y un respiro.
pub(crate) const PILL_RESERVED: f32 =
    SEGMENT_H + 2.0 * icons::COLUMN_PAD + icons::COLUMN_MARGIN + 6.0;

/// Dónde guarda egui, por fotograma, el rectángulo de la píldora.
pub(crate) fn pill_id() -> egui::Id {
    egui::Id::unique("pane_pill")
}

pub(crate) fn status_icon(status: Status) -> &'static str {
    match status {
        Status::Done => icons::STEP_DONE,
        Status::Review => icons::STEP_REVIEW,
        Status::Error => icons::ERRORS,
        Status::Pending => icons::STEP_PENDING,
    }
}

pub(crate) fn status_label(status: Status) -> &'static str {
    match status {
        Status::Done => "Hecho",
        Status::Review => "Por revisar",
        Status::Error => "Con error",
        Status::Pending => "Pendiente",
    }
}

pub(crate) fn status_color(p: &Palette, status: Status) -> Color32 {
    match status {
        Status::Done => p.status_done,
        Status::Review => p.status_review,
        Status::Error => p.status_error,
        Status::Pending => p.status_pending,
    }
}

/// El estado calculado de un paso. Con las cajas en error los resultados son
/// de las entradas anteriores: ningún paso cuenta como hecho.
pub(super) fn health(app: &App, step: Step) -> Health {
    let live = app.outcome.as_ref().filter(|_| app.errors.is_empty());
    steps::step_health(step, live, &app.errors, diagnostics::current(app))
}

pub(crate) fn status_of(app: &App, step: Step) -> Status {
    app.workspace.status(step, health(app, step))
}

fn tooltip(app: &App, step: Step, status: Status) -> String {
    let (warnings, errors) = steps::step_counts(step, diagnostics::current(app));
    let mut text = format!("{}: {}", step.title(), status_label(status));
    if errors > 0 {
        text.push_str(&format!(" · {errors} errores"));
    }
    if warnings > 0 {
        text.push_str(&format!(" · {warnings} avisos"));
    }
    text
}

/// Lo que se puede pulsar en el carril.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RailAction {
    Step(Step),
    Pane(Pane),
    /// Abrir o cerrar el visor 3D en el panel lateral.
    ToggleSide,
}

/// Una entrada bajo el paso elegido: una pestaña suya o «3D al lado».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RailEntry {
    pub action: RailAction,
    pub label: &'static str,
    pub selected: bool,
}

/// Las entradas que van bajo el paso elegido: sus pestañas (si tiene más de
/// una) y, en los pasos 3 a 5 fuera de la pestaña 3D, «3D al lado». Con ellas
/// las vistas se cambian sin una fila de pestañas encima del contenido.
pub(crate) fn sub_entries(step: Step, active: Pane, side_open: bool) -> Vec<RailEntry> {
    let panes = step.panes();
    if panes.len() < 2 {
        return Vec::new();
    }
    let mut entries: Vec<RailEntry> = panes
        .iter()
        .map(|&pane| RailEntry {
            action: RailAction::Pane(pane),
            label: pane.label(),
            selected: pane == active,
        })
        .collect();
    if step.side_3d() && active != Pane::Model3d {
        entries.push(RailEntry {
            action: RailAction::ToggleSide,
            label: "3D al lado",
            selected: side_open,
        });
    }
    entries
}

/// El carril. Devuelve lo pulsado: un paso, una de sus pestañas o «3D al lado».
pub(super) fn rail(ui: &mut egui::Ui, app: &App) -> Option<RailAction> {
    let p = theme::palette(ui.ctx());
    let frame = egui::Frame::new()
        .fill(p.rail_bg)
        .inner_margin(egui::Margin::symmetric(6, 8));
    let mut picked: Option<RailAction> = None;
    egui::Panel::left("steps")
        .exact_size(RAIL_WIDTH)
        .resizable(false)
        .frame(frame)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for step in Step::ALL {
                    if row(ui, app, step, p).clicked() {
                        picked = Some(RailAction::Step(step));
                    }
                    if app.workspace.step() == step {
                        let entries =
                            sub_entries(step, app.workspace.pane(), app.view3d.panel_open);
                        for entry in entries {
                            if sub_row(ui, &entry, p).clicked() {
                                picked = Some(entry.action);
                            }
                        }
                    }
                }
            });
        });
    picked
}

/// Una fila: icono de estado, «n · título» y la línea de valores clave.
fn row(ui: &mut egui::Ui, app: &App, step: Step, p: &Palette) -> egui::Response {
    const ICON_W: f32 = 26.0;
    let status = status_of(app, step);
    let selected = app.workspace.step() == step;
    let pad = egui::vec2(8.0, 6.0);
    let width = ui.available_width();
    let text_w = width - 2.0 * pad.x - ICON_W;
    let body = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::TextStyle::Small.resolve(ui.style());
    let summary = steps::step_summary(step, &app.session.inputs, app.outcome.as_ref());
    // El texto tenue no llega a AA sobre la fila elegida: ahí va el normal.
    let summary_color = if selected { p.text } else { p.text_weak };
    let painter = ui.painter();
    let title = painter.layout(
        format!("{} · {}", step.number(), step.title()),
        FontId::new(body.size, fonts::family(Weight::Semibold)),
        p.text,
        text_w,
    );
    let summary = painter.layout(summary, small, summary_color, text_w);
    let icon = painter.layout_no_wrap(
        status_icon(status).to_string(),
        FontId::new(body.size * 1.3, egui::FontFamily::Proportional),
        status_color(p, status),
    );
    let height = 2.0 * pad.y + title.size().y + 2.0 + summary.size().y;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 6.0, p.rail_selected_bg);
        let bar = egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height()));
        painter.rect_filled(bar, 2.0, p.accent);
    } else if response.hovered() {
        painter.rect_filled(rect, 6.0, p.rail_selected_bg.gamma_multiply(0.5));
    }
    painter.galley(rect.min + pad, icon, p.text);
    let text_x = rect.left() + pad.x + ICON_W;
    painter.galley(
        egui::pos2(text_x, rect.top() + pad.y),
        title.clone(),
        p.text,
    );
    painter.galley(
        egui::pos2(text_x, rect.top() + pad.y + title.size().y + 2.0),
        summary,
        summary_color,
    );
    response.on_hover_text(tooltip(app, step, status))
}

/// Una entrada bajo el paso elegido, sangrada hasta el texto del paso.
fn sub_row(ui: &mut egui::Ui, entry: &RailEntry, p: &Palette) -> egui::Response {
    const INDENT: f32 = 34.0;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), Sense::click());
    if entry.selected {
        ui.painter().rect_filled(rect, 5.0, p.accent_soft);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, 5.0, p.rail_selected_bg.gamma_multiply(0.5));
    }
    let ink = if entry.selected { p.accent } else { p.text };
    let weight = if entry.selected {
        Weight::Semibold
    } else {
        Weight::Regular
    };
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    ui.painter().text(
        egui::pos2(rect.left() + INDENT, rect.center().y),
        egui::Align2::LEFT_CENTER,
        entry.label,
        FontId::new(size, fonts::family(weight)),
        ink,
    );
    if entry.action == RailAction::ToggleSide {
        response.on_hover_text("Visor 3D en un panel a la derecha")
    } else {
        response
    }
}

/// Dónde caen la píldora y sus segmentos: arriba y centrada en `area`. Los
/// anchos son los de cada pestaña y, si lo hay, el de «3D al lado».
fn pill_layout(
    area: egui::Rect,
    tab_widths: &[f32],
    toggle_width: Option<f32>,
) -> (egui::Rect, Vec<egui::Rect>, Option<egui::Rect>) {
    let pad = icons::COLUMN_PAD;
    let mut inner: f32 =
        tab_widths.iter().sum::<f32>() + SEGMENT_GAP * tab_widths.len().saturating_sub(1) as f32;
    if let Some(width) = toggle_width {
        inner += SEPARATOR + SEGMENT_GAP + width;
    }
    let size = egui::vec2(inner + 2.0 * pad, SEGMENT_H + 2.0 * pad);
    let min = egui::pos2(
        (area.center().x - 0.5 * size.x).max(area.min.x),
        area.min.y + icons::COLUMN_MARGIN,
    );
    let pill = egui::Rect::from_min_size(min, size);
    let mut x = pill.min.x + pad;
    let y = pill.min.y + pad;
    let segments = tab_widths
        .iter()
        .map(|&width| {
            let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width, SEGMENT_H));
            x += width + SEGMENT_GAP;
            rect
        })
        .collect();
    let toggle = toggle_width.map(|width| {
        let left = x + SEPARATOR;
        egui::Rect::from_min_size(egui::pos2(left, y), egui::vec2(width, SEGMENT_H))
    });
    (pill, segments, toggle)
}

/// Un segmento de la píldora; devuelve si se pulsó.
fn segment(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    label: &str,
    selected: bool,
    tip: Option<&str>,
    p: &Palette,
) -> bool {
    let response = ui.interact(
        rect,
        ui.scope_id().with(("pane_pill_segment", label)),
        Sense::click(),
    );
    let fill = if selected {
        p.accent_soft
    } else if response.hovered() {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        Color32::TRANSPARENT
    };
    let ink = if selected { p.accent } else { p.text };
    ui.painter().rect_filled(rect, 4.0, fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::TextStyle::Body.resolve(ui.style()),
        ink,
    );
    let response = match tip {
        Some(tip) => response.on_hover_text(tip),
        None => response,
    };
    response.clicked()
}

/// Las pestañas del paso como una píldora flotante arriba y centrada en
/// `area`, encima del contenido. Con `side_3d` (pasos 3 a 5, fuera de la
/// pestaña 3D) lleva el botón «3D al lado». Devuelve la pestaña pulsada.
pub(super) fn pane_pill(
    ui: &mut egui::Ui,
    step: Step,
    active: Pane,
    side_3d: Option<&mut bool>,
    area: egui::Rect,
) -> Option<Pane> {
    let side_3d = side_3d.filter(|_| step.side_3d() && active != Pane::Model3d);
    let p = theme::palette(ui.ctx());
    let font = egui::TextStyle::Body.resolve(ui.style());
    let width_of = |ui: &egui::Ui, text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), p.text)
            .size()
            .x
            + 2.0 * SEGMENT_PAD
    };
    let panes = step.panes();
    let tab_widths: Vec<f32> = panes
        .iter()
        .map(|pane| width_of(ui, pane.label()))
        .collect();
    let toggle_width = side_3d.as_ref().map(|_| width_of(ui, "3D al lado"));
    let (pill, segments, toggle) = pill_layout(area, &tab_widths, toggle_width);
    ui.data_mut(|data| data.insert_temp(pill_id(), pill));
    let mut picked = None;
    // En una capa intermedia (por debajo de los modales): queda encima del visor y recibe los clics
    // antes que él.
    let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::unique("pane_pill_layer"));
    ui.scope_builder(
        egui::UiBuilder::new().layer_id(layer).max_rect(pill),
        |ui| {
            ui.painter().rect(
                pill,
                6.0,
                ui.visuals().window_fill,
                ui.visuals().widgets.noninteractive.bg_stroke,
                egui::StrokeKind::Inside,
            );
            for (&pane, &rect) in panes.iter().zip(&segments) {
                if segment(ui, rect, pane.label(), active == pane, None, p) && pane != active {
                    picked = Some(pane);
                }
            }
            if let (Some(open), Some(rect)) = (side_3d, toggle) {
                let x = rect.min.x - 0.5 * SEPARATOR - SEGMENT_GAP;
                ui.painter().line_segment(
                    [
                        egui::pos2(x, pill.min.y + icons::COLUMN_PAD + 4.0),
                        egui::pos2(x, pill.max.y - icons::COLUMN_PAD - 4.0),
                    ],
                    ui.visuals().widgets.noninteractive.bg_stroke,
                );
                if segment(
                    ui,
                    rect,
                    "3D al lado",
                    *open,
                    Some("Visor 3D en un panel a la derecha"),
                    p,
                ) {
                    *open = !*open;
                }
            }
        },
    );
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Status; 4] = [Status::Done, Status::Review, Status::Error, Status::Pending];

    #[test]
    fn status_icons_and_labels_are_distinct() {
        for (index, status) in ALL.iter().enumerate() {
            for other in &ALL[..index] {
                assert_ne!(status_icon(*status), status_icon(*other));
                assert_ne!(status_label(*status), status_label(*other));
            }
        }
    }

    #[test]
    fn rail_leaves_room_for_the_centre_at_900() {
        // El centro necesita al menos lo que b70e3ca le da a 900 px con letra
        // Grande: aquí se fija como mínimo la fila de pestañas más larga.
        const { assert!(900.0 - RAIL_WIDTH >= 640.0) };
    }

    #[test]
    fn the_pill_is_centred_at_the_top_and_inside_the_area() {
        for width in [420.0, 700.0, 1200.0] {
            let area = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(width, 500.0));
            let (pill, segments, toggle) =
                pill_layout(area, &[90.0, 40.0, 140.0, 90.0], Some(100.0));
            assert_eq!(segments.len(), 4);
            assert!(pill.min.y > area.min.y && pill.min.y < area.min.y + 20.0);
            assert!(pill.min.x >= area.min.x);
            for rect in segments.iter().chain(toggle.iter()) {
                assert!(pill.contains_rect(*rect), "{width}");
            }
            if pill.width() < area.width() {
                assert!((pill.center().x - area.center().x).abs() < 1.0, "{width}");
            }
            let last = segments.last().unwrap();
            assert!(!last.intersects(toggle.unwrap()));
        }
    }

    #[test]
    fn the_pill_reserve_covers_the_pill() {
        let area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 500.0));
        let (pill, _, _) = pill_layout(area, &[100.0], None);
        assert!(PILL_RESERVED > pill.max.y - area.min.y);
    }

    #[test]
    fn rail_width_is_the_one_of_the_spec() {
        assert_eq!(RAIL_WIDTH.to_bits(), 218.0f32.to_bits());
    }

    fn labels(entries: &[RailEntry]) -> Vec<&'static str> {
        entries.iter().map(|e| e.label).collect()
    }

    #[test]
    fn a_step_with_one_pane_has_no_sub_entries() {
        for step in [Step::Point, Step::Volute, Step::Performance, Step::Report] {
            let entries = sub_entries(step, step.panes()[0], false);
            assert!(entries.is_empty(), "{step:?}");
        }
    }

    #[test]
    fn the_meridian_lists_its_panes_and_the_side_toggle() {
        let entries = sub_entries(Step::Meridian, Pane::Meridian, false);
        assert_eq!(
            labels(&entries),
            ["Meridiano", "3D", "Lecturas", "3D al lado"]
        );
        let selected: Vec<bool> = entries.iter().map(|e| e.selected).collect();
        assert_eq!(selected, [true, false, false, false]);
        assert_eq!(entries[1].action, RailAction::Pane(Pane::Model3d));
        assert_eq!(entries[3].action, RailAction::ToggleSide);
    }

    #[test]
    fn the_side_toggle_follows_its_state_and_hides_in_the_3d_pane() {
        let on = sub_entries(Step::BladeAngles, Pane::Beta, true);
        assert!(on.last().unwrap().selected);
        assert_eq!(on.last().unwrap().label, "3D al lado");
        // En la propia pestaña 3D no tiene sentido «3D al lado».
        let in_3d = sub_entries(Step::BladeAngles, Pane::Model3d, true);
        assert!(!labels(&in_3d).contains(&"3D al lado"));
        let selected: Vec<&str> = in_3d
            .iter()
            .filter(|e| e.selected)
            .map(|e| e.label)
            .collect();
        assert_eq!(selected, ["3D"]);
    }

    #[test]
    fn a_step_without_a_side_panel_has_no_toggle() {
        let entries = sub_entries(Step::Main, Pane::Values, false);
        assert_eq!(labels(&entries), ["Valores", "3D"]);
    }
}
