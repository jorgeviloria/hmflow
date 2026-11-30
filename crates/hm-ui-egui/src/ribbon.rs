//! Cinta superior: acciones con iconos, resultados clave y estado.
//!
//! La lógica (fichas, tema, deshacer del paso) es pura y se prueba sin pintar;
//! `ribbon` solo la dibuja y devuelve qué acciones de archivo se pidieron.

use eframe::egui;

use crate::App;
use crate::bar::{MenuChoice, status, status_icon};
use crate::blade_beta::{BetaHistory, BetaSnapshot};
use crate::icons;
use crate::meridian;
use crate::model::{Inputs, Outcome};
use crate::steps::Step;

/// Una ficha de la cinta: etiqueta, valor y, si se puede abrir en el
/// inspector, la clave de su fila en el resumen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Figure {
    pub label: &'static str,
    pub value: String,
    pub key: Option<&'static str>,
}

/// d2, nq, η, NPSHr y P eje, en ese orden. Sin resultado, rayas y sin clave.
pub(crate) fn key_figures(outcome: Option<&Outcome>) -> [Figure; 5] {
    let dash = || "—".to_string();
    let figure = |label, key, value: Option<String>| Figure {
        label,
        key: value.as_ref().and(Some(key)),
        value: value.unwrap_or_else(dash),
    };
    let result = outcome.map(|outcome| &outcome.result);
    [
        figure(
            "d2",
            "d2",
            result.map(|r| format!("{:.0} mm", r.d2.si * 1000.0)),
        ),
        figure("nq", "nq", result.map(|r| format!("{:.0}", r.nq))),
        figure(
            "η",
            "eta",
            result.map(|r| format!("{:.1} %", r.eta * 100.0)),
        ),
        figure(
            "NPSHr",
            "npshr_d",
            result.map(|r| format!("{:.1} m", r.npshr_design.si)),
        ),
        figure(
            "P eje",
            "p_shaft",
            result.map(|r| format!("{:.1} kW", r.p_shaft.si / 1000.0)),
        ),
    ]
}

/// Sistema → Claro → Oscuro → Sistema.
pub(crate) fn next_theme(current: egui::ThemePreference) -> egui::ThemePreference {
    match current {
        egui::ThemePreference::System => egui::ThemePreference::Light,
        egui::ThemePreference::Light => egui::ThemePreference::Dark,
        egui::ThemePreference::Dark => egui::ThemePreference::System,
    }
}

/// El icono de la preferencia de tema actual.
pub(crate) fn theme_icon(preference: egui::ThemePreference) -> &'static str {
    match preference {
        egui::ThemePreference::System => icons::THEME_SYSTEM,
        egui::ThemePreference::Light => icons::THEME_LIGHT,
        egui::ThemePreference::Dark => icons::THEME_DARK,
    }
}

/// Los historiales que tiene la aplicación, uno por paso editable.
pub(crate) struct Histories<'a> {
    pub meridian: &'a mut meridian::History,
    pub beta: &'a mut BetaHistory,
}

/// Se puede deshacer en este paso. Solo Meridiano y Álabe β(r) tienen historial.
pub(crate) fn can_undo_step(step: Step, histories: &Histories) -> bool {
    match step {
        Step::Meridian => histories.meridian.can_undo(),
        Step::Blade => histories.beta.can_undo(),
        _ => false,
    }
}

/// Se puede rehacer en este paso.
pub(crate) fn can_redo_step(step: Step, histories: &Histories) -> bool {
    match step {
        Step::Meridian => histories.meridian.can_redo(),
        Step::Blade => histories.beta.can_redo(),
        _ => false,
    }
}

/// Deshace en el paso activo. `true` si cambió algo (hay que recalcular).
pub(crate) fn undo_step(step: Step, inputs: &mut Inputs, histories: &mut Histories) -> bool {
    match step {
        Step::Meridian => histories.meridian.undo(&mut inputs.meridian),
        Step::Blade => {
            let current = BetaSnapshot::of(inputs);
            histories
                .beta
                .undo(&current)
                .map(|s| s.apply(inputs))
                .is_some()
        }
        _ => false,
    }
}

