//! Campo con unidad (E3): lógica de lectura y escritura, sin interfaz.
//!
//! Las entradas siguen siendo texto «número unidad» (`"1060 gpm"`): es lo que
//! lee el motor y lo que guarda el `.hmf`. Aquí se parte ese texto en número y
//! unidad para mostrarlo en dos sitios, y se vuelve a juntar al editar. Nada de
//! esto toca el formato del proyecto.

use eframe::egui;
use hm_units::{Unit, parse_unit};

/// Una unidad que ofrece el selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UnitChoice {
    /// Como la lee `hm-units` y como se guarda: `"m3/h"`.
    pub symbol: &'static str,
    /// Como se ve: `"m³/h"`.
    pub label: &'static str,
}

const fn unit(symbol: &'static str, label: &'static str) -> UnitChoice {
    UnitChoice { symbol, label }
}

/// Qué mide un campo. De ahí salen las unidades que ofrece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Magnitude {
    Flow,
    Head,
    Speed,
    Length,
    /// Rugosidad.
    FineLength,
    Pressure,
    /// Altura de columna de líquido (aspiración, NPSHa).
    Column,
    Area,
    Angle,
    /// Ángulo del meridiano: grados, sin unidad escrita.
    AngleBare,
    /// °C, sin unidad escrita.
    Temperature,
    Fraction,
    Count,
}

const FLOW: [UnitChoice; 4] = [
    unit("m3/h", "m³/h"),
    unit("l/s", "l/s"),
    unit("gpm", "gpm"),
    unit("m3/s", "m³/s"),
];
const HEAD: [UnitChoice; 2] = [unit("m", "m"), unit("ft", "ft")];
// rad/s no está: `hm-units` trata el radián como adimensional y daría rpm→rad/s
// sin el factor 2π.
const SPEED: [UnitChoice; 2] = [unit("rpm", "rpm"), unit("1/s", "1/s")];
const LENGTH: [UnitChoice; 4] = [
    unit("mm", "mm"),
    unit("cm", "cm"),
    unit("m", "m"),
    unit("in", "in"),
];
// `hm-units` no conoce el micrómetro.
const FINE_LENGTH: [UnitChoice; 2] = [unit("mm", "mm"), unit("in", "in")];
const PRESSURE: [UnitChoice; 4] = [
    unit("kPa", "kPa"),
    unit("bar", "bar"),
    unit("atm", "atm"),
    unit("psi", "psi"),
];
const AREA: [UnitChoice; 3] = [unit("mm2", "mm²"), unit("cm2", "cm²"), unit("m2", "m²")];
const ANGLE: [UnitChoice; 2] = [unit("deg", "deg"), unit("rad", "rad")];

impl Magnitude {
    /// Las unidades del selector; la primera es la de fábrica. Vacía si la
    /// magnitud no tiene selector.
    pub(crate) fn units(self) -> &'static [UnitChoice] {
        match self {
            Self::Flow => &FLOW,
            Self::Head | Self::Column => &HEAD,
            Self::Speed => &SPEED,
            Self::Length => &LENGTH,
            Self::FineLength => &FINE_LENGTH,
            Self::Pressure => &PRESSURE,
            Self::Area => &AREA,
            Self::Angle => &ANGLE,
            Self::AngleBare | Self::Temperature | Self::Fraction | Self::Count => &[],
        }
    }

    /// Si el texto guardado lleva la unidad. Falso: va solo el número.
    pub(crate) fn writes_unit(self) -> bool {
        !self.units().is_empty()
    }
}

/// Qué significa dejar la caja vacía.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Empty {
    /// Es un error.
    Required,
    /// Calcula el motor: hay casilla «auto».
    Auto,
    /// Otra cosa («recta», «no se conoce»): sin casilla, se dice como hint.
    Meaning(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spec {
    pub magnitude: Magnitude,
    pub empty: Empty,
}

/// Un texto guardado, partido en número y unidad tal como se escribieron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Split {
    pub number: String,
    pub unit: Option<String>,
}

