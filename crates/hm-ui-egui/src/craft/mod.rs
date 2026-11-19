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

use crate::model::Outcome;
use crate::steps::{Step, step_state, step_summary, step_tooltip};
use crate::theme;
use crate::{App, blade_beta, curves, icons, inputs, meridian, plan, ribbon, summary};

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
    pub command: String,
    pub status: Option<String>,
    pub focus_command: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tab: Tab::Punto,
            show_browser: true,
            show_inspector: true,
            home: true,
            command: String::new(),
            status: None,
            focus_command: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Punto,
    Dimensiones,
    Meridiano,
    Alabe,
    Planta,
    Prestaciones,
    Herramientas,
}

impl Tab {
    const ALL: [Tab; 7] = [
        Tab::Punto,
        Tab::Dimensiones,
        Tab::Meridiano,
        Tab::Alabe,
        Tab::Planta,
        Tab::Prestaciones,
        Tab::Herramientas,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::Punto => "Punto",
            Tab::Dimensiones => "Dimensiones",
            Tab::Meridiano => "Meridiano",
            Tab::Alabe => "Álabe",
            Tab::Planta => "Planta",
            Tab::Prestaciones => "Prestaciones",
            Tab::Herramientas => "Herramientas",
        }
    }

    fn step(self) -> Option<Step> {
        match self {
            Tab::Punto => Some(Step::Point),
            Tab::Dimensiones => Some(Step::Main),
            Tab::Meridiano => Some(Step::Meridian),
            Tab::Alabe => Some(Step::Blade),
            Tab::Planta => Some(Step::Plan),
            Tab::Prestaciones => Some(Step::Performance),
            Tab::Herramientas => None,
        }
    }

    fn from_step(step: Step) -> Self {
        match step {
            Step::Point => Tab::Punto,
            Step::Main => Tab::Dimensiones,
            Step::Meridian => Tab::Meridiano,
            Step::Blade => Tab::Alabe,
            Step::Plan => Tab::Planta,
            Step::Performance => Tab::Prestaciones,
        }
    }
}

#[derive(Clone, Copy)]
enum Act {
    New,
    Open,
    Save,
    Generate,
    Home,
    Search,
    Theme,
    Settings,
    Help,
    Example,
    Goto(Tab),
    Status(&'static str),
}

pub(crate) fn ui(app: &mut App, ui: &mut egui::Ui) {
    let mut state = std::mem::take(&mut app.craft);
    if std::env::var_os("HMF_TAB").is_some() {
        state.home = false;
    }
    state.tab = Tab::from_step(app.step);
    shell(app, ui, &mut state);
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
            if state.show_inspector && !state.home {
                inspector(app, ui, state, rect);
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
                });
                *ui.visuals_mut() = bar_visuals;
                if kit::bar_icon(ui, icons::SAVE, "Guardar (Cmd/Ctrl+S)").clicked() {
                    act = Some(Act::Save);
                }
                if kit::bar_icon(ui, icons::UNDO, "Deshacer").clicked() {
                    act = Some(Act::Status("Deshacer global: Fase 1"));
                }
                if kit::bar_icon(ui, icons::REDO, "Rehacer").clicked() {
                    act = Some(Act::Status("Rehacer global: Fase 1"));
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
    let mut act = None;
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
                workspace(ui, &mut act);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        for tab in Tab::ALL {
                            let selected = state.tab == tab;
                            if ui
                                .selectable_label(selected, RichText::new(tab.label()).size(11.0))
                                .clicked()
                            {
                                act = Some(Act::Goto(tab));
                            }
                        }
                    });
                    ui.add_space(2.0);
                    ui.separator();
                    if let Some(a) = panels(ui, state.tab) {
                        act = Some(a);
                    }
                });
            });
        });
    apply(app, state, ui.ctx(), act);
}

fn workspace(ui: &mut egui::Ui, act: &mut Option<Act>) {
    let p = theme::palette(ui.ctx());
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
                ui.label(RichText::new("DISEÑO").size(10.0).strong());
                ui.label(RichText::new("espacio ▾").size(8.5).color(p.text_weak));
                ui.add_space(2.0);
                if ui
                    .add(egui::Button::new(RichText::new("Preparar").size(8.5)).frame(false))
                    .clicked()
                {
                    *act = Some(Act::Status(
                        "Espacios: Preparar · Modelo · Análisis · Resultados",
                    ));
                }
            });
        });
}

