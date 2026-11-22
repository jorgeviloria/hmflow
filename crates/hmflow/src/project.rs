//! Proyecto abierto: el `.hmf`, su análisis y la malla.
//!
//! Es el único módulo que abre, guarda, analiza y aplica ediciones. El resto
//! de la ventana lee el resultado.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hm_core::{Diagnostic, Severity};
use hm_design::geometry::{BladePoint, Fiber};
use hm_design::meridian::{EdgeExtent, EdgeMode};
use hm_design::plan::PlanModel;
use hm_design::{CurvePoint, meridian::MeridionalModel};
use hm_engine::{
    Analysis, Case, CurvePoints, Density, DensitySource, DesignEdits, DesignOptions, DesignReport,
    Duty, Entered, Fluid, FluidKind, Intake, Opened, Temperature, analyze, audit,
    case_from_project, cli_message, edited_options, lock_selection, meridian_edits, new_project,
    open_project, recalc, report, update_design, update_point, water_density_at,
};
use hm_project::{Meridian, MeridianEdge, MeridianWall, Project};

use crate::design::DesignPoint;
use crate::mesh::{self, ImpellerMesh};

pub(crate) const CURVE_POINTS: usize = 51;

/// β(r) de una o varias fibras: nombre y pares `[r_mm, beta_deg]`.
pub(crate) type BladeCurves = Vec<(String, Vec<[f64; 2]>)>;

/// La planta que se enseña mientras la voluta no tenga sólido: D1, D2 y
/// álabes. La voluta calculada y su lengua esperan a estar en el modelo.
pub(crate) fn impeller_plan(model: &PlanModel) -> PlanModel {
    let mut curves = model.curves.clone();
    curves.retain(|curve| curve.name != "Lengua" && curve.name != "Voluta");
    PlanModel { curves }
}

/// Las cajas del corte meridional. Deja en paz la Bézier, las tapas y los
/// recortes: solo mueve el cubo y el borde de ataque.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MeridianForm {
    pub hub_diameter: String,
    pub edge_shroud: String,
    pub edge_hub: String,
    pub edge_extent: MeridianExtent,
    pub edge_extent_delta: String,
    pub edge_shape: MeridianShape,
    pub edge: MeridianEdge,
    pub shroud: MeridianWall,
    pub hub: MeridianWall,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MeridianExtent {
    #[default]
    Independent,
    DeltaZ,
    DeltaR,
}

impl MeridianExtent {
    pub(crate) const ALL: [Self; 3] = [Self::Independent, Self::DeltaZ, Self::DeltaR];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Independent => "Independiente",
            Self::DeltaZ => "Δz constante",
            Self::DeltaR => "Δr constante",
        }
    }

    pub(crate) fn token(self) -> &'static str {
        match self {
            Self::Independent => "independent",
            Self::DeltaZ => "delta_z",
            Self::DeltaR => "delta_r",
        }
    }

    fn from_edge(edge: EdgeExtent) -> Self {
        match edge {
            EdgeExtent::Independent => Self::Independent,
            EdgeExtent::DeltaZ => Self::DeltaZ,
            EdgeExtent::DeltaR => Self::DeltaR,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MeridianShape {
    #[default]
    Channel,
    Line,
}

impl MeridianShape {
    pub(crate) const ALL: [Self; 2] = [Self::Channel, Self::Line];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Channel => "Sigue el canal",
            Self::Line => "Recta entre extremos",
        }
    }

    pub(crate) fn token(self) -> &'static str {
        match self {
            Self::Channel => "channel",
            Self::Line => "line",
        }
    }

    fn from_mode(mode: EdgeMode) -> Self {
        match mode {
            EdgeMode::Channel => Self::Channel,
            EdgeMode::Line => Self::Line,
        }
    }
}

impl MeridianForm {
    pub(crate) fn from_project(project: &Project) -> Self {
        let edits = meridian_edits(project);
        let section = project.meridian.clone().unwrap_or_default();
        Self {
            hub_diameter: edits
                .hub_diameter
                .map(|value| format!("{value:.3}"))
                .unwrap_or_default(),
            edge_shroud: edits.edge_shroud.map(number_text).unwrap_or_default(),
            edge_hub: edits.edge_hub.map(number_text).unwrap_or_default(),
            edge_extent: MeridianExtent::from_edge(edits.edge_extent),
            edge_extent_delta: edits
                .edge_extent_delta
                .map(|value| format!("{value:.3}"))
                .unwrap_or_default(),
            edge_shape: MeridianShape::from_mode(edits.edge_mode),
            edge: section.edge,
            shroud: section.shroud,
            hub: section.hub,
        }
    }