/// Parte «1060 gpm» en `("1060", Some("gpm"))`.
///
/// El número es el prefijo numérico tal como está escrito: signo, dígitos con
/// `.` o `,`, y exponente (también a medias, «1e», para que no salte mientras se
/// teclea). Sin prefijo numérico («mucho», «-», «») todo el texto es el número.
pub(crate) fn split(text: &str) -> Split {
    let text = text.trim();
    let bytes = text.as_bytes();
    let mut i = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let mut has_digit = false;
    while i < bytes.len() && (bytes[i].is_ascii_digit() || matches!(bytes[i], b'.' | b',')) {
        has_digit |= bytes[i].is_ascii_digit();
        i += 1;
    }
    if !has_digit {
        return Split {
            number: text.to_string(),
            unit: None,
        };
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(bytes.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        // Es exponente solo si lo que sigue es el final o un espacio.
        if j == bytes.len() || bytes[j] == b' ' {
            i = j;
        }
    }
    let rest = text[i..].trim();
    Split {
        number: text[..i].to_string(),
        unit: (!rest.is_empty()).then(|| rest.to_string()),
    }
}

/// Junta número y unidad en el texto que se guarda. Vacío si no hay número; solo
/// el número si la magnitud no escribe unidad, no hay unidad o el número aún no
/// tiene ni un dígito («-», «mucho»): con unidad, `split` no lo reconocería. El
/// número ya viene normalizado (`normalize_number`).
pub(crate) fn join(number: &str, unit: Option<&str>, spec: &Spec) -> String {
    let number = number.trim();
    match unit {
        Some(unit)
            if number.bytes().any(|b| b.is_ascii_digit())
                && spec.magnitude.writes_unit()
                && !unit.is_empty() =>
        {
            format!("{number} {unit}")
        }
        _ => number.to_string(),
    }
}

/// Lo que se teclea en la caja → lo que se guarda: la coma pasa a punto. Con más
/// de un separador («1.234,5») no se adivina: es un error.
pub(crate) fn normalize_number(typed: &str) -> Result<String, String> {
    let typed = typed.trim();
    let separators = typed.chars().filter(|c| matches!(c, '.' | ',')).count();
    if separators > 1 {
        return Err("un solo separador decimal, sin separador de miles".into());
    }
    Ok(typed.replace(',', "."))
}

/// El número de `from` pasado a `to`, con seis cifras significativas y sin ceros
/// de cola. `None` si el número no se lee o las unidades no son compatibles.
pub(crate) fn convert(number: &str, from: &str, to: &str) -> Option<String> {
    let value: f64 = normalize_number(number).ok()?.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    let (from, to): (Unit, Unit) = (parse_unit(from).ok()?, parse_unit(to).ok()?);
    if !from.compatible(&to) {
        return None;
    }
    let converted = to.from_si(from.to_si(value));
    Some(significant(converted, 6))
}

/// `value` con `digits` cifras significativas, sin ceros de cola.
fn significant(value: f64, digits: i32) -> String {
    if value == 0.0 {
        return "0".into();
    }
    #[allow(clippy::cast_possible_truncation)]
    let magnitude = value.abs().log10().floor() as i32;
    let decimals = usize::try_from((digits - 1 - magnitude).max(0)).unwrap_or(0);
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

/// Vacío o solo espacios: el campo está en «auto» (o sin valor).
pub(crate) fn is_auto(text: &str) -> bool {
    text.trim().is_empty()
}

/// El texto que queda al desmarcar «auto»: el valor calculado (`auto_text` trae
/// número y unidad) en la unidad elegida. Si no se puede convertir, el calculado
/// tal cual.
pub(crate) fn fix_auto(auto_text: &str, unit: &str, spec: &Spec) -> String {
    let calculated = split(auto_text);
    if !spec.magnitude.writes_unit() {
        return calculated.number;
    }
    let target = if unit.is_empty() {
        calculated.unit.as_deref()
    } else {
        Some(unit)
    };
    match (calculated.unit.as_deref(), target) {
        (Some(from), Some(to)) if from != to => convert(&calculated.number, from, to).map_or_else(
            || auto_text.trim().to_string(),
            |number| join(&number, Some(to), spec),
        ),
        (_, to) => join(&calculated.number, to, spec),
    }
}

/// Lo que el widget necesita saber de un campo.
pub(crate) struct FieldView<'a> {
    pub label: &'a str,
    pub spec: Spec,
    /// Lo que dice la caja vacía cuando no es «auto» (sin unidad dentro).
    pub hint: &'a str,
    /// Tooltip del rótulo.
    pub help: Option<&'a str>,
    /// Error del motor, bajo la caja y en rojo.
    pub error: Option<&'a str>,
    /// Valor calculado con su unidad («57.39 mm»), si el resultado lo trae.
    pub auto_text: Option<String>,
    pub enabled: bool,
}

/// Lo que enseña la caja numérica. Con valor escrito, su número; vacío con
/// casilla «auto», el valor calculado en la unidad del selector (o «auto» si aún
/// no hay); vacío sin casilla, la pista.
pub(crate) fn auto_display(view: &FieldView, text: &str, unit: &str) -> String {
    if !is_auto(text) {
        return split(text).number;
    }
    if view.spec.empty != Empty::Auto {
        return view.hint.to_string();
    }
    let Some(auto_text) = &view.auto_text else {
        return "auto".into();
    };
    let calculated = split(auto_text);
    match calculated.unit.as_deref() {
        Some(from) if view.spec.magnitude.writes_unit() && !unit.is_empty() && from != unit => {
            convert(&calculated.number, from, unit).unwrap_or(calculated.number)
        }
        _ => calculated.number,
    }
}

/// Un campo: rótulo arriba; debajo, caja con solo el número (a la derecha),
/// selector de unidad y, si el motor puede decidir, casilla «auto». Devuelve si
/// `text` cambió por una acción de quien usa la interfaz.
///
/// La unidad se guarda en el propio texto («1060 gpm»); con la caja vacía la
/// recuerda `ui.data` bajo `id`. Lo que no se reconoce se muestra tal cual y no
/// se reescribe.
pub(crate) fn unit_field(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    view: &FieldView,
    text: &mut String,
) -> bool {
    let id = ui.make_persistent_id(id);
    let spec = view.spec;
    let list = spec.magnitude.units();
    let parts = split(text);
    let remembered: Option<String> = ui.data(|d| d.get_temp(id));
    let unit: String = if list.is_empty() {
        String::new()
    } else {
        parts
            .unit
            .clone()
            .or(remembered)
            .or_else(|| {
                let prefs = crate::settings::UnitPrefs::current(ui.ctx());
                crate::settings::preferred(spec.magnitude, &prefs).map(str::to_string)
            })
            .unwrap_or_else(|| list[0].symbol.to_string())
    };
    let message_id = id.with("message");
    let typing_error: Option<String> = ui.data(|d| d.get_temp(message_id));
    let mut changed = false;

    let label = ui.label(view.label);
    if let Some(help) = view.help {
        label.on_hover_text(help);
    }
    ui.add_enabled_ui(view.enabled, |ui| {
        ui.horizontal(|ui| {
            // Mientras se teclea en la caja, vaciarla no la pasa a «auto»: dejaría de
            // aceptar teclas a mitad de escribir. Vuelve a «auto» al perder el foco.
            let box_id = id.with("number");
            let editing = ui.memory(|m| m.has_focus(box_id));
            let auto = spec.empty == Empty::Auto && is_auto(text) && !editing;
            // Vacío sin casilla: caja vacía con la pista; `auto_display` es solo para «auto».
            let mut shown = if is_auto(text) && !auto {
                String::new()
            } else {
                auto_display(view, text, &unit)
            };
            let mut edit = egui::TextEdit::singleline(&mut shown)
                .id(box_id)
                .align(egui::Align2::RIGHT_CENTER)
                .desired_width(110.0);
            if auto {
                // Gris de texto tenue (ya con contraste en `theme`) y sin foco.
                edit = edit
                    .interactive(false)
                    .text_color(ui.visuals().weak_text_color());
            } else if is_auto(text) {
                edit = edit.hint_text(view.hint);
            }
            if view.error.is_some() {
                edit = edit.text_color(ui.visuals().error_fg_color);
            }
            if ui.add(edit).changed() && !auto {
                match normalize_number(&shown) {
                    Ok(number) => {
                        *text = join(&number, Some(&unit), &spec);
                        ui.data_mut(|d| {
                            d.insert_temp(id, unit.clone());
                            d.remove::<String>(message_id);
                        });
                        changed = true;
                    }
                    Err(message) => {
                        ui.data_mut(|d| d.insert_temp(message_id, message));
                    }
                }
            }
            if spec.magnitude == Magnitude::Temperature {
                ui.label("°C");
            }
            if !list.is_empty() {
                let label_of = |symbol: &str| {
                    list.iter()
                        .find(|c| c.symbol == symbol)
                        .map_or_else(|| symbol.to_string(), |c| c.label.to_string())
                };
                let mut chosen = unit.clone();
                egui::ComboBox::from_id_salt(id.with("unit"))
                    .selected_text(label_of(&unit))
                    .width(64.0)
                    .show_ui(ui, |ui| {
                        // Una unidad fuera de la lista se conserva como entrada extra.
                        if !list.iter().any(|c| c.symbol == unit) {
                            ui.selectable_value(&mut chosen, unit.clone(), unit.as_str());
                        }
                        for choice in list {
                            ui.selectable_value(
                                &mut chosen,
                                choice.symbol.to_string(),
                                choice.label,
                            );
                        }
                    })
                    .response
                    .on_hover_text(
                        "Cambiar la unidad convierte el número (misma cantidad, con \
                         un redondeo de ~1e-6).",
                    );
                if chosen != unit {
                    if is_auto(text) {
                        ui.data_mut(|d| d.insert_temp(id, chosen));
                    } else if let Some(number) = convert(&parts.number, &unit, &chosen) {
                        *text = join(&number, Some(&chosen), &spec);
                        ui.data_mut(|d| d.insert_temp(id, chosen));
                        changed = true;
                    }
                    // Si el número no se lee, el texto se queda como está.
                }
            }
            if spec.empty == Empty::Auto {
                let mut checked = auto;
                let can_toggle = !auto || view.auto_text.is_some();
                let response =
                    ui.add_enabled(can_toggle, egui::Checkbox::new(&mut checked, "auto"));
                let response = if can_toggle {
                    response.on_hover_text(
                        "Marcada: el motor calcula el valor. Desmarcada: queda fijado el \
                         valor mostrado.",
                    )
                } else {
                    response.on_disabled_hover_text(
                        "Sin valor calculado todavía: corrige las entradas.",
                    )
                };
                if response.changed() {
                    ui.data_mut(|d| d.insert_temp(id, unit.clone()));
                    *text = if checked {
                        String::new()
                    } else {
                        fix_auto(view.auto_text.as_deref().unwrap_or(""), &unit, &spec)
                    };
                    changed = true;
                }
            }
        });
    });
    let red = ui.visuals().error_fg_color;
    for message in view
        .error
        .map(str::to_string)
        .into_iter()
        .chain(typing_error)
    {
        ui.label(egui::RichText::new(message).small().color(red));
    }
    ui.add_space(4.0);
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{Expect, READING_CASES};
    use hm_units::parse_quantity;

    fn spec(magnitude: Magnitude, empty: Empty) -> Spec {
        Spec { magnitude, empty }
    }

    fn split_of(number: &str, unit: Option<&str>) -> Split {
        Split {
            number: number.into(),
            unit: unit.map(Into::into),
        }
    }

    #[test]
    fn split_separates_number_and_unit() {
        assert_eq!(split("1060 gpm"), split_of("1060", Some("gpm")));
        assert_eq!(split("1060gpm"), split_of("1060", Some("gpm")));
        assert_eq!(split("-3.5 mm"), split_of("-3.5", Some("mm")));
        assert_eq!(split("1e3 m3/h"), split_of("1e3", Some("m3/h")));
        assert_eq!(split("20"), split_of("20", None));
        assert_eq!(split("mucho"), split_of("mucho", None));
        assert_eq!(split(""), split_of("", None));
    }

    #[test]
    fn a_number_being_typed_survives_join_and_split() {
        let flow = spec(Magnitude::Flow, Empty::Required);
        for typed in ["1", "1.", "-", ".5", "1e", "1e-", "1e-3", "-0.", "mucho"] {
            let text = join(typed, Some("m3/h"), &flow);
            let parts = split(&text);
            assert_eq!(parts.number, typed, "{text:?}");
            if typed.bytes().any(|b| b.is_ascii_digit()) {
                assert_eq!(parts.unit.as_deref(), Some("m3/h"), "{text:?}");
            }
        }
    }

    #[test]
    fn join_of_split_reads_the_same_in_every_reading_case() {
        let flow = spec(Magnitude::Flow, Empty::Required);
        for (field, text, _) in READING_CASES {
            let parts = split(text);
            let joined = join(&parts.number, parts.unit.as_deref(), &flow);
            match (parse_quantity(text), parse_quantity(&joined)) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(a.si, b.si, "{field} = {text:?}");
                    assert_eq!(a.unit.symbol, b.unit.symbol, "{field} = {text:?}");
                }
                (Err(_), Err(_)) => assert_eq!(joined, text.trim(), "{field} = {text:?}"),
                (a, b) => panic!("{field} = {text:?}: {a:?} y {b:?}"),
            }
        }
    }

    #[test]
    fn the_reading_cases_include_values_and_errors() {
        assert!(
            READING_CASES
                .iter()
                .any(|(_, _, e)| matches!(e, Expect::Value(_)))
        );
        assert!(
            READING_CASES
                .iter()
                .any(|(_, _, e)| matches!(e, Expect::Error(_)))
        );
    }

    #[test]
    fn a_text_that_is_not_touched_is_not_rewritten() {
        let fraction = spec(Magnitude::Fraction, Empty::Auto);
        assert_eq!(join(&split("0.0785").number, None, &fraction), "0.0785");
        let angle = spec(Magnitude::Angle, Empty::Auto);
        let parts = split("24 deg");
        assert_eq!(join(&parts.number, parts.unit.as_deref(), &angle), "24 deg");
        // Una magnitud sin unidad escrita no la añade aunque el texto la traiga.
        assert_eq!(
            join("1", Some("deg"), &spec(Magnitude::AngleBare, Empty::Auto)),
            "1"
        );
        // Sin número no hay texto: la unidad se recuerda aparte.
        assert_eq!(join("", Some("deg"), &angle), "");
    }

    #[test]
    fn comma_is_accepted_and_written_as_a_point() {
        assert_eq!(normalize_number("1,5"), Ok("1.5".into()));
        assert_eq!(normalize_number("1."), Ok("1.".into()));
        assert_eq!(normalize_number("-"), Ok("-".into()));
        assert!(normalize_number("1.234,5").is_err());
        assert!(normalize_number("1,234.5").is_err());
        assert!(normalize_number("1.5.3").is_err());
    }

    #[test]
    fn convert_keeps_the_physical_quantity() {
        assert_eq!(convert("1060", "gpm", "m3/h").as_deref(), Some("240.752"));
        assert_eq!(convert("1", "m3/h", "l/s").as_deref(), Some("0.277778"));
        assert_eq!(convert("83", "m", "ft").as_deref(), Some("272.31"));
        assert_eq!(convert("1,5", "m", "cm").as_deref(), Some("150"));
        assert_eq!(convert("0", "m", "ft").as_deref(), Some("0"));
        assert_eq!(convert("mucho", "m", "ft"), None);
        assert_eq!(convert("83", "m", "kg"), None);
        assert_eq!(convert("83", "m", "nada"), None);
    }

    #[test]
    fn rpm_does_not_convert_to_a_radian_unit() {
        // Por eso rad/s no está en la lista de velocidad.
        assert!(Magnitude::Speed.units().iter().all(|u| u.symbol != "rad/s"));
        assert_eq!(convert("60", "rpm", "1/s").as_deref(), Some("1"));
    }

    #[test]
    fn every_listed_unit_parses_with_the_right_dimension() {
        for magnitude in [
            Magnitude::Flow,
            Magnitude::Head,
            Magnitude::Speed,
            Magnitude::Length,
            Magnitude::FineLength,
            Magnitude::Pressure,
            Magnitude::Column,
            Magnitude::Area,
            Magnitude::Angle,
        ] {
            let list = magnitude.units();
            let first = parse_unit(list[0].symbol).unwrap();
            for choice in list {
                let parsed = parse_unit(choice.symbol)
                    .unwrap_or_else(|e| panic!("{magnitude:?} {}: {e}", choice.symbol));
                assert!(parsed.compatible(&first), "{magnitude:?} {}", choice.symbol);
            }
        }
        for bare in [
            Magnitude::AngleBare,
            Magnitude::Temperature,
            Magnitude::Fraction,
            Magnitude::Count,
        ] {
            assert!(bare.units().is_empty() && !bare.writes_unit());
        }
    }

    #[test]
    fn fix_auto_writes_the_calculated_value_in_the_chosen_unit() {
        let length = spec(Magnitude::Length, Empty::Auto);
        assert_eq!(fix_auto("57.39 mm", "cm", &length), "5.739 cm");
        assert_eq!(fix_auto("57.39 mm", "mm", &length), "57.39 mm");
        assert_eq!(fix_auto("57.39 mm", "", &length), "57.39 mm");
        let fraction = spec(Magnitude::Fraction, Empty::Auto);
        assert_eq!(fix_auto("0.0785", "", &fraction), "0.0785");
        let angle = spec(Magnitude::AngleBare, Empty::Auto);
        assert_eq!(fix_auto("12.0", "", &angle), "12.0");
        // Unidad incompatible con la calculada: el calculado tal cual.
        assert_eq!(fix_auto("57.39 mm", "kg", &length), "57.39 mm");
    }

    #[test]
    fn is_auto_is_empty_or_blank() {
        assert!(is_auto(""));
        assert!(is_auto("  "));
        assert!(!is_auto("0"));
    }

    fn view_with<'a>(spec: Spec, auto_text: Option<&str>) -> FieldView<'a> {
        FieldView {
            label: "Campo",
            spec,
            hint: "pista",
            help: None,
            error: None,
            auto_text: auto_text.map(Into::into),
            enabled: true,
        }
    }

    #[test]
    fn auto_display_shows_the_calculated_value_in_the_chosen_unit() {
        let view = view_with(spec(Magnitude::Length, Empty::Auto), Some("57.39 mm"));
        assert_eq!(auto_display(&view, "", "cm"), "5.739");
        assert_eq!(auto_display(&view, "", "mm"), "57.39");
    }

    #[test]
    fn auto_display_shows_the_fixed_value_when_there_is_one() {
        let view = view_with(spec(Magnitude::Length, Empty::Auto), Some("57.39 mm"));
        assert_eq!(auto_display(&view, "12 mm", "mm"), "12");
    }

    #[test]
    fn auto_display_without_a_calculated_value_says_auto_or_the_hint() {
        let none = view_with(spec(Magnitude::Length, Empty::Auto), None);
        assert_eq!(auto_display(&none, "", "mm"), "auto");
        let meaning = view_with(
            spec(Magnitude::Column, Empty::Meaning("no se conoce")),
            None,
        );
        assert_eq!(auto_display(&meaning, "", "m"), "pista");
    }

    #[test]
    fn auto_display_of_a_bare_magnitude_has_no_unit() {
        let view = view_with(spec(Magnitude::Fraction, Empty::Auto), Some("0.9"));
        assert_eq!(auto_display(&view, "", ""), "0.9");
    }
}

