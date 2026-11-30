//! Lo que necesita una ventana que edita el punto de diseño de un proyecto:
//! abrirlo (y decir si sabe editarlo) y reescribir el punto sin tocar el resto.

use hm_core::{Diagnostic, Diagnostics, PumpType};
use hm_design::geometry::DEFAULT_INCIDENCE_DEG;
use hm_design::{DesignOptions, LEGACY_METHODS, METHOD};
use hm_formula::Registry;
use hm_project::{BladeSections, Casing, Param, Project};
use hm_units::parse_quantity;

use crate::analysis::{Analysis, CurvePoints, require_stages};
use crate::audit::audit;
use crate::case::{Case, DensitySource, FluidKind, Temperature};
use crate::convert::{
    CASING_COPIES, case_from_project, casing_fit, design_options, override_error, param_value,
};
use crate::dispatch::analyze;
use crate::error::{CaseField, EngineError, cli_message, input_error};
use crate::fluid::{DEFAULT_WATER_TEMPERATURE_K, water_density_at};
use crate::project_ops::{
    check_case_matches_analysis, fluid_name, npsha_text, rho_text, same_value, suction_from,
    temperature_text, viscosity_text,
};
use crate::recalc::{Recalculated, recalc, take_manual_selections};
use crate::validate::field_code;

/// Densidad escrita que se admite aunque no sea la del agua a su temperatura.
const RHO_TOLERANCE: f64 = 0.005;

/// Un proyecto que la ventana sabe editar: su caso y lo que la auditoría dice.
#[derive(Debug)]
pub struct Opened {
    pub case: Case,
    pub diagnostics: Diagnostics,
    /// El texto guardado de `eta_m`, para mostrarlo tal cual. La ventana no lee
    /// los parámetros del proyecto.
    pub eta_m_text: Option<String>,
    /// `rho` y `eta_m` en `locked`: `update_point` no los reescribe.
    pub rho_locked: bool,
    pub eta_m_locked: bool,
    /// Lo que muestran las cajas de carcasa, selecciones y medidas.
    pub edits: DesignEdits,
}

#[derive(Debug, thiserror::Error)]
pub enum EditorError {
    /// El proyecto tiene errores de formato, un método que no es de este motor
    /// o un parámetro en `override`.
    #[error("el proyecto tiene errores")]
    Invalid { diagnostics: Diagnostics },
    /// Es válido, pero la ventana no lo sabe editar sin perder algo.
    #[error("{reason}")]
    Unsupported { reason: String },
}

/// Abre un proyecto para editarlo. La primera condición que se cumple decide.
///
/// Un `override` en cualquier parámetro lo rechaza: la ventana no lo evalúa y
/// guardar lo perdería de vista. Con el método anterior abre, y la lista de
/// diagnósticos empieza por el aviso `HM-PROJ-025`.
pub fn open_project(project: &Project) -> Result<Opened, EditorError> {
    let validation = project.validate(&Registry::all());
    if validation.has_errors() {
        return Err(EditorError::Invalid {
            diagnostics: validation,
        });
    }
    if project.design.pump_type != PumpType::EndSuction {
        return Err(unsupported(format!(
            "solo hay motor para end-suction; el proyecto es {}",
            project.design.pump_type
        )));
    }
    let method = project.design.method.as_str();
    let legacy = LEGACY_METHODS.contains(&method);
    if !legacy && !method.is_empty() && method != METHOD {
        // `audit` da el `HM-PROJ-016` de siempre.
        return Err(EditorError::Invalid {
            diagnostics: audit(project),
        });
    }
    reject_overrides(project)?;

    let case = case_from_project(project).map_err(invalid_from)?;
    if matches!(case.fluid.kind, FluidKind::Custom(_)) {
        return Err(unsupported("esta interfaz solo edita proyectos de agua"));
    }
    if !project.operating.viscosity.trim().is_empty() {
        return Err(unsupported("esta interfaz no edita una viscosidad escrita"));
    }
    if !is_locked(project, "rho") && rho_drifted(&case) {
        return Err(unsupported(
            "esta interfaz solo edita agua con la densidad de su temperatura",
        ));
    }

    let mut diagnostics = audit(project);
    if legacy {
        // El aviso ya va en `audit`; detrás, lo que dice el análisis del caso.
        if let Ok(analysis) = analyze(&case, CurvePoints::MINIMUM) {
            diagnostics.extend(analysis.diagnostics);
        }
    }
    let eta_m_text = project
        .params
        .get("eta_m")
        .and_then(param_value)
        .map(str::to_string);
    Ok(Opened {
        case,
        diagnostics,
        eta_m_text,
        rho_locked: is_locked(project, "rho"),
        eta_m_locked: is_locked(project, "eta_m"),
        edits: design_edits(project),
    })
}

