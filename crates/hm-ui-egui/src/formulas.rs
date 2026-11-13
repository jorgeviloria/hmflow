//! Fórmulas y fuentes para el modal de consulta: en qué paso cae cada fórmula
//! del registro, cómo se busca y qué enseña su ficha. Todo aquí es lógica
//! pura, sin pintar.

use eframe::egui;
use egui::RichText;
use hm_formula::{FormulaSpec, Registry, Validation};

use crate::model::Outcome;
use crate::steps::Step;
use crate::summary;
use crate::symbols::symbol;
use crate::theme;

const WIDTH: f32 = 900.0;
const LIST_WIDTH: f32 = 280.0;

/// Dónde se lista una fórmula: un paso, o el grupo final de banco y semejanza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    Step(Step),
    Bench,
}

impl Group {
    /// El orden de la lista; los grupos sin fórmulas no se enseñan.
    pub(crate) const ORDER: [Group; 9] = [
        Group::Step(Step::Point),
        Group::Step(Step::Main),
        Group::Step(Step::Meridian),
        Group::Step(Step::BladeAngles),
        Group::Step(Step::BladeEdges),
        Group::Step(Step::Volute),
        Group::Step(Step::Performance),
        Group::Step(Step::Report),
        Group::Bench,
    ];

    pub(crate) fn title(self) -> String {
        match self {
            Group::Step(step) => format!("{} · {}", step.number(), step.title()),
            Group::Bench => "Banco y semejanza".to_string(),
        }
    }

    fn position(self) -> usize {
        Group::ORDER
            .iter()
            .position(|group| *group == self)
            .unwrap_or(0)
    }
}

/// El grupo de una fórmula: ids exactos primero, luego prefijos. Lo que no
/// está previsto cae en las dimensiones principales, como en `step_of_code`.
pub(crate) fn step_of_formula(spec: &FormulaSpec) -> Group {
    let id = spec.id.as_str();
    if id.starts_with("bench.") || id.starts_with("similarity.") {
        return Group::Bench;
    }
    let step = match id {
        "design.thoma_sigma" | "design.npshr_design" | "design.npsh3_inlet" => Step::Point,
        "design.blade_inlet_angle"
        | "design.shockless_flow"
        | "design.throat_flow"
        | "design.impeller_inlet_relative_velocity"
        | "design.impeller_throat_velocity" => Step::BladeAngles,
        "mech.blade_thickness_ratio" => Step::BladeEdges,
        "design.cutwater_ratio"
        | "design.diffuser_allowable_angle"
        | "mech.double_volute_factor"
        | "design.volute_matching_flow"
        | "design.volute_matching_flow_cm" => Step::Volute,
        "design.shutoff_head"
        | "design.zero_head_flow_ratio"
        | "design.design_head_slope"
        | "design.curve_head_ratio"
        | "design.recirculation_onset"
        | "design.statistical_hydraulic_efficiency"
        | "design.leakage_volumetric_efficiency"
        | "design.volumetric_efficiency_gulich"
        | "design.mechanical_efficiency_estimate"
        | "mech.impeller_pressure_rise" => Step::Performance,
        _ if id.starts_with("npsh.") => Step::Point,
        _ if id.starts_with("design.volute_") || id.starts_with("mech.radial_") => Step::Volute,
        _ if id.starts_with("perf.")
            || id.starts_with("design.disk_")
            || id.starts_with("design.seal_")
            || id.starts_with("design.impeller_")
            || id.starts_with("design.viscous_")
            || id.starts_with("mech.axial_")
            || id.contains("_loss")
            || id.ends_with("_loss") =>
        {
            Step::Performance
        }
        _ => Step::Main,
    };
    Group::Step(step)
}

/// Una fórmula del registro con su grupo.
pub(crate) struct Entry<'a> {
    pub(crate) spec: &'a FormulaSpec,
    pub(crate) group: Group,
}

/// Todas las fórmulas, por grupo (en el orden de `Group::ORDER`) y título.
pub(crate) fn entries(registry: &Registry) -> Vec<Entry<'_>> {
    let mut out: Vec<Entry<'_>> = registry
        .iter()
        .map(|spec| Entry {
            spec,
            group: step_of_formula(spec),
        })
        .collect();
    out.sort_by(|a, b| {
        (a.group.position(), a.spec.title.as_str())
            .cmp(&(b.group.position(), b.spec.title.as_str()))
    });
    out
}

/// Minúsculas y sin acentos, para buscar sin pensar en ellos.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'ï' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            other => other,
        })
        .collect()
}

