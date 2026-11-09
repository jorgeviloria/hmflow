//! Cinta superior: acciones con iconos, resultados clave y estado.
// Se quita al pintar la cinta (tarea 4 de B1).
#![allow(dead_code)]
//!
//! Esta primera parte es lógica pura (las fichas de resultados); el pintado
//! llega con la cinta misma.

use crate::model::Outcome;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Basis, Inputs, compute};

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
}
