//! Comandos y journal de la ventana.
//!
//! Cada acción de la interfaz pasa por [`execute`]: un identificador estable y
//! parámetros JSON. Los comandos que cambian el proyecto guardan una
//! instantánea antes y después, que es lo que hace posible deshacer y rehacer
//! sin escribir un inverso para cada uno.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::App;
use crate::catalogue::Tab;
use crate::model::{FieldErrors, Inputs, Outcome};
use crate::session::Session;
use crate::steps::Step;

/// Qué hace un comando sobre el proyecto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Solo mueve la ventana o el foco. No entra en el journal.
    Ui,
    /// Cambia el proyecto, las entradas o el archivo. Se puede deshacer.
    Mutate,
}

/// La descripción de un comando.
pub(crate) struct CommandSpec {
    pub(crate) id: &'static str,
    pub(crate) label: &'static str,
    pub(crate) effect: Effect,
    pub(crate) run: fn(&mut App, &Value) -> Result<Value, String>,
}

impl CommandSpec {
    pub(crate) fn is_mutating(&self) -> bool {
        self.effect == Effect::Mutate
    }
}

/// Todos los comandos que la ventana puede ejecutar.
pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "file.new",
        label: "Nuevo",
        effect: Effect::Mutate,
        run: cmd_file_new,
    },
    CommandSpec {
        id: "file.open",
        label: "Abrir",
        effect: Effect::Mutate,
        run: cmd_file_open,
    },
    CommandSpec {
        id: "file.save",
        label: "Guardar",
        effect: Effect::Mutate,
        run: cmd_file_save,
    },
    CommandSpec {
        id: "file.save_as",
        label: "Guardar como",
        effect: Effect::Mutate,
        run: cmd_file_save_as,
    },
    CommandSpec {
        id: "file.export_report",
        label: "Exportar informe",
        effect: Effect::Mutate,
        run: cmd_export_report,
    },
    CommandSpec {
        id: "file.export_geometry",
        label: "Exportar geometría",
        effect: Effect::Mutate,
        run: cmd_export_geometry,
    },
    CommandSpec {
        id: "file.export_meridian",
        label: "Exportar meridiano",
        effect: Effect::Mutate,
        run: cmd_export_meridian,
    },
    CommandSpec {
        id: "design.generate",
        label: "Generar diseño",
        effect: Effect::Mutate,
        run: cmd_design_generate,
    },
    CommandSpec {
        id: "design.example",
        label: "Cargar ejemplo",
        effect: Effect::Mutate,
        run: cmd_design_example,
    },
    CommandSpec {
        id: "design.reselect",
        label: "Reelegir con el motor",
        effect: Effect::Mutate,
        run: cmd_design_reselect,
    },
    CommandSpec {
        id: "input.set",
        label: "Editar un campo",
        effect: Effect::Mutate,
        run: cmd_input_set,
    },
    CommandSpec {
        id: "input.set_meridian",
        label: "Editar el meridiano",
        effect: Effect::Mutate,
        run: cmd_input_set_meridian,
    },
    CommandSpec {
        id: "input.set_blade",
        label: "Editar el álabe",
        effect: Effect::Mutate,
        run: cmd_input_set_blade,
    },
    CommandSpec {
        id: "view.step",
        label: "Ir a un paso",
        effect: Effect::Ui,
        run: cmd_view_step,
    },
    CommandSpec {
        id: "view.tab",
        label: "Ir a una pestaña",
        effect: Effect::Ui,
        run: cmd_view_tab,
    },
    CommandSpec {
        id: "view.home",
        label: "Inicio",
        effect: Effect::Ui,
        run: cmd_view_home,
    },
    CommandSpec {
        id: "view.browser",
        label: "Árbol del proyecto",
        effect: Effect::Ui,
        run: cmd_view_browser,
    },
    CommandSpec {
        id: "view.inspector",
        label: "Inspector",
        effect: Effect::Ui,
        run: cmd_view_inspector,
    },
    CommandSpec {
        id: "view.theme",
        label: "Tema",
        effect: Effect::Ui,
        run: cmd_view_theme,
    },
    CommandSpec {
        id: "app.help",
        label: "Ayuda",
        effect: Effect::Ui,
        run: cmd_app_help,
    },
    CommandSpec {
        id: "app.settings",
        label: "Ajustes",
        effect: Effect::Ui,
        run: cmd_app_settings,
    },
    CommandSpec {
        id: "app.wizard",
        label: "Diseñar desde cero",
        effect: Effect::Ui,
        run: cmd_app_wizard,
    },
    CommandSpec {
        id: "app.report",
        label: "Informe",
        effect: Effect::Ui,
        run: cmd_app_report,
    },
    CommandSpec {
        id: "app.diagnostics",
        label: "Diagnósticos",
        effect: Effect::Ui,
        run: cmd_app_diagnostics,
    },
    CommandSpec {
        id: "app.recover",
        label: "Recuperar trabajo",
        effect: Effect::Mutate,
        run: cmd_app_recover,
    },
    CommandSpec {
        id: "app.search",
        label: "Buscar",
        effect: Effect::Ui,
        run: cmd_app_search,
    },
    CommandSpec {
        id: "edit.undo",
        label: "Deshacer",
        effect: Effect::Ui,
        run: cmd_edit_undo,
    },
    CommandSpec {
        id: "edit.redo",
        label: "Rehacer",
        effect: Effect::Ui,
        run: cmd_edit_redo,
    },
];