/// Rehace en el paso activo. `true` si cambió algo.
pub(crate) fn redo_step(step: Step, inputs: &mut Inputs, histories: &mut Histories) -> bool {
    match step {
        Step::Meridian => histories.meridian.redo(&mut inputs.meridian),
        Step::Blade => {
            let current = BetaSnapshot::of(inputs);
            histories
                .beta
                .redo(&current)
                .map(|s| s.apply(inputs))
                .is_some()
        }
        _ => false,
    }
}

const BUTTON_HEIGHT: f32 = 50.0;
const FIGURE_WIDTH: f32 = 84.0;
/// Ancho mínimo de una ficha: cabe «71.2 kW» en monoespaciada.
const FIGURE_MIN: f32 = 64.0;

/// Cuántas fichas caben en `available` y con qué ancho: primero se estrechan
/// hasta `FIGURE_MIN`; si aun así no caben las cinco, se quedan las primeras.
fn figure_fit(available: f32, spacing: f32) -> (usize, f32) {
    let width = available / 5.0 - spacing;
    if width >= FIGURE_MIN {
        return (5, width.min(FIGURE_WIDTH));
    }
    let count = (available.max(0.0) / (FIGURE_MIN + spacing)).floor() as usize;
    (count.min(5), FIGURE_MIN)
}

/// Un botón de cinta: icono de 22 px sobre una etiqueta de 11 px. Sin
/// etiqueta (cinta estrecha) queda solo el icono.
fn ribbon_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    enabled: bool,
    show_label: bool,
    tooltip: &str,
) -> egui::Response {
    let width = if show_label { 58.0 } else { 34.0 };
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, BUTTON_HEIGHT), sense);
    let visuals = ui.visuals();
    let color = if enabled {
        visuals.text_color()
    } else {
        visuals.weak_text_color().gamma_multiply(0.6)
    };
    if enabled && response.hovered() {
        ui.painter()
            .rect_filled(rect, 6.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let icon_y = if show_label {
        rect.top() + 18.0
    } else {
        rect.center().y
    };
    ui.painter().text(
        egui::pos2(rect.center().x, icon_y),
        egui::Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(22.0),
        color,
    );
    if show_label {
        ui.painter().text(
            egui::pos2(rect.center().x, rect.bottom() - 9.0),
            egui::Align2::CENTER_CENTER,
            label,
            egui::TextStyle::Small.resolve(ui.style()),
            color,
        );
    }
    response.on_hover_text(tooltip)
}

/// Un grupo: sus botones en fila y el nombre del grupo debajo.
fn group(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 0.0);
        ui.horizontal(add);
        ui.label(egui::RichText::new(name).small().weak());
    });
    ui.separator();
}

