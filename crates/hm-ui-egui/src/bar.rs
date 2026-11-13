//! Barra superior: menú Archivo, atajos, abrir, guardar, exportar y estado.

use eframe::egui;
use egui::RichText;
use hm_core::Severity;

use crate::App;
use crate::icons::{self, icon_button};
use crate::model::build_project;
use crate::session::{Command, Gate};
use crate::settings::{Settings, ToolbarStyle};
use crate::theme::{BarState, bar_chip};

const OPEN_SHORTCUT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);
const NEW_SHORTCUT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::N);
const SAVE_SHORTCUT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::S);
const EXPORT_SHORTCUT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::E);

// ---------------------------------------------------------------- barra

pub(super) fn top_bar(ui: &mut egui::Ui, app: &mut App) {
    let mut new_design = new_requested(ui.ctx());
    let mut open = open_requested(ui.ctx());
    let mut save_file = save_requested(ui.ctx());
    let mut save_as = false;
    let mut export_file = export_requested(ui.ctx());
    let mut export_geometry = false;
    let mut export_meridian = false;
    let mut settings_changed = false;
    let mut open_settings = false;
    let mut open_warnings = false;
    let mut open_formulas = false;
    let (warnings, errors) = crate::diagnostics::counts(app);
    let badge = crate::dialogs::warnings_badge(warnings, errors);
    let palette = crate::theme::palette(ui.ctx());
    let frame = egui::Frame::new()
        .fill(palette.bar)
        .inner_margin(egui::Margin::symmetric(8, 0));
    let label = app.session.bar_label();
    let dirty = app.session.dirty;
    let state = status(app);
    let fichas = crate::bar_results::fichas(app.outcome.as_ref(), app.stale());
    let mut goto_step = None;
    egui::Panel::top("top")
        .frame(frame)
        .exact_size(crate::theme::BAR_HEIGHT)
        .show(ui, |ui| {
            *ui.visuals_mut() = crate::theme::bar_visuals(ui.ctx().theme());
            let menu = file_menu(
                ui,
                &mut app.settings,
                &BarInfo {
                    badge: &badge,
                    label: label.as_deref(),
                    dirty,
                    status: state,
                    fichas: &fichas,
                },
            );
            goto_step = goto_step.or(menu.goto_step);
            new_design |= menu.new_design;
            open |= menu.open;
            save_file |= menu.save;
            save_as |= menu.save_as;
            export_file |= menu.export_report;
            export_geometry |= menu.export_geometry;
            export_meridian |= menu.export_meridian;
            settings_changed |= menu.settings_changed;
            open_settings |= menu.open_settings;
            open_warnings |= menu.open_warnings;
            open_formulas |= menu.open_formulas;
        });
    // El aviso de descarte flota bajo la barra, sin ocupar una segunda fila.
    if let Some(notice) = app.session.discard_notice() {
        egui::Area::new(egui::Id::unique("discard_notice"))
            .anchor(
                egui::Align2::RIGHT_TOP,
                egui::vec2(-10.0, crate::theme::BAR_HEIGHT + 6.0),
            )
            .show(ui.ctx(), |ui| {
                bar_chip(ui, notice, BarState::Error);
            });
    }
    if let Some(step) = goto_step {
        app.workspace.select_step(step);
    }
    if open_settings {
        app.settings_open = true;
    }
    app.warnings_open |= open_warnings;
    if open_formulas && !app.formulas_open {
        // El libro abre en la fórmula del valor elegido en Valores, si tiene.
        let id = crate::formulas::formula_of_value(app.outcome.as_ref(), app.selected);
        app.formulas_state.open_on(id);
    }
    app.formulas_open |= open_formulas;
    if settings_changed {
        let ctx = ui.ctx().clone();
        app.settings_changed(&ctx);
    }
    if new_design {
        apply_new(app);
    }
    if open {
        choose_and_open(app);
    }
    if save_as {
        choose_and_save(app);
    } else if save_file {
        save(app);
    }
    crate::report_modals::request_export(export_file, &mut app.report_modal);
    if export_geometry {
        choose_and_export_geometry(app);
    }
    if export_meridian {
        choose_and_export_meridian(app);
    }
}