pub(crate) fn find(id: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|command| command.id == id)
}

pub(crate) fn execute(app: &mut App, id: &str, params: Value) -> Result<Value, String> {
    execute_with_clock(app, id, params, Instant::now)
}

fn execute_with_clock(
    app: &mut App,
    id: &str,
    params: Value,
    mut now: impl FnMut() -> Instant,
) -> Result<Value, String> {
    let command = find(id).ok_or_else(|| format!("comando desconocido: {id}"))?;
    if !command.is_mutating() {
        return (command.run)(app, &params);
    }
    let started_at = now();
    let before = Snapshot::take(app);
    let value = (command.run)(app, &params)?;
    let after = Snapshot::take(app);
    app.journal.push(
        Entry {
            id: command.id,
            params,
            before,
            after,
            finished_at: now(),
            count: 1,
        },
        started_at,
    );
    Ok(value)
}

// ---------------------------------------------------------------- journal

/// Una entrada del journal: el comando y las dos orillas del cambio.
#[derive(Clone)]
struct Entry {
    id: &'static str,
    #[allow(dead_code, reason = "se guarda para el timeline y los scripts")]
    params: Value,
    before: Snapshot,
    after: Snapshot,
    finished_at: Instant,
    count: usize,
}

/// Una copia de lo que un comando puede cambiar.
#[derive(Clone)]
struct Snapshot {
    session: Session,
    outcome: Option<Outcome>,
    errors: FieldErrors,
    selected: &'static str,
    step: Step,
    tab: Tab,
    home: bool,
}

impl Snapshot {
    fn take(app: &App) -> Self {
        Self {
            session: app.session.clone(),
            outcome: app.outcome.clone(),
            errors: app.errors.clone(),
            selected: app.selected,
            step: app.step,
            tab: app.craft.tab,
            home: app.craft.home,
        }
    }

    fn restore(self, app: &mut App) {
        app.session = self.session;
        app.outcome = self.outcome;
        app.errors = self.errors;
        app.selected = self.selected;
        app.step = self.step;
        app.craft.tab = self.tab;
        app.craft.home = self.home;
    }
}

/// Una entrada del timeline.
pub(crate) struct JournalItem {
    pub(crate) label: String,
    pub(crate) count: usize,
    pub(crate) index: usize,
}

/// Deshacer y rehacer de la ventana. El estado es pequeño (un `.hmf`), así que
/// guardar instantáneas es más simple y más seguro que escribir inversos.
#[derive(Default)]
pub(crate) struct Journal {
    entries: Vec<Entry>,
    cursor: usize,
}