fn panels(ui: &mut egui::Ui, tab: Tab) -> Option<Act> {
    let mut act = None;
    ui.horizontal(|ui| match tab {
        Tab::Punto => {
            act = group(
                ui,
                "Proyecto",
                &[
                    (icons::NEW, "Nuevo", true, Act::New),
                    (icons::OPEN, "Abrir", true, Act::Open),
                    (regular::LIGHTBULB, "Ejemplo", true, Act::Example),
                ],
            );
            act = act.or(group(
                ui,
                "Punto de diseño",
                &[
                    (regular::GAUGE, "Q", true, Act::Goto(Tab::Punto)),
                    (regular::RULER, "H", true, Act::Goto(Tab::Punto)),
                    (regular::ARROW_CLOCKWISE, "n", true, Act::Goto(Tab::Punto)),
                    (regular::WAVE_SINE, "NPSHa", true, Act::Goto(Tab::Punto)),
                ],
            ));
            act = act.or(group(
                ui,
                "Fluido",
                &[
                    (regular::DROP, "Agua", true, Act::Goto(Tab::Punto)),
                    (regular::THERMOMETER, "80 °C", true, Act::Goto(Tab::Punto)),
                ],
            ));
        }
        Tab::Dimensiones => {
            act = group(
                ui,
                "Diseño",
                &[
                    (regular::PLAY, "Generar", true, Act::Generate),
                    (
                        regular::LIST_DASHES,
                        "Resumen",
                        true,
                        Act::Goto(Tab::Dimensiones),
                    ),
                ],
            );
            act = act.or(group(
                ui,
                "Avanzado",
                &[
                    (
                        regular::SLIDERS,
                        "φ",
                        true,
                        Act::Status("φ se edita en el punto de diseño"),
                    ),
                    (
                        regular::COMPASS,
                        "β2",
                        true,
                        Act::Status("β2 se edita en el punto de diseño"),
                    ),
                    (
                        regular::CIRCLE,
                        "Z",
                        true,
                        Act::Status("Z se edita en el punto de diseño"),
                    ),
                ],
            ));
        }
        Tab::Meridiano => {
            act = group(
                ui,
                "Perfil",
                &[
                    (regular::CIRCLE, "Hub", true, Act::Goto(Tab::Meridiano)),
                    (
                        regular::CIRCLE_HALF,
                        "Shroud",
                        true,
                        Act::Goto(Tab::Meridiano),
                    ),
                    (
                        regular::ARROWS_OUT_LINE_VERTICAL,
                        "Bordes",
                        true,
                        Act::Goto(Tab::Meridiano),
                    ),
                ],
            );
            act = act.or(group(
                ui,
                "Editar",
                &[
                    (
                        icons::UNDO,
                        "Deshacer",
                        false,
                        Act::Status("Deshacer: en la vista"),
                    ),
                    (
                        icons::REDO,
                        "Rehacer",
                        false,
                        Act::Status("Rehacer: en la vista"),
                    ),
                ],
            ));
        }
        Tab::Alabe => {
            act = group(
                ui,
                "Álabe",
                &[
                    (regular::WAVE_SINE, "β(r)", true, Act::Goto(Tab::Alabe)),
                    (regular::RULER, "Espesor", true, Act::Goto(Tab::Alabe)),
                    (
                        regular::BEZIER_CURVE,
                        "Curvatura",
                        true,
                        Act::Goto(Tab::Alabe),
                    ),
                ],
            );
        }
        Tab::Planta => {
            act = group(
                ui,
                "Voluta",
                &[
                    (regular::CIRCLE, "Sección", true, Act::Goto(Tab::Planta)),
                    (
                        regular::ARROW_BEND_UP_RIGHT,
                        "Lengua",
                        true,
                        Act::Goto(Tab::Planta),
                    ),
                    (regular::ARROW_RIGHT, "Salida", true, Act::Goto(Tab::Planta)),
                ],
            );
        }
        Tab::Prestaciones => {
            act = group(
                ui,
                "Curvas",
                &[
                    (
                        regular::CHART_LINE,
                        "H(Q)",
                        true,
                        Act::Goto(Tab::Prestaciones),
                    ),
                    (
                        regular::CHART_LINE,
                        "η(Q)",
                        true,
                        Act::Goto(Tab::Prestaciones),
                    ),
                    (
                        regular::CHART_LINE,
                        "NPSHr(Q)",
                        true,
                        Act::Goto(Tab::Prestaciones),
                    ),
                    (
                        regular::CHART_LINE,
                        "P(Q)",
                        true,
                        Act::Goto(Tab::Prestaciones),
                    ),
                ],
            );
            act = act.or(group(
                ui,
                "Informe",
                &[
                    (
                        icons::EXPORT,
                        "Exportar",
                        true,
                        Act::Status("Informe: Fase 2"),
                    ),
                    (
                        regular::FILE_TEXT,
                        "Vista previa",
                        true,
                        Act::Status("Informe: Fase 2"),
                    ),
                ],
            ));
        }
        Tab::Herramientas => {
            act = group(
                ui,
                "Interfaz",
                &[
                    (icons::THEME_LIGHT, "Tema", true, Act::Theme),
                    (regular::RULER, "Unidades", true, Act::Settings),
                    (regular::QUESTION, "Ayuda", true, Act::Help),
                ],
            );
        }
    });
    act
}