    /// Escribe las cajas sobre la sección que ya hubiera. Lo que no se toca
    /// —Bézier, tapas, recortes y segmentos— se conserva.
    pub(crate) fn to_meridian(&self, base: Option<&Meridian>) -> Meridian {
        let mut meridian = base.cloned().unwrap_or_default();
        meridian.hub_diameter = length_field(&self.hub_diameter);
        meridian.edge_shroud = fraction_field(&self.edge_shroud);
        meridian.edge_hub = fraction_field(&self.edge_hub);
        meridian.edge_extent = self.edge_extent.token().to_string();
        meridian.edge_extent_delta = length_field(&self.edge_extent_delta);
        meridian.edge_shape = self.edge_shape.token().to_string();
        meridian.edge = normalize_edge(self.edge.clone());
        meridian.shroud = normalize_wall(self.shroud.clone());
        meridian.hub = normalize_wall(self.hub.clone());
        meridian
    }
}

fn normalize_wall(mut wall: MeridianWall) -> MeridianWall {
    wall.p2_z = length_field(&wall.p2_z);
    wall.p2_r = length_field(&wall.p2_r);
    wall.start_angle_deg = fraction_field(&wall.start_angle_deg);
    wall.start_length = length_field(&wall.start_length);
    wall.end_angle_deg = fraction_field(&wall.end_angle_deg);
    wall.end_length = length_field(&wall.end_length);
    wall
}

fn normalize_edge(mut edge: MeridianEdge) -> MeridianEdge {
    edge.p2_along = fraction_field(&edge.p2_along);
    edge.p2_offset = length_field(&edge.p2_offset);
    edge.start_angle_deg = fraction_field(&edge.start_angle_deg);
    edge.start_length = length_field(&edge.start_length);
    edge.end_angle_deg = fraction_field(&edge.end_angle_deg);
    edge.end_length = length_field(&edge.end_length);
    edge
}

fn blade_points(points: &[BladePoint]) -> Vec<[f64; 2]> {
    points
        .iter()
        .map(|point| [point.r * 1000.0, point.beta.to_degrees()])
        .collect()
}

/// Escribe `mm` si el número va sin unidad. Vacío sigue siendo automático.
pub(crate) fn length_field(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() || text.chars().any(char::is_alphabetic) {
        text.to_string()
    } else {
        format!("{text} mm")
    }
}

/// Escribe `deg` si el número va sin unidad. Vacío sigue siendo automático.
pub(crate) fn angle_field(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() || text.chars().any(char::is_alphabetic) {
        text.to_string()
    } else {
        format!("{text} deg")
    }
}

fn fraction_field(text: &str) -> String {
    text.trim().to_string()
}