/// Cuántos comandos se recuerdan.
const MAX_ENTRIES: usize = 100;

impl Journal {
    fn push(&mut self, entry: Entry, started_at: Instant) {
        self.entries.truncate(self.cursor);
        if self.cursor == self.entries.len()
            && matches!(entry.id, "input.set_meridian" | "input.set_blade")
            && let Some(last) = self.entries.last_mut()
            && last.id == entry.id
            // Cuenta la pausa entre ediciones, sin sumar el recálculo de la nueva.
            && started_at.duration_since(last.finished_at) < Duration::from_millis(600)
        {
            last.after = entry.after;
            last.params = entry.params;
            last.finished_at = entry.finished_at;
            last.count += 1;
            self.cursor = self.entries.len();
            return;
        }
        if self.entries.len() >= MAX_ENTRIES {
            self.entries.remove(0);
            self.cursor = self.cursor.saturating_sub(1);
        }
        self.entries.truncate(self.cursor);
        self.entries.push(entry);
        self.cursor = self.entries.len();
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn cursor(&self) -> usize {
        self.cursor
    }

    pub(crate) fn items(&self) -> Vec<JournalItem> {
        self.entries
            .iter()
            .enumerate()
            .map(|(index, entry)| JournalItem {
                label: match entry.id {
                    "input.set" => {
                        let field = entry
                            .params
                            .get("field")
                            .and_then(Value::as_str)
                            .unwrap_or("campo");
                        let value = entry
                            .params
                            .get("value")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if value.is_empty() {
                            format!("{field} = —")
                        } else {
                            format!("{field} = {value}")
                        }
                    }
                    "input.set_meridian" => "Meridiano".to_string(),
                    "input.set_blade" => "Álabe".to_string(),
                    _ => find(entry.id)
                        .map(|command| command.label.to_string())
                        .unwrap_or_else(|| entry.id.to_string()),
                },
                count: entry.count,
                index,
            })
            .collect()
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.cursor < self.entries.len()
    }

    fn undo(&mut self) -> Option<Entry> {
        if self.cursor == 0 {
            return None;
        }
        self.cursor -= 1;
        self.entries.get(self.cursor).cloned()
    }

    fn redo(&mut self) -> Option<Entry> {
        if self.cursor >= self.entries.len() {
            return None;
        }
        let entry = self.entries.get(self.cursor).cloned();
        self.cursor += 1;
        entry
    }
}

pub(crate) fn undo_to(app: &mut App, index: usize) -> Result<(), String> {
    if index >= app.journal.cursor() {
        return Ok(());
    }
    while app.journal.cursor() > index {
        let entry = app
            .journal
            .undo()
            .ok_or_else(|| "No hay nada que deshacer".to_string())?;
        entry.before.restore(app);
    }
    Ok(())
}

pub(crate) fn redo_to(app: &mut App, index: usize) -> Result<(), String> {
    if index <= app.journal.cursor() {
        return Ok(());
    }
    while app.journal.cursor() < index {
        let entry = app
            .journal
            .redo()
            .ok_or_else(|| "No hay nada que rehacer".to_string())?;
        entry.after.restore(app);
    }
    Ok(())
}

fn undo(app: &mut App) -> Result<Value, String> {
    let entry = app
        .journal
        .undo()
        .ok_or_else(|| "No hay nada que deshacer".to_string())?;
    let id = entry.id;
    entry.before.restore(app);
    app.craft.status = Some(format!("Deshecho: {id}"));
    Ok(json!({ "undone": id }))
}

fn redo(app: &mut App) -> Result<Value, String> {
    let entry = app
        .journal
        .redo()
        .ok_or_else(|| "No hay nada que rehacer".to_string())?;
    let id = entry.id;
    entry.after.restore(app);
    app.craft.status = Some(format!("Rehecho: {id}"));
    Ok(json!({ "redone": id }))
}

// ---------------------------------------------------------------- comandos

fn cmd_file_new(app: &mut App, _: &Value) -> Result<Value, String> {
    crate::bar::apply_new(app);
    app.clear_recovery();
    app.step = Step::Point;
    app.craft.tab = Tab::Punto;
    app.craft.home = false;
    app.craft.status = Some("Proyecto nuevo".to_string());
    Ok(json!({ "status": "nuevo" }))
}

fn cmd_file_open(app: &mut App, params: &Value) -> Result<Value, String> {
    if let Some(path) = params.get("path").and_then(Value::as_str) {
        if app.session.open_path(Path::new(path)) {
            app.recompute();
            app.remember_recent(Path::new(path));
            app.clear_recovery();
            app.craft.home = false;
            app.craft.status = Some(format!("Abierto: {path}"));
            return Ok(json!({ "opened": path }));
        }
        return Err(app
            .session
            .notice
            .clone()
            .unwrap_or_else(|| format!("No se pudo abrir {path}")));
    }
    crate::bar::choose_and_open(app);
    app.craft.home = false;
    Ok(json!({ "status": "abrir" }))
}

fn cmd_file_save(app: &mut App, params: &Value) -> Result<Value, String> {
    if let Some(path) = params.get("path").and_then(Value::as_str) {
        app.session
            .save_to(Path::new(path))
            .map_err(|error| error.to_string())?;
        app.recompute();
        app.remember_recent(Path::new(path));
        app.clear_recovery();
        app.craft.status = Some(format!("Guardado: {path}"));
        return Ok(json!({ "saved": path }));
    }
    crate::bar::save(app);
    Ok(json!({ "status": "guardar" }))
}

fn cmd_file_save_as(app: &mut App, _: &Value) -> Result<Value, String> {
    crate::bar::choose_and_save(app);
    Ok(json!({ "status": "guardar como" }))
}

fn cmd_export_report(app: &mut App, _: &Value) -> Result<Value, String> {
    crate::bar::choose_and_export(app);
    Ok(json!({ "status": "exportar informe" }))
}

fn cmd_export_geometry(app: &mut App, _: &Value) -> Result<Value, String> {
    crate::bar::choose_and_export_geometry(app);
    Ok(json!({ "status": "exportar geometría" }))
}

fn cmd_export_meridian(app: &mut App, _: &Value) -> Result<Value, String> {
    crate::bar::choose_and_export_meridian(app);
    Ok(json!({ "status": "exportar meridiano" }))
}

fn cmd_design_generate(app: &mut App, _: &Value) -> Result<Value, String> {
    app.recompute();
    app.craft.home = false;
    let ok = app.outcome.is_some() && app.errors.is_empty() && !app.stale();
    if ok {
        app.step = Step::Main;
        app.craft.tab = Tab::Dimensiones;
        app.craft.status = Some("Diseño generado · siguiente: revisa las dimensiones".to_string());
        Ok(json!({ "ok": true, "step": "main" }))
    } else {
        app.step = Step::Point;
        app.craft.tab = Tab::Punto;
        app.craft.status = Some("Faltan datos: corrige los campos marcados".to_string());
        Ok(json!({ "ok": false, "step": "point" }))
    }
}

fn cmd_design_reselect(app: &mut App, _: &Value) -> Result<Value, String> {
    app.session.reselect()?;
    app.recompute();
    app.craft.status = Some("Selección recalculada con el motor".to_string());
    Ok(json!({ "status": "reselect" }))
}

fn cmd_design_example(app: &mut App, params: &Value) -> Result<Value, String> {
    let preset = params
        .get("preset")
        .and_then(Value::as_str)
        .unwrap_or("water");
    let (label, q, h, n, temperature, npsha) = match preset {
        "hot" => (
            "Agua caliente 80 °C",
            "80 m3/h",
            "40 m",
            "2900 rpm",
            "80 degC",
            "15 m",
        ),
        "large" => (
            "Caudal grande",
            "300 m3/h",
            "30 m",
            "1450 rpm",
            "20 degC",
            "15 m",
        ),
        "high" => (
            "Altura alta",
            "50 m3/h",
            "120 m",
            "2900 rpm",
            "20 degC",
            "15 m",
        ),
        _ => (
            "Agua 120 m³/h a 45 m",
            "120 m3/h",
            "45 m",
            "2900 rpm",
            "20 degC",
            "15 m",
        ),
    };
    let example = Inputs {
        q: q.to_string(),
        h: h.to_string(),
        n: n.to_string(),
        npsha: npsha.to_string(),
        temperature_c: temperature.to_string(),
        ..app.session.inputs.clone()
    };
    app.session.inputs = example;
    app.session.edited();
    let result = cmd_design_generate(app, &json!({}))?;
    app.craft.status = Some(format!("Plantilla cargada: {label}"));
    Ok(result)
}

fn cmd_input_set(app: &mut App, params: &Value) -> Result<Value, String> {
    let field = params
        .get("field")
        .and_then(Value::as_str)
        .ok_or_else(|| "falta `field`".to_string())?;
    let value = params
        .get("value")
        .and_then(Value::as_str)
        .ok_or_else(|| "falta `value`".to_string())?;
    set_input(&mut app.session.inputs, field, value)?;
    app.session.edited();
    app.recompute();
    Ok(json!({ "field": field, "value": value }))
}

fn set_input(inputs: &mut Inputs, field: &str, value: &str) -> Result<(), String> {
    let target = match field {
        "q" => &mut inputs.q,
        "h" => &mut inputs.h,
        "n" => &mut inputs.n,
        "temperature_c" | "temperature" => &mut inputs.temperature_c,
        "eta_m" => &mut inputs.eta_m,
        "npsha" => &mut inputs.npsha,
        "suction_pressure" => &mut inputs.suction_pressure,
        "suction_height" => &mut inputs.suction_height,
        "suction_losses" => &mut inputs.suction_losses,
        "suction_vapor" => &mut inputs.suction_vapor,
        "phi" => &mut inputs.phi,
        "blade_count" => &mut inputs.blade_count,
        "beta2" => &mut inputs.beta2,
        "roughness" => &mut inputs.roughness,
        "incidence" => &mut inputs.incidence,
        "beta_bow1" => &mut inputs.beta_bow1,
        "beta_bow2" => &mut inputs.beta_bow2,
        "beta_bow1_hub" => &mut inputs.beta_bow1_hub,
        "beta_bow2_hub" => &mut inputs.beta_bow2_hub,
        "beta_bow1_shroud" => &mut inputs.beta_bow1_shroud,
        "beta_bow2_shroud" => &mut inputs.beta_bow2_shroud,
        "beta_hold1" => &mut inputs.beta_hold1,
        "beta_hold2" => &mut inputs.beta_hold2,
        "thickness_hub" => &mut inputs.thickness_hub,
        "thickness_shroud" => &mut inputs.thickness_shroud,
        "draft_angle" => &mut inputs.draft_angle,
        "outlet_hub_radius" => &mut inputs.outlet_hub_radius,
        "beta_abscissa" => &mut inputs.beta_abscissa,
        "impeller" => &mut inputs.impeller,
        other => return Err(format!("campo desconocido: {other}")),
    };
    *target = value.to_string();
    Ok(())
}

fn cmd_input_set_meridian(app: &mut App, params: &Value) -> Result<Value, String> {
    let value = params
        .get("meridian")
        .ok_or_else(|| "falta `meridian`".to_string())?;
    let meridian: hm_project::Meridian = serde_json::from_value(value.clone())
        .map_err(|error| format!("meridiano inválido: {error}"))?;
    app.session.inputs.meridian = meridian;
    app.session.edited();
    app.recompute();
    Ok(json!({ "status": "meridiano" }))
}

fn cmd_input_set_blade(app: &mut App, params: &Value) -> Result<Value, String> {
    let text = |name: &str| {
        params
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| format!("falta `{name}`"))
    };
    let bow1 = text("bow1")?;
    let bow2 = text("bow2")?;
    let incidence = text("incidence")?;
    let beta2 = text("beta2")?;
    app.session.inputs.beta_bow1 = bow1;
    app.session.inputs.beta_bow2 = bow2;
    app.session.inputs.incidence = incidence;
    app.session.inputs.beta2 = beta2;
    if let Some(abscissa) = params.get("abscissa").and_then(Value::as_str) {
        app.session.inputs.beta_abscissa = abscissa.to_string();
    }
    app.session.edited();
    app.recompute();
    Ok(json!({ "status": "álabe" }))
}