/// Escribe el punto del caso en un proyecto que ya existe.
///
/// Exige las tres etapas y que el caso sea el que se analizó, como
/// `new_project`; no recalcula ni guarda. Cambian `[operating]`, `[suction]` y,
/// si están ausentes o en `manual`, `rho` y `eta_m`. Los demás parámetros, sus
/// modos, el método y el nombre quedan como estaban: poner al día los `auto` es
/// cosa de `recalc`.
pub fn update_point(
    mut project: Project,
    case: &Case,
    analysis: &Analysis,
) -> Result<Project, EngineError> {
    require_stages(analysis)?;
    check_case_matches_analysis(case, analysis)?;
    for name in ["rho", "eta_m"] {
        if matches!(project.params.get(name), Some(Param::Override { .. })) {
            return Err(override_error(name));
        }
    }
    check_locked_agrees(&project, "rho", analysis.input.rho.si)?;
    check_locked_agrees(&project, "eta_m", analysis.input.eta_m)?;

    project.operating.q = case.duty.q.text.clone();
    project.operating.h = case.duty.h.text.clone();
    project.operating.n = case.duty.n.text.clone();
    project.operating.fluid = fluid_name(&case.fluid.kind);
    project.operating.temperature = temperature_text(case.fluid.temperature.as_ref());
    project.operating.viscosity = viscosity_text(case.fluid.viscosity.as_ref());
    project.operating.npsha = npsha_text(&case.intake);
    project.suction = suction_from(&case.intake);

    rewrite_unless_fixed(&mut project, "rho", rho_text(case, analysis));
    rewrite_unless_fixed(&mut project, "eta_m", analysis.input.eta_m.to_string());

    let validation = project.validate(&Registry::all());
    if validation.has_errors() {
        return Err(EngineError::Invalid {
            diagnostics: validation,
        });
    }
    Ok(project)
}

/// Lo que una ventana edita del diseño, además del punto. Textos, como en el
/// archivo; vacío significa que decide el motor.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DesignEdits {
    pub casing: Option<Casing>,
    pub blade_sections: Option<BladeSections>,
    pub blade_edges: Option<hm_design::blade_edges::BladeEdges>,
    pub blade_setup: hm_design::BladeSetup,
    pub phi: String,
    pub blade_count: String,
    /// β2 fijado a mano, con unidad. Vacío: el de Euler.
    pub beta2: String,
    pub roughness: String,
    pub incidence: String,
    /// Diámetro de ojo fijado, con unidad.
    pub eye_diameter: String,
    /// Desviación de β(r) en las dos manijas (texto con unidad, vacío: recta).
    pub beta_bow1: String,
    pub beta_bow2: String,
    /// Desviación propia de β en cubo y tapa (nq > 40). Vacío: la media.
    pub beta_bow1_hub: String,
    pub beta_bow2_hub: String,
    pub beta_bow1_shroud: String,
    pub beta_bow2_shroud: String,
    /// Fracción de la abscisa con β plano en cada borde. Vacío: 0.
    pub beta_hold1: String,
    pub beta_hold2: String,
    /// Espesor de metal escrito en cubo y tapa. Vacío: el nominal.
    pub thickness_hub: String,
    pub thickness_shroud: String,
    /// Desmoldeo de cubo a tapa, con unidad. Vacío: sin desmoldeo.
    pub draft_angle: String,
    /// Radio de salida del cubo y ancho sobre el borde, con unidad.
    pub outlet_hub_radius: String,
    pub outlet_width: String,
    /// Abscisa de β: vacío (la del motor), `radius`, `arc` o `conformal`.
    pub beta_abscissa: String,
    /// Tipo de rodete: vacío (radial), `radial` o `semi_axial`.
    pub impeller: String,
}

