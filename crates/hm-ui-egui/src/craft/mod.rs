//! Interfaz «Craft» de HidroMac Flow.
//!
//! Estructura: barra de aplicación, selector de espacio, ribbon, árbol del
//! proyecto, visor, tarjetas contextuales, línea de comandos e historial.
//! La identidad visual es Meridian; el motor no se toca.
//!
//! Se enciende con `HMF_UI=craft`; por defecto sigue la interfaz clásica.

mod kit;

use eframe::egui;
use egui::{Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, pos2, vec2};
use egui_phosphor::regular;

use crate::catalogue::{self, Tab};
use crate::model::{Field, Outcome};
use crate::steps::{Step, step_of_code, step_state, step_summary, step_tooltip};
use crate::theme;
use crate::{App, blade_beta, commands, curves, icons, inputs, meridian, plan, ribbon, summary};

/// ¿Pedimos la interfaz nueva?
pub(crate) fn enabled() -> bool {
    matches!(
        std::env::var("HMF_UI").ok().as_deref(),
        Some("craft") | Some("craft-ui")
    )
}

/// Estado de la ventana Craft que no pertenece al proyecto.
pub(crate) struct State {
    pub tab: Tab,
    pub show_browser: bool,
    pub show_inspector: bool,
    pub home: bool,
    pub details: [bool; 6],
    pub units: String,
    pub command: String,
    pub status: Option<String>,
    pub theme_toggle: bool,
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_selected: usize,
    pub palette_focus: bool,
    pub settings_open: bool,
    pub wizard_open: bool,
    pub wizard_step: u8,
    pub report_open: bool,
    pub diagnostics_open: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tab: Tab::Punto,
            show_browser: true,
            show_inspector: true,
            home: true,
            details: [true; 6],
            units: "SI".to_string(),
            command: String::new(),
            status: None,
            theme_toggle: false,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_focus: false,
            settings_open: false,
            wizard_open: false,
            wizard_step: 1,
            report_open: false,
            diagnostics_open: false,
        }
    }
}

impl State {
    fn open_palette(&mut self) {
        self.palette_open = true;
        self.palette_query.clear();
        self.palette_selected = 0;
        self.palette_focus = true;
    }
}

#[derive(Clone, Copy)]
enum Act {
    New,
    Open,
    Save,
    SaveAs,
    ExportReport,
    ExportGeometry,
    ExportMeridian,
    Generate,
    Home,
    Search,
    Theme,
    Settings,
    Help,
    Example(&'static str),
    Wizard,
    Undo,
    Redo,
}

pub(crate) fn ui(app: &mut App, ui: &mut egui::Ui) {
    let mut state = std::mem::take(&mut app.craft);
    if std::env::var_os("HMF_TAB").is_some() {
        state.home = false;
    }
    if state.theme_toggle {
        kit::toggle_theme(ui.ctx());
        state.theme_toggle = false;
    }
    if !state.palette_open
        && !state.settings_open
        && !state.wizard_open
        && !state.report_open
        && !state.diagnostics_open
    {
        shortcuts(app, ui, &mut state);
    }
    shell(app, ui, &mut state);
    palette(app, ui, &mut state);
    settings(app, ui, &mut state);
    wizard(app, ui, &mut state);
    report(app, ui, &mut state);
    diagnostics(app, ui, &mut state);
    sync_prefs(app, &state, ui.ctx());
    app.craft = state;
}

fn shell(app: &mut App, ui: &mut egui::Ui, state: &mut State) {
    let p = theme::palette(ui.ctx());
    ui.painter().rect_filled(ui.max_rect(), 0.0, p.background);
    timeline(app, ui, state);
    footer(app, ui, state);
    app_bar(app, ui, state);
    ribbon(app, ui, state);
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(p.background))
        .show(ui, |ui| {
            let rect = ui.max_rect();
            viewport(app, ui, state, rect);
            if state.show_browser && !state.home {
                browser(app, ui, state, rect);
            }
            let context_height = if state.home {
                None
            } else {
                context_card_height(app, rect.height())
            };
            if let Some(height) = context_height {
                context_card(app, ui, state, rect, height);
            }
            if state.show_inspector && !state.home {
                inspector(app, ui, state, rect, context_height.unwrap_or(0.0));
            }
        });
}

// ---------------------------------------------------------------- barra

fn app_bar(app: &mut App, ui: &mut egui::Ui, state: &mut State) {
    let p = theme::palette(ui.ctx());
    let bg = kit::app_bar_bg(ui.ctx());
    let mut act = None;
    egui::Panel::top("craft_app_bar")
        .exact_size(42.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(bg)
                .inner_margin(egui::Margin::symmetric(10, 2)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new("◈").size(17.0).color(p.accent_soft));
                ui.label(
                    RichText::new("HidroMac Flow")
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(4.0);
                if kit::bar_icon(ui, regular::HOUSE, "Inicio").clicked() {
                    act = Some(Act::Home);
                }
                let bar_visuals = ui.visuals().clone();
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                ui.visuals_mut().widgets.hovered.weak_bg_fill = Color32::from_white_alpha(22);
                ui.visuals_mut().widgets.active.weak_bg_fill = Color32::from_white_alpha(30);
                ui.menu_button(RichText::new("Archivo").color(Color32::WHITE), |ui| {
                    if ui.button("Nuevo").clicked() {
                        act = Some(Act::New);
                        ui.close();
                    }
                    if ui.button("Abrir…").clicked() {
                        act = Some(Act::Open);
                        ui.close();
                    }
                    if ui.button("Guardar").clicked() {
                        act = Some(Act::Save);
                        ui.close();
                    }
                    if ui.button("Guardar como…").clicked() {
                        act = Some(Act::SaveAs);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Exportar informe…").clicked() {
                        act = Some(Act::ExportReport);
                        ui.close();
                    }
                    if ui.button("Exportar geometría…").clicked() {
                        act = Some(Act::ExportGeometry);
                        ui.close();
                    }
                    if ui.button("Exportar meridiano…").clicked() {
                        act = Some(Act::ExportMeridian);
                        ui.close();
                    }
                });
                *ui.visuals_mut() = bar_visuals;
                if kit::bar_icon(ui, icons::SAVE, "Guardar (Cmd/Ctrl+S)").clicked() {
                    act = Some(Act::Save);
                }
                if kit::bar_icon(ui, icons::UNDO, "Deshacer").clicked() {
                    act = Some(Act::Undo);
                }
                if kit::bar_icon(ui, icons::REDO, "Rehacer").clicked() {
                    act = Some(Act::Redo);
                }
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                let title = app
                    .session
                    .bar_label()
                    .unwrap_or_else(|| "Sin título".to_string());
                egui::Frame::new()
                    .fill(Color32::from_white_alpha(18))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 3))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(title)
                                .size(11.0)
                                .color(Color32::from_gray(225)),
                        );
                    });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let generate = ui.add(
                        egui::Button::new(
                            RichText::new(format!("{}  Generar diseño", regular::PLAY))
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(p.accent)
                        .corner_radius(6.0)
                        .min_size(vec2(132.0, 26.0)),
                    );
                    if generate.clicked() {
                        act = Some(Act::Generate);
                    }
                    if kit::bar_icon(ui, regular::MAGNIFYING_GLASS, "Buscar (S)").clicked() {
                        act = Some(Act::Search);
                    }
                    let theme_icon = if ui.ctx().theme() == egui::Theme::Dark {
                        icons::THEME_LIGHT
                    } else {
                        icons::THEME_DARK
                    };
                    if kit::bar_icon(ui, theme_icon, "Tema").clicked() {
                        act = Some(Act::Theme);
                    }
                    if kit::bar_icon(ui, regular::GEAR, "Ajustes").clicked() {
                        act = Some(Act::Settings);
                    }
                    if kit::bar_icon(ui, regular::QUESTION, "Ayuda").clicked() {
                        act = Some(Act::Help);
                    }
                    ui.label(
                        RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .size(9.5)
                            .color(Color32::from_gray(145)),
                    );
                });
            });
        });
    apply(app, state, ui.ctx(), act);
}

// ---------------------------------------------------------------- ribbon

fn ribbon(app: &mut App, ui: &mut egui::Ui, state: &mut State) {
    let p = theme::palette(ui.ctx());
    let mut pending: Option<(&'static str, serde_json::Value)> = None;
    egui::Panel::top("craft_ribbon")
        .exact_size(108.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(p.paper)
                .stroke(Stroke::new(1.0, p.grid))
                .inner_margin(egui::Margin::symmetric(8, 4)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                workspace(ui, state, &mut pending);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        for tab in Tab::ALL {
                            let selected = state.tab == tab;
                            if ui
                                .selectable_label(selected, RichText::new(tab.label()).size(11.0))
                                .clicked()
                            {
                                pending =
                                    Some(("view.tab", serde_json::json!({ "tab": tab.id() })));
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let more = ui.menu_button(RichText::new("»").size(15.0), |ui| {
                                ui.label(
                                    RichText::new("Todos los comandos de esta pestaña")
                                        .size(9.0)
                                        .strong(),
                                );
                                ui.separator();
                                for (panel, group) in catalogue::panels(state.tab) {
                                    ui.label(RichText::new(panel.label()).size(9.0).strong());
                                    for capability in group {
                                        let enabled = capability.status.is_ready();
                                        let label =
                                            format!("{}   {}", capability.icon, capability.label);
                                        if ui
                                            .add_enabled(
                                                enabled,
                                                egui::Button::new(RichText::new(label).size(10.0)),
                                            )
                                            .on_hover_text(capability.tooltip())
                                            .clicked()
                                        {
                                            pending =
                                                Some((capability.command, capability.params()));
                                            ui.close();
                                        }
                                    }
                                    ui.separator();
                                }
                            });
                            more.response.on_hover_text("Más comandos de esta pestaña");
                        });
                    });
                    ui.add_space(2.0);
                    ui.separator();
                    if let Some((id, params)) = panels(ui, state.tab) {
                        pending = Some((id, params));
                    }
                });
            });
        });
    if let Some((id, params)) = pending {
        run(app, state, id, params);
    }
}

