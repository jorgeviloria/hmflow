//! Panel de entradas: punto de diseño, carcasa, selecciones y medidas.

use eframe::egui;
use egui::RichText;

use crate::App;
use crate::model;
use crate::model::{
    CASING_BOXES, CasingBoxes, Field, FieldErrors, IntakeMode, LEAKAGE_BOXES, SELECTION_BOXES,
    SUCTION_BOXES, suction_box_error, suction_group_errors,
};
use crate::unit_field::{Empty, FieldView, Magnitude, Spec, unit_field};

/// El formulario de «Datos» (paso 1): lo de siempre, a ancho limitado para que
/// no se estire por toda la vista.
pub(super) fn inputs_body(ui: &mut egui::Ui, app: &mut App) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.set_max_width(460.0);
        inputs_content(ui, app);
    });
}

fn inputs_content(ui: &mut egui::Ui, app: &mut App) {
    ui.heading("Punto de diseño");
    ui.add_space(4.0);
    let mut changed = false;
    let errors = app.errors.clone();
    let eta_m_locked = app.session.basis.eta_m_is_locked();
    let required = |magnitude| Spec {
        magnitude,
        empty: Empty::Required,
    };
    for (field, label, magnitude, hint, text) in [
        (
            Field::Q,
            "Caudal Q",
            Magnitude::Flow,
            "1060",
            &mut app.session.inputs.q,
        ),
        (
            Field::H,
            "Altura H",
            Magnitude::Head,
            "83",
            &mut app.session.inputs.h,
        ),
        (
            Field::N,
            "Velocidad n",
            Magnitude::Speed,
            "1750",
            &mut app.session.inputs.n,
        ),
        (
            Field::Temperature,
            "Temperatura del agua",
            Magnitude::Temperature,
            "20",
            &mut app.session.inputs.temperature_c,
        ),
    ] {
        let view = FieldView {
            label,
            spec: required(magnitude),
            hint,
            help: None,
            error: error_of(&errors, field),
            auto_text: None,
            enabled: true,
        };
        changed |= unit_field(ui, label, &view, text);
    }
    // ηm: vacío es «el motor usa Gülich»; con el resultado se enseña ese valor.
    // En `locked` manda el archivo: escribir aquí no haría nada.
    let eta_m_text = &mut app.session.inputs.eta_m;
    let eta_m_auto = app
        .outcome
        .as_ref()
        .filter(|_| eta_m_text.trim().is_empty())
        .map(|outcome| format!("{:.3}", outcome.input.eta_m));
    let view = FieldView {
        label: "ηm cojinetes y cierre",
        spec: Spec {
            magnitude: Magnitude::Fraction,
            empty: Empty::Auto,
        },
        hint: "auto",
        help: Some("Vacío («auto»): el motor usa la estimación de Gülich."),
        error: error_of(&errors, Field::EtaM),
        auto_text: eta_m_auto,
        enabled: !eta_m_locked,
    };
    changed |= unit_field(ui, "eta_m", &view, eta_m_text);

    ui.label("NPSH disponible");
    ui.horizontal(|ui| {
        changed |= ui
            .selectable_value(
                &mut app.session.inputs.intake,
                IntakeMode::Written,
                "escrito",
            )
            .changed();
        changed |= ui
            .selectable_value(
                &mut app.session.inputs.intake,
                IntakeMode::Installation,
                "instalación",
            )
            .changed();
    });
    match app.session.inputs.intake {
        IntakeMode::Written => {
            let view = FieldView {
                label: "NPSHa (opcional)",
                spec: Spec {
                    magnitude: Magnitude::Column,
                    empty: Empty::Meaning("no se conoce"),
                },
                hint: "no se conoce",
                help: None,
                error: error_of(&errors, Field::Npsha),
                auto_text: None,
                enabled: true,
            };
            changed |= unit_field(ui, "npsha", &view, &mut app.session.inputs.npsha);
        }
        IntakeMode::Installation => {
            let boxes = [
                (
                    &mut app.session.inputs.suction_pressure,
                    "Presión en la aspiración",
                    "1 atm",
                ),
                (
                    &mut app.session.inputs.suction_height,
                    "Altura (opcional)",
                    "2 m",
                ),
                (
                    &mut app.session.inputs.suction_losses,
                    "Pérdidas (opcional)",
                    "0.5 m",
                ),
                (
                    &mut app.session.inputs.suction_vapor,
                    "Presión de vapor (opcional)",
                    "vacío: la del agua",
                ),
            ];
            for ((value, label, hint), (_, name)) in boxes.into_iter().zip(SUCTION_BOXES) {
                let error = suction_box_error(&errors, name);
                changed |= show_box(ui, ("suction", name), (label, hint), error, None, value);
            }
            for message in suction_group_errors(&errors) {
                ui.label(
                    RichText::new(message)
                        .small()
                        .color(ui.visuals().error_fg_color),
                );
            }
        }
    }
    ui.add_space(4.0);
    changed |= casing_section(ui, app, &errors);
    changed |= selections_section(ui, app, &errors);
    if app.reselect_requested {
        app.reselect_requested = false;
        // El aviso del panel dice qué cambió o por qué no se pudo.
        let _ = app.session.reselect();
        changed = false;
        app.recompute();
    }
    for (_, message) in errors.iter().filter(|(field, _)| *field == Field::General) {
        ui.label(
            RichText::new(message)
                .small()
                .color(ui.visuals().error_fg_color),
        );
    }
    if changed {
        app.note_edit();
        app.recompute();
    }
    ui.separator();
    ui.label(
        RichText::new(
            "Se recalcula al escribir. La densidad y la viscosidad salen de \
                     la temperatura (Kell; IAPWS R12-08).",
        )
        .small()
        .weak(),
    );
    if let Some(outcome) = &app.outcome {
        ui.label(
            RichText::new(format!("ρ = {:.1} kg/m³", outcome.input.rho.si))
                .small()
                .weak(),
        );
        if let Ok(Some(viscous)) = &outcome.viscous {
            ui.label(
                RichText::new(format!(
                    "ν = {:.3} cSt · fH = {:.3} · fη = {:.3}",
                    viscous.nu * 1e6,
                    viscous.f_h,
                    viscous.f_eta
                ))
                .small()
                .weak(),
            );
        }
    }
}