/// Lo que hay que mostrar en las cajas: solo las decisiones y las medidas. Un φ
/// en `manual` es lo que eligió el motor, y la caja va vacía.
pub fn design_edits(project: &Project) -> DesignEdits {
    let locked = |name: &str| match project.params.get(name) {
        Some(Param::Locked { value }) => value.clone(),
        _ => String::new(),
    };
    let measure = |name: &str, default: f64| {
        project
            .params
            .get(name)
            .and_then(param_value)
            // Un `locked` es una decisión aunque valga el defecto: se muestra.
            .filter(|text| {
                is_locked(project, name)
                    || !parse_quantity(text).is_ok_and(|value| (value.si - default).abs() < 1.0e-12)
            })
            .unwrap_or_default()
            .to_string()
    };
    // Un cero escrito es un valor, no «sin dato»: la desviación propia
    // plana del cubo y el desmoldeo nulo se muestran tal cual.
    let written = |name: &str| {
        project
            .params
            .get(name)
            .and_then(param_value)
            .unwrap_or_default()
            .to_string()
    };
    DesignEdits {
        casing: project.casing.clone(),
        blade_sections: project.blade_sections.clone(),
        blade_edges: project.blade_edges,
        blade_setup: project.design.blade_setup.clone(),
        phi: locked("phi"),
        blade_count: locked("blade_count"),
        beta2: locked("beta2"),
        roughness: measure("impeller_roughness", 0.0),
        incidence: measure("incidence_deg", DEFAULT_INCIDENCE_DEG.to_radians()),
        eye_diameter: written("eye_diameter"),
        beta_bow1: measure("beta_bow1_deg", 0.0),
        beta_bow2: measure("beta_bow2_deg", 0.0),
        beta_bow1_hub: written("beta_bow1_hub_deg"),
        beta_bow2_hub: written("beta_bow2_hub_deg"),
        beta_bow1_shroud: written("beta_bow1_shroud_deg"),
        beta_bow2_shroud: written("beta_bow2_shroud_deg"),
        beta_hold1: measure("beta_hold1", 0.0),
        beta_hold2: measure("beta_hold2", 0.0),
        thickness_hub: measure("blade_thickness_hub", 0.0),
        thickness_shroud: measure("blade_thickness_shroud", 0.0),
        draft_angle: written("draft_angle_deg"),
        outlet_hub_radius: measure("outlet_hub_radius", 0.0),
        outlet_width: written("outlet_width"),
        beta_abscissa: project.design.beta_abscissa.trim().to_string(),
        impeller: project.design.impeller.trim().to_string(),
    }
}