fn workspace(
    ui: &mut egui::Ui,
    state: &State,
    pending: &mut Option<(&'static str, serde_json::Value)>,
) {
    let p = theme::palette(ui.ctx());
    let workspace = state.tab.workspace();
    egui::Frame::new()
        .fill(p.background)
        .stroke(Stroke::new(1.0, p.grid))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(76.0);
            ui.set_height(84.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("◈").size(18.0).color(p.accent));
                ui.label(
                    RichText::new(workspace.label().to_uppercase())
                        .size(9.5)
                        .strong(),
                );
                ui.menu_button(
                    RichText::new("espacio ▾").size(8.5).color(p.text_weak),
                    |ui| {
                        for option in catalogue::Workspace::ALL {
                            if ui
                                .selectable_label(option == workspace, option.label())
                                .on_hover_text(option.about())
                                .clicked()
                            {
                                if let Some(tab) = option.tabs().first() {
                                    *pending =
                                        Some(("view.tab", serde_json::json!({ "tab": tab.id() })));
                                }
                                ui.close();
                            }
                        }
                    },
                );
            });
        });
}

fn panels(ui: &mut egui::Ui, tab: Tab) -> Option<(&'static str, serde_json::Value)> {
    let p = theme::palette(ui.ctx());
    let mut pending = None;
    ui.horizontal(|ui| {
        for (panel, group) in catalogue::panels(tab) {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    for capability in group {
                        let response = ui
                            .push_id(capability.id, |ui| {
                                kit::ribbon_button(
                                    ui,
                                    capability.icon,
                                    capability.label,
                                    capability.status.is_ready(),
                                )
                            })
                            .inner
                            .on_hover_text(capability.tooltip());
                        if response.clicked() {
                            pending = Some((capability.command, capability.params()));
                        }
                    }
                });
                ui.label(RichText::new(panel.label()).size(8.5).color(p.text_weak));
            });
        }
    });
    pending
}

/// Ejecuta un comando con el estado de la ventana prestado.
fn run(app: &mut App, state: &mut State, id: &str, params: serde_json::Value) {
    app.craft = std::mem::take(state);
    let result = commands::execute(app, id, params);
    *state = std::mem::take(&mut app.craft);
    if let Err(error) = result {
        state.status = Some(error);
    }
}

/// Atajos globales: S o Cmd/Ctrl+K buscan, G genera, Cmd/Ctrl+Z deshace.
fn shortcuts(app: &mut App, ui: &egui::Ui, state: &mut State) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let (mut open, mut generate, mut undo, mut redo) = (false, false, false, false);
    let (mut new, mut open_file, mut save, mut save_as, mut export) =
        (false, false, false, false, false);
    ui.ctx().input_mut(|input| {
        open = input.consume_key(egui::Modifiers::NONE, egui::Key::S)
            || input.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::K,
            ));
        generate = input.consume_key(egui::Modifiers::NONE, egui::Key::G);
        undo = input.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::Z,
        ));
        redo = input.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::Z,
        )) || input.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::Y,
        ));
        new = input.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::N,
        ));
        open_file = input.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::O,
        ));
        save_as = input.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::S,
        ));
        save = input.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::S,
        ));
        export = input.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::E,
        ));
    });
    if open {
        state.open_palette();
    }
    if generate {
        run(app, state, "design.generate", serde_json::json!({}));
    }
    if undo {
        run(app, state, "edit.undo", serde_json::json!({}));
    }
    if redo {
        run(app, state, "edit.redo", serde_json::json!({}));
    }
    if new {
        run(app, state, "file.new", serde_json::json!({}));
    }
    if open_file {
        run(app, state, "file.open", serde_json::json!({}));
    }
    if save_as {
        run(app, state, "file.save_as", serde_json::json!({}));
    } else if save {
        run(app, state, "file.save", serde_json::json!({}));
    }
    if export {
        run(app, state, "file.export_report", serde_json::json!({}));
    }
}

/// Busca en el catálogo por etiqueta, id, pestaña, panel o descripción.
fn search(query: &str) -> Vec<&'static catalogue::Capability> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        let mut hits: Vec<&'static catalogue::Capability> = catalogue::ALL
            .iter()
            .filter(|capability| capability.status.is_ready())
            .collect();
        hits.extend(
            catalogue::ALL
                .iter()
                .filter(|capability| !capability.status.is_ready()),
        );
        return hits;
    }
    let mut hits: Vec<(u8, &'static catalogue::Capability)> = catalogue::ALL
        .iter()
        .filter_map(|capability| {
            let text = format!(
                "{} {} {} {} {}",
                capability.label,
                capability.id,
                capability.tab.label(),
                capability.panel.label(),
                capability.tip
            )
            .to_lowercase();
            if !text.contains(&q) {
                return None;
            }
            let rank = if capability.label.to_lowercase().starts_with(&q) {
                0
            } else if capability.id.starts_with(q.as_str()) {
                1
            } else {
                2
            };
            let planned = if capability.status.is_ready() { 0 } else { 10 };
            Some((rank + planned, capability))
        })
        .collect();
    hits.sort_by_key(|(rank, capability)| (*rank, capability.label));
    hits.into_iter().map(|(_, capability)| capability).collect()
}

/// El buscador de comandos: `S` o `Cmd/Ctrl+K`.
fn palette(app: &mut App, ui: &mut egui::Ui, state: &mut State) {
    if !state.palette_open {
        return;
    }
    let p = theme::palette(ui.ctx());
    let mut close = false;
    let mut run_command: Option<(&'static str, serde_json::Value)> = None;
    let mut selected = state.palette_selected;
    let response = egui::Modal::new(egui::Id::unique("craft_palette"))
        .backdrop_color(Color32::from_black_alpha(80))
        .show(ui.ctx(), |ui| {
            ui.set_width(560.0);
            ui.label(RichText::new("Buscar comando").size(16.0).strong());
            ui.add_space(4.0);
            let text = ui.add(
                egui::TextEdit::singleline(&mut state.palette_query)
                    .hint_text("Comando, paso o parámetro…")
                    .desired_width(f32::INFINITY)
                    .font(FontId::proportional(12.5)),
            );
            if state.palette_focus {
                text.request_focus();
                state.palette_focus = false;
            }
            let hits = search(&state.palette_query);
            if hits.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("Sin resultados").color(p.text_weak));
            } else {
                selected = selected.min(hits.len() - 1);
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .id_salt("craft_palette_results")
                    .max_height(340.0)
                    .show(ui, |ui| {
                        for (index, capability) in hits.iter().enumerate() {
                            let is_selected = index == selected;
                            let ready = capability.status.is_ready();
                            let mut text = format!(
                                "{}   {}   · {} › {}",
                                capability.icon,
                                capability.label,
                                capability.tab.label(),
                                capability.panel.label()
                            );
                            if let Some(milestone) = capability.status.milestone() {
                                text.push_str(&format!("   — {milestone}"));
                            }
                            let response = ui
                                .add_enabled_ui(ready, |ui| {
                                    ui.selectable_label(is_selected, RichText::new(text).size(10.5))
                                })
                                .inner
                                .on_hover_text(capability.tooltip());
                            if response.clicked() && ready {
                                run_command = Some((capability.command, capability.params()));
                                close = true;
                            }
                        }
                    });
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new("Flechas elegir · Enter ejecutar · Esc cerrar")
                    .size(8.5)
                    .color(p.text_weak),
            );
            if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            if !hits.is_empty() {
                if ui.input(|input| input.key_pressed(egui::Key::ArrowDown)) {
                    selected = (selected + 1) % hits.len();
                }
                if ui.input(|input| input.key_pressed(egui::Key::ArrowUp)) {
                    selected = if selected == 0 {
                        hits.len() - 1
                    } else {
                        selected - 1
                    };
                }
                if ui.input(|input| input.key_pressed(egui::Key::Enter))
                    && let Some(capability) = hits.get(selected)
                    && capability.status.is_ready()
                {
                    run_command = Some((capability.command, capability.params()));
                    close = true;
                }
            }
        });
    if response.should_close() {
        close = true;
    }
    state.palette_selected = selected;
    if let Some((id, params)) = run_command {
        run(app, state, id, params);
        close = true;
    }
    if close {
        state.palette_open = false;
        state.palette_query.clear();
        state.palette_selected = 0;
    }
}