/// Bloque de la carcasa. Plegado sin carcasa. Devuelve si algo cambió.
fn casing_section(ui: &mut egui::Ui, app: &mut App, errors: &FieldErrors) -> bool {
    let has_casing = app.session.inputs.casing.is_some();
    let mut changed = false;
    // El id cambia con la casilla: un archivo con carcasa se abre desplegado.
    egui::CollapsingHeader::new("Carcasa")
        .id_salt(("casing", has_casing))
        .default_open(has_casing)
        .show(ui, |ui| {
            let mut wanted = has_casing;
            if ui
                .checkbox(&mut wanted, "Rodete para una carcasa existente")
                .changed()
            {
                if wanted {
                    app.session.add_casing();
                    changed = true;
                } else if app.session.remove_casing() {
                    changed = true;
                }
            }
            let Some(boxes) = &mut app.session.inputs.casing else {
                return;
            };
            changed |= casing_boxes(ui, boxes, &CASING_BOXES, errors);
            let has_leakage = LEAKAGE_BOXES.iter().any(|(name, _, _)| {
                boxes
                    .text_mut(name)
                    .is_some_and(|text| !text.trim().is_empty())
            });
            egui::CollapsingHeader::new("Anillos y agujeros (todos o ninguno)")
                .id_salt("leakage")
                .default_open(has_leakage)
                .show(ui, |ui| {
                    changed |= casing_boxes(ui, boxes, &LEAKAGE_BOXES, errors);
                });
        });
    changed
}