fn group(ui: &mut egui::Ui, label: &str, buttons: &[(&str, &str, bool, Act)]) -> Option<Act> {
    let p = theme::palette(ui.ctx());
    let mut clicked = None;
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            for (icon, text, enabled, act) in buttons {
                if kit::ribbon_button(ui, icon, text, *enabled).clicked() {
                    clicked = Some(*act);
                }
            }
        });
        ui.label(RichText::new(label).size(8.5).color(p.text_weak));
    });
    clicked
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
                for step in Step::ALL {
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
                    ui.painter().text(
                        pos2(row.left() + 26.0, row.top() + 5.0),
                        Align2::LEFT_TOP,
                        step.title(),
                        FontId::proportional(11.5),
                        p.text,
                    );
                    ui.painter().text(
                        pos2(row.left() + 26.0, row.top() + 21.0),
                        Align2::LEFT_TOP,
                        &summary,
                        FontId::proportional(9.0),
                        p.text_weak,
                    );
                    response.clone().on_hover_text(step_tooltip(step, &health));
                    if response.clicked() {
                        app.step = step;
                        state.tab = Tab::from_step(step);
                        state.home = false;
                    }
                    if selected {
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
    let mut edited = false;
    match app.step {
        Step::Point => {
            egui::ScrollArea::vertical()
                .id_salt("craft_point")
                .show(&mut child, |ui| inputs::point_view(ui, app));
        }
        Step::Main => {
            if let Some(outcome) = &app.outcome {
                egui::ScrollArea::vertical()
                    .id_salt("craft_summary")
                    .show(&mut child, |ui| {
                        summary::summary(ui, outcome, &mut app.selected);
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
                edited = meridian::meridian_view(
                    &mut child,
                    outcome,
                    &mut app.session.inputs.meridian,
                    &mut app.meridian_history,
                );
            } else {
                no_design(&mut child, p.text_weak);
            }
        }
        Step::Blade => {
            if let Some(outcome) = &app.outcome {
                edited = blade_beta::blade_beta_view(
                    &mut child,
                    outcome,
                    &mut app.session.inputs,
                    &mut app.beta_history,
                );
            } else {
                no_design(&mut child, p.text_weak);
            }
        }
    }
    if edited {
        app.session.edited();
        app.recompute();
    }
}

fn no_design(ui: &mut egui::Ui, color: Color32) {
    ui.add_space(18.0);
    ui.label(RichText::new("Sin diseño todavía.").strong());
    ui.label(RichText::new("Escribe el punto de diseño y pulsa «Generar diseño».").color(color));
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

// ---------------------------------------------------------------- inspector

fn inspector(app: &mut App, ui: &mut egui::Ui, state: &mut State, view: Rect) {
    let p = theme::palette(ui.ctx());
    let rect = Rect::from_min_size(
        pos2(view.right() - 318.0, view.top() + 8.0),
        vec2(310.0, view.height() - 16.0),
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

// ---------------------------------------------------------------- inicio

fn home_page(app: &mut App, ui: &mut egui::Ui, state: &mut State, content: Rect) {
    let p = theme::palette(ui.ctx());
    let mut act = None;
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content.shrink(24.0))
            .layout(Layout::top_down(Align::Center)),
    );
    child.set_clip_rect(content);
    egui::ScrollArea::vertical()
        .id_salt("craft_home")
        .show(&mut child, |ui| {
            ui.add_space(28.0);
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
            ui.add_space(18.0);
            ui.allocate_ui_with_layout(
                vec2(600.0, 160.0),
                Layout::left_to_right(Align::Min),
                |ui| {
                    for (title, description, button, action) in [
                        (
                            "Diseñar desde cero",
                            "Q, H, n, NPSHa y fluido. Cinco campos.",
                            "Empezar →",
                            Act::Goto(Tab::Punto),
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
                            Act::Example,
                        ),
                    ] {
                        egui::Frame::new()
                            .fill(p.paper)
                            .stroke(Stroke::new(1.0, p.grid))
                            .corner_radius(10.0)
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_width(180.0);
                                ui.set_min_height(118.0);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(title).strong().size(12.0));
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(description).size(9.5).color(p.text_weak),
                                    );
                                    ui.add_space(8.0);
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(button).size(10.0))
                                                .fill(p.accent_soft)
                                                .corner_radius(6.0),
                                        )
                                        .clicked()
                                    {
                                        act = Some(action);
                                    }
                                });
                            });
                        ui.add_space(8.0);
                    }
                },
            );
            ui.add_space(22.0);
            ui.separator();
            ui.add_space(10.0);
            ui.label(RichText::new("Recientes").size(10.0).strong());
            ui.label(
                RichText::new("Todavía no hay proyectos recientes. Abre uno o crea el primero.")
                    .size(9.5)
                    .color(p.text_weak),
            );
            ui.add_space(20.0);
            ui.label(
                RichText::new("Consejo: pulsa S o Cmd/Ctrl+K para buscar cualquier comando.")
                    .size(9.0)
                    .color(p.text_weak),
            );
        });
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
                if state.focus_command {
                    response.request_focus();
                    state.focus_command = false;
                }
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    run_command(app, state);
                }
                ui.separator();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(status_line(app, state))
                            .size(9.5)
                            .color(p.text_weak),
                    );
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
    line.push_str(&format!(" · {errors} errores · {warnings} avisos"));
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
        "guardar" => crate::bar::save(app),
        "abrir" => crate::bar::choose_and_open(app),
        "nuevo" => {
            crate::bar::apply_new(app);
            go(app, state, Step::Point);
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
                    state.status = Some("Deshacer global: Fase 1".into());
                }
                if kit::icon_button(ui, icons::REDO, "Rehacer").clicked() {
                    state.status = Some("Rehacer global: Fase 1".into());
                }
                ui.separator();
                for (step, label) in [
                    (Step::Point, "Punto"),
                    (Step::Main, "Dimensiones"),
                    (Step::Meridian, "Meridiano"),
                    (Step::Blade, "Álabe"),
                    (Step::Plan, "Planta"),
                    (Step::Performance, "Curvas"),
                ] {
                    if ui
                        .selectable_label(app.step == step, RichText::new(label).size(9.5))
                        .clicked()
                    {
                        go(app, state, step);
                    }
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

fn apply(app: &mut App, state: &mut State, ctx: &egui::Context, act: Option<Act>) {
    let Some(act) = act else { return };
    match act {
        Act::New => {
            crate::bar::apply_new(app);
            go(app, state, Step::Point);
        }
        Act::Open => crate::bar::choose_and_open(app),
        Act::Save => crate::bar::save(app),
        Act::Generate => generate(app, state),
        Act::Home => {
            state.home = true;
            state.status = None;
        }
        Act::Search => state.focus_command = true,
        Act::Theme => kit::toggle_theme(ctx),
        Act::Settings => state.status = Some("Ajustes: unidades, tema e idioma (Fase 2)".into()),
        Act::Help => {
            state.status = Some(
                "Ayuda: escribe Q, H, n y NPSHa; pulsa Generar diseño. S abre el buscador.".into(),
            )
        }
        Act::Example => example(app, state),
        Act::Goto(tab) => {
            state.home = false;
            state.tab = tab;
            if let Some(step) = tab.step() {
                app.step = step;
            }
        }
        Act::Status(text) => state.status = Some(text.into()),
    }
}

fn go(app: &mut App, state: &mut State, step: Step) {
    app.step = step;
    state.tab = Tab::from_step(step);
    state.home = false;
}

fn generate(app: &mut App, state: &mut State) {
    app.recompute();
    state.home = false;
    if app.outcome.is_some() {
        go(app, state, Step::Main);
        state.status = Some("Diseño generado · siguiente: revisa las dimensiones".to_string());
    } else {
        go(app, state, Step::Point);
        state.status = Some("Faltan datos: corrige los campos marcados".to_string());
    }
}

fn example(app: &mut App, state: &mut State) {
    app.session.inputs.q = "120 m3/h".into();
    app.session.inputs.h = "45 m".into();
    app.session.inputs.n = "2900 rpm".into();
    app.session.inputs.npsha = "15 m".into();
    app.session.inputs.temperature_c = "20 degC".into();
    app.session.edited();
    generate(app, state);
    state.status = Some("Ejemplo cargado: agua, 120 m³/h, 45 m, 2900 rpm".to_string());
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
}