/// Guarda lo que cambió de la ventana. Escribir solo cuando algo cambia evita
/// tocar el disco en cada fotograma.
fn sync_prefs(app: &mut App, state: &State, ctx: &egui::Context) {
    if std::env::var_os("HMF_SCREENSHOT").is_some()
        || std::env::var_os("HMF_CAPTURE").is_some()
        || std::env::var_os("HMF_INSPECT").is_some()
    {
        return;
    }
    let mut prefs = app.prefs.clone();
    prefs.theme = crate::prefs::theme_name(ctx).to_string();
    prefs.units = state.units.clone();
    prefs.show_browser = state.show_browser;
    prefs.show_inspector = state.show_inspector;
    prefs.tab = state.tab.id().to_string();
    prefs.details = state.details;
    let size = ctx.input(|input| input.viewport_rect().size());
    if size.x > 1.0 && size.y > 1.0 {
        prefs.window = Some([size.x, size.y]);
    }
    if prefs != app.prefs {
        app.prefs = prefs.clone();
        prefs.save();
    }
}

/// Ajustes de la ventana. Las preferencias persistentes llegan en la Fase 4.
fn settings(_app: &mut App, ui: &mut egui::Ui, state: &mut State) {
    if !state.settings_open {
        return;
    }
    let p = theme::palette(ui.ctx());
    let mut close = false;
    let response = egui::Modal::new(egui::Id::unique("craft_settings")).show(ui.ctx(), |ui| {
        ui.set_width(420.0);
        ui.label(RichText::new("Ajustes").size(16.0).strong());
        ui.add_space(6.0);
        ui.label(RichText::new("Tema").size(10.0).color(p.text_weak));
        ui.horizontal(|ui| {
            if ui.button("Claro").clicked() {
                ui.ctx().set_theme(egui::ThemePreference::Light);
            }
            if ui.button("Oscuro").clicked() {
                ui.ctx().set_theme(egui::ThemePreference::Dark);
            }
            if ui.button("Sistema").clicked() {
                ui.ctx().set_theme(egui::ThemePreference::System);
            }
        });
        ui.add_space(8.0);
        ui.separator();
        ui.label(
            RichText::new("Unidades de referencia")
                .size(10.0)
                .color(p.text_weak),
        );
        ui.horizontal(|ui| {
            if ui
                .selectable_label(state.units == "SI", "SI (m, m³/h, kW)")
                .clicked()
            {
                state.units = "SI".to_string();
            }
            if ui
                .selectable_label(state.units == "US", "US (ft, gpm, hp)")
                .clicked()
            {
                state.units = "US".to_string();
            }
        });
        ui.label(
            RichText::new("Las cajas aceptan la unidad que escribas; esto cambia la referencia.")
                .size(9.0)
                .color(p.text_weak),
        );
        ui.add_space(4.0);
        ui.label(RichText::new("Idioma: español").color(p.text_weak));
        ui.label(
            RichText::new("Tema, ventana y unidades se guardan en la carpeta de configuración.")
                .size(9.0)
                .color(p.text_weak),
        );
        ui.add_space(8.0);
        if ui.button("Cerrar").clicked() {
            close = true;
        }
    });
    if response.should_close() {
        close = true;
    }
    if close {
        state.settings_open = false;
    }
}

// ---------------------------------------------------------------- árbol

fn browser(app: &mut App, ui: &mut egui::Ui, state: &mut State, view: Rect) {
    let p = theme::palette(ui.ctx());
    let rect = Rect::from_min_size(
        pos2(view.left() + 8.0, view.top() + 8.0),
        vec2(250.0, view.height() - 16.0),
    );
    kit::card(ui, rect, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("ÁRBOL DEL PROYECTO")
                    .size(9.0)
                    .strong()
                    .color(p.text_weak),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(RichText::new(regular::X).size(10.0)).frame(false))
                    .on_hover_text("Ocultar el árbol")
                    .clicked()
                {
                    state.show_browser = false;
                }
            });
        });
        ui.add_space(4.0);
        let title = app
            .session
            .file_name()
            .unwrap_or_else(|| "Sin título".to_string());
        let dirty = if app.session.dirty { " ●" } else { "" };
        ui.label(RichText::new(format!("{title}{dirty}")).strong());
        ui.label(
            RichText::new("Diseño preliminar end-suction")
                .size(9.0)
                .color(p.text_weak),
        );
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("craft_browser")
            .max_height((rect.height() - 150.0).max(80.0))
            .show(ui, |ui| {
                for (index, step) in Step::ALL.into_iter().enumerate() {
                    let health = step_state(
                        step,
                        &app.session.inputs,
                        &app.errors,
                        app.step_diagnostics(),
                    );
                    let summary = step_summary(step, &app.session.inputs, app.outcome.as_ref());
                    let (mark, color) = kit::mark(ui.ctx(), health.health);
                    let selected = app.step == step;
                    let (row, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                    if selected {
                        ui.painter()
                            .rect_filled(row, 6.0, p.accent_soft.gamma_multiply(0.65));
                    } else if response.hovered() {
                        ui.painter()
                            .rect_filled(row, 6.0, p.grid.gamma_multiply(0.5));
                    }
                    ui.painter().text(
                        pos2(row.left() + 7.0, row.center().y),
                        Align2::LEFT_CENTER,
                        mark,
                        FontId::proportional(13.0),
                        color,
                    );
                    let text_clip =
                        Rect::from_min_max(row.min, pos2(row.right() - 48.0, row.bottom()));
                    let painter = ui.painter().with_clip_rect(text_clip);
                    painter.text(
                        pos2(row.left() + 26.0, row.top() + 5.0),
                        Align2::LEFT_TOP,
                        step.title(),
                        FontId::proportional(11.5),
                        p.text,
                    );
                    painter.text(
                        pos2(row.left() + 26.0, row.top() + 21.0),
                        Align2::LEFT_TOP,
                        &summary,
                        FontId::proportional(9.0),
                        p.text_weak,
                    );
                    let counter = if health.errors > 0 {
                        health.errors.to_string()
                    } else if health.warnings > 0 {
                        health.warnings.to_string()
                    } else {
                        String::new()
                    };
                    let counter_color = if health.errors > 0 { p.error } else { p.warn };
                    if !counter.is_empty() {
                        ui.painter().text(
                            pos2(row.right() - 30.0, row.center().y),
                            Align2::RIGHT_CENTER,
                            counter,
                            FontId::proportional(9.0),
                            counter_color,
                        );
                    }
                    let eye_rect = Rect::from_center_size(
                        pos2(row.right() - 12.0, row.center().y),
                        vec2(16.0, 16.0),
                    );
                    let eye = ui.interact(
                        eye_rect,
                        ui.scope_id().with(("craft_eye", step.id())),
                        Sense::click(),
                    );
                    eye.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("Mostrar detalles de {}", step.title()),
                        )
                    });
                    ui.painter().text(
                        eye_rect.center(),
                        Align2::CENTER_CENTER,
                        if state.details[index] {
                            regular::EYE
                        } else {
                            regular::EYE_SLASH
                        },
                        FontId::proportional(11.0),
                        p.text_weak,
                    );
                    response.clone().on_hover_text(step_tooltip(step, &health));
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("{}: {summary}", step.title()),
                        )
                    });
                    response.context_menu(|ui| {
                        if ui.button("Ir a este paso").clicked() {
                            go(app, state, step);
                            ui.close();
                        }
                        if ui.button("Generar diseño").clicked() {
                            generate(app, state);
                            ui.close();
                        }
                        if step != Step::Point && ui.button("Editar el punto").clicked() {
                            go(app, state, Step::Point);
                            ui.close();
                        }
                    });
                    if eye.clicked() {
                        state.details[index] = !state.details[index];
                    } else if response.clicked() {
                        app.step = step;
                        state.tab = Tab::from_step(step);
                        state.home = false;
                    }
                    if selected && state.details[index] {
                        for line in subtitles(step, app.outcome.as_ref()) {
                            ui.label(
                                RichText::new(format!("      {line}"))
                                    .size(9.0)
                                    .color(p.text_weak),
                            );
                        }
                    }
                }
            });
        ui.add_space(4.0);
        ui.separator();
        if (app.step == Step::Point || app.outcome.is_none())
            && ui
                .add(
                    egui::Button::new(RichText::new("▶  Generar diseño").strong())
                        .fill(p.accent)
                        .corner_radius(6.0),
                )
                .clicked()
        {
            generate(app, state);
        }
        if app.outcome.is_some() {
            let next = next_step(app.step);
            if let Some(next) = next
                && ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("→ Siguiente: {}", next.title())).size(10.0),
                        )
                        .frame(false),
                    )
                    .clicked()
            {
                app.step = next;
                state.tab = Tab::from_step(next);
            }
        }
        let count = app.step_diagnostics().map(|items| items.len()).unwrap_or(0) + app.errors.len();
        let label = if count == 0 {
            "Sin diagnósticos".to_string()
        } else {
            format!("{}  {count} diagnósticos", regular::WARNING)
        };
        if ui
            .add(egui::Button::new(RichText::new(label).size(9.0)).frame(false))
            .clicked()
        {
            run(app, state, "app.diagnostics", serde_json::json!({}));
        }
    });
}