#[cfg(test)]
/// Pruebas de interacción: pulsan y teclean sobre el widget real (los widgets se
/// localizan por AccessKit).
mod interaction {
    use super::*;
    use eframe::egui::{Event, PointerButton, Pos2, RawInput, Rect, Vec2};

    pub struct H {
        pub ctx: egui::Context,
        pub t: u32,
        pub nodes: Vec<(String, String, Rect)>,
    }
    impl H {
        pub fn new() -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            Self {
                ctx,
                t: 0,
                nodes: vec![],
            }
        }
        pub fn frame(&mut self, events: Vec<Event>, ui_fn: &mut dyn FnMut(&mut egui::Ui)) {
            self.t += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 800.0))),
                time: Some(f64::from(self.t) * 0.1),
                events,
                ..Default::default()
            };
            let out = self.ctx.run_ui(raw, |ui| ui_fn(ui));
            if let Some(update) = out.platform_output.accesskit_update {
                self.nodes = update
                    .nodes
                    .iter()
                    .filter_map(|(_, n)| {
                        let b = n.bounds()?;
                        Some((
                            format!("{:?}", n.role()),
                            format!("{}|{}", n.label().unwrap_or(""), n.value().unwrap_or("")),
                            Rect::from_min_max(
                                Pos2::new(b.x0 as f32, b.y0 as f32),
                                Pos2::new(b.x1 as f32, b.y1 as f32),
                            ),
                        ))
                    })
                    .collect();
            }
        }
        pub fn click(&mut self, at: Pos2, ui_fn: &mut dyn FnMut(&mut egui::Ui)) {
            let m = Event::PointerMoved(at);
            let d = Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            };
            let u = Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            };
            self.frame(vec![m], ui_fn);
            self.frame(vec![d], ui_fn);
            self.frame(vec![u], ui_fn);
            self.frame(vec![], ui_fn);
            self.frame(vec![], ui_fn);
        }
    }

    fn center(h: &H, role: &str, label: &str) -> Pos2 {
        h.nodes
            .iter()
            .find(|(r, l, _)| r == role && l.contains(label))
            .unwrap_or_else(|| panic!("sin {role} {label}: {:?}", h.nodes))
            .2
            .center()
    }
    fn typed(h: &mut H, text: &str, f: &mut dyn FnMut(&mut egui::Ui)) {
        use eframe::egui::{Key, Modifiers};
        let at = center(h, "TextInput", "");
        h.click(at, f);
        let key = |k, m| Event::Key {
            key: k,
            physical_key: Some(k),
            pressed: true,
            repeat: false,
            modifiers: m,
        };
        h.frame(vec![key(Key::A, Modifiers::COMMAND)], f);
        h.frame(vec![key(Key::Delete, Modifiers::NONE)], f);
        if !text.is_empty() {
            h.frame(vec![Event::Text(text.into())], f);
        }
        h.frame(vec![], f);
    }
    fn view(magnitude: Magnitude, empty: Empty, auto_text: Option<&str>) -> FieldView<'static> {
        FieldView {
            label: "Campo",
            spec: Spec { magnitude, empty },
            hint: "x",
            help: None,
            error: None,
            auto_text: auto_text.map(Into::into),
            enabled: true,
        }
    }

    #[test]
    fn the_design_point_fields_behave_when_used() {
        // 1. vaciar Q
        let mut h = H::new();
        let mut q = "1060 gpm".to_string();
        let v = view(Magnitude::Flow, Empty::Required, None);
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "q", &v, &mut q);
        };
        h.frame(vec![], &mut f);
        h.frame(vec![], &mut f);
        typed(&mut h, "", &mut f);
        drop(f);
        assert_eq!(q, "");

        // 2. 1,5 en H
        let mut h = H::new();
        let mut t = "83 m".to_string();
        let v = view(Magnitude::Head, Empty::Required, None);
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "h", &v, &mut t);
        };
        h.frame(vec![], &mut f);
        h.frame(vec![], &mut f);
        typed(&mut h, "1,5", &mut f);
        drop(f);
        assert_eq!(t, "1.5 m");

        // 3. 1060 gpm -> m3/h
        let mut h = H::new();
        let mut t = "1060 gpm".to_string();
        let v = view(Magnitude::Flow, Empty::Required, None);
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "q", &v, &mut t);
        };
        h.frame(vec![], &mut f);
        h.frame(vec![], &mut f);
        let at = center(&h, "ComboBox", "");
        h.click(at, &mut f);
        let at = center(&h, "Button", "m³/h");
        h.click(at, &mut f);
        drop(f);
        let (a, b) = (
            hm_units::parse_quantity("1060 gpm").unwrap().si,
            hm_units::parse_quantity(&t).unwrap().si,
        );
        assert!(((a - b) / a).abs() < 1e-5);

        // 4. 83 m en Q
        let mut h = H::new();
        let mut t = "83 m".to_string();
        let v = view(Magnitude::Flow, Empty::Required, None);
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "q", &v, &mut t);
        };
        h.frame(vec![], &mut f);
        h.frame(vec![], &mut f);
        let at = center(&h, "ComboBox", "");
        h.click(at, &mut f);
        let at = center(&h, "Button", "m³/h");
        h.click(at, &mut f);
        drop(f);
        assert_eq!(t, "83 m");

        // 5. ηm 1.5
        let mut h = H::new();
        let mut t = String::new();
        let v = view(Magnitude::Fraction, Empty::Auto, Some("0.987"));
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "eta", &v, &mut t);
        };
        h.frame(vec![], &mut f);
        h.frame(vec![], &mut f);
        // 6a. desmarcar auto
        let at = center(&h, "CheckBox", "");
        h.click(at, &mut f);
        let shown = h
            .nodes
            .iter()
            .find(|n| n.0 == "TextInput")
            .map(|n| n.1.clone());
        drop(f);
        assert_eq!(shown.as_deref(), Some("|0.987"));
        assert_eq!(t, "0.987");
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "eta", &v, &mut t);
        };
        typed(&mut h, "1.5", &mut f);
        drop(f);
        assert_eq!(t, "1.5");
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "eta", &v, &mut t);
        };
        let at = center(&h, "CheckBox", "");
        h.click(at, &mut f);
        drop(f);
        assert_eq!(t, "");

        // 6b. sin valor calculado: casilla deshabilitada
        let mut h = H::new();
        let mut t = String::new();
        let v = view(Magnitude::Fraction, Empty::Auto, None);
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "eta", &v, &mut t);
        };
        h.frame(vec![], &mut f);
        h.frame(vec![], &mut f);
        let at = center(&h, "CheckBox", "");
        h.click(at, &mut f);
        drop(f);
        assert_eq!(t, "");
    }

    #[test]
    fn casing_and_selection_boxes_behave_when_used() {
        // Una cota sin unidad se muestra tal cual y no se reescribe al mirarla.
        let mut h = H::new();
        let mut t = "425".to_string();
        let v = view(Magnitude::Length, Empty::Required, None);
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "d2", &v, &mut t);
        };
        h.frame(vec![], &mut f);
        h.frame(vec![], &mut f);
        typed(&mut h, "1,5", &mut f);
        drop(f);
        assert_eq!(t, "1.5 mm");

        // Desmarcar «auto» de Z y de φ fija el valor calculado, sin unidad.
        for (magnitude, auto, expected) in [
            (Magnitude::Count, "5", "5"),
            (Magnitude::Fraction, "0.0540", "0.0540"),
            (Magnitude::Angle, "15.7 deg", "15.7 deg"),
        ] {
            let mut h = H::new();
            let mut t = String::new();
            let v = view(magnitude, Empty::Auto, Some(auto));
            let mut f = |ui: &mut egui::Ui| {
                unit_field(ui, "x", &v, &mut t);
            };
            h.frame(vec![], &mut f);
            h.frame(vec![], &mut f);
            let at = center(&h, "CheckBox", "");
            h.click(at, &mut f);
            drop(f);
            assert_eq!(t, expected, "{magnitude:?}");
        }
    }

    #[test]
    fn meridian_boxes_behave_when_used() {
        // dH vacío (auto): se elige cm y se teclea «1,5» → «1.5 cm».
        let mut h = H::new();
        let mut t = String::new();
        let v = view(Magnitude::Length, Empty::Auto, Some("57.39 mm"));
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "dh", &v, &mut t);
        };
        h.frame(vec![], &mut f);
        h.frame(vec![], &mut f);
        let at = center(&h, "ComboBox", "");
        h.click(at, &mut f);
        let at = center(&h, "Button", "cm");
        h.click(at, &mut f);
        // En auto la caja enseña el calculado en la unidad elegida.
        let shown = h
            .nodes
            .iter()
            .find(|n| n.0 == "TextInput")
            .map(|n| n.1.clone());
        assert_eq!(shown.as_deref(), Some("|5.739"));
        // Desmarcar fija ese valor en cm.
        let at = center(&h, "CheckBox", "");
        h.click(at, &mut f);
        drop(f);
        assert_eq!(t, "5.739 cm");
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "dh", &v, &mut t);
        };
        typed(&mut h, "1,5", &mut f);
        drop(f);
        assert_eq!(t, "1.5 cm");

        // Ángulo de inicio (sin unidad escrita): desmarcar fija «12.0».
        let mut h = H::new();
        let mut t = String::new();
        let v = view(Magnitude::AngleBare, Empty::Auto, Some("12.0"));
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "start", &v, &mut t);
        };
        h.frame(vec![], &mut f);
        h.frame(vec![], &mut f);
        let at = center(&h, "CheckBox", "");
        h.click(at, &mut f);
        drop(f);
        assert_eq!(t, "12.0");
    }

    #[test]
    fn changing_the_preference_does_not_rewrite_fixed_text() {
        use crate::settings::UnitPrefs;
        let v = view(Magnitude::Flow, Empty::Required, None);

        // Caja vacía: la unidad preferida es la que se escribe.
        let mut h = H::new();
        UnitPrefs {
            flow: "gpm",
            ..UnitPrefs::default()
        }
        .publish(&h.ctx);
        let mut t = String::new();
        let mut f = |ui: &mut egui::Ui| {
            unit_field(ui, "q", &v, &mut t);
        };
        h.frame(vec![], &mut f);
        h.frame(vec![], &mut f);
        typed(&mut h, "12", &mut f);
        drop(f);
        assert_eq!(t, "12 gpm");

        // Texto ya fijado: cambiar la preferencia ni lo toca ni lo da por cambiado.
        let mut h = H::new();
        let mut t = "1060 m3/h".to_string();
        let mut changed = false;
        let mut f = |ui: &mut egui::Ui| changed |= unit_field(ui, "q", &v, &mut t);
        h.frame(vec![], &mut f);
        drop(f);
        UnitPrefs {
            flow: "l/s",
            ..UnitPrefs::default()
        }
        .publish(&h.ctx);
        let mut f = |ui: &mut egui::Ui| changed |= unit_field(ui, "q", &v, &mut t);
        h.frame(vec![], &mut f);
        h.frame(vec![], &mut f);
        drop(f);
        assert!(!changed);
        assert_eq!(t, "1060 m3/h");
    }
}