fn cmd_view_step(app: &mut App, params: &Value) -> Result<Value, String> {
    let id = params
        .get("step")
        .and_then(Value::as_str)
        .ok_or_else(|| "falta `step`".to_string())?;
    let step = Step::from_id(id).ok_or_else(|| format!("paso desconocido: {id}"))?;
    app.step = step;
    app.craft.tab = Tab::from_step(step);
    app.craft.home = false;
    app.craft.status = None;
    Ok(json!({ "step": step.id() }))
}

fn cmd_view_tab(app: &mut App, params: &Value) -> Result<Value, String> {
    let id = params
        .get("tab")
        .and_then(Value::as_str)
        .ok_or_else(|| "falta `tab`".to_string())?;
    let tab = Tab::from_id(id).ok_or_else(|| format!("pestaña desconocida: {id}"))?;
    app.craft.tab = tab;
    app.craft.home = false;
    if let Some(step) = tab.step() {
        app.step = step;
    }
    Ok(json!({ "tab": tab.id() }))
}

fn cmd_view_home(app: &mut App, _: &Value) -> Result<Value, String> {
    app.craft.home = true;
    app.craft.status = None;
    Ok(json!({ "home": true }))
}

fn cmd_view_browser(app: &mut App, params: &Value) -> Result<Value, String> {
    let show = params.get("show").and_then(Value::as_bool);
    app.craft.show_browser = show.unwrap_or(!app.craft.show_browser);
    Ok(json!({ "browser": app.craft.show_browser }))
}