fn subtitles(step: Step, outcome: Option<&Outcome>) -> Vec<String> {
    match step {
        Step::Point => vec!["Q · H · n · NPSHa".into(), "fluido y unidades".into()],
        Step::Main => vec![
            "d2 · b2 · nq".into(),
            "φ · β2 · Z".into(),
            "pérdidas y potencia".into(),
        ],
        Step::Meridian => vec!["hub · shroud".into(), "bordes y cotas".into()],
        Step::Blade => vec!["β(r) · espesor".into()],
        Step::Plan => vec!["voluta · lengua · salida".into()],
        Step::Performance => {
            let mut lines = vec!["H(Q) · η(Q) · NPSHr(Q)".into()];
            if let Some(outcome) = outcome {
                lines.push(format!(
                    "P eje {:.1} kW",
                    outcome.result.p_shaft.si / 1000.0
                ));
            }
            lines
        }
    }
}

fn next_step(step: Step) -> Option<Step> {
    match step {
        Step::Point => Some(Step::Main),
        Step::Main => Some(Step::Meridian),
        Step::Meridian => Some(Step::Blade),
        Step::Blade => Some(Step::Plan),
        Step::Plan => Some(Step::Performance),
        Step::Performance => None,
    }
}

// ---------------------------------------------------------------- visor

fn viewport(app: &mut App, ui: &mut egui::Ui, state: &mut State, rect: Rect) {
    let p = theme::palette(ui.ctx());
    ui.painter()
        .rect_filled(rect, 0.0, kit::viewport_bg(ui.ctx()));
    kit::grid(ui, rect);
    let left = if state.show_browser && !state.home {
        266.0
    } else {
        12.0
    };
    let right = if state.show_inspector && !state.home {
        326.0
    } else {
        12.0
    };
    let content = Rect::from_min_max(
        pos2(rect.left() + left, rect.top() + 46.0),
        pos2(rect.right() - right, rect.bottom() - 84.0),
    );
    if state.home {
        home_page(app, ui, state, content);
        return;
    }
    selection_bar(ui, rect, content);
    nav_bar(ui, state, content);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(content);
    if matches!(app.step, Step::Point | Step::Main) {
        flow_banner(app, state, &mut child);
    }
    let mut meridian_edit: Option<(hm_project::Meridian, hm_project::Meridian)> = None;
    let mut blade_edit: Option<(
        crate::blade_beta::BetaSnapshot,
        crate::blade_beta::BetaSnapshot,
    )> = None;
    match app.step {
        Step::Point => {
            egui::ScrollArea::vertical()
                .id_salt("craft_point")
                .show(&mut child, |ui| inputs::point_view(ui, app));
        }
        Step::Main => {
            summary_header(app, state, &mut child);
            if let Some(outcome) = &app.outcome {
                egui::ScrollArea::vertical()
                    .id_salt("craft_summary")
                    .show(&mut child, |ui| {
                        egui::ScrollArea::horizontal()
                            .id_salt("craft_summary_h")
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                            )
                            .show(ui, |ui| {
                                summary::summary(ui, outcome, &mut app.selected);
                            });
                    });
            } else {
                no_design(&mut child, p.text_weak);
            }
        }
        Step::Performance => {
            if let Some(outcome) = &app.outcome {
                curves::curves(&mut child, outcome);
            } else {
                no_design(&mut child, p.text_weak);
            }
        }
        Step::Plan => {
            if let Some(outcome) = &app.outcome {
                plan::plan_view(&mut child, outcome);
            } else {
                no_design(&mut child, p.text_weak);
            }
        }
        Step::Meridian => {
            if let Some(outcome) = &app.outcome {
                let before = app.session.inputs.meridian.clone();
                if meridian::meridian_view(
                    &mut child,
                    outcome,
                    &mut app.session.inputs.meridian,
                    &mut app.meridian_history,
                ) {
                    meridian_edit = Some((before, app.session.inputs.meridian.clone()));
                }
            } else {
                no_design(&mut child, p.text_weak);
            }
        }
        Step::Blade => {
            if let Some(outcome) = &app.outcome {
                let before = crate::blade_beta::BetaSnapshot::of(&app.session.inputs);
                if blade_beta::blade_beta_view(
                    &mut child,
                    outcome,
                    &mut app.session.inputs,
                    &mut app.beta_history,
                ) {
                    blade_edit = Some((
                        before,
                        crate::blade_beta::BetaSnapshot::of(&app.session.inputs),
                    ));
                }
            } else {
                no_design(&mut child, p.text_weak);
            }
        }
    }
    if let Some((before, after)) = meridian_edit {
        app.session.inputs.meridian = before;
        match serde_json::to_value(&after) {
            Ok(value) => {
                if let Err(error) = commands::execute(
                    app,
                    "input.set_meridian",
                    serde_json::json!({ "meridian": value }),
                ) {
                    state.status = Some(error);
                }
            }
            Err(error) => state.status = Some(format!("No se pudo guardar el meridiano: {error}")),
        }
    }
    if let Some((before, after)) = blade_edit {
        before.apply(&mut app.session.inputs);
        if let Err(error) = commands::execute(
            app,
            "input.set_blade",
            serde_json::json!({
                "bow1": after.bow1,
                "bow2": after.bow2,
                "incidence": after.incidence,
                "beta2": after.beta2,
            }),
        ) {
            state.status = Some(error);
        }
    }
}

fn no_design(ui: &mut egui::Ui, color: Color32) {
    ui.add_space(18.0);
    ui.label(RichText::new("Sin diseño todavía.").strong());
    ui.label(RichText::new("Escribe el punto de diseño y pulsa «Generar diseño».").color(color));
}

fn summary_header(app: &mut App, state: &mut State, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Dimensiones principales").strong().size(12.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(egui::Button::new(RichText::new("Informe").size(9.0)).frame(false))
                .clicked()
            {
                run(app, state, "app.report", serde_json::json!({}));
            }
            if ui
                .add(egui::Button::new(RichText::new("Ver curvas →").size(9.0)).frame(false))
                .clicked()
            {
                go(app, state, Step::Performance);
            }
        });
    });
    ui.separator();
}

/// El camino corto: punto → revisar → generar, siempre a la vista.
fn flow_banner(app: &mut App, state: &mut State, ui: &mut egui::Ui) {
    let p = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        let point = ui.selectable_label(
            app.step == Step::Point,
            RichText::new("1 · Punto").size(10.0),
        );
        if point.clicked() {
            go(app, state, Step::Point);
        }
        ui.label(RichText::new("→").size(10.0).color(p.text_weak));
        let review = ui.selectable_label(
            app.step == Step::Main,
            RichText::new("2 · Revisar").size(10.0),
        );
        if review.clicked() {
            go(app, state, Step::Main);
        }
        ui.label(RichText::new("→").size(10.0).color(p.text_weak));
        if ui
            .add(egui::Button::new(RichText::new("3 · Generar").size(10.0)).frame(false))
            .on_hover_text("Calcular el diseño completo")
            .clicked()
        {
            generate(app, state);
        }
        if app.outcome.is_some() {
            kit::pill(ui, "Vista previa en vivo", p.ok);
        }
        if ui.available_width() > 180.0 {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Generar diseño →").strong().size(10.0))
                            .fill(p.accent)
                            .corner_radius(6.0),
                    )
                    .clicked()
                {
                    generate(app, state);
                }
            });
        }
    });
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);
}

fn selection_bar(ui: &mut egui::Ui, view: Rect, content: Rect) {
    let width = 300.0;
    let rect = Rect::from_min_size(
        pos2(content.center().x - width / 2.0, view.top() + 10.0),
        vec2(width, 28.0),
    );
    kit::floating(ui, rect, |ui| {
        let p = theme::palette(ui.ctx());
        ui.label(RichText::new("Seleccionar:").size(9.5).color(p.text_weak));
        ui.label(RichText::new("parámetro ▾").size(10.0));
        ui.separator();
        ui.label(RichText::new("☐ Caja").size(9.5).color(p.text_weak));
    });
}

fn nav_bar(ui: &mut egui::Ui, state: &mut State, content: Rect) {
    let width = 300.0;
    let rect = Rect::from_min_size(
        pos2(content.center().x - width / 2.0, content.bottom() + 10.0),
        vec2(width, 28.0),
    );
    kit::floating(ui, rect, |ui| {
        for (icon, tip) in [
            (regular::HAND, "Mover"),
            (regular::MAGNIFYING_GLASS, "Zoom"),
            (regular::CORNERS_OUT, "Ajustar"),
            (regular::HOUSE, "Inicio"),
        ] {
            if kit::icon_button(ui, icon, tip).clicked() {
                state.status = Some(format!("{tip}: Fase 2"));
            }
        }
        ui.separator();
        ui.label(
            RichText::new("Estilo ▾")
                .size(9.0)
                .color(theme::palette(ui.ctx()).text_weak),
        );
    });
}

/// Cuánto ocupa la tarjeta contextual de la derecha, si toca mostrarla.
fn context_card_height(app: &App, view_height: f32) -> Option<f32> {
    if app.step == Step::Point {
        return None;
    }
    let max = (view_height - 140.0).max(150.0);
    if app.step == Step::Performance && app.outcome.is_some() {
        Some((view_height * 0.32).clamp(160.0, 230.0).min(max))
    } else {
        Some((view_height * 0.42).clamp(250.0, 286.0).min(max))
    }
}

