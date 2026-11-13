//! Los avisos del diseño para el modal «Avisos»: pestañas por gravedad y filas
//! ordenadas por paso. Todo aquí es lógica pura, sin pintar.

use eframe::egui;
use egui::RichText;
use hm_core::{Diagnostic, Severity};

use crate::diagnostics::Note;
use crate::steps::{Step, step_of_code};
use crate::theme;
use crate::workspace::{Status, Workspace};

const WIDTH: f32 = 760.0;

/// Las pestañas del modal, de menos a más grave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Warnings,
    Info,
    Errors,
}

impl Tab {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Tab::Warnings => "Avisos",
            Tab::Info => "Informativos",
            Tab::Errors => "Errores",
        }
    }

    /// La pestaña de una gravedad: los bloqueantes cuentan como errores.
    pub(crate) fn of(severity: Severity) -> Tab {
        match severity {
            Severity::Error | Severity::Blocking => Tab::Errors,
            Severity::Warning => Tab::Warnings,
            Severity::Info => Tab::Info,
        }
    }
}

/// Una fila del modal: a qué paso pertenece, qué pasa y qué hacer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row<'a> {
    pub(crate) step: Step,
    pub(crate) code: &'a str,
    pub(crate) message: &'a str,
    pub(crate) hint: Option<&'a str>,
}

/// Las filas de una pestaña, por paso (1→8) y luego por código.
pub(crate) fn rows(diagnostics: &[Diagnostic], tab: Tab) -> Vec<Row<'_>> {
    let mut out: Vec<Row<'_>> = diagnostics
        .iter()
        .filter(|diagnostic| Tab::of(diagnostic.severity) == tab)
        .map(|diagnostic| Row {
            step: step_of_code(&diagnostic.code),
            code: &diagnostic.code,
            message: &diagnostic.message,
            hint: diagnostic.hint.as_deref(),
        })
        .collect();
    out.sort_by(|a, b| (a.step.number(), a.code).cmp(&(b.step.number(), b.code)));
    out
}

/// Cuántas filas tiene cada pestaña, en el orden Avisos, Informativos, Errores.
pub(crate) fn tab_counts(diagnostics: &[Diagnostic]) -> [usize; 3] {
    [Tab::Warnings, Tab::Info, Tab::Errors].map(|tab| rows(diagnostics, tab).len())
}

/// La pestaña que se abre sola: la más grave que tenga filas.
pub(crate) fn default_tab(diagnostics: &[Diagnostic]) -> Tab {
    let [warnings, info, errors] = tab_counts(diagnostics);
    if errors > 0 {
        Tab::Errors
    } else if warnings > 0 {
        Tab::Warnings
    } else if info > 0 {
        Tab::Info
    } else {
        Tab::Warnings
    }
}

/// Lo que el modal necesita saber del diseño, sin depender de `App`.
pub(crate) struct Content<'a> {
    /// `false` sin resultado (entradas inválidas o aún sin calcular).
    pub(crate) has_design: bool,
    pub(crate) diagnostics: &'a [Diagnostic],
    pub(crate) notes: Vec<Note>,
    /// El estado de cada paso, en el orden de `Step::ALL`.
    pub(crate) status: [Status; 8],
}

/// La pestaña elegida; `None` hasta que el modal elige la más grave. Solo
/// vive mientras el modal está abierto.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct State {
    pub(crate) tab: Option<Tab>,
}

impl State {
    /// Solo para las capturas: `HMF_AVISOS=info|errors` abre esa pestaña.
    pub(crate) fn from_env(text: Option<&str>) -> Self {
        let tab = match text {
            Some("info") => Some(Tab::Info),
            Some("errors") => Some(Tab::Errors),
            Some("warnings") => Some(Tab::Warnings),
            _ => None,
        };
        Self { tab }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Open,
    Close,
    /// «Ir al paso»: cambia de paso y cierra.
    Goto(Step),
}

/// Lo que dice una pestaña sin filas, para que no quede un hueco.
pub(crate) fn empty_text(tab: Tab) -> &'static str {
    match tab {
        Tab::Warnings => "Sin avisos",
        Tab::Info => "Sin informativos",
        Tab::Errors => "Sin errores",
    }
}

/// Aplica lo que devolvió el modal: «Ir al paso» cambia el paso y lo cierra.
pub(crate) fn apply(outcome: Outcome, workspace: &mut Workspace, open: &mut bool) {
    match outcome {
        Outcome::Open => {}
        Outcome::Close => *open = false,
        Outcome::Goto(step) => {
            workspace.select_step(step);
            *open = false;
        }
    }
}