fn number_text(value: f64) -> String {
    let mut text = format!("{value:.4}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

/// Deja las cajas del álabe con unidad antes de escribirlas.
pub(crate) fn normalized_blade_edits(edits: &DesignEdits) -> DesignEdits {
    DesignEdits {
        beta_bow1: angle_field(&edits.beta_bow1),
        beta_bow2: angle_field(&edits.beta_bow2),
        beta_bow1_hub: angle_field(&edits.beta_bow1_hub),
        beta_bow2_hub: angle_field(&edits.beta_bow2_hub),
        beta_bow1_shroud: angle_field(&edits.beta_bow1_shroud),
        beta_bow2_shroud: angle_field(&edits.beta_bow2_shroud),
        beta_hold1: fraction_field(&edits.beta_hold1),
        beta_hold2: fraction_field(&edits.beta_hold2),
        thickness_hub: length_field(&edits.thickness_hub),
        thickness_shroud: length_field(&edits.thickness_shroud),
        draft_angle: angle_field(&edits.draft_angle),
        outlet_hub_radius: length_field(&edits.outlet_hub_radius),
        beta_abscissa: edits.beta_abscissa.trim().to_string(),
        ..edits.clone()
    }
}

/// Un proyecto con todo lo que la ventana necesita para pintarlo.
pub(crate) struct Workspace {
    pub project: Project,
    pub analysis: Arc<Analysis>,
    pub mesh: Arc<ImpellerMesh>,
    pub triangles: usize,
    pub diagnostics: Vec<Diagnostic>,
    pub hub_diameter_mm: f64,
    pub blade_thickness_mm: f64,
    pub shroud_thickness_mm: f64,
}

impl Workspace {
    /// Proyecto nuevo a partir del punto de diseño.
    pub(crate) fn generate(point: &DesignPoint, name: &str) -> Result<Self, Vec<String>> {
        let case = case_from_point(point)?;
        let analysis = analyze(&case, CurvePoints::clamped(CURVE_POINTS))
            .map_err(|error| vec![cli_message(&error)])?;
        let mut project = new_project(name, &case, &analysis).map_err(engine_errors)?;
        if point.blade_count.is_some() {
            lock_selection(&mut project, "blade_count");
        }
        if point.beta2_deg.is_some() {
            lock_selection(&mut project, "beta2");
        }
        let diagnostics = audit(&project).into_vec();
        Self::from_analysis(project, analysis, diagnostics)
    }

    /// Proyecto leído de disco, ya validado por `open_project`.
    pub(crate) fn open(project: Project) -> Result<(Self, Opened), Vec<String>> {
        let opened = open_project(&project).map_err(editor_errors)?;
        let analysis =
            analyze(&opened.case, CurvePoints::clamped(CURVE_POINTS)).map_err(engine_errors)?;
        let workspace =
            Self::from_analysis(project, analysis, opened.diagnostics.clone().into_vec())?;
        Ok((workspace, opened))
    }

    /// Aplica un punto nuevo sin tocar las selecciones ni las medidas.
    pub(crate) fn with_point(&self, point: &DesignPoint) -> Result<Self, Vec<String>> {
        let mut case = case_from_project(&self.project).map_err(engine_errors)?;
        let locked_density = case.fluid.density.clone();
        apply_point(&mut case, point)?;
        if matches!(
            self.project.params.get("rho"),
            Some(hm_project::Param::Locked { .. })
        ) {
            case.fluid.density = locked_density;
        }
        let analysis = analyze(&case, CurvePoints::clamped(CURVE_POINTS)).map_err(engine_errors)?;
        let project =
            update_point(self.project.clone(), &case, &analysis).map_err(engine_errors)?;
        let diagnostics = audit(&project).into_vec();
        Self::from_analysis(project, analysis, diagnostics)
    }

    /// Aplica las cajas del rodete y recalcula.
    pub(crate) fn with_design(&self, edits: &DesignEdits) -> Result<Self, Vec<String>> {
        let recalculated = update_design(self.project.clone(), edits).map_err(engine_errors)?;
        let case = case_from_project(&recalculated.project).map_err(engine_errors)?;
        let analysis = analyze(&case, CurvePoints::clamped(CURVE_POINTS)).map_err(engine_errors)?;
        let mut diagnostics = recalculated.diagnostics.into_vec();
        diagnostics.extend(audit(&recalculated.project).into_vec());
        Self::from_analysis(recalculated.project, analysis, diagnostics)
    }

    /// Aplica las cajas del meridiano y recalcula.
    pub(crate) fn with_meridian(&self, form: &MeridianForm) -> Result<Self, Vec<String>> {
        let mut project = self.project.clone();
        project.meridian = Some(form.to_meridian(project.meridian.as_ref()));
        let recalculated = recalc(project, false).map_err(engine_errors)?;
        let case = case_from_project(&recalculated.project).map_err(engine_errors)?;
        let analysis = analyze(&case, CurvePoints::clamped(CURVE_POINTS)).map_err(engine_errors)?;
        let mut diagnostics = recalculated.diagnostics.into_vec();
        diagnostics.extend(audit(&recalculated.project).into_vec());
        Self::from_analysis(recalculated.project, analysis, diagnostics)
    }

    /// Dibuja el meridiano de las cajas sin escribir nada.
    pub(crate) fn meridian_preview(
        &self,
        form: &MeridianForm,
    ) -> Result<MeridionalModel, Vec<String>> {
        let mut project = self.project.clone();
        project.meridian = Some(form.to_meridian(project.meridian.as_ref()));
        hm_engine::meridian(&project).map_err(engine_errors)
    }

    /// β(r) de las cajas del álabe, sin escribir nada.
    pub(crate) fn blade_preview(&self, edits: &DesignEdits) -> Result<BladeCurves, Vec<String>> {
        let options = edited_options(Some(&self.project), edits).map_err(engine_errors)?;
        let mut case = case_from_project(&self.project).map_err(engine_errors)?;
        case.design = options;
        let analysis = analyze(&case, CurvePoints::MINIMUM).map_err(engine_errors)?;
        let geometry = analysis
            .geometry
            .as_ref()
            .map_err(|error| vec![error.to_string()])?;
        let mut curves = Vec::new();
        if geometry.impeller.fibers.is_empty() {
            curves.push(("Álabe".to_string(), blade_points(&geometry.impeller.blade)));
        } else {
            for fiber in &geometry.impeller.fibers {
                let name = match fiber.fiber {
                    Fiber::Hub => "Cubo",
                    Fiber::Mean => "Media",
                    Fiber::Shroud => "Tapa",
                };
                curves.push((
                    name.to_string(),
                    fiber
                        .points
                        .iter()
                        .map(|point| [point.r * 1000.0, point.beta.to_degrees()])
                        .collect(),
                ));
            }
        }
        Ok(curves)
    }

    /// Rehace los automáticos. Con `reselect`, también las selecciones manuales.
    pub(crate) fn recalculated(&self, reselect: bool) -> Result<Self, Vec<String>> {
        let recalculated = recalc(self.project.clone(), reselect).map_err(engine_errors)?;
        let case = case_from_project(&recalculated.project).map_err(engine_errors)?;
        let analysis = analyze(&case, CurvePoints::clamped(CURVE_POINTS)).map_err(engine_errors)?;
        let mut diagnostics = recalculated.diagnostics.into_vec();
        diagnostics.extend(audit(&recalculated.project).into_vec());
        Self::from_analysis(recalculated.project, analysis, diagnostics)
    }

    fn from_analysis(
        project: Project,
        analysis: Analysis,
        base: Vec<Diagnostic>,
    ) -> Result<Self, Vec<String>> {
        let result = &analysis.result;
        let geometry = analysis
            .geometry
            .as_ref()
            .map_err(|error| vec![format!("HM-GEO-001 · {error}")])?;
        let mechanics = analysis.mechanics.as_ref().ok();
        let edits = meridian_edits(&project);
        let meridional = hm_design::meridian::meridional_model_with(result, &edits)
            .ok()
            .or_else(|| hm_design::meridian::meridional_model(result).ok());
        let hub_diameter_mm = meridional
            .as_ref()
            .map(|model| model.params.d1i)
            .or_else(|| mechanics.map(|mechanics| mechanics.hub_diameter * 1000.0))
            .unwrap_or(0.0);
        let blade_thickness_mm = mechanics
            .map(|mechanics| mechanics.blade_thickness * 1000.0)
            .unwrap_or(0.0);
        let shroud_thickness_mm = mechanics
            .map(|mechanics| mechanics.shroud_thickness * 1000.0)
            .unwrap_or(0.0);
        let mesh = Arc::new(mesh::impeller(
            result,
            geometry,
            meridional.as_ref(),
            mechanics,
        ));
        let triangles = mesh.indices.len() / 3;
        let mut diagnostics = base;
        diagnostics.extend(analysis.diagnostics.iter().cloned());
        Ok(Self {
            project,
            analysis: Arc::new(analysis),
            mesh,
            triangles,
            diagnostics: dedup(diagnostics),
            hub_diameter_mm,
            blade_thickness_mm,
            shroud_thickness_mm,
        })
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        self.project.save(path).map_err(|error| error.to_string())
    }

    pub(crate) fn report(&self, points: usize) -> Result<DesignReport, Vec<String>> {
        let points = CurvePoints::new(points)
            .ok_or_else(|| vec![format!("{points} puntos de curva no es válido")])?;
        report(&self.project, points).map_err(engine_errors)
    }

    pub(crate) fn meridian(&self) -> Result<MeridionalModel, Vec<String>> {
        hm_engine::meridian(&self.project).map_err(engine_errors)
    }

    pub(crate) fn plan(&self) -> Result<PlanModel, Vec<String>> {
        hm_engine::plan(&self.project).map_err(engine_errors)
    }

    pub(crate) fn name(&self) -> &str {
        &self.project.project.name
    }

    pub(crate) fn point(&self) -> Result<DesignPoint, String> {
        point_from_project(&self.project)
    }

    pub(crate) fn curves(&self) -> &[CurvePoint] {
        &self.analysis.curve
    }

    pub(crate) fn design_flow(&self) -> f64 {
        self.analysis.input.q.si * 3600.0
    }

    pub(crate) fn metrics(&self) -> [(String, String); 6] {
        let result = &self.analysis.result;
        [
            ("D2".to_string(), format!("{:.0} mm", result.d2.si * 1000.0)),
            ("nq".to_string(), format!("{:.1}", result.nq)),
            (
                "Eficiencia".to_string(),
                format!("{:.1} %", result.eta * 100.0),
            ),
            (
                "NPSHr".to_string(),
                format!("{:.2} m", result.npshr_design.si),
            ),
            (
                "P eje".to_string(),
                format!("{:.1} kW", result.p_shaft.si / 1000.0),
            ),
            (
                "Álabes".to_string(),
                format!("{}", result.selection.blade_count),
            ),
        ]
    }

    pub(crate) fn warnings(&self) -> Vec<String> {
        self.diagnostics
            .iter()
            .filter(|diagnostic| {
                matches!(
                    diagnostic.severity,
                    Severity::Warning | Severity::Error | Severity::Blocking
                )
            })
            .map(|diagnostic| format!("{} · {}", diagnostic.code, diagnostic.message))
            .collect()
    }

    pub(crate) fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|diagnostic| {
                matches!(
                    diagnostic.severity,
                    Severity::Warning | Severity::Error | Severity::Blocking
                )
            })
            .count()
    }

    pub(crate) fn status_line(&self) -> String {
        let result = &self.analysis.result;
        format!(
            "D2 {:.0} mm · nq {:.1} · η {:.1} % · NPSHr {:.2} m · P {:.1} kW · {} aviso{}",
            result.d2.si * 1000.0,
            result.nq,
            result.eta * 100.0,
            result.npshr_design.si,
            result.p_shaft.si / 1000.0,
            self.warning_count(),
            if self.warning_count() == 1 { "" } else { "s" }
        )
    }
}