fn cmd_view_inspector(app: &mut App, params: &Value) -> Result<Value, String> {
    let show = params.get("show").and_then(Value::as_bool);
    app.craft.show_inspector = show.unwrap_or(!app.craft.show_inspector);
    Ok(json!({ "inspector": app.craft.show_inspector }))
}

fn cmd_view_theme(app: &mut App, _: &Value) -> Result<Value, String> {
    app.craft.theme_toggle = true;
    Ok(json!({ "theme": "toggle" }))
}

fn cmd_app_help(app: &mut App, _: &Value) -> Result<Value, String> {
    app.craft.status = Some(
        "Ayuda: escribe Q, H, n y NPSHa; pulsa Generar diseño. S abre el buscador.".to_string(),
    );
    Ok(json!({ "status": "ayuda" }))
}

fn cmd_app_settings(app: &mut App, _: &Value) -> Result<Value, String> {
    app.craft.settings_open = true;
    app.craft.status = None;
    Ok(json!({ "status": "ajustes" }))
}

fn cmd_app_wizard(app: &mut App, _: &Value) -> Result<Value, String> {
    app.craft.wizard_open = true;
    app.craft.wizard_step = 1;
    app.craft.home = false;
    app.craft.status = None;
    Ok(json!({ "status": "wizard" }))
}