/// La expresión con los nombres de variable cambiados por sus símbolos
/// (`psi` → ψ); los nombres de función (`sqrt(`) se dejan.
pub(crate) fn pretty(expression: &str) -> String {
    let chars: Vec<char> = expression.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let starts = (c.is_ascii_alphabetic() || c == '_')
            && (i == 0 || !(chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '.'));
        if !starts {
            out.push(c);
            i += 1;
            continue;
        }
        let mut j = i;
        while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
            j += 1;
        }
        let word: String = chars[i..j].iter().collect();
        if chars.get(j) == Some(&'(') {
            out.push_str(&word);
        } else {
            out.push_str(&symbol(&word));
        }
        i = j;
    }
    out
}

/// Todo lo que se busca de una fórmula, junto: título, id, fuente, símbolos
/// de las entradas y la expresión con símbolos.
fn haystack(spec: &FormulaSpec) -> String {
    let mut text = format!("{} {} {}", spec.title, spec.id, spec.source);
    for name in spec.inputs.keys() {
        text.push(' ');
        text.push_str(&symbol(name));
    }
    if let Some(expression) = spec.expr.get("value") {
        text.push(' ');
        text.push_str(&pretty(expression));
    }
    fold(&text)
}

/// Si la fórmula casa con la búsqueda: todas las palabras, sin importar
/// mayúsculas ni acentos. Búsqueda vacía: casa con todo.
pub(crate) fn matches(entry: &Entry<'_>, query: &str) -> bool {
    let haystack = haystack(entry.spec);
    fold(query)
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

/// Lo que enseña la ficha de una fórmula.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sheet {
    pub(crate) title: String,
    pub(crate) id: String,
    pub(crate) expression: Option<String>,
    /// (símbolo, valor) en este diseño; solo si la fórmula cuelga de una fila
    /// del resumen.
    pub(crate) value: Option<(String, String)>,
    /// Entradas: (símbolo, unidad).
    pub(crate) depends_on: Vec<(String, String)>,
    pub(crate) validity: String,
    pub(crate) source: String,
    pub(crate) assumptions: Option<String>,
    pub(crate) checked_in: String,
}

fn validation_label(validation: Validation) -> &'static str {
    match validation {
        Validation::Pilot => "Piloto",
        Validation::Reference => "Referencia",
        Validation::Bench => "Banco",
    }
}

pub(crate) fn sheet(spec: &FormulaSpec, outcome: Option<&Outcome>) -> Sheet {
    let value = outcome.and_then(|outcome| {
        summary::rows(outcome)
            .into_iter()
            .flat_map(|(_, group)| group)
            .find(|row| row.formula == Some(spec.id.as_str()))
            .map(|row| (row.label.to_string(), row.value))
    });
    let unit = if spec.units == "1" {
        String::new()
    } else {
        format!(" {}", spec.units)
    };
    Sheet {
        title: spec.title.clone(),
        id: spec.id.clone(),
        expression: spec.expr.get("value").map(|text| pretty(text)),
        value,
        depends_on: spec
            .inputs
            .iter()
            .map(|(name, unit)| (symbol(name).into_owned(), unit.clone()))
            .collect(),
        validity: format!(
            "{}{unit} · {}",
            spec.range,
            validation_label(spec.validation)
        ),
        source: full_source(&spec.source),
        assumptions: spec
            .notes
            .as_ref()
            .and_then(|notes| notes.assumptions.clone()),
        checked_in: spec.test.clone(),
    }
}

/// Un libro o norma de la bibliografía: cómo se cita en las fuentes y su
/// nombre completo.
pub(crate) struct Book {
    pub(crate) short: &'static str,
    pub(crate) full: &'static str,
}

/// Los libros que citan las fuentes del registro y los de `ATTRIBUTION.md`.
/// Los datos editoriales de Srinivasan los confirma Jorge.
pub(crate) const BIBLIOGRAPHY: &[Book] = &[
    Book {
        short: "Gülich 2020",
        full: "Gülich, Centrifugal Pumps, 4.ª ed., Springer, 2020",
    },
    Book {
        short: "Srinivasan 2017",
        full: "Srinivasan, Rotodynamic Pumps, 2.ª ed., 2017",
    },
    Book {
        short: "ISO 9906",
        full: "ISO 9906, Rotodynamic pumps: hydraulic performance acceptance tests",
    },
    Book {
        short: "Stepanoff 1957",
        full: "Stepanoff, Centrifugal and Axial Flow Pumps, 1957",
    },
    Book {
        short: "Pfleiderer/Petermann",
        full: "Pfleiderer y Petermann, Strömungsmaschinen",
    },
    Book {
        short: "Lobanoff/Ross",
        full: "Lobanoff y Ross, Centrifugal Pumps: Design and Application",
    },
    Book {
        short: "Japikse/Marscher/Furst",
        full: "Japikse, Marscher y Furst, Centrifugal Pump Design and Performance",
    },
];