/// Punto de diseño con el `.hmf` ya abierto.
pub(crate) fn point_from_project(project: &Project) -> Result<DesignPoint, String> {
    let q = parse_quantity(&project.operating.q)?;
    let h = parse_quantity(&project.operating.h)?;
    let n = parse_quantity(&project.operating.n)?;
    let temperature = if project.operating.temperature.trim().is_empty() {
        20.0
    } else {
        parse_quantity(&project.operating.temperature)? - 273.15
    };
    let npsha = if project.operating.npsha.trim().is_empty() {
        None
    } else {
        Some(parse_quantity(&project.operating.npsha)?)
    };
    Ok(DesignPoint {
        q_m3h: q * 3600.0,
        h_m: h,
        n_rpm: n * 60.0,
        npsha_m: npsha,
        temperature_c: temperature,
        blade_count: None,
        beta2_deg: None,
    })
}

/// Caso de agua con las opciones por defecto y el punto escrito.
pub(crate) fn case_from_point(point: &DesignPoint) -> Result<Case, Vec<String>> {
    let temperature = Temperature {
        text: format!("{} degC", point.temperature_c),
        kelvin: point.temperature_c + 273.15,
    };
    let density = water_density_at(&temperature)
        .ok_or_else(|| vec!["El agua no tiene densidad tabulada a esa temperatura.".to_string()])?;
    let mut case = Case {
        pump_type: hm_engine::PumpType::EndSuction,
        duty: Duty {
            q: entered(&format!("{} m3/h", point.q_m3h))?,
            h: entered(&format!("{} m", point.h_m))?,
            n: entered(&format!("{} rpm", point.n_rpm))?,
        },
        fluid: Fluid {
            kind: FluidKind::Water,
            temperature: Some(temperature),
            density: Density {
                value: density,
                source: DensitySource::WaterAtTemperature,
            },
            viscosity: None,
        },
        intake: match point.npsha_m {
            Some(value) => Intake::Available(entered(&format!("{value} m"))?),
            None => Intake::None,
        },
        mechanical_efficiency: None,
        design: DesignOptions {
            blade_count: point.blade_count,
            beta2_rad: point.beta2_deg.map(f64::to_radians),
            ..DesignOptions::default()
        },
    };
    apply_point(&mut case, point)?;
    Ok(case)
}