/// La cinta: acciones con icono, resultados clave y estado. Devuelve las
/// acciones de archivo pedidas; `top_bar` las ejecuta junto con las del menú.
pub(super) fn ribbon(ui: &mut egui::Ui, app: &mut App) -> MenuChoice {
    let mut choice = MenuChoice::default();
    let show_labels = ui.available_width() > 1180.0;
    let step = app.step;
    ui.horizontal(|ui| {
        group(ui, "Proyecto", |ui| {
            let b = |ui: &mut egui::Ui, icon, label, tip: &str| {
                ribbon_button(ui, icon, label, true, show_labels, tip).clicked()
            };
            choice.new_design = b(ui, icons::NEW, "Nuevo", "Nuevo diseño (⌘N)");
            choice.open = b(ui, icons::OPEN, "Abrir", "Abrir un proyecto (⌘O)");
            choice.save = b(ui, icons::SAVE, "Guardar", "Guardar (⌘S)");
            choice.save_as = b(ui, icons::SAVE_AS, "Guardar como", "Guardar como…");
            choice.export_report = b(ui, icons::EXPORT, "Exportar", "Exportar informe (⌘E)");
        });
        let (can_undo, can_redo) = {
            let histories = Histories {
                meridian: &mut app.meridian_history,
                beta: &mut app.beta_history,
            };
            (
                can_undo_step(step, &histories),
                can_redo_step(step, &histories),
            )
        };
        let (mut undo, mut redo) = (false, false);
        group(ui, "Edición", |ui| {
            undo = ribbon_button(
                ui,
                icons::UNDO,
                "Deshacer",
                can_undo,
                show_labels,
                "Deshacer en este paso (⌘Z)",
            )
            .clicked();
            redo = ribbon_button(
                ui,
                icons::REDO,
                "Rehacer",
                can_redo,
                show_labels,
                "Rehacer en este paso (⇧⌘Z)",
            )
            .clicked();
        });
        let mut edited = false;
        {
            let mut histories = Histories {
                meridian: &mut app.meridian_history,
                beta: &mut app.beta_history,
            };
            if undo {
                edited |= undo_step(step, &mut app.session.inputs, &mut histories);
            }
            if redo {
                edited |= redo_step(step, &mut app.session.inputs, &mut histories);
            }
        }
        group(ui, "Vista", |ui| {
            let preference = ui.ctx().options(|o| o.theme_preference);
            if ribbon_button(
                ui,
                theme_icon(preference),
                "Tema",
                true,
                show_labels,
                "Tema: sistema, claro u oscuro",
            )
            .clicked()
            {
                ui.ctx().set_theme(next_theme(preference));
            }
        });
        let mut reselect = false;
        group(ui, "Cálculo", |ui| {
            reselect = ribbon_button(
                ui,
                icons::RESELECT,
                "Reelegir",
                app.session.project.is_some(),
                show_labels,
                "Reelegir con el motor lo que esté en manual (necesita un archivo abierto)",
            )
            .clicked();
        });
        if reselect {
            // El aviso del panel dice qué cambió o por qué no se pudo.
            let _ = app.session.reselect();
            app.recompute();
        }
        if edited {
            app.session.edited();
            app.recompute();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            status_pill(ui, app);
            ui.add_space(8.0);
            let (count, width) = figure_fit(ui.available_width(), ui.spacing().item_spacing.x);
            let figures = key_figures(app.outcome.as_ref());
            for figure in figures[..count].iter().rev() {
                if let (true, Some(key)) = (figure_cell(ui, figure, width), figure.key) {
                    app.selected = key;
                }
            }
        });
    });
    choice
}

