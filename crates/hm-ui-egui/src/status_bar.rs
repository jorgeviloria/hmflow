//! Barra de estado inferior: estado del cálculo, unidades, fluido, método y
//! paso actual.

use eframe::egui;
use egui::RichText;
use hm_engine::METHOD;

use crate::App;
use crate::settings::UnitPrefs;
use crate::steps::Step;
use crate::theme::BarState;

/// Alto de la barra de estado, en puntos.
pub(crate) const STATUS_HEIGHT: f32 = 22.0;

/// Estado del cálculo: texto y color del punto.
pub(crate) fn calc_state(
    has_outcome: bool,
    stale: bool,
    has_errors: bool,
) -> (&'static str, BarState) {
    if !has_outcome {
        ("Sin diseño", BarState::Error)
    } else if stale {
        ("Desactualizado", BarState::Warn)
    } else if has_errors {
        ("Con errores", BarState::Error)
    } else {
        ("Calculado", BarState::Ok)
    }
}

/// «m3/h» → «m³/h», «mm2» → «mm²».
fn pretty(symbol: &str) -> String {
    symbol.replace('2', "²").replace('3', "³")
}

/// Las unidades en que se escribe: caudal, altura y longitud fina.
fn units_text(units: &UnitPrefs) -> String {
    [units.flow, units.head, units.fine_length]
        .map(pretty)
        .join(" · ")
}

/// Fluido: agua a la temperatura de la caja y, si hay diseño, su densidad.
fn fluid_text(temperature: &str, rho: Option<f64>) -> String {
    let temperature = temperature.trim();
    let base = if temperature.is_empty() {
        "Agua".to_string()
    } else {
        format!("Agua {temperature} °C")
    };
    match rho {
        Some(rho) => format!("{base} · {rho:.0} kg/m³"),
        None => base,
    }
}

/// Los segmentos de texto, de izquierda a derecha, sin el estado ni el paso.
pub(crate) fn segments(units: &UnitPrefs, temperature: &str, rho: Option<f64>) -> Vec<String> {
    vec![
        units_text(units),
        fluid_text(temperature, rho),
        METHOD.to_string(),
    ]
}

pub(crate) fn show(ui: &mut egui::Ui, app: &App) {
    let p = crate::theme::palette(ui.ctx());
    let frame = egui::Frame::new()
        .fill(p.bar)
        .inner_margin(egui::Margin::symmetric(10, 0));
    let outcome = app.outcome.as_ref();
    let (text, state) = calc_state(
        outcome.is_some(),
        !app.errors.is_empty() || app.stale(),
        outcome.is_some_and(|outcome| outcome.has_errors()),
    );
    let rho = outcome.map(|outcome| outcome.input.rho.si);
    let segments = segments(&app.settings.units, &app.session.inputs.temperature_c, rho);
    let step: Step = app.workspace.step();
    egui::Panel::bottom("status")
        .frame(frame)
        .exact_size(STATUS_HEIGHT)
        .show(ui, |ui| {
            *ui.visuals_mut() = crate::theme::bar_visuals(ui.ctx().theme());
            let small = egui::TextStyle::Small.resolve(ui.style());
            let color = match state {
                BarState::Ok => p.bar_ok,
                BarState::Warn => p.bar_warn,
                BarState::Error => p.bar_error,
            };
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new("●").color(color).font(small.clone()));
                ui.label(RichText::new(text).color(p.bar_text).font(small.clone()));
                for segment in &segments {
                    ui.separator();
                    ui.label(
                        RichText::new(segment)
                            .color(p.bar_text_weak)
                            .font(small.clone()),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("Paso {} · {}", step.number(), step.title()))
                            .color(p.bar_text_weak)
                            .font(small.clone()),
                    );
                });
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calc_state_reads_calculado_or_desactualizado() {
        assert_eq!(calc_state(true, false, false), ("Calculado", BarState::Ok));
        assert_eq!(
            calc_state(true, true, false),
            ("Desactualizado", BarState::Warn)
        );
        assert_eq!(
            calc_state(true, false, true),
            ("Con errores", BarState::Error)
        );
        assert_eq!(calc_state(false, false, false).0, "Sin diseño");
    }

    #[test]
    fn segments_show_fluid_and_method() {
        let segments = segments(&UnitPrefs::default(), "20", Some(998.2));
        assert_eq!(segments[1], "Agua 20 °C · 998 kg/m³");
        assert_eq!(segments[2], METHOD);
    }

    #[test]
    fn density_is_not_invented_without_a_design() {
        let segments = segments(&UnitPrefs::default(), "20", None);
        assert_eq!(segments[1], "Agua 20 °C");
    }

    #[test]
    fn units_use_superscripts() {
        assert_eq!(pretty("m3/h"), "m³/h");
        assert!(units_text(&UnitPrefs::default()).contains('³'));
    }
}