fn apply_point(case: &mut Case, point: &DesignPoint) -> Result<(), Vec<String>> {
    let temperature = Temperature {
        text: format!("{} degC", point.temperature_c),
        kelvin: point.temperature_c + 273.15,
    };
    let density = water_density_at(&temperature)
        .ok_or_else(|| vec!["El agua no tiene densidad tabulada a esa temperatura.".to_string()])?;
    case.duty = Duty {
        q: entered(&format!("{} m3/h", point.q_m3h))?,
        h: entered(&format!("{} m", point.h_m))?,
        n: entered(&format!("{} rpm", point.n_rpm))?,
    };
    case.fluid.kind = FluidKind::Water;
    case.fluid.temperature = Some(temperature);
    case.fluid.density = Density {
        value: density,
        source: DensitySource::WaterAtTemperature,
    };
    case.fluid.viscosity = None;
    case.intake = match point.npsha_m {
        Some(value) => Intake::Available(entered(&format!("{value} m"))?),
        None => Intake::None,
    };
    Ok(())
}

fn entered(text: &str) -> Result<Entered, Vec<String>> {
    Entered::parse(text).map_err(|error| vec![error.to_string()])
}

fn parse_quantity(text: &str) -> Result<f64, String> {
    hm_units::parse_quantity(text)
        .map(|quantity| quantity.si)
        .map_err(|error| error.to_string())
}

fn engine_errors(error: hm_engine::EngineError) -> Vec<String> {
    match error {
        hm_engine::EngineError::Invalid { diagnostics }
        | hm_engine::EngineError::DesignHasErrors { diagnostics }
        | hm_engine::EngineError::RecalculatedInvalid { diagnostics } => diagnostics
            .iter()
            .map(|diagnostic| format!("{} · {}", diagnostic.code, diagnostic.message))
            .collect(),
        other => vec![cli_message(&other)],
    }
}