/// Escribe `edits` en el proyecto, sin calcular nada.
fn apply_edits(project: &mut Project, edits: &DesignEdits) -> Result<(), EngineError> {
    if let Some(casing) = &edits.casing {
        casing_fit(casing)?;
    }
    // Con carcasa o sin ella, la voluta guardada es de la otra. Un `locked` es una
    // decisión: se queda, y el diseño dice si contradice a la carcasa.
    if project.casing.is_some() != edits.casing.is_some() {
        for name in CASING_COPIES {
            if !is_locked(project, name) {
                project.params.remove(name);
            }
        }
    }
    let leaves_mixed_flow =
        project.design.impeller.trim() == "semi_axial" && edits.impeller.trim() != "semi_axial";
    let releases_outlet_width =
        project.params.contains_key("outlet_width") && edits.outlet_width.trim().is_empty();
    if leaves_mixed_flow || releases_outlet_width {
        for name in ["phi", "beta2"] {
            if matches!(project.params.get(name), Some(Param::Manual { .. })) {
                project.params.remove(name);
            }
        }
    }
    project.casing = edits.casing.clone();
    project.blade_sections = edits.blade_sections.clone();
    project.blade_edges = edits.blade_edges;
    project.design.blade_setup = edits.blade_setup.clone();
    write_decision(project, "phi", &edits.phi);
    write_decision(project, "blade_count", &edits.blade_count);
    write_decision(project, "beta2", &edits.beta2);
    write_measure(project, "impeller_roughness", &edits.roughness);
    write_measure(project, "incidence_deg", &edits.incidence);
    write_decision(project, "eye_diameter", &edits.eye_diameter);
    write_measure(project, "beta_bow1_deg", &edits.beta_bow1);
    write_measure(project, "beta_bow2_deg", &edits.beta_bow2);
    write_measure(project, "beta_bow1_hub_deg", &edits.beta_bow1_hub);
    write_measure(project, "beta_bow2_hub_deg", &edits.beta_bow2_hub);
    write_measure(project, "beta_bow1_shroud_deg", &edits.beta_bow1_shroud);
    write_measure(project, "beta_bow2_shroud_deg", &edits.beta_bow2_shroud);
    write_measure(project, "beta_hold1", &edits.beta_hold1);
    write_measure(project, "beta_hold2", &edits.beta_hold2);
    write_measure(project, "blade_thickness_hub", &edits.thickness_hub);
    write_measure(project, "blade_thickness_shroud", &edits.thickness_shroud);
    write_measure(project, "draft_angle_deg", &edits.draft_angle);
    write_measure(project, "outlet_hub_radius", &edits.outlet_hub_radius);
    write_measure(project, "outlet_width", &edits.outlet_width);
    project.design.beta_abscissa = edits.beta_abscissa.trim().to_string();
    project.design.impeller = edits.impeller.trim().to_string();
    Ok(())
}

/// Las opciones con que calcular `edits` antes de guardarlos. Salen del mismo
/// camino que [`update_design`]: lo que la ventana muestra es lo que escribe.
pub fn edited_options(
    project: Option<&Project>,
    edits: &DesignEdits,
) -> Result<DesignOptions, EngineError> {
    let mut edited = project
        .cloned()
        .unwrap_or_else(|| Project::new("cajas", PumpType::EndSuction));
    apply_edits(&mut edited, edits)?;
    design_options(&edited)
}

/// Como [`edited_options`], sin lo que está en `manual`: lo que usará
/// [`reselect_design`].
pub fn reselected_options(
    project: &Project,
    edits: &DesignEdits,
) -> Result<DesignOptions, EngineError> {
    let mut edited = project.clone();
    apply_edits(&mut edited, edits)?;
    take_manual_selections(&mut edited);
    design_options(&edited)
}

/// Escribe `edits` y recalcula. `update_point` escribe el punto; esto, el resto.
///
/// No reelige nunca: lo que esté en `manual` se conserva, aunque quede de otra
/// selección, y `HM-DES-019` lo avisa. Reelegir es una orden aparte,
/// [`reselect_design`]. Soltar un valor quita el `locked`.
pub fn update_design(
    mut project: Project,
    edits: &DesignEdits,
) -> Result<Recalculated, EngineError> {
    apply_edits(&mut project, edits)?;
    recalc(project, false)
}

/// Como [`update_design`], y además rehace lo que esté en `manual`. Lo `locked` se
/// respeta. `changes` dice qué cambió.
pub fn reselect_design(
    mut project: Project,
    edits: &DesignEdits,
) -> Result<Recalculated, EngineError> {
    apply_edits(&mut project, edits)?;
    recalc(project, true)
}

/// Con valor, `locked`. Vacío suelta un `locked`; un `manual` se queda.
fn write_decision(project: &mut Project, name: &str, text: &str) {
    let text = text.trim();
    if !text.is_empty() {
        let value = text.to_string();
        project
            .params
            .insert(name.to_string(), Param::Locked { value });
    } else if is_locked(project, name) {
        project.params.remove(name);
    }
}