/// La fuente con el nombre completo del libro la primera vez que se cita
/// («Gülich 2020 (Gülich, Centrifugal Pumps, …)»); lo que no se reconoce
/// queda tal cual.
pub(crate) fn full_source(source: &str) -> String {
    let mut out = source.to_string();
    for book in BIBLIOGRAPHY {
        if out.contains(book.short) {
            out = out.replacen(book.short, &format!("{} ({})", book.short, book.full), 1);
        }
    }
    out
}

/// Qué enseña la columna derecha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Selection {
    Formula(String),
    Bibliography,
}

/// Lo que el usuario eligió y buscó; solo vive mientras el modal está abierto.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct State {
    pub(crate) selection: Option<Selection>,
    pub(crate) query: String,
}

impl State {
    /// Abre en la fórmula `id`, o sin elegir (entonces sale la primera).
    pub(crate) fn open_on(&mut self, id: Option<&str>) {
        self.selection = id.map(|id| Selection::Formula(id.to_string()));
        self.query.clear();
    }

    /// Solo para las capturas: `HMF_FORMULA=<id>|bibliografia` y `HMF_BUSCAR`.
    pub(crate) fn from_env(formula: Option<&str>, query: Option<&str>) -> Self {
        let selection = match formula {
            Some("bibliografia") => Some(Selection::Bibliography),
            Some(id) if !id.is_empty() => Some(Selection::Formula(id.to_string())),
            _ => None,
        };
        Self {
            selection,
            query: query.unwrap_or_default().to_string(),
        }
    }
}

/// La fórmula del valor elegido en Valores, si tiene.
pub(crate) fn formula_of_value(outcome: Option<&Outcome>, key: &str) -> Option<&'static str> {
    summary::rows(outcome?)
        .into_iter()
        .flat_map(|(_, group)| group)
        .find(|row| row.key == key)
        .and_then(|row| row.formula)
}

/// Qué se dibuja a la derecha: lo elegido aunque el filtro lo oculte; sin
/// elección (o con una que ya no existe), la primera que casa con el filtro o,
/// si ninguna casa, la primera de todas. La ficha nunca queda vacía.
pub(crate) fn shown<'a>(state: &State, entries: &[Entry<'a>]) -> Option<&'a FormulaSpec> {
    match &state.selection {
        Some(Selection::Bibliography) => None,
        Some(Selection::Formula(id)) => entries
            .iter()
            .find(|entry| entry.spec.id == *id)
            .or_else(|| first_match(state, entries))
            .map(|entry| entry.spec),
        None => first_match(state, entries).map(|entry| entry.spec),
    }
}

fn first_match<'e, 'a>(state: &State, entries: &'e [Entry<'a>]) -> Option<&'e Entry<'a>> {
    entries
        .iter()
        .find(|entry| matches(entry, &state.query))
        .or_else(|| entries.first())
}

fn label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(
        RichText::new(text)
            .small()
            .color(theme::palette(ui.ctx()).text_weak),
    );
}

fn sheet_ui(ui: &mut egui::Ui, sheet: &Sheet, has_design: bool) {
    let weak = theme::palette(ui.ctx()).text_weak;
    ui.label(RichText::new(&sheet.title).size(20.0).strong());
    ui.label(RichText::new(&sheet.id).monospace().color(weak));
    if let Some(expression) = &sheet.expression {
        ui.add_space(8.0);
        ui.label(RichText::new(expression).monospace().size(16.0));
    }
    label(ui, "Valor en este diseño");
    match (&sheet.value, has_design) {
        (Some((name, value)), _) => ui.label(RichText::new(format!("{name} = {value}")).strong()),
        (None, false) => ui.label("Sin valor: no hay diseño."),
        (None, true) => ui.label("Sin valor propio: la fórmula se usa dentro del cálculo."),
    };
    if !sheet.depends_on.is_empty() {
        label(ui, "Depende de");
        let inputs: Vec<String> = sheet
            .depends_on
            .iter()
            .map(|(name, unit)| format!("{name} [{unit}]"))
            .collect();
        ui.label(inputs.join("    "));
    }
    label(ui, "Validez");
    ui.label(&sheet.validity);
    label(ui, "Fuente");
    ui.label(&sheet.source);
    if let Some(assumptions) = &sheet.assumptions {
        label(ui, "Supuestos");
        ui.label(assumptions);
    }
    label(ui, "Comprobada en");
    ui.label(RichText::new(&sheet.checked_in).monospace().small());
}