fn cmd_app_report(app: &mut App, _: &Value) -> Result<Value, String> {
    app.craft.report_open = true;
    app.craft.status = None;
    Ok(json!({ "status": "informe" }))
}

fn cmd_app_diagnostics(app: &mut App, _: &Value) -> Result<Value, String> {
    app.craft.diagnostics_open = true;
    app.craft.status = None;
    Ok(json!({ "status": "diagnósticos" }))
}

fn cmd_app_recover(app: &mut App, _: &Value) -> Result<Value, String> {
    let Some(path) = app.recovery.clone() else {
        return Err("No hay un autoguardado que recuperar".to_string());
    };
    if !app.session.open_path(&path) {
        return Err(app
            .session
            .notice
            .clone()
            .unwrap_or_else(|| "No se pudo abrir el autoguardado".to_string()));
    }
    // El autoguardado no es el archivo del proyecto: al guardar hay que
    // elegir un nombre.
    app.session.file = None;
    app.session.dirty = true;
    app.recompute();
    app.recovery = None;
    app.craft.home = false;
    app.craft.status = Some("Trabajo recuperado · guárdalo con un nombre nuevo".to_string());
    Ok(json!({ "recovered": path.to_string_lossy() }))
}

fn cmd_app_search(app: &mut App, _: &Value) -> Result<Value, String> {
    app.craft.palette_open = true;
    app.craft.palette_query.clear();
    app.craft.palette_selected = 0;
    app.craft.palette_focus = true;
    Ok(json!({ "status": "buscar" }))
}