/// La tarjeta contextual: el punto de diseño mientras miras otra vista, o
/// los controles de resultados cuando estás en Prestaciones.
fn context_card(app: &mut App, ui: &mut egui::Ui, state: &mut State, view: Rect, height: f32) {
    let p = theme::palette(ui.ctx());
    let rect = Rect::from_min_size(
        pos2(view.right() - 318.0, view.top() + 8.0),
        vec2(310.0, height),
    );
    let point = app.step != Step::Performance;
    let title = if point {
        "PUNTO DE DISEÑO"
    } else {
        "RESULTADOS"
    };
    kit::card(ui, rect, |ui| {
        ui.label(RichText::new(title).size(9.0).strong().color(p.text_weak));
        ui.add_space(3.0);
        ui.separator();
        let reserve = if point { 86.0 } else { 54.0 };
        egui::ScrollArea::vertical()
            .id_salt("craft_context")
            .max_height((height - reserve).max(50.0))
            .show(ui, |ui| {
                if point {
                    point_fields(app, ui, height > 260.0);
                } else {
                    results_contents(app, ui, state);
                }
            });
        if point {
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Generar diseño").strong())
                            .fill(p.accent)
                            .corner_radius(6.0),
                    )
                    .clicked()
                {
                    generate(app, state);
                }
                if ui
                    .add(egui::Button::new(RichText::new("Punto completo").size(9.0)).frame(false))
                    .clicked()
                {
                    go(app, state, Step::Point);
                }
            });
        }
    });
}

fn point_fields(app: &mut App, ui: &mut egui::Ui, tall: bool) {
    wizard_box(ui, app, Field::Q, "Caudal Q", "120 m3/h");
    wizard_box(ui, app, Field::H, "Altura H", "45 m");
    wizard_box(ui, app, Field::N, "Velocidad n", "2900 rpm");
    if tall {
        wizard_box(ui, app, Field::Npsha, "NPSHa (opcional)", "15 m");
        wizard_box(ui, app, Field::Temperature, "Temperatura, °C", "20");
    }
}

fn results_contents(app: &mut App, ui: &mut egui::Ui, state: &mut State) {
    let p = theme::palette(ui.ctx());
    for figure in ribbon::key_figures(app.outcome.as_ref()) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(figure.label).size(9.5).color(p.text_weak));
            ui.label(RichText::new(figure.value).size(10.5).strong());
        });
    }
    ui.add_space(3.0);
    ui.label(
        RichText::new("Curvas preliminares; el banco las cierra.")
            .size(8.5)
            .color(p.text_weak),
    );
    ui.add_space(4.0);
    if ui
        .add(egui::Button::new(
            RichText::new("Exportar informe").size(9.5),
        ))
        .clicked()
    {
        run(app, state, "file.export_report", serde_json::json!({}));
    }
    if ui
        .add(egui::Button::new(
            RichText::new("Exportar geometría").size(9.5),
        ))
        .clicked()
    {
        run(app, state, "file.export_geometry", serde_json::json!({}));
    }
    if ui
        .add(egui::Button::new(RichText::new("Ver curvas").size(9.5)).frame(false))
        .clicked()
    {
        go(app, state, Step::Performance);
    }
}

// ---------------------------------------------------------------- inspector

fn inspector(app: &mut App, ui: &mut egui::Ui, state: &mut State, view: Rect, top: f32) {
    let p = theme::palette(ui.ctx());
    let offset = if top > 0.0 { top + 8.0 } else { 0.0 };
    let rect = Rect::from_min_size(
        pos2(view.right() - 318.0, view.top() + 8.0 + offset),
        vec2(310.0, (view.height() - 16.0 - offset).max(80.0)),
    );
    let mut generate_clicked = false;
    kit::card(ui, rect, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("INSPECTOR")
                    .size(9.0)
                    .strong()
                    .color(p.text_weak),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(RichText::new(regular::X).size(10.0)).frame(false))
                    .on_hover_text("Ocultar el inspector")
                    .clicked()
                {
                    state.show_inspector = false;
                }
            });
        });
        ui.add_space(3.0);
        let Some(outcome) = &app.outcome else {
            ui.label(RichText::new("Todavía no hay diseño.").strong());
            ui.label(
                RichText::new("Escribe el punto y genera el diseño para ver la fórmula y la fuente de cada cifra.")
                    .size(9.5)
                    .color(p.text_weak),
            );
            ui.add_space(6.0);
            if ui
                .add(
                    egui::Button::new(RichText::new("▶  Generar diseño").strong())
                        .fill(p.accent)
                        .corner_radius(6.0),
                )
                .clicked()
            {
                generate_clicked = true;
            }
            return;
        };
        let all = summary::rows(outcome);
        let Some(row) = all
            .iter()
            .flat_map(|(_, group)| group.iter())
            .find(|row| row.key == app.selected)
        else {
            ui.label(
                RichText::new("Elige una cifra en el resumen o en la leyenda.")
                    .size(10.0)
                    .color(p.text_weak),
            );
            return;
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(row.label).size(10.0).color(p.text_weak));
            kit::pill(ui, "Auto", p.accent);
        });
        ui.label(RichText::new(&row.value).size(24.0).strong());
        let Some(id) = row.formula else {
            ui.label(
                RichText::new("Selección por tabla de nq; sin fórmula.")
                    .size(9.5)
                    .color(p.text_weak),
            );
            return;
        };
        let Some(spec) = app.registry.get(id) else {
            return;
        };
        ui.add_space(4.0);
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("craft_inspector")
            .max_height((rect.height() - 150.0).max(100.0))
            .show(ui, |ui| {
                ui.label(RichText::new(&spec.title).strong());
                ui.label(RichText::new(id).monospace().size(9.5).color(p.text_weak));
                if let Some(expression) = spec.expr.get("value") {
                    ui.add_space(4.0);
                    ui.label(RichText::new(expression).monospace().size(10.5));
                }
                ui.add_space(6.0);
                egui::Grid::new("craft_formula")
                    .num_columns(2)
                    .spacing([8.0, 3.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Validación").size(9.5).color(p.text_weak));
                        ui.label(format!("{:?}", spec.validation));
                        ui.end_row();
                        ui.label(RichText::new("Unidades").size(9.5).color(p.text_weak));
                        ui.label(&spec.units);
                        ui.end_row();
                        ui.label(RichText::new("Rango").size(9.5).color(p.text_weak));
                        ui.label(&spec.range);
                        ui.end_row();
                        for (name, unit) in &spec.inputs {
                            ui.label(RichText::new("Entrada").size(9.5).color(p.text_weak));
                            ui.label(format!("{name} [{unit}]"));
                            ui.end_row();
                        }
                    });
                ui.add_space(6.0);
                ui.label(RichText::new("Fuente").size(9.5).color(p.text_weak));
                ui.label(RichText::new(&spec.source).size(9.5));
                if let Some(notes) = spec
                    .notes
                    .as_ref()
                    .and_then(|notes| notes.assumptions.as_ref())
                {
                    ui.add_space(4.0);
                    ui.label(RichText::new("Supuestos").size(9.5).color(p.text_weak));
                    ui.label(RichText::new(notes).size(9.5));
                }
            });
        ui.add_space(4.0);
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Editar").size(10.0)).clicked() {
                state.status = Some(format!("Editar {id}: Fase 2"));
            }
            if ui
                .button(RichText::new("Fijar a mano").size(10.0))
                .clicked()
            {
                state.status = Some("Los valores a mano se editan en el punto de diseño".into());
            }
        });
    });
    if generate_clicked {
        generate(app, state);
    }
}

/// Un campo del asistente, con su error debajo.
fn wizard_box(ui: &mut egui::Ui, app: &mut App, field: Field, label: &str, hint: &str) {
    let p = theme::palette(ui.ctx());
    ui.label(RichText::new(label).size(10.0).color(p.text_weak));
    let value = match field {
        Field::Q => &mut app.session.inputs.q,
        Field::H => &mut app.session.inputs.h,
        Field::N => &mut app.session.inputs.n,
        Field::Npsha => &mut app.session.inputs.npsha,
        Field::Temperature => &mut app.session.inputs.temperature_c,
        _ => return,
    };
    let changed = egui::Frame::new()
        .fill(p.paper)
        .stroke(Stroke::new(1.0, p.grid))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(value)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY)
                    .font(FontId::proportional(11.5)),
            )
            .changed()
        })
        .inner;
    if changed {
        app.session.edited();
        app.recompute();
    }
    if let Some(error) = inputs::error_of(&app.errors, field) {
        ui.label(RichText::new(error).size(9.0).color(p.error));
    }
}