fn row_ui(ui: &mut egui::Ui, row: &Row<'_>, status: Status, goto: &mut Option<Step>) {
    let palette = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        // El estado se dice con icono y texto, no solo con color.
        let color = crate::step_rail::status_color(palette, status);
        ui.label(RichText::new(crate::step_rail::status_icon(status)).color(color));
        ui.label(RichText::new(format!("{} · {}", row.step.number(), row.step.title())).strong());
        ui.label(RichText::new(row.code).small().color(palette.text_weak));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Ir al paso").clicked() {
                *goto = Some(row.step);
            }
        });
    });
    ui.label(row.message);
    if let Some(hint) = row.hint {
        ui.label(RichText::new(format!("→ {hint}")).color(palette.text_weak));
    }
    ui.separator();
}

fn notes_ui(ui: &mut egui::Ui, notes: &[Note]) {
    let palette = theme::palette(ui.ctx());
    for note in notes {
        let color = if note.error {
            palette.error
        } else {
            palette.warn
        };
        ui.label(RichText::new(&note.text).color(color));
    }
    if !notes.is_empty() {
        ui.separator();
    }
}

/// El modal «Avisos»: pestañas por gravedad y, por fila, el paso, qué pasa,
/// qué hacer y un botón que lleva al paso.
pub(crate) fn warnings_modal(
    ctx: &egui::Context,
    content: &Content<'_>,
    state: &mut State,
) -> Outcome {
    let mut tab = state
        .tab
        .unwrap_or_else(|| default_tab(content.diagnostics));
    let mut goto = None;
    let close = crate::dialogs::modal(ctx, "warnings_modal", "Avisos", WIDTH, |ui| {
        if !content.has_design {
            notes_ui(ui, &content.notes);
            ui.label("Sin diseño todavía: corrige las entradas.");
            return;
        }
        let counts = tab_counts(content.diagnostics);
        ui.horizontal(|ui| {
            for (kind, count) in [Tab::Warnings, Tab::Info, Tab::Errors]
                .into_iter()
                .zip(counts)
            {
                ui.selectable_value(&mut tab, kind, format!("{} {count}", kind.label()));
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            if tab == Tab::Warnings {
                notes_ui(ui, &content.notes);
            }
            let found = rows(content.diagnostics, tab);
            if found.is_empty() {
                ui.label(RichText::new(empty_text(tab)).weak());
            }
            for row in &found {
                let index = Step::ALL
                    .iter()
                    .position(|step| *step == row.step)
                    .unwrap_or(0);
                row_ui(ui, row, content.status[index], &mut goto);
            }
        });
    });
    state.tab = Some(tab);
    match (goto, close) {
        (Some(step), _) => Outcome::Goto(step),
        (None, true) => Outcome::Close,
        (None, false) => Outcome::Open,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sin `Diagnostic::new`: este comprueba el registro de códigos y aquí
    /// hace falta también un código que no existe.
    fn diagnostic(severity: Severity, code: &str, hint: Option<&str>) -> Diagnostic {
        Diagnostic {
            severity,
            code: code.to_string(),
            message: format!("mensaje de {code}"),
            hint: hint.map(str::to_string),
        }
    }

    #[test]
    fn tab_of_severity_groups_blocking_with_error() {
        assert_eq!(Tab::of(Severity::Blocking), Tab::Errors);
        assert_eq!(Tab::of(Severity::Error), Tab::Errors);
        assert_eq!(Tab::of(Severity::Warning), Tab::Warnings);
        assert_eq!(Tab::of(Severity::Info), Tab::Info);
        assert_eq!(Tab::Errors.label(), "Errores");
    }

    #[test]
    fn rows_are_ordered_by_step_then_code() {
        let all = [
            diagnostic(Severity::Warning, "HM-DES-036", None),
            diagnostic(Severity::Warning, "HM-DES-027", None),
            diagnostic(Severity::Warning, "HM-PROJ-014", None),
            diagnostic(Severity::Warning, "HM-DES-050", None),
        ];
        let codes: Vec<&str> = rows(&all, Tab::Warnings)
            .iter()
            .map(|row| row.code)
            .collect();
        // Punto (1), Meridiano (3), y los dos del álabe (4) por código.
        assert_eq!(
            codes,
            ["HM-PROJ-014", "HM-DES-027", "HM-DES-036", "HM-DES-050"]
        );
    }

    #[test]
    fn rows_keep_the_hint_and_drop_none() {
        let all = [
            diagnostic(Severity::Info, "HM-DES-017", Some("reduce ψ")),
            diagnostic(Severity::Info, "HM-DES-035", None),
            diagnostic(Severity::Error, "HM-DES-001", None),
        ];
        let info = rows(&all, Tab::Info);
        assert_eq!(info.len(), 2);
        assert_eq!(info[0].hint, Some("reduce ψ"));
        assert_eq!(info[1].hint, None);
        assert_eq!(info[0].message, "mensaje de HM-DES-017");
    }

    #[test]
    fn an_unknown_code_lands_in_main_without_panic() {
        let all = [diagnostic(Severity::Warning, "HM-XXX-999", None)];
        let found = rows(&all, Tab::Warnings);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].step, Step::Main);
    }

    #[test]
    fn default_tab_prefers_errors_then_warnings_then_info() {
        let info = diagnostic(Severity::Info, "HM-DES-017", None);
        let warning = diagnostic(Severity::Warning, "HM-DES-035", None);
        let blocking = diagnostic(Severity::Blocking, "HM-DES-001", None);
        assert_eq!(default_tab(&[]), Tab::Warnings);
        assert_eq!(default_tab(std::slice::from_ref(&info)), Tab::Info);
        assert_eq!(default_tab(&[info.clone(), warning.clone()]), Tab::Warnings);
        assert_eq!(default_tab(&[info, warning, blocking]), Tab::Errors);
    }

    #[test]
    fn tab_counts_match_rows() {
        let all = [
            diagnostic(Severity::Warning, "HM-DES-035", None),
            diagnostic(Severity::Info, "HM-DES-017", None),
            diagnostic(Severity::Info, "HM-DES-006", None),
            diagnostic(Severity::Error, "HM-DES-001", None),
            diagnostic(Severity::Blocking, "HM-DES-002", None),
        ];
        assert_eq!(tab_counts(&all), [1, 2, 2]);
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
        content: &Content<'_>,
        state: &mut State,
    ) -> Outcome {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let mut outcome = Outcome::Open;
        let _ = ctx.run_ui(raw, |ui| {
            outcome = warnings_modal(ui.ctx(), content, state);
        });
        outcome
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

    fn content(has_design: bool, diagnostics: &[Diagnostic]) -> Content<'_> {
        Content {
            has_design,
            diagnostics,
            notes: vec![],
            status: [Status::Done; 8],
        }
    }

    #[test]
    fn the_modal_opens_in_each_tab_without_a_result() {
        let ctx = context();
        for tab in [Tab::Warnings, Tab::Info, Tab::Errors] {
            let mut state = State { tab: Some(tab) };
            for _ in 0..3 {
                assert_eq!(
                    frame(&ctx, vec![], &content(false, &[]), &mut state),
                    Outcome::Open
                );
            }
        }
    }

    #[test]
    fn the_modal_paints_every_row_without_panic() {
        let ctx = context();
        let all = [
            diagnostic(Severity::Warning, "HM-DES-035", Some("sube β1B")),
            diagnostic(Severity::Info, "HM-DES-017", None),
            diagnostic(Severity::Error, "HM-XXX-999", None),
        ];
        let mut state = State::default();
        for _ in 0..3 {
            assert_eq!(
                frame(&ctx, vec![], &content(true, &all), &mut state),
                Outcome::Open
            );
        }
        // Abre sola en la pestaña más grave.
        assert_eq!(state.tab, Some(Tab::Errors));
    }

    #[test]
    fn escape_closes_the_modal() {
        let ctx = context();
        let mut state = State::default();
        frame(&ctx, vec![], &content(true, &[]), &mut state);
        assert_eq!(
            frame(&ctx, vec![escape()], &content(true, &[]), &mut state),
            Outcome::Close
        );
    }

    #[test]
    fn an_empty_tab_says_so() {
        assert_eq!(empty_text(Tab::Errors), "Sin errores");
        assert_eq!(empty_text(Tab::Warnings), "Sin avisos");
        assert_eq!(empty_text(Tab::Info), "Sin informativos");
    }

    #[test]
    fn goto_closes_and_selects_the_step() {
        use crate::steps::Pane;
        let mut workspace = Workspace::new((Step::Main, Pane::Values));
        let mut open = true;
        apply(Outcome::Open, &mut workspace, &mut open);
        assert!(open);
        apply(Outcome::Goto(Step::BladeAngles), &mut workspace, &mut open);
        assert_eq!(workspace.step(), Step::BladeAngles);
        assert!(!open);
    }

    #[test]
    fn the_env_picks_the_tab() {
        assert_eq!(State::from_env(Some("info")).tab, Some(Tab::Info));
        assert_eq!(State::from_env(Some("errors")).tab, Some(Tab::Errors));
        assert_eq!(State::from_env(None).tab, None);
    }
}
