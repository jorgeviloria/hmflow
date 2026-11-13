//! Los modales del paso 8 (E9): «Secciones del reporte» y «Exportar», y lo que
//! hace falta para guardar la hoja (HTML) y el informe (JSON).
// Las tareas 7 y 8 de E9 lo van usando; hasta entonces hay piezas sin usar.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use eframe::egui;

use crate::dialogs;
use crate::report_doc::{Doc, Section, Selection};
use crate::report_html;
use crate::session::Session;

/// Qué modal del reporte está abierto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Modal {
    Sections,
    Export,
}

impl Modal {
    /// Solo para las capturas: `HMF_MODAL=sections|export`.
    pub(crate) fn from_env(text: Option<&str>) -> Option<Modal> {
        match text {
            Some("sections") => Some(Modal::Sections),
            Some("export") => Some(Modal::Export),
            _ => None,
        }
    }
}

/// Qué se guarda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Html,
    Json,
    Both,
}

/// «Exportar informe» (la barra, el menú Archivo o su atajo) abre el modal.
pub(crate) fn request_export(order: bool, modal: &mut Option<Modal>) {
    if order {
        *modal = Some(Modal::Export);
    }
}

/// Si el diseño que hay en memoria sirve para el reporte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Design {
    /// No hay resultado todavía.
    Missing,
    /// Hay un resultado viejo: las entradas actuales tienen errores o cambiaron
    /// y el cálculo no se rehízo.
    Outdated,
    Current,
}

impl Design {
    pub(crate) fn of(has_outcome: bool, outdated: bool) -> Self {
        match (has_outcome, outdated) {
            (false, _) => Design::Missing,
            (true, true) => Design::Outdated,
            (true, false) => Design::Current,
        }
    }

    /// Por qué no hay reporte, si no lo hay.
    pub(crate) fn reason(self) -> Option<&'static str> {
        match self {
            Design::Missing => Some(NO_DESIGN),
            Design::Outdated => Some(OUTDATED),
            Design::Current => None,
        }
    }
}

/// Qué formatos se pueden guardar ahora y, si no, por qué.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Availability {
    html: Result<(), &'static str>,
    json: Result<(), &'static str>,
}

const NO_DESIGN: &str = "Sin diseño todavía: corrige las entradas";
const OUTDATED: &str = "Las entradas tienen errores o cambiaron: corrígelas en el paso 1";
const NO_SECTIONS: &str = "Marca al menos una sección";

impl Availability {
    /// El HTML pide diseño y alguna sección; el JSON, solo diseño.
    pub(crate) fn of(design: Design, selection: &Selection) -> Self {
        if let Some(reason) = design.reason() {
            return Self {
                html: Err(reason),
                json: Err(reason),
            };
        }
        Self {
            html: if selection.is_empty() {
                Err(NO_SECTIONS)
            } else {
                Ok(())
            },
            json: Ok(()),
        }
    }

    /// `Ok` si `format` se puede guardar; si no, el motivo.
    pub(crate) fn allows(&self, format: Format) -> Result<(), &'static str> {
        match format {
            Format::Html => self.html,
            Format::Json => self.json,
            Format::Both => self.html.and(self.json),
        }
    }
}

/// «4 de 5 secciones».
pub(crate) fn counts_text(selection: &Selection) -> String {
    format!("{} de {} secciones", selection.count(), Section::ALL.len())
}

/// Las rutas con que se llama a `Session::export_to`, una por archivo. La
/// primera es lo que eligió el usuario; el hermano (el JSON de «Ambos») parte
/// del mismo nombre sin extensión, así que, si ya existe, no se pisa.
pub(crate) fn export_paths(chosen: &Path, format: Format) -> Vec<(PathBuf, &'static str)> {
    match format {
        Format::Html => vec![(chosen.to_path_buf(), "html")],
        Format::Json => vec![(chosen.to_path_buf(), "json")],
        Format::Both => {
            let known = chosen
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("json")
                });
            let stem = if known {
                chosen.with_extension("")
            } else {
                chosen.to_path_buf()
            };
            vec![(chosen.to_path_buf(), "html"), (stem, "json")]
        }
    }
}