/// Asistente de tres pasos: punto, revisar y generar.
fn wizard(app: &mut App, ui: &mut egui::Ui, state: &mut State) {
    if !state.wizard_open {
        return;
    }
    let p = theme::palette(ui.ctx());
    let mut close = false;
    let mut next = false;
    let mut back = false;
    let mut generate_now = false;
    let mut go_step = None;
    let response = egui::Modal::new(egui::Id::unique("craft_wizard")).show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Diseñar desde cero").size(16.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Cerrar").clicked() {
                    close = true;
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (number, label) in [(1, "Punto"), (2, "Revisar"), (3, "Generar")] {
                let active = state.wizard_step == number;
                let ready = number == 1
                    || (number >= 2 && app.outcome.is_some())
                    || (number == 3 && app.outcome.is_some());
                let response = ui
                    .add_enabled_ui(ready, |ui| {
                        ui.selectable_label(
                            active,
                            RichText::new(format!("{number} · {label}")).size(10.0),
                        )
                    })
                    .inner;
                if response.clicked() {
                    state.wizard_step = number;
                }
            }
        });
        ui.separator();
        match state.wizard_step {
            1 => {
                wizard_box(ui, app, Field::Q, "Caudal Q", "120 m3/h");
                wizard_box(ui, app, Field::H, "Altura H", "45 m");
                wizard_box(ui, app, Field::N, "Velocidad n", "2900 rpm");
                wizard_box(ui, app, Field::Npsha, "NPSHa (opcional)", "15 m");
                wizard_box(
                    ui,
                    app,
                    Field::Temperature,
                    "Temperatura del agua, °C",
                    "20",
                );
                ui.add_space(4.0);
                let valid = app.outcome.is_some() && app.errors.is_empty() && !app.stale();
                if !valid {
                    ui.label(
                        RichText::new("Corrige los campos marcados para continuar.")
                            .size(9.5)
                            .color(p.error),
                    );
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancelar").clicked() {
                        close = true;
                    }
                    if ui
                        .add_enabled(
                            valid,
                            egui::Button::new(RichText::new("Siguiente →").strong()),
                        )
                        .clicked()
                    {
                        next = true;
                    }
                });
            }
            2 => {
                ui.label(RichText::new("Revisa la propuesta").strong());
                ui.add_space(4.0);
                for figure in ribbon::key_figures(app.outcome.as_ref()) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(figure.label).size(10.0).color(p.text_weak));
                        ui.label(RichText::new(figure.value).size(11.0).strong());
                    });
                }
                ui.add_space(4.0);
                kit::pill(ui, "Auto", p.accent);
                ui.label(
                    RichText::new(
                        "HMFlow propone estos valores; puedes cambiarlos en el punto de diseño.",
                    )
                    .size(9.0)
                    .color(p.text_weak),
                );
                if !app.errors.is_empty() {
                    ui.label(
                        RichText::new("Hay campos que corregir antes de generar.")
                            .size(9.5)
                            .color(p.error),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("← Atrás").clicked() {
                        back = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Generar diseño").strong())
                                .fill(p.accent),
                        )
                        .clicked()
                    {
                        generate_now = true;
                    }
                });
            }
            _ => {
                ui.label(RichText::new("Diseño generado").strong());
                ui.add_space(4.0);
                for figure in ribbon::key_figures(app.outcome.as_ref()) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(figure.label).size(10.0).color(p.text_weak));
                        ui.label(RichText::new(figure.value).size(11.0).strong());
                    });
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Siguiente: revisa las dimensiones o abre el meridiano.")
                        .size(9.0)
                        .color(p.text_weak),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Revisar dimensiones").clicked() {
                        go_step = Some(Step::Main);
                    }
                    if ui.button("Meridiano").clicked() {
                        go_step = Some(Step::Meridian);
                    }
                    if ui.button("Cerrar").clicked() {
                        close = true;
                    }
                });
            }
        }
    });
    if response.should_close() {
        close = true;
    }
    if close {
        state.wizard_open = false;
    }
    if back {
        state.wizard_step = 1;
    }
    if next {
        state.wizard_step = 2;
    }
    if generate_now {
        generate(app, state);
        let ok = app.outcome.is_some() && app.errors.is_empty() && !app.stale();
        if ok {
            state.wizard_step = 3;
        }
    }
    if let Some(step) = go_step {
        state.wizard_open = false;
        go(app, state, step);
    }
}

/// Vista previa del informe: lee el mismo JSON que se exporta.
fn report(app: &mut App, ui: &mut egui::Ui, state: &mut State) {
    if !state.report_open {
        return;
    }
    let p = theme::palette(ui.ctx());
    let mut close = false;
    let mut export = false;
    let mut copy = false;
    let json = app.session.export_json();
    let report: Result<serde_json::Value, String> = match &json {
        Ok(text) => serde_json::from_str(text).map_err(|error| error.to_string()),
        Err(error) => Err(error.clone()),
    };
    let title = app.session.project_name();
    let response = egui::Modal::new(egui::Id::unique("craft_report")).show(ui.ctx(), |ui| {
        ui.set_width(760.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Informe").size(16.0).strong());
            ui.label(RichText::new(title.clone()).size(10.0).color(p.text_weak));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Cerrar").clicked() {
                    close = true;
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("craft_report_scroll")
            .max_height(560.0)
            .show(ui, |ui| match &report {
                Ok(report) => report_contents(ui, report),
                Err(error) => {
                    ui.label(
                        RichText::new("No se pudo armar el informe.")
                            .strong()
                            .color(p.error),
                    );
                    ui.label(RichText::new(error).size(10.0).color(p.text_weak));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Corrige el punto de diseño y vuelve a intentarlo.")
                            .size(9.5)
                            .color(p.text_weak),
                    );
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new(RichText::new("Exportar informe").strong())
                        .fill(p.accent)
                        .corner_radius(6.0),
                )
                .clicked()
            {
                export = true;
            }
            if ui.button("Copiar JSON").clicked() {
                copy = true;
            }
        });
    });
    if response.should_close() {
        close = true;
    }
    if copy && let Ok(text) = &json {
        ui.ctx().copy_text(text.clone());
        state.status = Some("Informe copiado al portapapeles".to_string());
    }
    if export {
        run(app, state, "file.export_report", serde_json::json!({}));
    }
    if close {
        state.report_open = false;
    }
}

fn report_contents(ui: &mut egui::Ui, report: &serde_json::Value) {
    let p = theme::palette(ui.ctx());
    if let Some(method) = report.get("method").and_then(serde_json::Value::as_str) {
        ui.label(
            RichText::new(format!("Método {method}"))
                .size(9.5)
                .color(p.text_weak),
        );
    }
    report_map(ui, "Punto de operación", report.get("input"));
    report_map(ui, "Selecciones", report.get("selection"));
    report_map(ui, "Resultados", report.get("results"));
    if let Some(curve) = report.get("curve").and_then(serde_json::Value::as_array) {
        ui.add_space(4.0);
        ui.label(RichText::new("Curva").strong().size(10.0));
        ui.label(
            RichText::new(format!("{} puntos", curve.len()))
                .size(9.5)
                .color(p.text_weak),
        );
    }
    ui.add_space(4.0);
    ui.label(RichText::new("Diagnósticos").strong().size(10.0));
    let empty = report
        .get("diagnostics")
        .and_then(serde_json::Value::as_array)
        .is_none_or(|items| items.is_empty());
    if empty {
        ui.label(RichText::new("Sin avisos.").size(9.5).color(p.ok));
    } else if let Some(items) = report
        .get("diagnostics")
        .and_then(serde_json::Value::as_array)
    {
        for item in items {
            let code = item
                .get("code")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let message = item
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            ui.label(
                RichText::new(format!("{code}  {message}"))
                    .size(9.5)
                    .color(p.text),
            );
        }
    }
}

fn report_map(ui: &mut egui::Ui, title: &str, value: Option<&serde_json::Value>) {
    let Some(map) = value.and_then(serde_json::Value::as_object) else {
        return;
    };
    if map.is_empty() {
        return;
    }
    let p = theme::palette(ui.ctx());
    ui.add_space(4.0);
    ui.label(RichText::new(title).strong().size(10.0));
    egui::Grid::new(ui.scope_id().with(title))
        .num_columns(4)
        .spacing([8.0, 2.0])
        .show(ui, |ui| {
            let items: Vec<_> = map.iter().collect();
            for (index, (key, measure)) in items.iter().enumerate() {
                ui.label(RichText::new(*key).size(9.0).color(p.text_weak));
                ui.label(RichText::new(measure_text(measure)).size(9.5));
                if index % 2 == 1 {
                    ui.end_row();
                }
            }
            if items.len() % 2 == 1 {
                ui.end_row();
            }
        });
}

fn measure_text(measure: &serde_json::Value) -> String {
    let Some(value) = measure.get("value").and_then(serde_json::Value::as_f64) else {
        return "—".to_string();
    };
    let unit = measure
        .get("unit")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    match unit {
        "m" if value.abs() < 1.0 => format!("{:.2} mm", value * 1000.0),
        "m" => format!("{value:.3} m"),
        "m3/s" => format!("{:.2} m³/h", value * 3600.0),
        "m2" => format!("{:.1} mm²", value * 1e6),
        "1/s" => format!("{:.0} rpm", value * 60.0),
        "W" => format!("{:.2} kW", value / 1000.0),
        "Pa" => format!("{:.2} MPa", value / 1e6),
        "rad" => format!("{:.2}°", value.to_degrees()),
        "1" => format!("{value:.4}"),
        _ => format!("{value:.4} {unit}"),
    }
}