/// Ctrl+N y, en macOS, también ⌘N. `COMMAND` es ⌘ en Mac y Ctrl en el resto.
fn new_requested(ctx: &egui::Context) -> bool {
    pressed_once(ctx, NEW_SHORTCUT) || pressed_once(ctx, ctrl(NEW_SHORTCUT))
}

/// Ctrl+O y, en macOS, también ⌘O. `COMMAND` es ⌘ en Mac y Ctrl en el resto.
fn open_requested(ctx: &egui::Context) -> bool {
    pressed_once(ctx, OPEN_SHORTCUT) || pressed_once(ctx, ctrl(OPEN_SHORTCUT))
}

/// Ctrl+S y, en macOS, también ⌘S.
fn save_requested(ctx: &egui::Context) -> bool {
    pressed_once(ctx, SAVE_SHORTCUT) || pressed_once(ctx, ctrl(SAVE_SHORTCUT))
}

/// Ctrl+E y, en macOS, también ⌘E.
fn export_requested(ctx: &egui::Context) -> bool {
    pressed_once(ctx, EXPORT_SHORTCUT) || pressed_once(ctx, ctrl(EXPORT_SHORTCUT))
}

fn ctrl(shortcut: egui::KeyboardShortcut) -> egui::KeyboardShortcut {
    egui::KeyboardShortcut::new(egui::Modifiers::CTRL, shortcut.logical_key)
}

/// El atajo, sin contar las repeticiones de una tecla mantenida.
///
/// `consume_shortcut` las incluye, y Nuevo y Abrir confirman el descarte al
/// repetirse: dejar la tecla apretada tiraría el trabajo. La repetición se
/// consume igual, para que no llegue a otro sitio.
fn pressed_once(ctx: &egui::Context, shortcut: egui::KeyboardShortcut) -> bool {
    ctx.input_mut(|input| {
        let fresh = input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } if *key == shortcut.logical_key
                    && modifiers.matches_logically(shortcut.modifiers)
            )
        });
        input.consume_shortcut(&shortcut) && fresh
    })
}

struct MenuChoice {
    goto_step: Option<crate::steps::Step>,
    new_design: bool,
    open: bool,
    save: bool,
    save_as: bool,
    export_report: bool,
    export_geometry: bool,
    export_meridian: bool,
    settings_changed: bool,
    open_settings: bool,
    open_warnings: bool,
    open_formulas: bool,
}

/// Lo que la fila pinta además de las órdenes: estado, nombre y avisos.
struct BarInfo<'a> {
    badge: &'a (String, bool),
    label: Option<&'a str>,
    dirty: bool,
    status: (&'static str, BarState),
    fichas: &'a [crate::bar_results::Ficha],
}