fn editor_errors(error: hm_engine::EditorError) -> Vec<String> {
    match error {
        hm_engine::EditorError::Invalid { diagnostics } => diagnostics
            .iter()
            .map(|diagnostic| format!("{} · {}", diagnostic.code, diagnostic.message))
            .collect(),
        hm_engine::EditorError::Unsupported { reason } => vec![reason],
    }
}

fn dedup(diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let mut seen = HashSet::new();
    diagnostics
        .into_iter()
        .filter(|diagnostic| seen.insert((diagnostic.code.clone(), diagnostic.message.clone())))
        .collect()
}

/// Una foto del proyecto para deshacer y rehacer.
#[derive(Clone)]
pub(crate) struct Snapshot {
    pub project: Project,
    pub analysis: Arc<Analysis>,
    pub mesh: Arc<ImpellerMesh>,
    pub triangles: usize,
    pub diagnostics: Vec<Diagnostic>,
    pub hub_diameter_mm: f64,
    pub blade_thickness_mm: f64,
    pub shroud_thickness_mm: f64,
    pub revision: u64,
}

#[derive(Default)]
pub(crate) struct Journal {
    entries: Vec<Snapshot>,
    cursor: usize,
}

impl Journal {
    pub(crate) fn reset(&mut self, snapshot: Snapshot) {
        self.entries.clear();
        self.entries.push(snapshot);
        self.cursor = 0;
    }

    pub(crate) fn push(&mut self, snapshot: Snapshot) {
        self.entries.truncate(self.cursor + 1);
        self.entries.push(snapshot);
        self.cursor = self.entries.len() - 1;
    }

    pub(crate) fn current(&self) -> Option<&Snapshot> {
        self.entries.get(self.cursor)
    }

    pub(crate) fn undo(&mut self) -> Option<Snapshot> {
        if self.cursor == 0 {
            return None;
        }
        self.cursor -= 1;
        self.entries.get(self.cursor).cloned()
    }

    pub(crate) fn redo(&mut self) -> Option<Snapshot> {
        let next = self.cursor + 1;
        if next >= self.entries.len() {
            return None;
        }
        self.cursor = next;
        self.entries.get(self.cursor).cloned()
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn position(&self) -> usize {
        self.cursor
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.cursor + 1 < self.entries.len()
    }
}

impl Workspace {
    pub(crate) fn snapshot(&self, revision: u64) -> Snapshot {
        Snapshot {
            project: self.project.clone(),
            analysis: Arc::clone(&self.analysis),
            mesh: Arc::clone(&self.mesh),
            triangles: self.triangles,
            diagnostics: self.diagnostics.clone(),
            hub_diameter_mm: self.hub_diameter_mm,
            blade_thickness_mm: self.blade_thickness_mm,
            shroud_thickness_mm: self.shroud_thickness_mm,
            revision,
        }
    }

    pub(crate) fn from_snapshot(snapshot: Snapshot) -> Self {
        Self {
            project: snapshot.project,
            analysis: snapshot.analysis,
            mesh: snapshot.mesh,
            triangles: snapshot.triangles,
            diagnostics: snapshot.diagnostics,
            hub_diameter_mm: snapshot.hub_diameter_mm,
            blade_thickness_mm: snapshot.blade_thickness_mm,
            shroud_thickness_mm: snapshot.shroud_thickness_mm,
        }
    }
}

/// Diálogo nativo para abrir un `.hmf`.
pub(crate) fn pick_open() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Proyecto de HMFlow", &["hmf"])
        .pick_file()
}

/// Diálogo nativo para guardar un `.hmf`.
pub(crate) fn pick_save(current: Option<&Path>, name: &str) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().add_filter("Proyecto de HMFlow", &["hmf"]);
    if let Some(parent) = current.and_then(Path::parent) {
        dialog = dialog.set_directory(parent);
    }
    if let Some(name) = current
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
    {
        dialog = dialog.set_file_name(name);
    } else {
        dialog = dialog.set_file_name(format!("{}.hmf", file_stem(name)));
    }
    let path = dialog.save_file()?;
    Some(with_extension(path))
}

/// Diálogo nativo para exportar un archivo de texto.
pub(crate) fn pick_export(stem: &str, extension: &str, label: &str) -> Option<PathBuf> {
    let path = rfd::FileDialog::new()
        .add_filter(label, &[extension])
        .set_file_name(format!("{}.{}", file_stem(stem), extension))
        .save_file()?;
    if path.extension().is_none() {
        let mut path = path;
        path.set_extension(extension);
        Some(path)
    } else {
        Some(path)
    }
}

fn file_stem(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|character| {
            if character.is_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '-'
            }
        })
        .collect();
    let stem = stem.trim_matches('-');
    if stem.is_empty() {
        "diseno".to_string()
    } else {
        stem.to_string()
    }
}