/// Bloque de selecciones y medidas. Plegado si no hay nada que mostrar.
fn selections_section(ui: &mut egui::Ui, app: &mut App, errors: &FieldErrors) -> bool {
    let key = app.session.view_key().map(std::path::Path::to_path_buf);
    let force = app.session.take_open_selections()
        || model::selections_needed(errors, app.outcome.as_ref());
    let outcome = app.outcome.as_ref();
    let inputs = &mut app.session.inputs;
    let filled = SELECTION_BOXES.iter().any(|(name, _, _)| {
        inputs
            .selection_mut(name)
            .is_some_and(|text| !text.trim().is_empty())
    });
    let open = filled || inputs.casing.is_some();
    let mut changed = false;
    let mut requested = false;
    let can_reselect = app.session.project.is_some();
    // Un archivo con algo fijado se abre desplegado.
    egui::CollapsingHeader::new("Selecciones y medidas")
        .id_salt(("selections", key))
        .default_open(open)
        .open(force.then_some(true))
        .show(ui, |ui| {
            // Con forma 3D la desviación son cuatro campos de la pestaña Geometría.
            let three_d =
                inputs.blade.shape.family() == hm_design::blade_setup::BladeFamily::ThreeD;
            for (name, label, hint) in SELECTION_BOXES {
                if three_d && matches!(name, "beta_bow1_deg" | "beta_bow2_deg") {
                    continue;
                }
                if let Some(value) = inputs.selection_mut(name) {
                    let error = error_of(errors, Field::Selection(name));
                    let auto_text = auto_text_of(name, outcome);
                    changed |= show_box(
                        ui,
                        ("selection", name),
                        (label, hint),
                        error,
                        auto_text,
                        value,
                    );
                }
            }
            requested = ui
                .add_enabled(can_reselect, egui::Button::new("Reelegir con el motor"))
                .on_hover_text(
                    "Rehace lo que esté en manual para este punto. Lo fijado se respeta. \
                     No se escribe hasta guardar.",
                )
                .clicked();
        });
    app.reselect_requested = requested;
    changed
}