/// Todos los avisos, con su paso y su código.
fn diagnostics(app: &mut App, ui: &mut egui::Ui, state: &mut State) {
    if !state.diagnostics_open {
        return;
    }
    let p = theme::palette(ui.ctx());
    let diagnostics: Vec<hm_core::Diagnostic> = app
        .step_diagnostics()
        .map(|items| items.to_vec())
        .unwrap_or_default();
    let field_errors = app.errors.clone();
    let migration = app.session.migration_note();
    let panel_notice = app.session.panel_notice().map(str::to_string);
    let reselect_hint = app
        .outcome
        .as_ref()
        .is_some_and(|outcome| outcome.reselect_hint);
    let mut close = false;
    let mut go_step = None;
    let mut recalc = false;
    let mut reselect = false;
    let total = diagnostics.len() + field_errors.len();
    let response = egui::Modal::new(egui::Id::unique("craft_diagnostics")).show(ui.ctx(), |ui| {
        ui.set_width(620.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Diagnósticos").size(16.0).strong());
            ui.label(
                RichText::new(format!("{total} diagnósticos"))
                    .size(10.0)
                    .color(p.text_weak),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Cerrar").clicked() {
                    close = true;
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("craft_diagnostics_scroll")
            .max_height(500.0)
            .show(ui, |ui| {
                if let Some(note) = &migration {
                    ui.label(RichText::new(note).size(9.5).color(p.warn));
                }
                if let Some(notice) = &panel_notice {
                    ui.label(RichText::new(notice).size(9.5).color(p.error));
                }
                if reselect_hint {
                    ui.label(
                        RichText::new(crate::model::RESELECT_HINT)
                            .size(9.5)
                            .color(p.warn),
                    );
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Reelegir con el motor").strong())
                                .fill(p.accent_soft)
                                .corner_radius(6.0),
                        )
                        .clicked()
                    {
                        reselect = true;
                    }
                    ui.separator();
                }
                if total == 0 {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("{}  Sin avisos", icons::OK))
                            .color(p.ok)
                            .strong(),
                    );
                    ui.label(
                        RichText::new("El diseño está limpio con las entradas actuales.")
                            .size(9.5)
                            .color(p.text_weak),
                    );
                    return;
                }
                for diagnostic in &diagnostics {
                    let (icon, color) = if diagnostic.is_error() {
                        (icons::ERROR, p.error)
                    } else if diagnostic.severity == hm_core::Severity::Warning {
                        (icons::WARNING, p.warn)
                    } else {
                        (icons::INFO, p.text_weak)
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon).color(color));
                        ui.label(
                            RichText::new(&diagnostic.code)
                                .monospace()
                                .size(9.0)
                                .color(p.text_weak),
                        );
                    });
                    ui.label(RichText::new(&diagnostic.message).size(10.0));
                    if let Some(hint) = &diagnostic.hint {
                        ui.label(RichText::new(hint).size(9.0).color(p.text_weak));
                    }
                    if ui
                        .add(egui::Button::new(RichText::new("Ir al paso").size(9.0)).frame(false))
                        .clicked()
                    {
                        go_step = Some(step_of_code(&diagnostic.code));
                    }
                    ui.separator();
                }
                for (field, message) in &field_errors {
                    ui.label(
                        RichText::new(format!("{field:?}: {message}"))
                            .size(9.5)
                            .color(p.error),
                    );
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Corregir el punto").size(9.0))
                                .frame(false),
                        )
                        .clicked()
                    {
                        go_step = Some(Step::Point);
                    }
                    ui.separator();
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Recalcular").clicked() {
                recalc = true;
            }
            ui.label(
                RichText::new("Los avisos de campo se corrigen en el punto de diseño.")
                    .size(8.5)
                    .color(p.text_weak),
            );
        });
    });
    if response.should_close() {
        close = true;
    }
    if let Some(step) = go_step {
        state.diagnostics_open = false;
        go(app, state, step);
    }
    if recalc {
        state.diagnostics_open = false;
        generate(app, state);
    }
    if reselect {
        state.diagnostics_open = false;
        run(app, state, "design.reselect", serde_json::json!({}));
    }
    if close {
        state.diagnostics_open = false;
    }
}

// ---------------------------------------------------------------- inicio

fn home_card(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    button: &str,
    action: Act,
    act: &mut Option<Act>,
) {
    let p = theme::palette(ui.ctx());
    egui::Frame::new()
        .fill(p.paper)
        .stroke(Stroke::new(1.0, p.grid))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(180.0);
            ui.set_min_height(112.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).strong().size(12.0));
                ui.add_space(4.0);
                ui.label(RichText::new(description).size(9.5).color(p.text_weak));
                ui.add_space(8.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new(button).size(10.0))
                            .fill(p.accent_soft)
                            .corner_radius(6.0),
                    )
                    .clicked()
                {
                    *act = Some(action);
                }
            });
        });
    ui.add_space(8.0);
}

fn home_page(app: &mut App, ui: &mut egui::Ui, state: &mut State, content: Rect) {
    let p = theme::palette(ui.ctx());
    let mut act = None;
    let mut open_recent: Option<String> = None;
    let mut recover = false;
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content.shrink(24.0))
            .layout(Layout::top_down(Align::Center)),
    );
    child.set_clip_rect(content);
    egui::ScrollArea::vertical()
        .id_salt("craft_home")
        .show(&mut child, |ui| {
            ui.add_space(24.0);
            ui.label(
                RichText::new("¿Qué bomba quieres diseñar?")
                    .size(24.0)
                    .strong(),
            );
            ui.label(
                RichText::new(
                    "Empieza por el punto de diseño. HMFlow propone las dimensiones y tú decides.",
                )
                .size(11.0)
                .color(p.text_weak),
            );
            ui.add_space(14.0);
            if app.recovery.is_some() {
                ui.allocate_ui_with_layout(
                    vec2(600.0, 88.0),
                    Layout::top_down(Align::Center),
                    |ui| {
                        egui::Frame::new()
                            .fill(p.warn.gamma_multiply(0.12))
                            .stroke(Stroke::new(1.0, p.warn))
                            .corner_radius(10.0)
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.label(RichText::new("Trabajo sin guardar").strong());
                                ui.label(
                                    RichText::new("Hay un autoguardado de la sesión anterior.")
                                        .size(9.5)
                                        .color(p.text_weak),
                                );
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("Recuperar").strong())
                                            .fill(p.warn.gamma_multiply(0.35))
                                            .corner_radius(6.0),
                                    )
                                    .clicked()
                                {
                                    recover = true;
                                }
                            });
                    },
                );
                ui.add_space(12.0);
            }
            ui.allocate_ui_with_layout(
                vec2(600.0, 160.0),
                Layout::left_to_right(Align::Min),
                |ui| {
                    for (title, description, button, action) in [
                        (
                            "Diseñar desde cero",
                            "Q, H, n, NPSHa y fluido. Cinco campos.",
                            "Empezar →",
                            Act::Wizard,
                        ),
                        (
                            "Abrir un proyecto",
                            "Un .hmf existente, con sus fórmulas y avisos.",
                            "Abrir →",
                            Act::Open,
                        ),
                        (
                            "Usar un ejemplo",
                            "Agua, 120 m³/h, 45 m, 2900 rpm.",
                            "Cargar →",
                            Act::Example("water"),
                        ),
                    ] {
                        home_card(ui, title, description, button, action, &mut act);
                    }
                },
            );
            ui.add_space(16.0);
            ui.label(RichText::new("Recientes").size(10.0).strong());
            let recent = app.prefs.recent.clone();
            if recent.is_empty() {
                ui.label(
                    RichText::new(
                        "Todavía no hay proyectos recientes. Abre uno o crea el primero.",
                    )
                    .size(9.5)
                    .color(p.text_weak),
                );
            } else {
                ui.allocate_ui_with_layout(
                    vec2(520.0, 190.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        for path in recent.iter().take(4) {
                            let file = std::path::Path::new(path);
                            let name = file
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.clone());
                            let folder = file
                                .parent()
                                .map(|parent| parent.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let row = egui::Frame::new()
                                .fill(p.paper)
                                .stroke(Stroke::new(1.0, p.grid))
                                .corner_radius(8.0)
                                .inner_margin(egui::Margin::symmetric(10, 5))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(regular::FILE_TEXT)
                                                .size(14.0)
                                                .color(p.accent),
                                        );
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(name).size(10.5).strong());
                                            ui.label(
                                                RichText::new(folder).size(8.5).color(p.text_weak),
                                            );
                                        });
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Abrir").size(9.0),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .clicked()
                                                {
                                                    open_recent = Some(path.clone());
                                                }
                                            },
                                        );
                                    });
                                });
                            row.response.on_hover_text(path);
                        }
                    },
                );
            }
            ui.add_space(18.0);
            ui.label(RichText::new("Plantillas").size(11.0).strong());
            ui.label(
                RichText::new("Un clic y el diseño queda generado.")
                    .size(9.5)
                    .color(p.text_weak),
            );
            ui.add_space(8.0);
            ui.allocate_ui_with_layout(
                vec2(600.0, 160.0),
                Layout::left_to_right(Align::Min),
                |ui| {
                    for (title, description, preset, button) in [
                        ("Agua caliente", "80 m³/h · 40 m · 80 °C", "hot", "Cargar →"),
                        (
                            "Caudal grande",
                            "300 m³/h · 30 m · 1450 rpm",
                            "large",
                            "Cargar →",
                        ),
                        (
                            "Altura alta",
                            "50 m³/h · 120 m · 2900 rpm",
                            "high",
                            "Cargar →",
                        ),
                    ] {
                        home_card(
                            ui,
                            title,
                            description,
                            button,
                            Act::Example(preset),
                            &mut act,
                        );
                    }
                },
            );
            ui.add_space(16.0);
            ui.label(
                RichText::new("Consejo: pulsa S o Cmd/Ctrl+K para buscar cualquier comando.")
                    .size(9.0)
                    .color(p.text_weak),
            );
        });
    if let Some(path) = open_recent {
        run(app, state, "file.open", serde_json::json!({ "path": path }));
    }
    if recover {
        run(app, state, "app.recover", serde_json::json!({}));
    }
    apply(app, state, ui.ctx(), act);
}