/// La fila única: marca, menú ☰ (Archivo y Ver juntos), iconos de Nuevo,
/// Abrir, Guardar y Exportar, el nombre del proyecto y, a la derecha, el
/// estado, Fórmulas y Configuración. Solo iconos, con el nombre y el atajo
/// en el tooltip.
fn file_menu(ui: &mut egui::Ui, settings: &mut Settings, info: &BarInfo) -> MenuChoice {
    let mut choice = MenuChoice {
        goto_step: None,
        new_design: false,
        open: false,
        save: false,
        save_as: false,
        export_report: false,
        export_geometry: false,
        export_meridian: false,
        settings_changed: false,
        open_settings: false,
        open_warnings: false,
        open_formulas: false,
    };
    let style = ToolbarStyle::IconsOnly;
    egui::MenuBar::new().ui(ui, |ui| {
        marker(ui);
        ui.menu_button(icons::MENU, |ui| {
            main_menu(ui, settings, &mut choice);
        })
        .response
        .on_hover_text("Menú");
        ui.separator();
        let buttons = [
            (icons::NEW, "Nuevo", NEW_SHORTCUT),
            (icons::OPEN, "Abrir", OPEN_SHORTCUT),
            (icons::SAVE, "Guardar", SAVE_SHORTCUT),
            (icons::EXPORT, "Exportar informe", EXPORT_SHORTCUT),
        ];
        for (icon, name, shortcut) in buttons {
            if icon == icons::EXPORT {
                ui.separator();
            }
            let hint = format!("{name} ({})", ui.ctx().format_shortcut(&shortcut));
            let clicked = ui
                .add(icon_button(ui, icon, name, style))
                .on_hover_text(hint)
                .clicked();
            match icon {
                icons::NEW => choice.new_design |= clicked,
                icons::OPEN => choice.open |= clicked,
                icons::SAVE => choice.save |= clicked,
                _ => choice.export_report |= clicked,
            }
        }
        project_crumb(ui, info.label, info.dirty);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let gear = icon_button(ui, icons::SETTINGS, "Configuración", style);
            if ui.add(gear).on_hover_text("Configuración").clicked() {
                choice.open_settings = true;
            }
            let book = icon_button(ui, icons::FORMULAS, "Fórmulas", style);
            if ui.add(book).on_hover_text("Fórmulas y fuentes").clicked() {
                choice.open_formulas = true;
            }
            ui.separator();
            if status_icon(ui, info.badge, info.status).clicked() {
                choice.open_warnings = true;
            }
            ui.add_space(14.0);
            let room = ui.available_width() - 8.0;
            if let Some(step) = crate::bar_results::show(ui, info.fichas, room) {
                choice.goto_step = Some(step);
            }
        });
    });
    choice
}

/// La marca: «hm» débil y «flow» claro, en semibold.
fn marker(ui: &mut egui::Ui) {
    let p = crate::theme::palette(ui.ctx());
    let family = crate::fonts::family(crate::fonts::Weight::Semibold);
    let size = egui::TextStyle::Body.resolve(ui.style()).size * 1.15;
    let font = egui::FontId::new(size, family);
    let mut job = egui::text::LayoutJob::default();
    job.append(
        "hm",
        0.0,
        egui::TextFormat::simple(font.clone(), p.bar_text_weak),
    );
    job.append("flow", 0.0, egui::TextFormat::simple(font, p.bar_text));
    ui.add(egui::Label::new(job).selectable(false));
    ui.add_space(4.0);
}

/// El nombre del archivo, con un punto ámbar si hay cambios sin guardar.
fn project_crumb(ui: &mut egui::Ui, label: Option<&str>, dirty: bool) {
    let Some(label) = label else {
        return;
    };
    let name = label.strip_suffix(" ●").unwrap_or(label);
    ui.separator();
    ui.add(
        egui::Label::new(RichText::new(name))
            .truncate()
            .selectable(false),
    );
    if dirty {
        let p = crate::theme::palette(ui.ctx());
        ui.label(RichText::new("●").color(p.bar_warn))
            .on_hover_text("Cambios sin guardar");
    }
}