fn casing_boxes(
    ui: &mut egui::Ui,
    boxes: &mut CasingBoxes,
    list: &[(&'static str, &str, &str)],
    errors: &FieldErrors,
) -> bool {
    let mut changed = false;
    for (name, label, hint) in list {
        if let Some(value) = boxes.text_mut(name) {
            let error = error_of(errors, Field::Casing(name));
            changed |= show_box(ui, ("casing", name), (label, hint), error, None, value);
        }
    }
    changed
}

/// Qué es cada caja de las tablas del modelo: su magnitud y qué significa
/// dejarla vacía. La casilla «auto» solo existe donde vacío es «calcula el motor».
fn spec_of_box(name: &str) -> Option<Spec> {
    let spec = |magnitude, empty| Some(Spec { magnitude, empty });
    match name {
        "d2"
        | "neck_diameter"
        | "eye_diameter_max"
        | "bore_diameter"
        | "hub_diameter"
        | "b3"
        | "cutwater_radius"
        | "seal_clearance"
        | "seal_length"
        | "rear_seal_diameter"
        | "rear_seal_length"
        | "balance_hole_diameter"
        | "balance_hole_circle" => spec(Magnitude::Length, Empty::Required),
        "shaft_seal_diameter" => spec(Magnitude::Length, Empty::Meaning("el cubo")),
        "wrap" => spec(Magnitude::Angle, Empty::Required),
        "throat_area" => spec(Magnitude::Area, Empty::Meaning("sin medir")),
        "channels" | "balance_hole_count" => spec(Magnitude::Count, Empty::Required),
        "phi" => spec(Magnitude::Fraction, Empty::Auto),
        "blade_count" => spec(Magnitude::Count, Empty::Auto),
        "beta2" => spec(Magnitude::Angle, Empty::Auto),
        "impeller_roughness" => spec(Magnitude::FineLength, Empty::Auto),
        "incidence_deg" => spec(Magnitude::Angle, Empty::Auto),
        "beta_bow1_deg" | "beta_bow2_deg" => spec(Magnitude::Angle, Empty::Meaning("recta")),
        "pressure" => spec(Magnitude::Pressure, Empty::Required),
        "height" | "losses" => spec(Magnitude::Column, Empty::Meaning("sin valor")),
        "vapor_pressure" => spec(Magnitude::Pressure, Empty::Meaning("la del agua")),
        _ => None,
    }
}

/// Lo que el motor decidiría en las cajas con casilla «auto», con su unidad. Las
/// de fábrica (incidencia, rugosidad) valen siempre; el resto, solo si hay
/// resultado.
fn auto_text_of(name: &str, outcome: Option<&model::Outcome>) -> Option<String> {
    let selection = outcome.map(|outcome| &outcome.result.selection);
    match name {
        "phi" => selection.map(|s| format!("{:.4}", s.phi)),
        "blade_count" => selection.map(|s| s.blade_count.to_string()),
        "beta2" => selection.map(|s| format!("{:.1} deg", s.beta2_deg)),
        "incidence_deg" => Some("2 deg".into()),
        "impeller_roughness" => Some("0 mm".into()),
        _ => None,
    }
}

/// «Z (vacío: el motor)» → rótulo «Z» y ayuda «vacío: el motor». Lo que significa
/// el vacío ya lo dicen la casilla «auto» o la pista de la caja.
fn split_label(label: &str) -> (&str, Option<&str>) {
    match label.split_once(" (vacío") {
        Some((short, rest)) => (
            short,
            Some(rest.trim_end_matches(')').trim_start_matches(':')),
        ),
        None => (label, None),
    }
}

/// Una caja de las tablas del modelo con el campo con unidad. `hint` es el
/// ejemplo de la tabla, que puede traer la unidad («425 mm»): en la caja va solo
/// el número.
fn show_box(
    ui: &mut egui::Ui,
    (section, name): (&str, &str),
    (label, hint): (&str, &str),
    error: Option<&str>,
    auto_text: Option<String>,
    text: &mut String,
) -> bool {
    let Some(spec) = spec_of_box(name) else {
        return false;
    };
    let parts = crate::unit_field::split(hint);
    let hint = match spec.empty {
        Empty::Meaning(meaning) => meaning,
        _ if spec.magnitude == Magnitude::Count => hint,
        _ if parts.unit.is_some() => parts.number.as_str(),
        _ => hint,
    };
    let (short, help) = split_label(label);
    let view = FieldView {
        label: short,
        spec,
        hint,
        help: help.or(match spec.empty {
            Empty::Meaning(meaning) => Some(meaning),
            _ => None,
        }),
        error,
        auto_text,
        enabled: true,
    };
    unit_field(ui, (section, name), &view, text)
}

/// El mensaje de error de un campo, si lo hay.
fn error_of(errors: &FieldErrors, field: Field) -> Option<&str> {
    errors
        .iter()
        .find(|(which, _)| *which == field)
        .map(|(_, message)| message.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{Expect, reading_of};
    use crate::unit_field::split;

    /// Todas las cajas de las cuatro tablas: la clave y el ejemplo.
    fn every_box() -> Vec<(&'static str, &'static str)> {
        let mut boxes: Vec<(&str, &str)> = CASING_BOXES
            .iter()
            .chain(LEAKAGE_BOXES.iter())
            .chain(SELECTION_BOXES.iter())
            .map(|(name, _, hint)| (*name, *hint))
            .collect();
        boxes.extend([
            ("pressure", "1 atm"),
            ("height", "2 m"),
            ("losses", "0.5 m"),
            ("vapor_pressure", "vacío: la del agua"),
        ]);
        boxes
    }

    #[test]
    fn every_box_has_a_spec_and_its_unit_list_covers_the_example() {
        for (name, hint) in every_box() {
            let spec = spec_of_box(name).unwrap_or_else(|| panic!("{name} sin Spec"));
            if let Some(unit) = split(hint).unit.filter(|_| spec.magnitude.writes_unit()) {
                assert!(
                    spec.magnitude.units().iter().any(|u| u.symbol == unit),
                    "{name}: «{unit}» no está en su lista"
                );
            }
        }
    }

    #[test]
    fn auto_checkbox_only_where_the_engine_decides() {
        let auto: Vec<&str> = every_box()
            .into_iter()
            .map(|(name, _)| name)
            .filter(|name| spec_of_box(name).is_some_and(|s| s.empty == Empty::Auto))
            .collect();
        assert_eq!(
            auto,
            [
                "phi",
                "blade_count",
                "beta2",
                "impeller_roughness",
                "incidence_deg"
            ]
        );
    }

    #[test]
    fn the_factory_values_shown_for_auto_boxes_are_accepted_by_the_engine() {
        for (name, text) in [("impeller_roughness", "0 mm"), ("incidence_deg", "2 deg")] {
            assert!(
                matches!(reading_of(name, text), Expect::Accepted | Expect::Value(_)),
                "{name} = {text:?}"
            );
        }
    }
}
