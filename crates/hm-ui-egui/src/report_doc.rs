//! El modelo de la ficha técnica del paso 8 (E9): secciones, bloques y su
//! armado a partir del diseño. Lógica pura, sin pintar: de aquí salen la
//! vista previa y el HTML.
// Las tareas 3 a 7 de E9 lo van usando; hasta entonces hay piezas sin usar.
#![allow(dead_code)]

use hm_formula::Registry;

use crate::chart::{AxisTitle, Series};
use crate::curves::{ETA_AXIS, POWER_AXIS, performance_series};
use crate::formulas;
use crate::model::Outcome;
use crate::settings::UnitPrefs;
use crate::steps::{Step, step_summary};
use crate::summary;
use crate::theme::Palette;
use crate::warnings::{self, Tab};

/// Lo que se puede incluir o dejar fuera de la hoja.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    Data,
    Results,
    Curves,
    Warnings,
    Appendix,
}

impl Section {
    pub(crate) const ALL: [Section; 5] = [
        Section::Data,
        Section::Results,
        Section::Curves,
        Section::Warnings,
        Section::Appendix,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Section::Data => "Datos del proyecto",
            Section::Results => "Resultados",
            Section::Curves => "Curvas",
            Section::Warnings => "Avisos",
            Section::Appendix => "Apéndice",
        }
    }

    fn index(self) -> usize {
        Section::ALL
            .iter()
            .position(|section| *section == self)
            .unwrap_or(0)
    }
}

/// Las secciones elegidas. Por defecto, todas. Solo vive en la sesión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Selection([bool; 5]);

impl Default for Selection {
    fn default() -> Self {
        Selection([true; 5])
    }
}

impl Selection {
    pub(crate) fn contains(&self, section: Section) -> bool {
        self.0[section.index()]
    }

    pub(crate) fn set(&mut self, section: Section, on: bool) {
        self.0[section.index()] = on;
    }

    pub(crate) fn count(&self) -> usize {
        self.0.iter().filter(|on| **on).count()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.count() == 0
    }
}

/// Una gráfica de la hoja (la rellena la tarea 2).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChartSpec {
    pub title: String,
    pub x: AxisTitle,
    pub y: AxisTitle,
    pub series: Vec<Series>,
    pub design_point: Option<[f64; 2]>,
}

/// Una fila de la sección Avisos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NoteRow {
    /// «3 · Meridiano».
    pub step: String,
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
    /// «Aviso», «Informativo» o «Error».
    pub severity: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Block {
    Heading(String),
    Facts {
        title: String,
        rows: Vec<(String, String)>,
    },
    Chart(ChartSpec),
    Notes(Vec<NoteRow>),
    Formula(formulas::Sheet),
    Bibliography,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Doc {
    pub title: String,
    pub project: String,
    pub method: String,
    pub date: String,
    /// «Diseño con errores» cuando el resultado los tiene.
    pub status: Option<String>,
    pub blocks: Vec<Block>,
}

/// La hoja del diseño con las secciones elegidas. `None` sin resultado o con
/// la selección vacía.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    outcome: Option<&Outcome>,
    selection: &Selection,
    project: &str,
    method: &str,
    date: &str,
    registry: &Registry,
    palette: &Palette,
    prefs: &UnitPrefs,
) -> Option<Doc> {
    let outcome = outcome?;
    if selection.is_empty() {
        return None;
    }
    let mut blocks = Vec::new();
    if selection.contains(Section::Data) {
        blocks.push(Block::Heading(Section::Data.label().to_string()));
        blocks.push(data_facts(outcome));
    }
    if selection.contains(Section::Results) {
        blocks.push(Block::Heading(Section::Results.label().to_string()));
        blocks.extend(summary::rows(outcome).into_iter().map(|(title, rows)| {
            Block::Facts {
                title: title.to_string(),
                rows: rows
                    .into_iter()
                    .map(|row| (row.label.into_owned(), row.value))
                    .collect(),
            }
        }));
    }
    if selection.contains(Section::Curves) {
        blocks.push(Block::Heading(Section::Curves.label().to_string()));
        blocks.extend(
            performance_charts(outcome, palette, prefs)
                .into_iter()
                .map(Block::Chart),
        );
    }
    if selection.contains(Section::Warnings) {
        blocks.push(Block::Heading(Section::Warnings.label().to_string()));
        blocks.push(Block::Notes(note_rows(outcome)));
    }
    if selection.contains(Section::Appendix) {
        blocks.push(Block::Heading("Apéndice · fórmulas y fuentes".to_string()));
        blocks.extend(
            appendix_sheets(outcome, registry)
                .into_iter()
                .map(Block::Formula),
        );
        blocks.push(Block::Bibliography);
    }
    Some(Doc {
        title: "Ficha técnica".to_string(),
        project: project.to_string(),
        method: method.to_string(),
        date: date.to_string(),
        status: outcome
            .has_errors()
            .then(|| "Diseño con errores".to_string()),
        blocks,
    })
}