/// El estado de los avisos como icono con recuento, verde, ámbar o rojo; el
/// texto largo del estado va en el tooltip.
fn status_icon(
    ui: &mut egui::Ui,
    badge: &(String, bool),
    status: (&'static str, BarState),
) -> egui::Response {
    let p = crate::theme::palette(ui.ctx());
    let (text, state) = status;
    let color = match state {
        BarState::Ok => p.bar_ok,
        BarState::Warn => p.bar_warn,
        BarState::Error => p.bar_error,
    };
    let icon = if badge.1 {
        icons::ERRORS
    } else {
        icons::WARNINGS
    };
    let total: String = badge
        .0
        .chars()
        .filter(char::is_ascii_digit)
        .collect::<String>();
    let count = if total.is_empty() { "0" } else { &total };
    let body = egui::TextStyle::Body.resolve(ui.style());
    let mut job = egui::text::LayoutJob::default();
    job.append(
        icon,
        0.0,
        egui::TextFormat::simple(
            egui::FontId::new(body.size * 1.4, egui::FontFamily::Proportional),
            color,
        ),
    );
    job.append(
        count,
        4.0,
        egui::TextFormat {
            valign: egui::Align::Center,
            ..egui::TextFormat::simple(body, color)
        },
    );
    ui.add(egui::Button::new(job))
        .on_hover_text(format!("{text} · {}", badge.0))
}

/// El menú ☰: Archivo y Ver en una sola lista.
fn main_menu(ui: &mut egui::Ui, settings: &mut Settings, choice: &mut MenuChoice) {
    let item = |ui: &mut egui::Ui, text: &str, shortcut: Option<&egui::KeyboardShortcut>| {
        let mut button = egui::Button::new(text);
        if let Some(shortcut) = shortcut {
            button = button.shortcut_text(ui.ctx().format_shortcut(shortcut));
        }
        let clicked = ui.add(button).clicked();
        if clicked {
            ui.close();
        }
        clicked
    };
    choice.new_design |= item(ui, "Nuevo", Some(&NEW_SHORTCUT));
    choice.open |= item(ui, "Abrir…", Some(&OPEN_SHORTCUT));
    ui.separator();
    choice.save |= item(ui, "Guardar", Some(&SAVE_SHORTCUT));
    choice.save_as |= item(ui, "Guardar como…", None);
    ui.separator();
    choice.export_report |= item(ui, "Exportar informe…", Some(&EXPORT_SHORTCUT));
    choice.export_geometry |= item(ui, "Exportar geometría…", None);
    choice.export_meridian |= item(ui, "Exportar meridiano…", None);
    ui.separator();
    ui.label("Tema");
    let before = settings.theme;
    ui.radio_value(
        &mut settings.theme,
        egui::ThemePreference::System,
        "Sistema",
    );
    ui.radio_value(&mut settings.theme, egui::ThemePreference::Light, "Claro");
    ui.radio_value(&mut settings.theme, egui::ThemePreference::Dark, "Oscuro");
    choice.settings_changed |= settings.theme != before;
    ui.separator();
    choice.open_settings |= item(ui, "Configuración…", None);
}

fn apply_new(app: &mut App) {
    if app.session.request(Command::New) == Gate::Proceed {
        app.session.new_design();
        app.workspace.reset_review();
        app.recompute();
    }
}

fn choose_and_open(app: &mut App) {
    if app.session.request(Command::Open) != Gate::Proceed {
        return;
    }
    let Some(path) = rfd::FileDialog::new()
        .set_title("Abrir proyecto")
        .add_filter("hmflow", &["hmf"])
        .pick_file()
    else {
        // El diálogo no descartó nada: la próxima orden vuelve a pedir confirmación.
        if app.session.dirty {
            app.session.notice = None;
        }
        return;
    };
    if app.session.open_path(&path) {
        app.workspace.reset_review();
        app.recompute();
    }
}

/// Sin ruta, Guardar es Guardar como. Con errores de caja o de etapa no abre
/// el diálogo ni escribe.
fn save(app: &mut App) {
    if !can_save(app) {
        return;
    }
    if let Some(path) = app.session.file.clone() {
        write_to(app, &path);
        return;
    }
    choose_and_save(app);
}

fn choose_and_save(app: &mut App) {
    if !can_save(app) {
        return;
    }
    app.session.disarm();
    let Some(path) = rfd::FileDialog::new()
        .set_title("Guardar proyecto")
        .add_filter("hmflow", &["hmf"])
        .save_file()
    else {
        return;
    };
    write_to(app, &path);
}

fn write_to(app: &mut App, path: &std::path::Path) {
    if app.session.save_to(path).is_ok() {
        app.recompute();
    }
}

fn can_save(app: &mut App) -> bool {
    let name = app.session.project_name();
    match build_project(
        &app.session.inputs,
        &app.session.basis,
        app.session.project.as_ref(),
        &name,
    ) {
        Ok(_) => true,
        Err(message) => {
            app.session.disarm();
            app.session.notice = Some(message);
            false
        }
    }
}

/// El corte meridional en CSV, el mismo que dibuja la pestaña.
fn choose_and_export_meridian(app: &mut App) {
    let Ok(csv) = app.session.export_meridian_csv() else {
        return;
    };
    let Some(path) = rfd::FileDialog::new()
        .set_title("Exportar meridiano")
        .add_filter("CSV", &["csv"])
        .set_file_name(format!("{}-meridiano", app.session.project_name()))
        .save_file()
    else {
        return;
    };
    // Si falla, el error ya está en `notice`.
    let _ = app.session.export_to(&path, &csv, "csv");
}

/// La vista en planta en CSV, la misma que dibuja el visor. Con errores de
/// caja o de etapa no abre el diálogo ni escribe.
fn choose_and_export_geometry(app: &mut App) {
    let Ok(csv) = app.session.export_csv() else {
        return;
    };
    let Some(path) = rfd::FileDialog::new()
        .set_title("Exportar geometría")
        .add_filter("CSV", &["csv"])
        .set_file_name(app.session.project_name())
        .save_file()
    else {
        return;
    };
    // Si falla, el error ya está en `notice`.
    let _ = app.session.export_to(&path, &csv, "csv");
}

fn status(app: &App) -> (&'static str, BarState) {
    let Some(outcome) = &app.outcome else {
        return ("SIN DISEÑO", BarState::Error);
    };
    if !app.errors.is_empty() || app.stale() {
        return (
            "ENTRADAS INVÁLIDAS · resultados anteriores",
            BarState::Error,
        );
    }
    // Con un archivo recién abierto, la barra mira esos avisos, no los de
    // `compute`: la lista es una sola.
    if let Some(diagnostics) = &app.session.opened_diagnostics {
        let stage_failed =
            outcome.geometry.is_err() || outcome.mechanics.is_err() || outcome.viscous.is_err();
        if stage_failed || diagnostics.iter().any(hm_core::Diagnostic::is_error) {
            ("ERRORES", BarState::Error)
        } else if diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Warning)
        {
            ("REVISAR AVISOS", BarState::Warn)
        } else {
            ("SIN AVISOS", BarState::Ok)
        }
    } else if outcome.has_errors() {
        ("ERRORES", BarState::Error)
    } else if outcome
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Warning)
    {
        ("REVISAR AVISOS", BarState::Warn)
    } else {
        ("SIN AVISOS", BarState::Ok)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_event(key: egui::Key, pressed: bool) -> egui::RawInput {
        egui::RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
            ..Default::default()
        }
    }

    /// Cuántos fotogramas dieron la orden. `true` pulsa la tecla, `false` la
    /// suelta; dos `true` seguidos son la repetición de una tecla mantenida.
    fn orders(requested: fn(&egui::Context) -> bool, key: egui::Key, presses: &[bool]) -> usize {
        let ctx = egui::Context::default();
        let mut count = 0;
        for pressed in presses {
            let mut output = ctx.run_ui(key_event(key, *pressed), |ui| {
                count += usize::from(requested(ui.ctx()));
            });
            output.textures_delta.clear();
        }
        count
    }

    #[test]
    fn bar_is_a_single_row_of_bar_height() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx, crate::settings::TextSize::Normal);
        let mut height = 0.0;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut settings = Settings::default();
            let badge = ("Avisos".to_string(), false);
            egui::Panel::top("t")
                .exact_size(crate::theme::BAR_HEIGHT)
                .show(ui, |ui| {
                    let info = BarInfo {
                        badge: &badge,
                        label: Some("a.hmf"),
                        dirty: true,
                        status: ("SIN AVISOS", BarState::Ok),
                        fichas: &[],
                    };
                    let before = ui.min_rect().height();
                    file_menu(ui, &mut settings, &info);
                    height = ui.min_rect().height().max(before);
                });
        });
        output.textures_delta.clear();
        assert!(height <= crate::theme::BAR_HEIGHT + 0.5, "{height}");
    }

    #[test]
    fn holding_a_shortcut_is_one_order() {
        let hold = [true, true, true];
        assert_eq!(orders(new_requested, egui::Key::N, &hold), 1);
        assert_eq!(orders(open_requested, egui::Key::O, &hold), 1);
    }

    #[test]
    fn pressing_a_shortcut_again_is_a_second_order() {
        let twice = [true, false, true];
        assert_eq!(orders(new_requested, egui::Key::N, &twice), 2);
        assert_eq!(orders(open_requested, egui::Key::O, &twice), 2);
    }
}