/// Junta los resultados de cada archivo en un solo aviso, o `None` si todo
/// salió bien. Dice cuál falló y cuál sí se guardó.
pub(crate) fn combine(results: &[(&'static str, Result<(), String>)]) -> Option<String> {
    let failed: Vec<String> = results
        .iter()
        .filter_map(|(name, result)| {
            result
                .as_ref()
                .err()
                .map(|error| format!("No se pudo guardar {name}: {error}."))
        })
        .collect();
    if failed.is_empty() {
        return None;
    }
    let mut message = failed.join(" ");
    let saved: Vec<&str> = results
        .iter()
        .filter(|(_, result)| result.is_ok())
        .map(|(name, _)| *name)
        .collect();
    if !saved.is_empty() {
        message.push_str(&format!(" {} sí se guardó.", saved.join(" y ")));
    }
    Some(message)
}

/// Guarda el formato pedido en `chosen`. Con un fallo, el aviso queda en
/// `session.notice` y no oculta el archivo que sí se guardó.
pub(crate) fn export_files(
    session: &mut Session,
    format: Format,
    html: Option<&str>,
    chosen: &Path,
) -> Result<(), String> {
    let mut results: Vec<(&'static str, Result<(), String>)> = Vec::new();
    for (path, extension) in export_paths(chosen, format) {
        let result = if extension == "html" {
            match html {
                Some(text) => session.export_to(&path, text, "html"),
                None => Err("no hay hoja que guardar".to_string()),
            }
        } else {
            session
                .export_json()
                .and_then(|json| session.export_to(&path, &json, "json"))
        };
        results.push((if extension == "html" { "HTML" } else { "JSON" }, result));
    }
    match combine(&results) {
        None => Ok(()),
        Some(message) => {
            session.notice = Some(message.clone());
            Err(message)
        }
    }
}

/// El modal «Secciones del reporte». Devuelve «cerrar».
pub(crate) fn sections_modal(ctx: &egui::Context, selection: &mut Selection) -> bool {
    dialogs::modal(
        ctx,
        "report_sections",
        "Secciones del reporte",
        460.0,
        |ui| {
            for section in Section::ALL {
                let mut on = selection.contains(section);
                if ui.checkbox(&mut on, section.label()).changed() {
                    selection.set(section, on);
                }
            }
            ui.add_space(6.0);
            ui.label(egui::RichText::new(counts_text(selection)).weak());
        },
    )
}

/// El modal «Exportar». Devuelve «cerrar» y el formato pedido, si lo hay.
pub(crate) fn export_modal(
    ctx: &egui::Context,
    availability: Availability,
    project: &str,
) -> (bool, Option<Format>) {
    let mut asked = None;
    let close = dialogs::modal(ctx, "report_export", "Exportar", 420.0, |ui| {
        ui.label(format!("Ficha técnica de «{project}»"));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (label, format) in [
                ("HTML", Format::Html),
                ("JSON", Format::Json),
                ("HTML y JSON", Format::Both),
            ] {
                let allowed = availability.allows(format);
                let button = ui.add_enabled(allowed.is_ok(), egui::Button::new(label));
                if button.clicked() {
                    asked = Some(format);
                }
                if let Err(reason) = allowed {
                    button.on_disabled_hover_text(reason);
                }
            }
        });
        if let Err(reason) = availability.allows(Format::Both) {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(reason).weak());
        }
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("El HTML se imprime a PDF desde el navegador (Imprimir → PDF).")
                .weak(),
        );
    });
    (close, asked)
}