/// Las cuatro curvas de Prestaciones, en las unidades preferidas del usuario.
/// Solo H trae su punto de diseño: no se inventan los de las demás.
fn performance_charts(outcome: &Outcome, palette: &Palette, prefs: &UnitPrefs) -> Vec<ChartSpec> {
    let perf = performance_series(outcome, palette, prefs);
    let chart = |title: &str, y: AxisTitle, series: &[Series], design_point| ChartSpec {
        title: title.to_string(),
        x: perf.q_title,
        y,
        series: series.to_vec(),
        design_point,
    };
    vec![
        chart("H", perf.h_title, &perf.head, Some(perf.design)),
        chart("NPSH", perf.npsh_title, &perf.npsh, None),
        chart("η", ETA_AXIS, &perf.eta, None),
        chart("P", POWER_AXIS, &perf.power, None),
    ]
}

/// La ficha de cada fórmula que cuelga de una fila del resumen, una vez y en
/// el orden del resumen.
fn appendix_sheets(outcome: &Outcome, registry: &Registry) -> Vec<formulas::Sheet> {
    let mut seen: Vec<&str> = Vec::new();
    let mut sheets = Vec::new();
    for (_, rows) in summary::rows(outcome) {
        for id in rows.iter().filter_map(|row| row.formula) {
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            if let Some(spec) = registry.get(id) {
                sheets.push(formulas::sheet(spec, Some(outcome)));
            }
        }
    }
    sheets
}

/// Una línea por paso con el mismo texto que el carril (el Reporte no se
/// lista a sí mismo).
fn data_facts(outcome: &Outcome) -> Block {
    Block::Facts {
        title: "Pasos del diseño".to_string(),
        rows: Step::ALL
            .into_iter()
            .filter(|step| *step != Step::Report)
            .map(|step| {
                (
                    format!("{} · {}", step.number(), step.title()),
                    step_summary(step, &outcome.inputs, Some(outcome)),
                )
            })
            .collect(),
    }
}

/// Todos los diagnósticos, los más graves primero y, dentro de cada
/// gravedad, por paso y código.
fn note_rows(outcome: &Outcome) -> Vec<NoteRow> {
    [
        (Tab::Errors, "Error"),
        (Tab::Warnings, "Aviso"),
        (Tab::Info, "Informativo"),
    ]
    .into_iter()
    .flat_map(|(tab, severity)| {
        warnings::rows(&outcome.diagnostics, tab)
            .into_iter()
            .map(move |row| NoteRow {
                step: format!("{} · {}", row.step.number(), row.step.title()),
                code: row.code.to_string(),
                message: row.message.to_string(),
                hint: row.hint.map(str::to_string),
                severity,
            })
    })
    .collect()
}