/// Una ficha de resultado: etiqueta pequeña sobre el valor, en un rectángulo
/// de ancho `width`. `true` si la pulsaron.
fn figure_cell(ui: &mut egui::Ui, figure: &Figure, width: f32) -> bool {
    let sense = if figure.key.is_some() {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, BUTTON_HEIGHT - 8.0), sense);
    let visuals = ui.visuals();
    if figure.key.is_some() && response.hovered() {
        ui.painter()
            .rect_filled(rect, 6.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let weak = visuals.weak_text_color();
    let strong = visuals.strong_text_color();
    ui.painter().text(
        egui::pos2(rect.left() + 6.0, rect.top() + 11.0),
        egui::Align2::LEFT_CENTER,
        figure.label,
        egui::TextStyle::Small.resolve(ui.style()),
        weak,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 6.0, rect.top() + 29.0),
        egui::Align2::LEFT_CENTER,
        &figure.value,
        egui::TextStyle::Monospace.resolve(ui.style()),
        strong,
    );
    if figure.key.is_none() {
        return false;
    }
    response
        .on_hover_text("Ver fórmula y fuente en el inspector")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// El estado global: icono y texto sobre un fondo tenue de su color.
fn status_pill(ui: &mut egui::Ui, app: &App) {
    let (text, color) = status(ui, app);
    egui::Frame::new()
        .fill(color.gamma_multiply(0.15))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("{}  {text}", status_icon(text))).color(color),
                )
                .wrap_mode(egui::TextWrapMode::Extend),
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Basis, compute};

    #[test]
    fn figures_shrink_and_then_drop_to_fit() {
        // Con sitio de sobra, las cinco a ancho completo.
        assert_eq!(figure_fit(1000.0, 4.0), (5, FIGURE_WIDTH));
        // Algo menos: las cinco, más estrechas.
        assert_eq!(figure_fit(5.0 * (70.0 + 4.0), 4.0), (5, 70.0));
        // Menos que el mínimo para cinco: solo las que caben, al mínimo.
        assert_eq!(figure_fit(3.0 * (FIGURE_MIN + 4.0), 4.0), (3, FIGURE_MIN));
        assert_eq!(figure_fit(0.0, 4.0).0, 0);
    }

    #[test]
    fn figures_without_result_are_dashes() {
        let figures = key_figures(None);
        assert!(figures.iter().all(|f| f.value == "—" && f.key.is_none()));
    }

    #[test]
    fn figures_match_the_result() {
        let outcome = compute(&Inputs::default(), &Basis::default()).unwrap();
        let figures = key_figures(Some(&outcome));
        let labels: Vec<_> = figures.iter().map(|f| f.label).collect();
        assert_eq!(labels, ["d2", "nq", "η", "NPSHr", "P eje"]);
        assert!(figures[0].value.ends_with(" mm"));
        assert!(figures[2].value.ends_with(" %"));
        assert!(figures[3].value.ends_with(" m"));
        assert!(figures[4].value.ends_with(" kW"));
    }

    #[test]
    fn figure_keys_exist_in_the_summary() {
        let outcome = compute(&Inputs::default(), &Basis::default()).unwrap();
        let rows = crate::summary::rows(&outcome);
        for figure in key_figures(Some(&outcome)) {
            let key = figure.key.expect("con resultado todas tienen clave");
            assert!(
                rows.iter()
                    .any(|(_, group)| group.iter().any(|row| row.key == key)),
                "{key} no es una fila del resumen"
            );
        }
    }

    #[test]
    fn theme_cycles_through_the_three_preferences() {
        use egui::ThemePreference::{Dark, Light, System};
        assert_eq!(next_theme(System), Light);
        assert_eq!(next_theme(Light), Dark);
        assert_eq!(next_theme(Dark), System);
    }

    #[test]
    fn theme_icons_are_distinct_per_preference() {
        use egui::ThemePreference::{Dark, Light, System};
        let icons = [theme_icon(System), theme_icon(Light), theme_icon(Dark)];
        assert!(icons[0] != icons[1] && icons[1] != icons[2] && icons[0] != icons[2]);
    }

    #[test]
    fn undo_and_redo_follow_a_meridian_edit() {
        let mut inputs = Inputs::default();
        let mut meridian_history = meridian::History::default();
        let mut beta_history = BetaHistory::default();
        meridian_history.follow(&inputs.meridian);
        inputs.meridian.hub_diameter = "20 mm".into();
        meridian_history.record(&inputs.meridian, 1.0);
        let mut histories = Histories {
            meridian: &mut meridian_history,
            beta: &mut beta_history,
        };
        assert!(can_undo_step(Step::Meridian, &histories));
        assert!(!can_redo_step(Step::Meridian, &histories));
        assert!(undo_step(Step::Meridian, &mut inputs, &mut histories));
        assert_eq!(inputs.meridian.hub_diameter, "");
        assert!(can_redo_step(Step::Meridian, &histories));
        assert!(redo_step(Step::Meridian, &mut inputs, &mut histories));
        assert_eq!(inputs.meridian.hub_diameter, "20 mm");
    }

    #[test]
    fn undo_and_redo_follow_a_beta_edit() {
        let mut inputs = Inputs::default();
        let mut meridian_history = meridian::History::default();
        let mut beta_history = BetaHistory::default();
        beta_history.follow(&BetaSnapshot::of(&inputs));
        inputs.beta_bow1 = "6 deg".into();
        beta_history.record(&BetaSnapshot::of(&inputs), 1.0);
        let mut histories = Histories {
            meridian: &mut meridian_history,
            beta: &mut beta_history,
        };
        assert!(undo_step(Step::Blade, &mut inputs, &mut histories));
        assert_eq!(inputs.beta_bow1, "");
        assert!(redo_step(Step::Blade, &mut inputs, &mut histories));
        assert_eq!(inputs.beta_bow1, "6 deg");
    }

    #[test]
    fn other_steps_have_no_history() {
        let mut inputs = Inputs::default();
        let mut meridian_history = meridian::History::default();
        let mut beta_history = BetaHistory::default();
        let mut histories = Histories {
            meridian: &mut meridian_history,
            beta: &mut beta_history,
        };
        for step in [Step::Point, Step::Main, Step::Plan, Step::Performance] {
            assert!(!can_undo_step(step, &histories));
            assert!(!can_redo_step(step, &histories));
            assert!(!undo_step(step, &mut inputs, &mut histories));
            assert!(!redo_step(step, &mut inputs, &mut histories));
        }
    }
}
