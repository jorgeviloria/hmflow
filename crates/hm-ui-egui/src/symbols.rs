//! Símbolos en vez de nombres de variable: solo al mostrar. Los identificadores
//! (`eta_h`, claves de fila, códigos de aviso) no cambian.

use std::borrow::Cow;

/// Notación de Gülich. Primero manda esta tabla; lo que no esté sigue la regla
/// general de [`symbol`].
pub(crate) const TABLE: &[(&str, &str)] = &[
    ("slip", "γ"),
    ("dn", "δ"),
    ("d0", "d₀"),
    ("d1", "d₁"),
    ("d2", "d₂"),
    ("b1", "b₁"),
    ("b2", "b₂"),
    ("u2", "u₂"),
    ("cu2", "c₂u"),
    ("cm2", "c₂m"),
    ("sigma", "σ"),
    ("nq", "n_q"),
    ("qth", "Q_th"),
    ("eta", "η"),
    ("eta_h", "η_h"),
    ("eta_v", "η_v"),
    ("p_hyd", "P_h"),
    ("p_shaft", "P"),
    ("p_max", "P_máx"),
    ("p_hyd_loss", "ΔP_h"),
    ("p_vol_loss", "ΔP_v"),
    ("p_mech_loss", "ΔP_m"),
    ("p_disk_loss", "ΔP_RR"),
    ("torque", "M"),
    ("npshr_d", "NPSH_r"),
    ("h0", "H₀"),
    ("r3", "r₃"),
    ("b3", "b₃"),
    ("c3", "c₃"),
    ("r4", "r₄"),
    ("a360", "A₃₆₀"),
    ("d360", "d₃₆₀"),
    ("blade_count", "Z"),
];

/// Letras griegas que la regla general reconoce, con su nombre en inglés.
pub(crate) const GREEK: &[(&str, &str)] = &[
    ("alpha", "α"),
    ("beta", "β"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("epsilon", "ε"),
    ("eta", "η"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("nu", "ν"),
    ("rho", "ρ"),
    ("sigma", "σ"),
    ("tau", "τ"),
    ("phi", "φ"),
    ("psi", "ψ"),
    ("omega", "ω"),
];

const SUBSCRIPTS: [char; 10] = ['₀', '₁', '₂', '₃', '₄', '₅', '₆', '₇', '₈', '₉'];

/// Símbolo de un nombre de variable. Regla general sobre el tramo anterior al
/// primer `_`: si sus letras son una griega se cambia por la letra; las cifras
/// finales pasan a subíndice si el tramo es griego o tiene una o dos letras; lo
/// que sigue al `_` queda igual.
pub(crate) fn symbol<'a>(name: &'a str) -> Cow<'a, str> {
    if let Some((_, symbol)) = TABLE.iter().find(|(key, _)| *key == name) {
        return Cow::Borrowed(symbol);
    }
    let (head, rest) = match name.split_once('_') {
        Some((head, rest)) => (head, Some(rest)),
        None => (name, None),
    };
    let letters = head.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &head[letters.len()..];
    let greek = GREEK
        .iter()
        .find(|(key, _)| *key == letters)
        .map(|(_, symbol)| *symbol);
    let subscript_digits = !digits.is_empty()
        && !letters.is_empty()
        && (greek.is_some() || letters.chars().count() <= 2);
    if greek.is_none() && !subscript_digits {
        return Cow::Borrowed(name);
    }
    let mut out = String::from(greek.unwrap_or(letters));
    if subscript_digits {
        out.extend(
            digits
                .chars()
                .map(|c| SUBSCRIPTS[c.to_digit(10).unwrap_or(0) as usize]),
        );
    } else {
        out.push_str(digits);
    }
    if let Some(rest) = rest {
        out.push('_');
        out.push_str(rest);
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::{self, Weight};
    use crate::settings::Typeface;
    use eframe::egui;

    #[test]
    fn table_symbols() {
        for (name, want) in [
            ("eta_h", "η_h"),
            ("d2", "d₂"),
            ("nq", "n_q"),
            ("npshr_d", "NPSH_r"),
            ("cu2", "c₂u"),
            ("a360", "A₃₆₀"),
        ] {
            assert_eq!(symbol(name), want);
        }
    }

    #[test]
    fn general_rule() {
        for (name, want) in [
            ("beta1", "β₁"),
            ("eta_x", "η_x"),
            ("q_opt", "q_opt"),
            ("volute_c", "volute_c"),
            ("x12", "x₁₂"),
            ("", ""),
        ] {
            assert_eq!(symbol(name), want);
        }
    }

    #[test]
    fn every_shown_parameter_is_in_the_table() {
        for spec in hm_engine::PARAM_SPECS
            .iter()
            .filter(|s| s.formula.is_some())
        {
            assert!(
                TABLE.iter().any(|(key, _)| *key == spec.name),
                "«{}» no tiene símbolo en la tabla",
                spec.name
            );
        }
    }

    #[test]
    fn the_three_typefaces_cover_every_symbol_alone() {
        let mut text = String::from("αβγδεηλμνρστφψω₀₁₂₃₄₅₆₇₈₉ψφβ₁BΔ²³·°");
        for (_, symbol) in TABLE {
            text.push_str(symbol);
        }
        for (_, symbol) in GREEK {
            text.push_str(symbol);
        }
        for t in Typeface::ALL {
            for w in [Weight::Regular, Weight::Medium, Weight::Semibold] {
                let mut defs = egui::FontDefinitions::empty();
                defs.font_data.insert(
                    "solo".into(),
                    std::sync::Arc::new(egui::FontData::from_static(fonts::bytes(t, w))),
                );
                defs.families
                    .insert(egui::FontFamily::Proportional, vec!["solo".into()]);
                let ctx = egui::Context::default();
                ctx.set_fonts(defs);
                let _ = ctx.run_ui(Default::default(), |_| {});
                let id = egui::FontId::new(14.0, egui::FontFamily::Proportional);
                for c in text.chars() {
                    assert!(
                        ctx.fonts_mut(|f| f.has_glyph(&id, c)),
                        "{t:?} {w:?}: falta «{c}» (U+{:04X})",
                        c as u32
                    );
                }
            }
        }
    }
}