/// «13-nov-2026» a partir de segundos Unix (UTC), sin dependencias.
pub(crate) fn civil_date(unix_seconds: i64) -> String {
    const MONTHS: [&str; 12] = [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
    ];
    // Días civiles desde 1970-01-01 (algoritmo de Howard Hinnant).
    let days = unix_seconds.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{day:02}-{}-{year}", MONTHS[(month - 1) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Basis, Inputs, compute};
    use crate::theme::LIGHT;
    use hm_core::{Diagnostic, Severity};

    fn outcome() -> Outcome {
        compute(&Inputs::default(), &Basis::default()).unwrap()
    }

    fn doc_of(outcome: Option<&Outcome>, selection: &Selection) -> Option<Doc> {
        build(
            outcome,
            selection,
            "end-suction",
            "end_suction_v0.9",
            "13-nov-2026",
            &Registry::all(),
            &LIGHT,
            &UnitPrefs::default(),
        )
    }

    fn only(section: Section) -> Selection {
        let mut selection = Selection::default();
        for other in Section::ALL {
            selection.set(other, other == section);
        }
        selection
    }

    fn diagnostic(severity: Severity, code: &str, hint: Option<&str>) -> Diagnostic {
        Diagnostic {
            severity,
            code: code.to_string(),
            message: format!("mensaje de {code}"),
            hint: hint.map(str::to_string),
        }
    }

    #[test]
    fn selection_defaults_to_all_sections() {
        let selection = Selection::default();
        assert_eq!(selection.count(), 5);
        assert!(Section::ALL.iter().all(|s| selection.contains(*s)));
        assert!(!selection.is_empty());
    }

    #[test]
    fn an_empty_selection_has_no_doc() {
        let mut selection = Selection::default();
        for section in Section::ALL {
            selection.set(section, false);
        }
        assert!(selection.is_empty());
        assert!(doc_of(Some(&outcome()), &selection).is_none());
    }

    #[test]
    fn no_outcome_has_no_doc() {
        assert!(doc_of(None, &Selection::default()).is_none());
    }

    #[test]
    fn data_section_has_one_line_per_step_with_the_rail_text() {
        let outcome = outcome();
        let doc = doc_of(Some(&outcome), &only(Section::Data)).unwrap();
        let Some(Block::Facts { rows, .. }) = doc
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Facts { .. }))
        else {
            panic!("falta la tabla de pasos");
        };
        // Siete: el Reporte no se lista a sí mismo.
        assert_eq!(rows.len(), 7);
        let expected = step_summary(Step::Main, &outcome.inputs, Some(&outcome));
        assert!(
            rows.iter()
                .any(|(label, value)| label == "2 · Dimensiones principales" && *value == expected)
        );
    }

    #[test]
    fn results_section_copies_the_summary_groups() {
        let outcome = outcome();
        let doc = doc_of(Some(&outcome), &only(Section::Results)).unwrap();
        let titles: Vec<&str> = doc
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Facts { title, .. } => Some(title.as_str()),
                _ => None,
            })
            .collect();
        let expected: Vec<&str> = summary::rows(&outcome)
            .into_iter()
            .map(|(title, _)| title)
            .collect();
        assert_eq!(titles, expected);
        assert_eq!(titles[0], "Diseño");
        let first = summary::rows(&outcome).remove(0).1.remove(0);
        let Some(Block::Facts { rows, .. }) = doc
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Facts { .. }))
        else {
            panic!("faltan las tablas");
        };
        assert_eq!(rows[0], (first.label.into_owned(), first.value));
    }

    #[test]
    fn a_design_with_errors_is_marked() {
        let mut outcome = outcome();
        outcome.diagnostics.clear();
        let clean = doc_of(Some(&outcome), &Selection::default()).unwrap();
        assert_eq!(clean.status.is_some(), outcome.has_errors());
        outcome
            .diagnostics
            .push(diagnostic(Severity::Error, "HM-XXX-999", None));
        let doc = doc_of(Some(&outcome), &Selection::default()).unwrap();
        assert_eq!(doc.status.as_deref(), Some("Diseño con errores"));
    }

    #[test]
    fn warnings_section_lists_every_severity_with_its_step() {
        let mut outcome = outcome();
        outcome.diagnostics = vec![
            diagnostic(Severity::Info, "HM-DES-036", None),
            diagnostic(Severity::Warning, "HM-DES-027", Some("Reduce ψ.")),
            diagnostic(Severity::Error, "HM-XXX-999", None),
        ];
        let doc = doc_of(Some(&outcome), &only(Section::Warnings)).unwrap();
        let Some(Block::Notes(notes)) = doc
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Notes(_)))
        else {
            panic!("faltan los avisos");
        };
        assert_eq!(notes.len(), 3);
        // Los más graves primero.
        assert_eq!(notes[0].severity, "Error");
        assert_eq!(notes[1].severity, "Aviso");
        assert_eq!(notes[1].step, "3 · Meridiano");
        assert_eq!(notes[1].hint.as_deref(), Some("Reduce ψ."));
        assert_eq!(notes[2].severity, "Informativo");
        assert_eq!(notes[2].step, "4 · Álabe: ángulos");
        assert_eq!(notes[2].hint, None);
    }

    #[test]
    fn civil_date_examples() {
        assert_eq!(civil_date(0), "01-ene-1970");
        assert_eq!(civil_date(1_794_528_000), "13-nov-2026");
        assert_eq!(civil_date(1_709_164_800), "29-feb-2024");
        assert_eq!(civil_date(1_798_761_599), "31-dic-2026");
        assert_eq!(civil_date(1_798_761_600), "01-ene-2027");
        assert_eq!(civil_date(-1), "31-dic-1969");
    }

    #[test]
    fn unselected_sections_leave_no_blocks() {
        let doc = doc_of(Some(&outcome()), &only(Section::Warnings)).unwrap();
        let headings: Vec<&str> = doc
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Heading(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(headings, ["Avisos"]);
        assert!(
            !doc.blocks
                .iter()
                .any(|block| matches!(block, Block::Facts { .. }))
        );
    }

    #[test]
    fn curves_section_has_the_four_performance_charts_in_order() {
        let outcome = outcome();
        let doc = doc_of(Some(&outcome), &only(Section::Curves)).unwrap();
        let charts = charts_of(&doc);
        let titles: Vec<&str> = charts.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["H", "NPSH", "η", "P"]);
        let perf = crate::curves::performance_series(&outcome, &LIGHT, &UnitPrefs::default());
        assert_eq!(charts[0].x, perf.q_title);
        assert_eq!(charts[0].y, perf.h_title);
        assert_eq!(charts[1].y, perf.npsh_title);
        assert_eq!(charts[2].y, crate::curves::ETA_AXIS);
        assert_eq!(charts[3].y, crate::curves::POWER_AXIS);
        assert!(charts.iter().all(|chart| chart.x == perf.q_title));
    }

    #[test]
    fn the_head_chart_marks_the_design_point() {
        let outcome = outcome();
        let perf = crate::curves::performance_series(&outcome, &LIGHT, &UnitPrefs::default());
        let doc = doc_of(Some(&outcome), &only(Section::Curves)).unwrap();
        let charts = charts_of(&doc);
        assert_eq!(charts[0].design_point, Some(perf.design));
        // Solo H trae su punto de diseño; no se inventan los demás.
        assert!(charts[1..].iter().all(|chart| chart.design_point.is_none()));
    }

    #[test]
    fn the_npsh_chart_keeps_npsha_and_npshr() {
        let inputs = Inputs {
            npsha: "15 m".to_string(),
            ..Inputs::default()
        };
        let outcome = compute(&inputs, &Basis::default()).unwrap();
        let doc = doc_of(Some(&outcome), &only(Section::Curves)).unwrap();
        let names: Vec<&str> = charts_of(&doc)[1]
            .series
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(names, ["NPSHr", "NPSHa"]);
    }

    #[test]
    fn an_empty_curve_gives_charts_without_points_not_a_panic() {
        let mut outcome = outcome();
        outcome.curve.clear();
        let doc = doc_of(Some(&outcome), &only(Section::Curves)).unwrap();
        let charts = charts_of(&doc);
        assert_eq!(charts.len(), 4);
        assert!(
            charts
                .iter()
                .all(|chart| chart.series.iter().all(|s| s.points.is_empty()))
        );
        assert!(charts[0].design_point.is_some());
    }

    #[test]
    fn appendix_has_each_summary_formula_once() {
        let outcome = outcome();
        let doc = doc_of(Some(&outcome), &only(Section::Appendix)).unwrap();
        let ids: Vec<&str> = doc
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Formula(sheet) => Some(sheet.id.as_str()),
                _ => None,
            })
            .collect();
        assert!(!ids.is_empty());
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "ids repetidos: {ids:?}");
        // Cada ficha cuelga de una fila del resumen: trae su valor.
        assert!(doc.blocks.iter().all(|block| match block {
            Block::Formula(sheet) => sheet.value.is_some(),
            _ => true,
        }));
    }

    #[test]
    fn appendix_ends_with_the_bibliography() {
        let doc = doc_of(Some(&outcome()), &only(Section::Appendix)).unwrap();
        assert!(matches!(doc.blocks.last(), Some(Block::Bibliography)));
        assert!(matches!(
            doc.blocks.first(),
            Some(Block::Heading(text)) if text == "Apéndice · fórmulas y fuentes"
        ));
    }

    #[test]
    fn charts_follow_the_preferred_units() {
        let outcome = outcome();
        let prefs = UnitPrefs {
            flow: "gpm",
            ..UnitPrefs::default()
        };
        let doc = build(
            Some(&outcome),
            &only(Section::Curves),
            "p",
            "m",
            "d",
            &Registry::all(),
            &LIGHT,
            &prefs,
        )
        .unwrap();
        assert_eq!(charts_of(&doc)[0].x.unit, "gpm");
    }

    fn charts_of(doc: &Doc) -> Vec<&ChartSpec> {
        doc.blocks
            .iter()
            .filter_map(|block| match block {
                Block::Chart(chart) => Some(chart),
                _ => None,
            })
            .collect()
    }
}