// ---------------------------------------------------------------- pie

fn footer(app: &mut App, ui: &mut egui::Ui, state: &mut State) {
    let p = theme::palette(ui.ctx());
    egui::Panel::bottom("craft_footer")
        .exact_size(30.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(p.paper)
                .inner_margin(egui::Margin::symmetric(10, 3)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new(">").monospace().size(11.0).color(p.text_weak));
                let response = ui.add(
                    egui::TextEdit::singleline(&mut state.command)
                        .hint_text("Escribe un comando… (S para buscar)")
                        .desired_width(430.0)
                        .font(FontId::proportional(10.5)),
                );
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    run_command(app, state);
                }
                ui.separator();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(status_line(app, state))
                            .size(9.5)
                            .color(p.text_weak),
                    )
                    .on_hover_text(format!(
                        "Motor {} · {} fórmulas",
                        hm_engine::METHOD,
                        app.registry.len()
                    ));
                });
            });
        });
}

fn status_line(app: &App, state: &State) -> String {
    if let Some(status) = &state.status {
        return status.clone();
    }
    if state.home {
        return "Inicio · elige una opción para empezar".into();
    }
    let Some(outcome) = &app.outcome else {
        return "Sin diseño".into();
    };
    let figures = ribbon::key_figures(Some(outcome));
    let mut line = figures
        .iter()
        .map(|figure| format!("{} {}", figure.label, figure.value))
        .collect::<Vec<_>>()
        .join(" · ");
    let warnings = outcome
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == hm_core::Severity::Warning)
        .count();
    let errors = outcome
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.is_error())
        .count();
    let infos = outcome
        .diagnostics
        .iter()
        .filter(|diagnostic| {
            !diagnostic.is_error() && diagnostic.severity != hm_core::Severity::Warning
        })
        .count();
    line.push_str(&format!(
        " · {errors} errores · {warnings} avisos · {infos} notas"
    ));
    line.push_str(&format!(" · {}", state.units));
    line
}

fn run_command(app: &mut App, state: &mut State) {
    let command = state.command.trim().to_lowercase();
    state.command.clear();
    match command.as_str() {
        "" => {}
        "generar" | "generar diseño" | "generate" => generate(app, state),
        "punto" => go(app, state, Step::Point),
        "dimensiones" | "resumen" => go(app, state, Step::Main),
        "meridiano" => go(app, state, Step::Meridian),
        "alabe" | "álabe" => go(app, state, Step::Blade),
        "planta" => go(app, state, Step::Plan),
        "curvas" | "prestaciones" => go(app, state, Step::Performance),
        "guardar" => run(app, state, "file.save", serde_json::json!({})),
        "abrir" => run(app, state, "file.open", serde_json::json!({})),
        "nuevo" => run(app, state, "file.new", serde_json::json!({})),
        "deshacer" => run(app, state, "edit.undo", serde_json::json!({})),
        "rehacer" => run(app, state, "edit.redo", serde_json::json!({})),
        "inicio" => run(app, state, "view.home", serde_json::json!({})),
        "exportar" | "informe" => run(app, state, "file.export_report", serde_json::json!({})),
        "geometria" | "geometría" => {
            run(app, state, "file.export_geometry", serde_json::json!({}))
        }
        other => state.status = Some(format!("No entiendo «{other}»")),
    }
}

fn timeline(app: &mut App, ui: &mut egui::Ui, state: &mut State) {
    let p = theme::palette(ui.ctx());
    egui::Panel::bottom("craft_timeline")
        .exact_size(40.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(p.background)
                .inner_margin(egui::Margin::symmetric(10, 4)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                if kit::icon_button(ui, icons::UNDO, "Deshacer").clicked() {
                    run(app, state, "edit.undo", serde_json::json!({}));
                }
                if kit::icon_button(ui, icons::REDO, "Rehacer").clicked() {
                    run(app, state, "edit.redo", serde_json::json!({}));
                }
                ui.separator();
                let items = app.journal.items();
                let cursor = app.journal.cursor();
                if items.is_empty() {
                    ui.label(
                        RichText::new("Sin comandos todavía")
                            .size(9.0)
                            .color(p.text_weak),
                    );
                } else {
                    egui::ScrollArea::horizontal()
                        .id_salt("craft_timeline_scroll")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .max_height(26.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let mut clicked = None;
                                for item in &items {
                                    if item.index == cursor {
                                        ui.label(RichText::new("│").size(12.0).color(p.accent));
                                    }
                                    let done = item.index < cursor;
                                    let label = if item.count > 1 {
                                        format!("{} ×{}", item.label, item.count)
                                    } else {
                                        item.label.clone()
                                    };
                                    let response = ui.add(
                                        egui::Button::new(RichText::new(label).size(8.5))
                                            .frame(false)
                                            .fill(if done {
                                                p.accent_soft.gamma_multiply(0.55)
                                            } else {
                                                Color32::TRANSPARENT
                                            })
                                            .corner_radius(4.0),
                                    );
                                    if response.clicked() {
                                        clicked = Some(item.index);
                                    }
                                }
                                if cursor == items.len() {
                                    ui.label(RichText::new("│").size(12.0).color(p.accent));
                                }
                                if let Some(index) = clicked {
                                    let target = if index < app.journal.cursor() {
                                        index
                                    } else {
                                        index + 1
                                    };
                                    let result = if target < app.journal.cursor() {
                                        commands::undo_to(app, target)
                                    } else {
                                        commands::redo_to(app, target)
                                    };
                                    if let Err(error) = result {
                                        state.status = Some(error);
                                    }
                                }
                            });
                        });
                }
                ui.separator();
                ui.label(
                    RichText::new(format!("{} fórmulas", app.registry.len()))
                        .size(9.0)
                        .color(p.text_weak),
                );
            });
        });
}

// ---------------------------------------------------------------- acciones

fn apply(app: &mut App, state: &mut State, _ctx: &egui::Context, act: Option<Act>) {
    let Some(act) = act else { return };
    match act {
        Act::New => run(app, state, "file.new", serde_json::json!({})),
        Act::Open => run(app, state, "file.open", serde_json::json!({})),
        Act::Save => run(app, state, "file.save", serde_json::json!({})),
        Act::SaveAs => run(app, state, "file.save_as", serde_json::json!({})),
        Act::ExportReport => run(app, state, "file.export_report", serde_json::json!({})),
        Act::ExportGeometry => run(app, state, "file.export_geometry", serde_json::json!({})),
        Act::ExportMeridian => run(app, state, "file.export_meridian", serde_json::json!({})),
        Act::Generate => run(app, state, "design.generate", serde_json::json!({})),
        Act::Home => run(app, state, "view.home", serde_json::json!({})),
        Act::Search => run(app, state, "app.search", serde_json::json!({})),
        Act::Theme => run(app, state, "view.theme", serde_json::json!({})),
        Act::Settings => run(app, state, "app.settings", serde_json::json!({})),
        Act::Help => run(app, state, "app.help", serde_json::json!({})),
        Act::Example(preset) => run(
            app,
            state,
            "design.example",
            serde_json::json!({ "preset": preset }),
        ),
        Act::Wizard => run(app, state, "app.wizard", serde_json::json!({})),
        Act::Undo => run(app, state, "edit.undo", serde_json::json!({})),
        Act::Redo => run(app, state, "edit.redo", serde_json::json!({})),
    }
}

fn go(app: &mut App, state: &mut State, step: Step) {
    run(
        app,
        state,
        "view.step",
        serde_json::json!({ "step": step.id() }),
    );
}

fn generate(app: &mut App, state: &mut State) {
    run(app, state, "design.generate", serde_json::json!({}));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_with_a_step_round_trips() {
        for tab in Tab::ALL {
            if let Some(step) = tab.step() {
                assert_eq!(Tab::from_step(step), tab, "{tab:?}");
            }
        }
    }

    #[test]
    fn the_suggested_next_step_ends_at_performance() {
        let mut step = Step::Point;
        let mut seen = 0;
        while let Some(next) = next_step(step) {
            seen += 1;
            step = next;
        }
        assert_eq!(step, Step::Performance);
        assert_eq!(seen, 5);
    }

    #[test]
    fn search_without_a_query_returns_the_whole_catalogue() {
        assert_eq!(search("").len(), catalogue::ALL.len());
    }

    #[test]
    fn search_finds_by_label_and_panel() {
        assert!(
            search("meridiano")
                .iter()
                .any(|cap| cap.id == "ui.meridian.hub")
        );
        assert!(search("curvas").iter().any(|cap| cap.id == "ui.curves.h"));
        assert!(
            search("vista previa")
                .iter()
                .any(|cap| cap.id == "ui.report.preview")
        );
        assert!(search("zzzz").is_empty());
    }

    #[test]
    fn search_lists_ready_before_planned() {
        let hits = search("");
        let planned = hits
            .iter()
            .position(|cap| !cap.status.is_ready())
            .unwrap_or(hits.len());
        assert!(
            hits[..planned].iter().all(|cap| cap.status.is_ready()),
            "una entrada planificada aparece antes que una lista"
        );
    }

    #[test]
    fn opening_the_palette_resets_its_query() {
        let mut state = State {
            palette_query: "meridiano".into(),
            ..State::default()
        };
        state.open_palette();
        assert!(state.palette_open);
        assert!(state.palette_query.is_empty());
        assert!(state.palette_focus);
    }
}