/// Pregunta dónde guardar y guarda. Sin hoja, el HTML no sale.
pub(crate) fn choose_and_export(session: &mut Session, doc: Option<&Doc>, format: Format) {
    let html = doc.map(report_html::render);
    let extension = if format == Format::Json {
        "json"
    } else {
        "html"
    };
    let (filter_name, project) = if format == Format::Json {
        ("Informe JSON", session.project_name())
    } else {
        ("Ficha técnica HTML", session.project_name())
    };
    let Some(chosen) = rfd::FileDialog::new()
        .set_title("Exportar")
        .add_filter(filter_name, &[extension])
        .set_file_name(report_html::suggested_name(&project, extension))
        .save_file()
    else {
        return;
    };
    // Si falla, el aviso ya está en `session.notice`.
    let _ = export_files(session, format, html.as_deref(), &chosen);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{TextSize, Typeface};
    use crate::theme;

    fn none_selected() -> Selection {
        let mut selection = Selection::default();
        for section in Section::ALL {
            selection.set(section, false);
        }
        selection
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hmflow-e9-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, Typeface::Plex);
        theme::install(&ctx, TextSize::Normal);
        ctx
    }

    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, mut body: impl FnMut(&egui::Context)) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let _ = ctx.run_ui(raw, |ui| body(ui.ctx()));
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
    fn export_is_disabled_without_a_design_and_says_why() {
        let availability = Availability::of(Design::Missing, &Selection::default());
        for format in [Format::Html, Format::Json, Format::Both] {
            assert_eq!(availability.allows(format), Err(NO_DESIGN), "{format:?}");
        }
    }

    #[test]
    fn export_is_disabled_with_no_sections_and_says_why() {
        let availability = Availability::of(Design::Current, &none_selected());
        assert_eq!(availability.allows(Format::Html), Err(NO_SECTIONS));
        assert_eq!(availability.allows(Format::Both), Err(NO_SECTIONS));
        // El JSON es el informe entero: no depende de las secciones.
        assert_eq!(availability.allows(Format::Json), Ok(()));
    }

    #[test]
    fn export_is_disabled_with_an_outdated_design_and_says_why() {
        assert_eq!(Design::of(true, true), Design::Outdated);
        assert_eq!(Design::of(false, true), Design::Missing);
        assert_eq!(Design::of(true, false), Design::Current);
        let availability = Availability::of(Design::Outdated, &Selection::default());
        for format in [Format::Html, Format::Json, Format::Both] {
            let reason = availability.allows(format).unwrap_err();
            assert!(
                reason.contains("errores o cambiaron"),
                "{format:?}: {reason}"
            );
        }
    }

    #[test]
    fn export_is_available_with_a_design_and_sections() {
        let availability = Availability::of(Design::Current, &Selection::default());
        for format in [Format::Html, Format::Json, Format::Both] {
            assert_eq!(availability.allows(format), Ok(()), "{format:?}");
        }
    }

    #[test]
    fn the_sections_count_reads_naturally() {
        assert_eq!(counts_text(&Selection::default()), "5 de 5 secciones");
        let mut selection = Selection::default();
        selection.set(Section::Appendix, false);
        assert_eq!(counts_text(&selection), "4 de 5 secciones");
        assert_eq!(counts_text(&none_selected()), "0 de 5 secciones");
    }

    #[test]
    fn an_export_order_opens_the_export_modal_instead_of_saving() {
        let mut modal = None;
        request_export(false, &mut modal);
        assert_eq!(modal, None);
        request_export(true, &mut modal);
        assert_eq!(modal, Some(Modal::Export));
        modal = Some(Modal::Sections);
        request_export(true, &mut modal);
        assert_eq!(modal, Some(Modal::Export));
    }

    #[test]
    fn the_env_picks_the_modal() {
        assert_eq!(Modal::from_env(Some("sections")), Some(Modal::Sections));
        assert_eq!(Modal::from_env(Some("export")), Some(Modal::Export));
        assert_eq!(Modal::from_env(Some("warnings")), None);
        assert_eq!(Modal::from_env(None), None);
    }

    #[test]
    fn export_paths_share_the_stem_and_add_each_extension() {
        let both = export_paths(Path::new("/tmp/informe.html"), Format::Both);
        assert_eq!(
            both,
            vec![
                (PathBuf::from("/tmp/informe.html"), "html"),
                (PathBuf::from("/tmp/informe"), "json"),
            ]
        );
        let bare = export_paths(Path::new("/tmp/informe"), Format::Both);
        assert_eq!(bare[0], (PathBuf::from("/tmp/informe"), "html"));
        assert_eq!(bare[1], (PathBuf::from("/tmp/informe"), "json"));
        assert_eq!(
            export_paths(Path::new("/tmp/informe.json"), Format::Json),
            vec![(PathBuf::from("/tmp/informe.json"), "json")]
        );
        assert_eq!(
            export_paths(Path::new("/tmp/informe.html"), Format::Html),
            vec![(PathBuf::from("/tmp/informe.html"), "html")]
        );
    }

    #[test]
    fn export_paths_keep_spaces_and_accents() {
        let both = export_paths(Path::new("/tmp/Ficha Técnica ñ 1.html"), Format::Both);
        assert_eq!(both[1].0, PathBuf::from("/tmp/Ficha Técnica ñ 1"));
    }

    #[test]
    fn both_formats_are_written_with_the_same_name() {
        let dir = temp_dir("both");
        let mut session = Session::default();
        let chosen = dir.join("informe.html");
        export_files(
            &mut session,
            Format::Both,
            Some("<html>hoja</html>"),
            &chosen,
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("informe.html")).unwrap(),
            "<html>hoja</html>"
        );
        let json = std::fs::read_to_string(dir.join("informe.json")).unwrap();
        assert!(json.contains("hmflow.design-report"), "{json}");
        assert_eq!(session.notice, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_collision_is_reported_and_nothing_is_overwritten() {
        let dir = temp_dir("collision");
        std::fs::write(dir.join("informe.json"), "mío").unwrap();
        let mut session = Session::default();
        let result = export_files(
            &mut session,
            Format::Both,
            Some("<html>hoja</html>"),
            &dir.join("informe.html"),
        );
        let message = result.unwrap_err();
        assert!(message.contains("ya existe informe.json"), "{message}");
        // El JSON ajeno sigue intacto y el HTML sí se guardó, y el aviso lo dice.
        assert_eq!(
            std::fs::read_to_string(dir.join("informe.json")).unwrap(),
            "mío"
        );
        assert!(dir.join("informe.html").exists());
        assert!(message.contains("HTML sí se guardó"), "{message}");
        assert_eq!(session.notice.as_deref(), Some(message.as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn if_one_file_fails_the_other_is_still_reported() {
        assert_eq!(combine(&[("HTML", Ok(())), ("JSON", Ok(()))]), None);
        assert_eq!(
            combine(&[("HTML", Ok(())), ("JSON", Err("boom".into()))]).as_deref(),
            Some("No se pudo guardar JSON: boom. HTML sí se guardó.")
        );
        assert_eq!(
            combine(&[("HTML", Err("a".into())), ("JSON", Err("b".into()))]).as_deref(),
            Some("No se pudo guardar HTML: a. No se pudo guardar JSON: b.")
        );
    }

    #[test]
    fn html_without_a_sheet_does_not_write() {
        let dir = temp_dir("nosheet");
        let mut session = Session::default();
        let result = export_files(&mut session, Format::Html, None, &dir.join("x.html"));
        assert!(result.is_err());
        assert!(!dir.join("x.html").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn escape_closes_both_modals() {
        let ctx = context();
        let mut selection = Selection::default();
        let mut sections_closed = false;
        frame(&ctx, vec![], |ctx| {
            sections_closed |= sections_modal(ctx, &mut selection);
        });
        assert!(!sections_closed, "sin Esc no se cierra");
        frame(&ctx, vec![escape()], |ctx| {
            sections_closed |= sections_modal(ctx, &mut selection);
        });
        assert!(sections_closed);

        let ctx = context();
        let availability = Availability::of(Design::Current, &Selection::default());
        let mut export_closed = false;
        frame(&ctx, vec![], |ctx| {
            export_closed |= export_modal(ctx, availability, "p").0;
        });
        assert!(!export_closed);
        frame(&ctx, vec![escape()], |ctx| {
            export_closed |= export_modal(ctx, availability, "p").0;
        });
        assert!(export_closed);
    }

    #[test]
    fn the_export_modal_opens_without_a_design() {
        let ctx = context();
        let availability = Availability::of(Design::Missing, &Selection::default());
        let mut asked = None;
        frame(&ctx, vec![], |ctx| {
            asked = export_modal(ctx, availability, "sin título").1;
        });
        assert_eq!(asked, None);
    }

    /// El rectángulo de las áreas de primer plano (el modal) tras dos
    /// fotogramas: el primero solo mide.
    fn modal_rect(
        ctx: &egui::Context,
        screen: egui::Rect,
        mut body: impl FnMut(&egui::Context),
    ) -> egui::Rect {
        for _ in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let _ = ctx.run_ui(raw, |ui| body(ui.ctx()));
        }
        let layers = ctx.memory(|memory| memory.areas().visible_layer_ids());
        layers
            .into_iter()
            .filter(|layer| layer.order == egui::Order::Foreground)
            .filter_map(|layer| egui::AreaState::load(ctx, layer.id))
            .map(|state| state.rect())
            .fold(egui::Rect::NOTHING, |all, rect| all.union(rect))
    }

    #[test]
    fn the_modals_fit_a_900x600_window_with_large_text() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0));
        for which in 0..2 {
            let ctx = egui::Context::default();
            crate::fonts::install(&ctx, Typeface::Plex);
            theme::install(&ctx, TextSize::Large);
            let mut selection = Selection::default();
            let availability = Availability::of(Design::Missing, &Selection::default());
            let used = modal_rect(&ctx, screen, |ctx| {
                if which == 0 {
                    sections_modal(ctx, &mut selection);
                } else {
                    export_modal(ctx, availability, "un proyecto con un nombre muy largo");
                }
            });
            assert!(used.width() > 200.0, "modal {which} sin pintar: {used:?}");
            assert!(
                screen.expand(0.5).contains_rect(used),
                "modal {which}: {used:?}"
            );
        }
    }
}
