//! Campo con unidad (E3): lógica de lectura y escritura, sin interfaz.
//!
//! Las entradas siguen siendo texto «número unidad» (`"1060 gpm"`): es lo que
//! lee el motor y lo que guarda el `.hmf`. Aquí se parte ese texto en número y
//! unidad para mostrarlo en dos sitios, y se vuelve a juntar al editar. Nada de
//! esto toca el formato del proyecto.

#![allow(dead_code)] // hasta que el widget (Tarea 3) lo use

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
}