fn bibliography_ui(ui: &mut egui::Ui) {
    ui.label(RichText::new("Bibliografía").size(20.0).strong());
    ui.add_space(6.0);
    for book in BIBLIOGRAPHY {
        ui.label(RichText::new(book.short).strong());
        ui.label(book.full);
        ui.add_space(4.0);
    }
    ui.add_space(6.0);
    ui.label(
        RichText::new(
            "Obras con copyright: el programa cita ecuaciones y páginas, no reproduce texto.",
        )
        .weak(),
    );
}

/// El modal «Fórmulas y fuentes»: a la izquierda la lista por paso con su
/// buscador y a la derecha la ficha de la elegida. Solo consulta; devuelve
/// «cerrar».
pub(crate) fn formulas_modal(
    ctx: &egui::Context,
    registry: &Registry,
    outcome: Option<&Outcome>,
    state: &mut State,
) -> bool {
    let all = entries(registry);
    let height = (ctx.content_rect().height() * 0.6).max(200.0);
    crate::dialogs::modal(ctx, "formulas_modal", "Fórmulas y fuentes", WIDTH, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LIST_WIDTH);
                ui.add(
                    egui::TextEdit::singleline(&mut state.query)
                        .hint_text("Buscar fórmula, fuente o símbolo")
                        .desired_width(LIST_WIDTH),
                );
                let current = shown(state, &all).map(|spec| spec.id.clone());
                let bibliography = state.selection == Some(Selection::Bibliography);
                egui::ScrollArea::vertical()
                    .id_salt("formulas_list")
                    .max_height(height - 30.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let mut any = false;
                        for group in Group::ORDER {
                            let found: Vec<&Entry<'_>> = all
                                .iter()
                                .filter(|entry| {
                                    entry.group == group && matches(entry, &state.query)
                                })
                                .collect();
                            if found.is_empty() {
                                continue;
                            }
                            any = true;
                            ui.add_space(6.0);
                            ui.label(RichText::new(group.title()).strong());
                            for entry in found {
                                let on =
                                    !bibliography && current.as_deref() == Some(&entry.spec.id);
                                if ui.selectable_label(on, &entry.spec.title).clicked() {
                                    state.selection =
                                        Some(Selection::Formula(entry.spec.id.clone()));
                                }
                            }
                        }
                        if !any {
                            ui.label(RichText::new("Ninguna fórmula coincide").weak());
                        }
                        ui.add_space(8.0);
                        if ui.selectable_label(bibliography, "Bibliografía").clicked() {
                            state.selection = Some(Selection::Bibliography);
                        }
                    });
            });
            ui.separator();
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .id_salt("formulas_sheet")
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match shown(state, &all) {
                        Some(spec) => sheet_ui(ui, &sheet(spec, outcome), outcome.is_some()),
                        None => bibliography_ui(ui),
                    });
            });
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> Registry {
        Registry::all()
    }

    fn outcome() -> Outcome {
        crate::model::compute(
            &crate::model::Inputs::default(),
            &crate::model::Basis::default(),
        )
        .unwrap()
    }

    fn group_of(id: &str) -> Group {
        step_of_formula(registry().get(id).unwrap())
    }

    #[test]
    fn every_registry_formula_has_a_group() {
        let registry = registry();
        let all = entries(&registry);
        assert_eq!(all.len(), registry.len());
        for entry in &all {
            let bench = entry.spec.id.starts_with("bench.") || entry.spec.id == "similarity.nq";
            assert_eq!(entry.group == Group::Bench, bench, "{}", entry.spec.id);
        }
        // Los pasos que tienen fórmulas propias no quedan vacíos.
        for step in [
            Step::Point,
            Step::Main,
            Step::BladeAngles,
            Step::BladeEdges,
            Step::Volute,
            Step::Performance,
        ] {
            assert!(
                all.iter().any(|entry| entry.group == Group::Step(step)),
                "{step:?} sin fórmulas"
            );
        }
    }

    #[test]
    fn step_of_formula_examples() {
        assert_eq!(group_of("design.d2"), Group::Step(Step::Main));
        assert_eq!(
            group_of("design.volute_throat_area"),
            Group::Step(Step::Volute)
        );
        assert_eq!(
            group_of("design.disk_friction_loss"),
            Group::Step(Step::Performance)
        );
        assert_eq!(
            group_of("design.blade_inlet_angle"),
            Group::Step(Step::BladeAngles)
        );
        assert_eq!(group_of("npsh.npsha"), Group::Step(Step::Point));
        assert_eq!(group_of("bench.total_head"), Group::Bench);
        assert_eq!(group_of("similarity.nq"), Group::Bench);
        assert_eq!(Group::Bench.title(), "Banco y semejanza");
        assert_eq!(
            Group::Step(Step::Main).title(),
            "2 · Dimensiones principales"
        );
    }

    #[test]
    fn entries_follow_the_group_order() {
        let registry = registry();
        let positions: Vec<usize> = entries(&registry)
            .iter()
            .map(|entry| entry.group.position())
            .collect();
        assert!(positions.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn search_finds_by_title_id_source_and_symbol() {
        let registry = registry();
        let all = entries(&registry);
        let found = |query: &str| -> Vec<&str> {
            all.iter()
                .filter(|entry| matches(entry, query))
                .map(|entry| entry.spec.id.as_str())
                .collect()
        };
        assert!(found("ec. 4.47").contains(&"design.hydraulic_efficiency"));
        assert!(found("gulich").len() > 10, "sin acentos ni mayúsculas");
        assert!(found("DESIGN.D2").contains(&"design.d2"));
        assert!(found("eficiencia hidraulica").contains(&"design.hydraulic_efficiency"));
        assert!(
            !found("η").is_empty(),
            "símbolos de la expresión y de las entradas"
        );
        assert!(found("zzz-no-existe").is_empty());
    }

    #[test]
    fn empty_query_matches_all() {
        let registry = registry();
        assert!(entries(&registry).iter().all(|entry| matches(entry, "")));
        assert!(entries(&registry).iter().all(|entry| matches(entry, "  ")));
    }

    #[test]
    fn sheet_has_value_only_for_summary_rows() {
        let registry = registry();
        let outcome = outcome();
        let d2 = sheet(
            registry.get("design.head_coefficient").unwrap(),
            Some(&outcome),
        );
        let value = d2.value.expect("ψ cuelga de una fila del resumen");
        assert_eq!(value.0, "ψ");
        assert!(!value.1.is_empty());
        let loss = sheet(
            registry.get("design.impeller_shock_loss").unwrap(),
            Some(&outcome),
        );
        assert_eq!(loss.value, None);
        let none = sheet(registry.get("design.head_coefficient").unwrap(), None);
        assert_eq!(none.value, None);
    }

    #[test]
    fn sheet_depends_on_uses_symbols_and_units() {
        let registry = registry();
        let d2 = sheet(registry.get("design.d2").unwrap(), None);
        assert_eq!(
            d2.depends_on,
            [
                ("H".to_string(), "m".to_string()),
                ("n".to_string(), "1/s".to_string()),
                ("ψ".to_string(), "1".to_string()),
            ]
        );
        let expression = d2.expression.unwrap();
        assert!(expression.contains('ψ'), "{expression}");
        assert!(expression.contains("sqrt("), "{expression}");
    }

    #[test]
    fn validity_reads_range_and_validation() {
        let registry = registry();
        let d2 = sheet(registry.get("design.d2").unwrap(), None);
        assert_eq!(d2.validity, "0 .. 2 m · Referencia");
        let efficiency = sheet(registry.get("design.hydraulic_efficiency").unwrap(), None);
        assert_eq!(efficiency.validity, "0.5 .. 1 · Referencia");
    }

    #[test]
    fn full_source_expands_known_books_and_keeps_unknown() {
        let text = full_source("Srinivasan 2017, ec. (4.47), p. 115; Gülich 2020, p. 3");
        assert!(text.starts_with("Srinivasan 2017 (Srinivasan, Rotodynamic Pumps"));
        assert!(text.contains("Gülich 2020 (Gülich, Centrifugal Pumps"));
        assert!(text.contains("ec. (4.47), p. 115"), "la página se conserva");
        assert_eq!(
            full_source("Autor Desconocido 1999, p. 3"),
            "Autor Desconocido 1999, p. 3"
        );
    }

    /// Las citas «Apellido AAAA» de un texto.
    fn citations(text: &str) -> Vec<String> {
        let words: Vec<&str> = text
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .collect();
        words
            .windows(2)
            .filter(|pair| {
                pair[0].chars().next().is_some_and(char::is_uppercase)
                    && pair[1].len() == 4
                    && pair[1].chars().all(|c| c.is_ascii_digit())
            })
            .map(|pair| format!("{} {}", pair[0], pair[1]))
            .collect()
    }

    #[test]
    fn the_bibliography_covers_every_book_the_registry_cites() {
        let registry = registry();
        for spec in registry.iter() {
            for cited in citations(&spec.source) {
                assert!(
                    BIBLIOGRAPHY.iter().any(|book| book.short == cited),
                    "{}: «{cited}» no está en BIBLIOGRAPHY",
                    spec.id
                );
            }
        }
    }

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, crate::settings::Typeface::Plex);
        theme::install(&ctx, crate::settings::TextSize::Normal);
        ctx
    }

    fn frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        outcome: Option<&Outcome>,
        state: &mut State,
    ) -> bool {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let registry = registry();
        let mut close = false;
        let _ = ctx.run_ui(raw, |ui| {
            close = formulas_modal(ui.ctx(), &registry, outcome, state);
        });
        close
    }

    fn escape() -> egui::Event {
        egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn the_modal_opens_without_a_result_and_with_one() {
        let ctx = context();
        let outcome = outcome();
        for result in [None, Some(&outcome)] {
            for selection in [
                None,
                Some(Selection::Bibliography),
                Some(Selection::Formula("design.d2".to_string())),
                Some(Selection::Formula("no.existe".to_string())),
            ] {
                let mut state = State {
                    selection,
                    query: String::new(),
                };
                for _ in 0..3 {
                    assert!(!frame(&ctx, vec![], result, &mut state));
                }
            }
        }
    }

    #[test]
    fn a_search_with_no_matches_still_opens() {
        let ctx = context();
        let mut state = State::from_env(None, Some("zzz-no-existe"));
        for _ in 0..3 {
            assert!(!frame(&ctx, vec![], None, &mut state));
        }
    }

    #[test]
    fn escape_closes_the_modal() {
        let ctx = context();
        let mut state = State::default();
        frame(&ctx, vec![], None, &mut state);
        assert!(frame(&ctx, vec![escape()], None, &mut state));
    }

    #[test]
    fn open_on_selects_the_value_formula_or_none() {
        let mut state = State {
            selection: None,
            query: "algo".to_string(),
        };
        state.open_on(Some("design.d2"));
        assert_eq!(
            state.selection,
            Some(Selection::Formula("design.d2".to_string()))
        );
        assert!(state.query.is_empty(), "abrir limpia la búsqueda");
        state.open_on(None);
        assert_eq!(state.selection, None);
    }

    #[test]
    fn the_value_formula_comes_from_the_summary_row() {
        let outcome = outcome();
        assert_eq!(
            formula_of_value(Some(&outcome), "psi"),
            Some("design.head_coefficient")
        );
        assert_eq!(formula_of_value(Some(&outcome), "nada"), None);
        assert_eq!(formula_of_value(None, "psi"), None);
    }

    #[test]
    fn a_filter_that_hides_the_selection_keeps_the_sheet() {
        let registry = registry();
        let all = entries(&registry);
        let state = State {
            selection: Some(Selection::Formula("design.d2".to_string())),
            query: "volute".to_string(),
        };
        assert!(!matches(
            all.iter()
                .find(|entry| entry.spec.id == "design.d2")
                .unwrap(),
            &state.query
        ));
        assert_eq!(shown(&state, &all).unwrap().id, "design.d2");
    }

    #[test]
    fn nothing_selected_picks_the_first_match_or_the_first_entry() {
        let registry = registry();
        let all = entries(&registry);
        let none = State::default();
        assert_eq!(shown(&none, &all).unwrap().id, all[0].spec.id);
        let searching = State::from_env(None, Some("volute"));
        let first = all
            .iter()
            .find(|entry| matches(entry, "volute"))
            .unwrap()
            .spec
            .id
            .clone();
        assert_eq!(shown(&searching, &all).unwrap().id, first);
        let nothing = State::from_env(None, Some("zzz-no-existe"));
        assert_eq!(shown(&nothing, &all).unwrap().id, all[0].spec.id);
        assert!(shown(&State::from_env(Some("bibliografia"), None), &all).is_none());
    }
}