/// Con valor, se escribe sin cambiar de modo. Vacío vuelve al valor por defecto.
fn write_measure(project: &mut Project, name: &str, text: &str) {
    let text = text.trim();
    let value = text.to_string();
    if text.is_empty() {
        project.params.remove(name);
    } else if is_locked(project, name) {
        project
            .params
            .insert(name.to_string(), Param::Locked { value });
    } else {
        project
            .params
            .insert(name.to_string(), Param::Manual { value });
    }
}

/// Un `locked` no se toca; por eso tiene que ser el valor con que se calculó.
///
/// Si el usuario cambió algo de lo que depende (la temperatura para `rho`, la
/// eficiencia para `eta_m`), guardar dejaría un archivo que no reproduce lo que
/// vio en pantalla, sin avisar. Se rechaza y se dice qué está bloqueado.
fn check_locked_agrees(
    project: &Project,
    name: &'static str,
    analyzed: f64,
) -> Result<(), EngineError> {
    let Some(Param::Locked { value }) = project.params.get(name) else {
        return Ok(());
    };
    if parse_quantity(value).is_ok_and(|locked| same_value(locked.si, analyzed)) {
        return Ok(());
    }
    Err(input_error(
        CaseField::Param(name),
        field_code(CaseField::Param(name)),
        format!(
            "`{name}` está en locked ({value}) y el cálculo usó otro valor; \
             desbloquéalo en el proyecto o deja el dato como estaba"
        ),
    ))
}

/// Ausente o `manual` se reescribe como `manual`; `locked` se respeta.
fn rewrite_unless_fixed(project: &mut Project, name: &str, value: String) {
    match project.params.get(name) {
        None | Some(Param::Manual { .. }) => {
            project
                .params
                .insert(name.to_string(), Param::Manual { value });
        }
        Some(_) => {}
    }
}

fn is_locked(project: &Project, name: &str) -> bool {
    matches!(project.params.get(name), Some(Param::Locked { .. }))
}

fn unsupported(reason: impl Into<String>) -> EditorError {
    EditorError::Unsupported {
        reason: reason.into(),
    }
}

/// El motor falló al leer un proyecto que ya validaba: es un error del
/// proyecto, con el diagnóstico del motor.
fn invalid_from(error: EngineError) -> EditorError {
    let diagnostic = match error {
        EngineError::Input { diagnostic, .. } => diagnostic,
        other => Diagnostic::error("HM-PROJ-014", cli_message(&other)),
    };
    let mut diagnostics = Diagnostics::new();
    diagnostics.push(diagnostic);
    EditorError::Invalid { diagnostics }
}

/// Cualquier parámetro en `override`, con el mismo diagnóstico que da la
/// auditoría.
fn reject_overrides(project: &Project) -> Result<(), EditorError> {
    let mut diagnostics = Diagnostics::new();
    for (name, param) in &project.params {
        if matches!(param, Param::Override { .. }) {
            diagnostics.push(
                Diagnostic::error(
                    "HM-PROJ-019",
                    format!("`{name}` está en override; la auditoría no evalúa overrides"),
                )
                .with_hint("Usa manual o locked."),
            );
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(EditorError::Invalid { diagnostics })
    }
}

/// Una densidad escrita que se aleja más de 0,5 % de la del agua a su
/// temperatura (20 °C si no hay) ya no es «agua»: guardar la reescribiría.
/// Una bloqueada no entra aquí, porque guardar no la toca.
fn rho_drifted(case: &Case) -> bool {
    let DensitySource::Explicit { text } = &case.fluid.density.source else {
        return false;
    };
    if text.trim().is_empty() {
        return false;
    }
    let default = Temperature {
        text: "20 degC".to_string(),
        kelvin: DEFAULT_WATER_TEMPERATURE_K,
    };
    let temperature = case.fluid.temperature.as_ref().unwrap_or(&default);
    let Some(water) = water_density_at(temperature) else {
        return true;
    };
    (case.fluid.density.value.si - water.si).abs() > RHO_TOLERANCE * water.si
}