fn cmd_edit_undo(app: &mut App, _: &Value) -> Result<Value, String> {
    undo(app)
}

fn cmd_edit_redo(app: &mut App, _: &Value) -> Result<Value, String> {
    redo(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::new(crate::prefs::Prefs::default())
    }

    #[test]
    fn command_ids_are_unique() {
        for (index, command) in COMMANDS.iter().enumerate() {
            assert!(
                !COMMANDS[..index].iter().any(|other| other.id == command.id),
                "id repetido: {}",
                command.id
            );
        }
    }

    #[test]
    fn every_command_has_a_label() {
        for command in COMMANDS {
            assert!(!command.label.is_empty(), "{} sin etiqueta", command.id);
        }
    }

    #[test]
    fn input_set_is_undoable_and_redoable() {
        let mut app = app();
        let original = app.session.inputs.q.clone();
        execute(
            &mut app,
            "input.set",
            json!({ "field": "q", "value": "100 m3/h" }),
        )
        .unwrap();
        assert_eq!(app.session.inputs.q, "100 m3/h");
        assert!(app.journal.can_undo());

        execute(&mut app, "edit.undo", json!({})).unwrap();
        assert_eq!(app.session.inputs.q, original);
        assert!(app.journal.can_redo());

        execute(&mut app, "edit.redo", json!({})).unwrap();
        assert_eq!(app.session.inputs.q, "100 m3/h");
    }

    #[test]
    fn navigation_does_not_enter_the_journal() {
        let mut app = app();
        execute(&mut app, "view.step", json!({ "step": "meridian" })).unwrap();
        assert_eq!(app.step, Step::Meridian);
        assert_eq!(app.craft.tab, Tab::Meridiano);
        assert_eq!(app.journal.len(), 0);
    }

    #[test]
    fn undo_without_history_explains_why() {
        let mut app = app();
        let error = execute(&mut app, "edit.undo", json!({})).unwrap_err();
        assert!(error.contains("nada que deshacer"));
    }

    #[test]
    fn a_mutating_command_can_be_undone() {
        let mut app = app();
        let before = app.session.inputs.clone();
        execute(&mut app, "design.example", json!({})).unwrap();
        assert_ne!(app.session.inputs, before);
        assert_eq!(app.journal.len(), 1);
        execute(&mut app, "edit.undo", json!({})).unwrap();
        assert_eq!(app.session.inputs, before);
    }

    #[test]
    fn the_wizard_command_opens_the_first_step() {
        let mut app = app();
        execute(&mut app, "app.wizard", json!({})).unwrap();
        assert!(app.craft.wizard_open);
        assert_eq!(app.craft.wizard_step, 1);
        assert!(!app.craft.home);
    }

    #[test]
    fn report_and_diagnostics_commands_open_their_windows() {
        let mut app = app();
        execute(&mut app, "app.report", json!({})).unwrap();
        assert!(app.craft.report_open);
        execute(&mut app, "app.diagnostics", json!({})).unwrap();
        assert!(app.craft.diagnostics_open);
    }

    #[test]
    fn a_meridian_edit_is_journaled_and_undone() {
        let mut app = app();
        let before = app.session.inputs.meridian.clone();
        let mut after = before.clone();
        after.hub_diameter = "12 mm".to_string();
        let value = serde_json::to_value(&after).unwrap();
        execute(&mut app, "input.set_meridian", json!({ "meridian": value })).unwrap();
        assert_eq!(app.session.inputs.meridian.hub_diameter, "12 mm");
        execute(&mut app, "edit.undo", json!({})).unwrap();
        assert_eq!(app.session.inputs.meridian, before);
    }

    #[test]
    fn a_blade_drag_coalesces_into_one_journal_entry() {
        let mut app = app();
        let before = app.session.inputs.beta_bow1.clone();
        let origin = Instant::now();
        let mut edit = |bow, start, finish| {
            let mut times = [start, finish]
                .map(|ms| origin + Duration::from_millis(ms))
                .into_iter();
            execute_with_clock(
                &mut app,
                "input.set_blade",
                json!({
                    "bow1": bow,
                    "bow2": "0 deg",
                    "incidence": "2 deg",
                    "beta2": "20 deg",
                }),
                || times.next().unwrap(),
            )
            .unwrap();
        };

        // Los recálculos duran más de 600 ms, pero la pausa entre arrastres es breve.
        edit("1 deg", 0, 1_000);
        edit("2 deg", 1_100, 2_100);
        edit("3 deg", 2_200, 3_200);
        edit("4 deg", 3_800, 4_800);

        let items = app.journal.items();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].count, 3);
        assert_eq!(items[1].count, 1);
        execute(&mut app, "edit.undo", json!({})).unwrap();
        assert_eq!(app.session.inputs.beta_bow1, "3 deg");
        execute(&mut app, "edit.undo", json!({})).unwrap();
        assert_eq!(app.session.inputs.beta_bow1, before);
    }

    #[test]
    fn the_abscissa_and_the_blade_handles_are_settable_by_command() {
        let mut app = app();
        execute(
            &mut app,
            "input.set",
            json!({ "field": "beta_abscissa", "value": "conformal" }),
        )
        .unwrap();
        assert_eq!(app.session.inputs.beta_abscissa, "conformal");
        execute(
            &mut app,
            "input.set",
            json!({ "field": "impeller", "value": "semi_axial" }),
        )
        .unwrap();
        assert_eq!(app.session.inputs.impeller, "semi_axial");
        execute(
            &mut app,
            "input.set",
            json!({ "field": "beta_hold1", "value": "0.08" }),
        )
        .unwrap();
        assert_eq!(app.session.inputs.beta_hold1, "0.08");
    }

    #[test]
    fn recovery_opens_as_an_untitled_dirty_project() {
        let mut app = app();
        let fixture = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../hm-project/tests/fixtures/end_suction_v0.10.hmf"
        ));
        app.recovery = Some(fixture.to_path_buf());
        execute(&mut app, "app.recover", json!({})).unwrap();
        assert!(app.session.file.is_none());
        assert!(app.session.dirty);
        assert!(!app.craft.home);
        assert!(app.recovery.is_none());
    }

    #[test]
    fn the_timeline_undoes_and_redoes_to_a_command() {
        let mut app = app();
        let q = app.session.inputs.q.clone();
        let h = app.session.inputs.h.clone();
        execute(
            &mut app,
            "input.set",
            json!({ "field": "q", "value": "1 m3/h" }),
        )
        .unwrap();
        execute(
            &mut app,
            "input.set",
            json!({ "field": "h", "value": "2 m" }),
        )
        .unwrap();
        assert_eq!(app.journal.items().len(), 2);
        undo_to(&mut app, 0).unwrap();
        assert_eq!(app.session.inputs.q, q);
        assert_eq!(app.session.inputs.h, h);
        redo_to(&mut app, 2).unwrap();
        assert_eq!(app.session.inputs.q, "1 m3/h");
        assert_eq!(app.session.inputs.h, "2 m");
    }
}