fn with_extension(mut path: PathBuf) -> PathBuf {
    if path.extension().is_none() {
        path.set_extension("hmf");
    }
    path
}

/// Últimos proyectos abiertos. Vive fuera del `.hmf`.
pub(crate) fn recents() -> Vec<PathBuf> {
    let Some(path) = recents_path() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(8)
        .map(PathBuf::from)
        .collect()
}

pub(crate) fn remember(path: &Path) {
    if cfg!(test) {
        return;
    }
    let Some(file) = recents_path() else {
        return;
    };
    let mut paths = recents();
    paths.retain(|candidate| candidate != path);
    paths.insert(0, path.to_path_buf());
    paths.truncate(8);
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text = paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let _ = std::fs::write(file, text + "\n");
}

fn recents_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let base = if cfg!(target_os = "macos") {
        PathBuf::from(home).join("Library/Application Support/HMFlow")
    } else {
        PathBuf::from(home).join(".config/hmflow")
    };
    Some(base.join("recent.txt"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sample_generates_a_project() {
        for (name, _, point) in crate::design::SAMPLES {
            let workspace = Workspace::generate(&point, name)
                .unwrap_or_else(|errors| panic!("{name}: {}", errors.join(" · ")));
            assert!(workspace.analysis.result.d2.si > 0.0, "{name}");
            assert!(!workspace.mesh.indices.is_empty(), "{name}");
            assert_eq!(workspace.curves().len(), CURVE_POINTS, "{name}");
        }
    }

    #[test]
    fn a_saved_project_opens_with_the_same_curves() {
        let workspace =
            Workspace::generate(&DesignPoint::default(), "ida y vuelta").expect("diseño válido");
        let text = workspace.project.to_toml().expect("toml");
        let loaded = Project::from_toml(&text).expect("proyecto válido");
        let (opened, _) = Workspace::open(loaded).expect("abre");
        assert_eq!(
            opened.project.to_toml().expect("toml"),
            workspace.project.to_toml().expect("toml")
        );
        assert_eq!(opened.curves().len(), workspace.curves().len());
    }

    #[test]
    fn changing_the_point_keeps_the_impeller_selection() {
        let workspace = Workspace::generate(
            &DesignPoint {
                blade_count: Some(7),
                ..DesignPoint::default()
            },
            "selección",
        )
        .expect("diseño válido");
        let edited = workspace
            .with_point(&DesignPoint {
                h_m: 50.0,
                blade_count: None,
                ..workspace.point().expect("punto")
            })
            .expect("punto válido");
        assert_eq!(edited.analysis.result.selection.blade_count, 7);
        assert!((edited.point().expect("punto").h_m - 50.0).abs() < 1.0e-9);
    }

    #[test]
    fn the_curves_run_from_03_to_13_of_the_design_flow() {
        let workspace =
            Workspace::generate(&DesignPoint::default(), "curvas").expect("diseño válido");
        let curves = workspace.curves();
        let design = workspace.design_flow();
        assert!((curves[0].q.value() / design - 0.3).abs() < 1.0e-9);
        assert!((curves[curves.len() - 1].q.value() / design - 1.3).abs() < 1.0e-9);
    }

    #[test]
    fn a_meridian_edit_changes_the_cut_and_persists() {
        let workspace =
            Workspace::generate(&DesignPoint::default(), "meridiano").expect("diseño válido");
        let mut form = MeridianForm::from_project(&workspace.project);
        form.hub_diameter = "45".to_string();
        form.edge_shroud = "0.1".to_string();
        form.edge_extent = MeridianExtent::DeltaZ;
        form.edge_extent_delta = "2".to_string();
        form.shroud.p2_z = "10".to_string();
        form.shroud.p2_r = "50".to_string();
        form.edge.start_length = "3".to_string();
        let edited = workspace.with_meridian(&form).expect("meridiano válido");
        let project = &edited.project;
        let section = project.meridian.as_ref().expect("sección escrita");
        assert_eq!(section.hub_diameter, "45 mm");
        assert_eq!(section.edge_extent, "delta_z");
        assert_eq!(section.edge_extent_delta, "2 mm");
        let edits = meridian_edits(project);
        assert_eq!(edits.hub_diameter, Some(45.0));
        assert_eq!(edits.edge_shroud, Some(0.1));
        assert_eq!(edits.edge_extent, EdgeExtent::DeltaZ);
        assert_eq!(
            edits.wall(hm_design::meridian::Wall::Shroud).p2,
            Some([10.0, 50.0])
        );
        assert_eq!(edits.edge.start_length, Some(3.0));
        let text = project.to_toml().expect("toml");
        let loaded = Project::from_toml(&text).expect("proyecto válido");
        assert_eq!(
            meridian_edits(&loaded).hub_diameter,
            Some(45.0),
            "el .hmf conserva el cubo"
        );
    }

    #[test]
    fn an_impossible_meridian_edit_is_rejected() {
        let workspace =
            Workspace::generate(&DesignPoint::default(), "meridiano malo").expect("diseño válido");
        let mut form = MeridianForm::from_project(&workspace.project);
        form.edge_shroud = "1.5".to_string();
        assert!(workspace.with_meridian(&form).is_err());
    }

    #[test]
    fn a_blade_edit_changes_the_bow_and_persists() {
        let workspace =
            Workspace::generate(&DesignPoint::default(), "álabe").expect("diseño válido");
        let mut edits = hm_engine::design_edits(&workspace.project);
        edits.beta_bow1 = "10".to_string();
        edits.beta_hold1 = "0.2".to_string();
        let edits = normalized_blade_edits(&edits);
        let edited = workspace.with_design(&edits).expect("álabe válido");
        assert!((edited.analysis.result.selection.blade_bow_deg.0 - 10.0).abs() < 1.0e-9);
        assert!((edited.analysis.result.selection.blade_hold.0 - 0.2).abs() < 1.0e-9);
        let loaded =
            Project::from_toml(&edited.project.to_toml().expect("toml")).expect("proyecto válido");
        let read = hm_engine::design_edits(&loaded);
        assert_eq!(read.beta_bow1, "10 deg");
        assert_eq!(read.beta_hold1, "0.2");
    }

    #[test]
    fn the_blade_preview_returns_at_least_one_curve() {
        let workspace =
            Workspace::generate(&DesignPoint::default(), "vista álabe").expect("diseño válido");
        let edits = hm_engine::design_edits(&workspace.project);
        let curves = workspace.blade_preview(&edits).expect("vista previa");
        assert!(!curves.is_empty());
        assert!(curves.iter().all(|(_, points)| points.len() > 1));
    }

    #[test]
    fn the_report_has_the_requested_curve_points() {
        let workspace =
            Workspace::generate(&DesignPoint::default(), "informe").expect("diseño válido");
        let report = workspace.report(11).expect("informe válido");
        assert_eq!(report.format, hm_engine::REPORT_FORMAT);
        assert_eq!(report.curve.len(), 11);
        let json = serde_json::to_string_pretty(&report).expect("json");
        assert!(json.contains(hm_engine::REPORT_FORMAT));
        assert!(json.contains("\"curve\""));
    }

    #[test]
    fn the_plan_view_hides_the_volute_until_it_has_a_solid() {
        let workspace =
            Workspace::generate(&DesignPoint::default(), "planta").expect("diseño válido");
        let full = workspace.plan().expect("planta");
        assert!(full.curves.iter().any(|curve| curve.name == "Voluta"));
        assert!(full.curves.iter().any(|curve| curve.name == "Lengua"));
        let visible = impeller_plan(&full);
        assert!(!visible.curves.iter().any(|curve| curve.name == "Voluta"));
        assert!(!visible.curves.iter().any(|curve| curve.name == "Lengua"));
        assert!(visible.curves.iter().any(|curve| curve.name == "D1"));
        assert!(visible.curves.iter().any(|curve| curve.name == "D2"));
        assert!(
            visible
                .curves
                .iter()
                .any(|curve| curve.name.starts_with("Álabe"))
        );
    }

    #[test]
    fn the_2d_views_export_the_same_csv_as_the_kernel() {
        let workspace =
            Workspace::generate(&DesignPoint::default(), "geometría").expect("diseño válido");
        let plan = workspace.plan().expect("planta");
        assert_eq!(
            plan.to_csv(),
            hm_engine::plan(&workspace.project)
                .expect("planta")
                .to_csv()
        );
        assert_eq!(plan.fingerprint_text().len(), 16);
        let meridian = workspace.meridian().expect("meridiano");
        assert_eq!(
            meridian.to_csv(),
            hm_engine::meridian(&workspace.project)
                .expect("meridiano")
                .to_csv()
        );
        assert_eq!(meridian.fingerprint_text().len(), 16);
    }

    #[test]
    fn the_journal_walks_snapshots() {
        let first = Workspace::generate(&DesignPoint::default(), "journal").expect("diseño");
        let second = first
            .with_point(&DesignPoint {
                h_m: 50.0,
                ..first.point().expect("punto")
            })
            .expect("punto válido");
        let mut journal = Journal::default();
        journal.reset(first.snapshot(0));
        journal.push(second.snapshot(1));
        assert!(journal.can_undo());
        let undone = journal.undo().expect("deshacer");
        assert_eq!(undone.revision, 0);
        let redone = journal.redo().expect("rehacer");
        assert_eq!(redone.revision, 1);
    }
}
