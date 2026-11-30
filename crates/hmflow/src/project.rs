//! Proyecto abierto: el `.hmf`, su análisis y la malla.
//!
//! Es el único módulo que abre, guarda, analiza y aplica ediciones. El resto
//! de la ventana lee el resultado.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hm_core::{Diagnostic, Severity};
use hm_design::blade_flow::{BladeFlowError, BladePassage, blade_passage};
use hm_design::geometry::{Fiber, developed_chord};
use hm_design::material::{ImpellerMaterial, MaterialDimensions, MaterialError, MaterialField};
use hm_design::meridian::{EdgeExtent, EdgeMode};
use hm_design::plan::PlanModel;
use hm_design::{CurvePoint, RotorFamily, SpecialRotor, meridian::MeridionalModel, special_rotor};
use hm_engine::{
    Analysis, Case, CurvePoints, Density, DensitySource, DesignEdits, DesignOptions, DesignReport,
    Duty, Entered, Fluid, FluidKind, Intake, Opened, Temperature, analyze, analyze_with_meridian,
    audit, case_from_project, cli_message, edited_options, lock_selection, meridian_edits,
    new_project, open_project, recalc, report, update_design, update_point, water_density_at,
};
use hm_geometry::material_profile::MaterialProfiles;
use hm_project::{Meridian, MeridianCenterline, MeridianEdge, MeridianWall, Project};

use crate::design::DesignPoint;
use crate::mesh::{self, ImpellerMesh};

pub(crate) const CURVE_POINTS: usize = 51;

pub(crate) struct BladePreview {
    pub mesh: Arc<ImpellerMesh>,
    /// Escena 3D en vivo para el visor principal (malla + perfiles por span en f64).
    pub live_scene: Arc<crate::viewport3d::scene::CadScene>,
    pub curves: Vec<BladeCurve>,
    pub lean_deg: Vec<f64>,
    pub edge_sections: Vec<(Fiber, Vec<[f64; 2]>)>,
    pub edges: hm_design::blade_edges::BladeEdges,
    pub outlet_diameter_mm: f64,
    pub outlet: Option<hm_design::meridian::MeridianOutlet>,
}

pub(crate) struct BladeCurve {
    /// Fibra estándar equivalente si coincide con 0, 25 %, 50 %, 75 % o 100 %.
    pub fiber: Option<Fiber>,
    /// Fracción de span `0.0` (cubo) a `1.0` (tapa).
    pub span_fraction: f64,
    /// Etiqueta legible para la UI (p. ej. `"Cubo"`, `"33%"`, `"Media"`, `"Tapa"`).
    pub label: String,
    pub points: Vec<BladePlotPoint>,
    pub flow: Result<BladePassage, BladeFlowError>,
}

pub(crate) struct BladePlotPoint {
    pub m: f64,
    /// Abscisa meridional normalizada `ξ ∈ [0, 1]`.
    pub xi: f64,
    pub theta_deg: f64,
    pub beta_deg: f64,
    /// Ángulo relativo del flujo 1D `β_F(M)` en grados (si está disponible).
    pub beta_flow_deg: Option<f64>,
    /// Carga 1D `B'(M)` en m²/s (si está disponible).
    pub loading_b_prime: Option<f64>,
    /// Coordenada axial `z` en mm (para proyección periférica `(z, T)`).
    pub z_mm: f64,
    /// Arco circunferencial `T = r·θ` en mm (para proyección periférica `(z, T)`).
    pub t_arc_mm: f64,
    /// Curvatura conforme `κ_tm`.
    pub curvature_tm: f64,
}

/// La planta que se enseña mientras la voluta no tenga sólido: D1, D2 y
/// álabes. La voluta calculada y su lengua esperan a estar en el modelo.
pub(crate) fn impeller_plan(model: &PlanModel) -> PlanModel {
    let mut curves = model.curves.clone();
    curves.retain(|curve| curve.name != "Lengua" && curve.name != "Voluta");
    PlanModel { curves }
}

/// Las cajas del editor hidráulico del corte meridional.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MeridianForm {
    pub hub_diameter: String,
    pub axial_length: String,
    pub edge_shroud: String,
    pub edge_hub: String,
    pub edge_extent: MeridianExtent,
    pub edge_extent_delta: String,
    pub edge_shape: MeridianShape,
    pub edge: MeridianEdge,
    pub shroud: MeridianWall,
    pub hub: MeridianWall,
    pub centerline: MeridianCenterline,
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
            axial_length: edits
                .axial_length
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
            centerline: section.centerline,
        }
    }

    /// Escribe las cotas hidráulicas sobre la sección existente.
    pub(crate) fn to_meridian(&self, base: Option<&Meridian>) -> Meridian {
        let mut meridian = base.cloned().unwrap_or_default();
        meridian.hub_diameter = length_field(&self.hub_diameter);
        meridian.axial_length = length_field(&self.axial_length);
        meridian.edge_shroud = fraction_field(&self.edge_shroud);
        meridian.edge_hub = fraction_field(&self.edge_hub);
        meridian.edge_extent = self.edge_extent.token().to_string();
        meridian.edge_extent_delta = length_field(&self.edge_extent_delta);
        meridian.edge_shape = self.edge_shape.token().to_string();
        meridian.edge = normalize_edge(self.edge.clone());
        meridian.shroud = normalize_wall(self.shroud.clone());
        meridian.hub = normalize_wall(self.hub.clone());
        meridian.centerline = self.centerline.clone();
        meridian.centerline.offset_z = length_field(&self.centerline.offset_z);
        meridian.centerline.offset_r = length_field(&self.centerline.offset_r);
        meridian.centerline.area_percent = self
            .centerline
            .area_percent
            .each_ref()
            .map(|text| fraction_field(text));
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
        incidence: angle_field(&edits.incidence),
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
        outlet_width: length_field(&edits.outlet_width),
        beta_abscissa: edits.beta_abscissa.trim().to_string(),
        ..edits.clone()
    }
}

/// Un proyecto con todo lo que la ventana necesita para pintarlo.
#[derive(Clone)]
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
        let mut case = case_from_point(point)?;
        // Bloque A.1: todos los proyectos nuevos usan el motor moderno `ConformalTM` por defecto.
        if case.design.mean_line.is_none() {
            case.design.mean_line = Some(hm_design::MeanLineSetup::default());
        }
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
        let analysis = analyze_with_meridian(
            &opened.case,
            CurvePoints::clamped(CURVE_POINTS),
            &meridian_edits(&project),
        )
        .map_err(engine_errors)?;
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
        let analysis = analyze_with_meridian(
            &case,
            CurvePoints::clamped(CURVE_POINTS),
            &meridian_edits(&self.project),
        )
        .map_err(engine_errors)?;
        let project =
            update_point(self.project.clone(), &case, &analysis).map_err(engine_errors)?;
        let diagnostics = audit(&project).into_vec();
        Self::from_analysis(project, analysis, diagnostics)
    }

    /// Aplica las cajas del rodete y recalcula.
    pub(crate) fn with_design(&self, edits: &DesignEdits) -> Result<Self, Vec<String>> {
        if let Some(rotor) = edits.blade_setup.special {
            let mut workspace = self.clone();
            workspace.project.design.blade_setup.special = Some(rotor);
            workspace.install_special(rotor)?;
            return Ok(workspace);
        }
        let recalculated = update_design(self.project.clone(), edits).map_err(engine_errors)?;
        let case = case_from_project(&recalculated.project).map_err(engine_errors)?;
        let analysis = analyze_with_meridian(
            &case,
            CurvePoints::clamped(CURVE_POINTS),
            &meridian_edits(&recalculated.project),
        )
        .map_err(engine_errors)?;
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
        let analysis = analyze_with_meridian(
            &case,
            CurvePoints::clamped(CURVE_POINTS),
            &meridian_edits(&recalculated.project),
        )
        .map_err(engine_errors)?;
        let mut diagnostics = recalculated.diagnostics.into_vec();
        diagnostics.extend(audit(&recalculated.project).into_vec());
        Self::from_analysis(recalculated.project, analysis, diagnostics)
    }

    /// Dibuja el meridiano de las cajas sin escribir nada.
    pub(crate) fn meridian_preview(
        &self,
        form: &MeridianForm,
    ) -> Result<MeridionalModel, Vec<String>> {
        if let Some(rotor) = self.special_rotor() {
            return Err(vec![format!(
                "El rodete {} tiene dimensionamiento manual.",
                rotor.law.family().label()
            )]);
        }
        let meridian_section = form.to_meridian(self.project.meridian.as_ref());
        let edits = hm_engine::meridian_edits_of(&meridian_section);
        hm_design::meridian::meridional_model_with(&self.analysis.result, &edits)
            .map_err(|error| vec![error.to_string()])
    }

    /// Curvas y malla del álabe a partir de las mismas cajas, sin escribir nada.
    pub(crate) fn blade_preview(&self, edits: &DesignEdits) -> Result<BladePreview, Vec<String>> {
        if let Some(rotor) = edits.blade_setup.special {
            let (geometry, mesh) = special_mesh(rotor)?;
            let n_st = geometry.stations.len().max(2);
            let curves = [
                (Fiber::Hub, 0, 0.0, "Cubo"),
                (Fiber::Mean, special_rotor::SPANS / 2, 0.5, "Media"),
                (Fiber::Shroud, special_rotor::SPANS - 1, 1.0, "Tapa"),
            ]
            .into_iter()
            .map(|(fiber, span, span_fraction, label)| BladeCurve {
                fiber: Some(fiber),
                span_fraction,
                label: label.to_string(),
                flow: Err(BladeFlowError::ManualRotor),
                points: geometry
                    .stations
                    .iter()
                    .enumerate()
                    .map(|(i, row)| {
                        let point = row[span];
                        BladePlotPoint {
                            m: point.m,
                            xi: i as f64 / (n_st - 1) as f64,
                            theta_deg: point.mean.theta.to_degrees(),
                            beta_deg: point.beta.to_degrees(),
                            beta_flow_deg: None,
                            loading_b_prime: None,
                            z_mm: point.mean.z,
                            t_arc_mm: point.mean.r * point.mean.theta,
                            curvature_tm: 0.0,
                        }
                    })
                    .collect(),
            })
            .collect();
            let loft = geometry.to_blade_loft(
                rotor.blade_count,
                rotor.law == hm_design::RotorLaw::Barske,
            );
            let live_scene = Arc::new(
                crate::viewport3d::scene::CadScene::from_procedural_fallback(
                    0,
                    rotor.blade_count,
                    &mesh,
                    None,
                )
                .with_loft_span_profiles(&loft),
            );
            return Ok(BladePreview {
                mesh,
                live_scene,
                curves,
                lean_deg: Vec::new(),
                edge_sections: Vec::new(),
                edges: Default::default(),
                outlet_diameter_mm: rotor.diameter_mm,
                outlet: None,
            });
        }
        let options = edited_options(Some(&self.project), edits).map_err(engine_errors)?;
        let mut case = case_from_project(&self.project).map_err(engine_errors)?;
        case.design = options;
        let analysis =
            analyze_with_meridian(&case, CurvePoints::MINIMUM, &meridian_edits(&self.project))
                .map_err(engine_errors)?;
        let geometry = analysis
            .geometry
            .as_ref()
            .map_err(|error| vec![error.to_string()])?;
        let passage = |fiber| {
            blade_passage(
                &analysis.input,
                &analysis.result,
                &geometry.impeller,
                analysis.meridian.as_ref().ok(),
                fiber,
            )
        };
        let loadings = hm_design::blade_loading::impeller_loading_1d(
            &analysis.input,
            &analysis.result,
            &geometry.impeller,
        );
        let lean_deg = hm_design::blade_diagnostics::blade_lean_analysis(&geometry.impeller)
            .map(|l| l.station_lean_deg)
            .unwrap_or_default();
        let curves = if !geometry.impeller.spans.is_empty() {
            geometry
                .impeller
                .spans
                .iter()
                .enumerate()
                .map(|(idx, span)| {
                    let pct = (span.span_fraction * 100.0).round() as i32;
                    let label = match span.fiber {
                        Some(Fiber::Hub) => "Cubo".to_string(),
                        Some(Fiber::Mean) => "Media".to_string(),
                        Some(Fiber::Shroud) => "Tapa".to_string(),
                        _ => format!("{pct}%"),
                    };
                    let flow = hm_design::blade_flow::blade_passage_for_span(
                        &analysis.input,
                        &analysis.result,
                        &geometry.impeller,
                        idx,
                    );
                    let load_pts = loadings.get(idx).map(|l| l.points.as_slice());
                    let zt = hm_design::meanline::peripheral_zt_projection(span);
                    let arc_max = span.points.last().map_or(1.0, |p| p.arc.max(1.0e-6));
                    BladeCurve {
                        fiber: span.fiber,
                        span_fraction: span.span_fraction,
                        label,
                        flow,
                        points: span
                            .points
                            .iter()
                            .enumerate()
                            .map(|(j, point)| {
                                let lp = load_pts.and_then(|pts| pts.get(j));
                                let [z_mm, t_arc_mm] = zt
                                    .get(j)
                                    .copied()
                                    .unwrap_or([point.z * 1000.0, point.r * point.theta * 1000.0]);
                                BladePlotPoint {
                                    m: point.m,
                                    xi: lp.map_or_else(|| (point.arc / arc_max).clamp(0.0, 1.0), |p| p.xi),
                                    theta_deg: point.theta.to_degrees(),
                                    beta_deg: point.beta.to_degrees(),
                                    beta_flow_deg: lp.map(|p| p.beta_flow_rad.to_degrees()),
                                    loading_b_prime: lp.map(|p| p.loading_b_prime),
                                    z_mm,
                                    t_arc_mm,
                                    curvature_tm: span.curvature_tm.get(j).copied().unwrap_or(0.0),
                                }
                            })
                            .collect(),
                    }
                })
                .collect()
        } else if geometry.impeller.fibers.is_empty() {
            let points = &geometry.impeller.blade;
            let r0 = points.first().map_or(1.0, |point| point.r);
            let r_span = (points.last().map_or(r0 + 1.0, |p| p.r) - r0).max(1.0e-6);
            let load_pts = loadings.first().map(|l| l.points.as_slice());
            vec![BladeCurve {
                fiber: None,
                span_fraction: 0.5,
                label: "2D".to_string(),
                flow: passage(None),
                points: points
                    .iter()
                    .enumerate()
                    .map(|(j, point)| {
                        let lp = load_pts.and_then(|pts| pts.get(j));
                        BladePlotPoint {
                            m: (point.r / r0).ln(),
                            xi: lp.map_or_else(|| ((point.r - r0) / r_span).clamp(0.0, 1.0), |p| p.xi),
                            theta_deg: point.theta.to_degrees(),
                            beta_deg: point.beta.to_degrees(),
                            beta_flow_deg: lp.map(|p| p.beta_flow_rad.to_degrees()),
                            loading_b_prime: lp.map(|p| p.loading_b_prime),
                            z_mm: 0.0,
                            t_arc_mm: point.r * point.theta * 1000.0,
                            curvature_tm: 0.0,
                        }
                    })
                    .collect(),
            }]
        } else {
            geometry
                .impeller
                .fibers
                .iter()
                .enumerate()
                .map(|(idx, fiber)| {
                    let frac = fiber.fiber.section_index() as f64 / 4.0;
                    let label = match fiber.fiber {
                        Fiber::Hub => "Cubo".to_string(),
                        Fiber::Mean => "Media".to_string(),
                        Fiber::Shroud => "Tapa".to_string(),
                        _ => format!("{}%", (frac * 100.0).round() as i32),
                    };
                    let load_pts = loadings.get(idx).map(|l| l.points.as_slice());
                    let arc_max = fiber.points.last().map_or(1.0, |p| p.arc.max(1.0e-6));
                    BladeCurve {
                        fiber: Some(fiber.fiber),
                        span_fraction: frac,
                        label,
                        flow: passage(Some(fiber.fiber)),
                        points: fiber
                            .points
                            .iter()
                            .enumerate()
                            .map(|(j, point)| {
                                let lp = load_pts.and_then(|pts| pts.get(j));
                                BladePlotPoint {
                                    m: point.m,
                                    xi: lp.map_or_else(|| (point.arc / arc_max).clamp(0.0, 1.0), |p| p.xi),
                                    theta_deg: point.theta.to_degrees(),
                                    beta_deg: point.beta.to_degrees(),
                                    beta_flow_deg: lp.map(|p| p.beta_flow_rad.to_degrees()),
                                    loading_b_prime: lp.map(|p| p.loading_b_prime),
                                    z_mm: point.z * 1000.0,
                                    t_arc_mm: point.r * point.theta * 1000.0,
                                    curvature_tm: 0.0,
                                }
                            })
                            .collect(),
                    }
                })
                .collect()
        };
        let mesh = mesh::impeller(
            &analysis.result,
            geometry,
            analysis.meridian.as_ref().ok(),
            analysis.mechanics.as_ref().ok(),
        )
        .map_err(|error| vec![error.to_string()])?;
        let section = |points: Vec<([f64; 3], f64)>| {
            developed_chord(points.iter().map(|(position, _)| *position))
                .into_iter()
                .zip(points)
                .map(|(arc, (_, thickness))| [arc * 1000.0, thickness * 1000.0])
                .collect::<Vec<_>>()
        };
        let edge_sections = if !geometry.impeller.spans.is_empty() {
            let sp = &geometry.impeller.spans;
            let last = sp.len() - 1;
            let mid = sp.len() / 2;
            [
                (Fiber::Hub, &sp[0]),
                (Fiber::Mean, &sp[mid]),
                (Fiber::Shroud, &sp[last]),
            ]
            .into_iter()
            .map(|(fiber, span)| {
                (
                    fiber,
                    section(
                        span.points
                            .iter()
                            .map(|p| ([p.z, p.r, p.theta], p.thickness))
                            .collect(),
                    ),
                )
            })
            .collect()
        } else if geometry.impeller.fibers.is_empty() {
            let cylindrical = section(
                geometry
                    .impeller
                    .blade
                    .iter()
                    .map(|p| ([0.0, p.r, p.theta], p.thickness))
                    .collect(),
            );
            [Fiber::Hub, Fiber::Mean, Fiber::Shroud]
                .into_iter()
                .map(|fiber| (fiber, cylindrical.clone()))
                .collect()
        } else {
            geometry
                .impeller
                .fibers
                .iter()
                .filter(|fiber| matches!(fiber.fiber, Fiber::Hub | Fiber::Mean | Fiber::Shroud))
                .map(|fiber| {
                    (
                        fiber.fiber,
                        section(
                            fiber
                                .points
                                .iter()
                                .map(|p| ([p.z, p.r, p.theta], p.thickness))
                                .collect(),
                        ),
                    )
                })
                .collect()
        };
        let mesh = Arc::new(mesh);
        static LIVE_REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(100_000);
        let rev = LIVE_REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut live = crate::viewport3d::scene::CadScene::from_procedural_fallback(
            rev,
            analysis.result.selection.blade_count,
            &mesh,
            None,
        );
        if let Ok(loft) = hm_design::blade_loft::build_blade_loft(
            &analysis.result,
            &geometry.impeller,
            analysis.meridian.as_ref().ok(),
        ) {
            live = live.with_loft_span_profiles(&loft);
        }
        Ok(BladePreview {
            mesh,
            live_scene: Arc::new(live),
            curves,
            lean_deg,
            edge_sections,
            edges: analysis.result.selection.blade_edges,
            outlet_diameter_mm: analysis.result.d2.si * 1000.0,
            outlet: analysis.meridian.as_ref().ok().map(MeridionalModel::outlet),
        })
    }

    /// Rehace los automáticos. Con `reselect`, también las selecciones manuales.
    pub(crate) fn recalculated(&self, reselect: bool) -> Result<Self, Vec<String>> {
        let recalculated = recalc(self.project.clone(), reselect).map_err(engine_errors)?;
        let case = case_from_project(&recalculated.project).map_err(engine_errors)?;
        let analysis = analyze_with_meridian(
            &case,
            CurvePoints::clamped(CURVE_POINTS),
            &meridian_edits(&recalculated.project),
        )
        .map_err(engine_errors)?;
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
        let meridional = analysis.meridian.as_ref().ok();
        let hub_diameter_mm = meridional
            .map(|model| model.params.d1i)
            .or_else(|| mechanics.map(|mechanics| mechanics.hub_diameter * 1000.0))
            .unwrap_or(0.0);
        let blade_thickness_mm = mechanics
            .map(|mechanics| mechanics.blade_thickness * 1000.0)
            .unwrap_or(0.0);
        let shroud_thickness_mm = mechanics
            .map(|mechanics| mechanics.shroud_thickness * 1000.0)
            .unwrap_or(0.0);
        let mesh = Arc::new(
            mesh::impeller(result, geometry, meridional, mechanics)
                .map_err(|error| vec![format!("HM-GEO-001 · {error}")])?,
        );
        let triangles = mesh.indices.len() / 3;
        let mut diagnostics = base;
        diagnostics.extend(analysis.diagnostics.iter().cloned());
        let mut workspace = Self {
            project,
            analysis: Arc::new(analysis),
            mesh,
            triangles,
            diagnostics: dedup(diagnostics),
            hub_diameter_mm,
            blade_thickness_mm,
            shroud_thickness_mm,
        };
        if let Some(rotor) = workspace.special_rotor() {
            workspace.install_special(rotor)?;
            return Ok(workspace);
        }
        if let Some(material) = workspace.project.impeller_material {
            match workspace.with_material(dimensions_from_file(material)) {
                Ok(with_material) => return Ok(with_material),
                Err(error) => workspace.diagnostics.push(Diagnostic::warning(
                    "HM-MATERIAL-001",
                    format!("Revisa el material del rodete. {}", error.message),
                )),
            }
        }
        Ok(workspace)
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        self.project.save(path).map_err(|error| error.to_string())
    }

    pub(crate) fn special_rotor(&self) -> Option<SpecialRotor> {
        self.project.design.blade_setup.special
    }

    pub(crate) fn suggest_special(&self, family: RotorFamily) -> SpecialRotor {
        let duty = &self.analysis.input;
        special_rotor::suggest(family, duty.q.si, duty.h.si, duty.n.si * 60.0)
    }

    fn install_special(&mut self, rotor: SpecialRotor) -> Result<(), Vec<String>> {
        let (_, mesh) = special_mesh(rotor)?;
        self.triangles = mesh.indices.len() / 3;
        self.mesh = mesh;
        self.hub_diameter_mm = rotor.inner_diameter_mm;
        self.blade_thickness_mm = rotor.thickness_mm;
        self.shroud_thickness_mm = 0.0;
        self.diagnostics.clear();
        Ok(())
    }

    pub(crate) fn report(&self, points: usize) -> Result<DesignReport, Vec<String>> {
        let points = CurvePoints::new(points)
            .ok_or_else(|| vec![format!("{points} puntos de curva no es válido")])?;
        report(&self.project, points).map_err(engine_errors)
    }

    pub(crate) fn meridian(&self) -> Result<MeridionalModel, Vec<String>> {
        hm_engine::meridian(&self.project).map_err(engine_errors)
    }

    pub(crate) fn material_dimensions(&self) -> MaterialDimensions {
        if let Some(stored) = self.project.impeller_material {
            return dimensions_from_file(stored);
        }
        let mechanics = self.analysis.mechanics.as_ref().ok();
        let calculated =
            mechanics.map_or(self.analysis.result.d2.si * 0.02, |m| m.shroud_thickness);
        let thickness = (calculated * 100_000.0).ceil() / 100_000.0;
        let hub = self.hub_diameter_mm / 1000.0;
        let bore = mechanics.map_or(hub * 0.6, |m| m.shaft_min_diameter);
        MaterialDimensions {
            hub_thickness: thickness,
            shroud_thickness: thickness,
            bore_diameter: (bore * 1000.0).ceil() / 1000.0,
            boss_diameter: ((hub.max(bore + 2.0 * thickness)) * 1000.0).ceil() / 1000.0,
            boss_length: thickness * 2.0,
            hub_back: hm_design::material::HubBackProfile::default(),
        }
    }

    pub(crate) fn material(
        &self,
        dims: MaterialDimensions,
    ) -> Result<ImpellerMaterial, MaterialError> {
        self.material_with_profiles(dims, self.project.material_profiles.as_ref())
    }

    pub(crate) fn material_with_profiles(
        &self,
        dims: MaterialDimensions,
        profiles: Option<&MaterialProfiles>,
    ) -> Result<ImpellerMaterial, MaterialError> {
        let model = self.analysis.meridian.as_ref().map_err(|_| MaterialError {
            field: MaterialField::HubThickness,
            message: "Se necesita un canal meridional válido para definir el material.",
        })?;
        let material = ImpellerMaterial::build(model, dims, self.analysis.result.d2.si * 500.0)?;
        if let Some(profiles) = profiles {
            material.with_profiles(profiles)
        } else {
            Ok(material)
        }
    }

    pub(crate) fn with_material(&self, dims: MaterialDimensions) -> Result<Self, MaterialError> {
        self.with_material_profiles(dims, self.project.material_profiles.as_ref())
    }

    pub(crate) fn with_material_profiles(
        &self,
        dims: MaterialDimensions,
        profiles: Option<&MaterialProfiles>,
    ) -> Result<Self, MaterialError> {
        let section = self.material_with_profiles(dims, profiles)?;
        let mesh = self
            .mesh
            .with_material(&section, false)
            .ok_or(MaterialError {
                field: MaterialField::HubThickness,
                message: "Se necesita un perfil válido del álabe para obtener el rodete.",
            })?;
        let mut workspace = self.clone();
        workspace.project.material_profiles = profiles.filter(|p| !p.is_empty()).cloned();
        workspace.project.impeller_material = Some(hm_project::ImpellerMaterial {
            hub_thickness: dims.hub_thickness,
            shroud_thickness: dims.shroud_thickness,
            bore_diameter: dims.bore_diameter,
            boss_diameter: dims.boss_diameter,
            boss_length: dims.boss_length,
            hub_back: dims.hub_back,
        });
        workspace.triangles = mesh.indices.len() / 3;
        workspace.mesh = Arc::new(mesh);
        workspace
            .diagnostics
            .retain(|item| item.code != "HM-MATERIAL-001");
        Ok(workspace)
    }

    pub(crate) fn write_material_step(
        &self,
        path: &Path,
    ) -> Result<hm_cad_occt::impeller::Inspection, String> {
        if let Some(message) = self.material_step_limitation() {
            return Err(message.to_owned());
        }
        let special_rotor = self.special_rotor();
        let section = if special_rotor.is_some() {
            None
        } else {
            let stored = self.project.impeller_material.ok_or_else(|| {
                "Aplica las dimensiones del material antes de exportar.".to_string()
            })?;
            let dims = dimensions_from_file(stored);
            Some(
                self.material(dims)
                    .map_err(|error| error.message.to_owned())?,
            )
        };
        let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let existing = std::fs::metadata(&target).ok();
        if existing
            .as_ref()
            .is_some_and(|item| item.permissions().readonly())
        {
            return Err("El archivo STEP de destino es de solo lectura.".to_string());
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let temporary =
            target.with_file_name(format!(".hmflow-{}-{seq}.step.tmp", std::process::id()));
        let file = std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| e.to_string())?;
        drop(file);
        let result = (|| {
            let solid = if let Some(rotor) = special_rotor {
                // Bloque C.1: rodetes especiales (Barske, Axial, Inductor) vía SolidCore f64.
                let (_, solid) = ImpellerMesh::build_solidcore_special_rotor(rotor)?;
                solid
            } else {
                // Bloque A.3: exportar STEP vía SolidCore directo desde BladeLoftSpec (f64 puro)
                // para 2D, Free3d, Ruled3d, SemiAxial y todos los perfiles de borde (Bézier/Elipse/Lineal).
                let section = section.expect("sección de material validada");
                let geometry = self
                    .analysis
                    .geometry
                    .as_ref()
                    .map_err(|error| error.to_string())?;
                let meridian = self.analysis.meridian.as_ref().ok();
                hm_design::blade_loft::build_blade_loft(
                    &self.analysis.result,
                    &geometry.impeller,
                    meridian,
                )
                .map_err(|error| error.to_string())
                .and_then(|loft| {
                    ImpellerMesh::build_solidcore_impeller_from_loft(&loft, &section)
                })
                .or_else(|loft_err| {
                    self.mesh
                        .build_solidcore_impeller(
                            &section,
                            self.analysis.result.selection.blade_count,
                            1,
                        )
                        .map_err(|fallback_err| format!("{loft_err} (respaldo: {fallback_err})"))
                })?
            };
            solid
                .write_step(self.name(), &temporary)
                .map_err(|error| error.to_string())?;
            let metrics = solid.metrics();
            let inspection = hm_cad_occt::impeller::Inspection {
                diameter_mm: metrics.diameter_mm,
                bore_diameter_mm: metrics.bore_diameter_mm,
                volume_mm3: metrics.volume_mm3,
            };
            let file = std::fs::File::options()
                .write(true)
                .open(&temporary)
                .map_err(|e| e.to_string())?;
            if let Some(existing) = existing {
                file.set_permissions(existing.permissions())
                    .map_err(|e| e.to_string())?;
            }
            file.sync_all().map_err(|e| e.to_string())?;
            drop(file);
            std::fs::rename(&temporary, &target).map_err(|e| e.to_string())?;
            Ok(inspection)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(temporary);
        }
        result
    }

    pub(crate) fn material_step_limitation(&self) -> Option<&'static str> {
        if self.special_rotor().is_some() {
            return None;
        }
        if self.analysis.geometry.is_err() {
            return Some("La geometría hidráulica del rodete no es válida para exportar STEP.");
        }
        None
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
        if let Some(rotor) = self.special_rotor() {
            let inner = if rotor.law.family() == RotorFamily::Barske {
                "Ø ataque"
            } else {
                "Ø cubo"
            };
            let length = if rotor.law.family() == RotorFamily::Barske {
                "Altura del álabe"
            } else {
                "Cuerda axial"
            };
            return [
                ("Aplicación".into(), rotor.law.family().label().into()),
                ("Ø exterior".into(), format!("{:.2} mm", rotor.diameter_mm)),
                (inner.into(), format!("{:.2} mm", rotor.inner_diameter_mm)),
                (length.into(), format!("{:.2} mm", rotor.length_mm)),
                ("Espesor".into(), format!("{:.2} mm", rotor.thickness_mm)),
                ("Álabes".into(), rotor.blade_count.to_string()),
            ];
        }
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
        if let Some(rotor) = self.special_rotor() {
            return format!(
                "{} · {} · Ø {:.2} mm · {} álabes",
                rotor.law.family().label(),
                rotor.law.family().shape_label(),
                rotor.diameter_mm,
                rotor.blade_count,
            );
        }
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

fn special_mesh(
    rotor: SpecialRotor,
) -> Result<(special_rotor::RotorGeometry, Arc<ImpellerMesh>), Vec<String>> {
    let geometry = special_rotor::build(rotor).map_err(|error| vec![error.into()])?;
    let mesh = mesh::special_impeller(rotor, &geometry).map_err(|error| vec![error.into()])?;
    Ok((geometry, Arc::new(mesh)))
}

fn dimensions_from_file(stored: hm_project::ImpellerMaterial) -> MaterialDimensions {
    MaterialDimensions {
        hub_thickness: stored.hub_thickness,
        shroud_thickness: stored.shroud_thickness,
        bore_diameter: stored.bore_diameter,
        boss_diameter: stored.boss_diameter,
        boss_length: stored.boss_length,
        hub_back: stored.hub_back,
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
            blade_shape: hm_design::BladeShape::Automatic,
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
    fn custom_material_keeps_the_4hh_channel_and_exports_the_machined_profile() {
        use hm_geometry::material_profile::Profile;
        let (name, _, point) = crate::design::SAMPLES[4];
        let w = Workspace::generate(&point, name).unwrap();
        let mut edits = hm_engine::design_edits(&w.project);
        edits.blade_setup.shape = hm_design::BladeShape::Free2d;
        let w = w.with_design(&edits).unwrap();
        let dims = w.material_dimensions();
        let material = w.material(dims).unwrap();
        let mut hub = material.hub.editable_contour();
        let start = hub.face.nodes[0];
        let [end, boss] = material.hub.inlet[0];
        let [eye, bore] = material.hub.inlet[2];
        let radius = 1.2;
        let seat = bore + (boss - bore) / 3.0;
        hub.mount = Some(Profile::polyline(vec![
            start,
            [end, boss],
            [end, seat],
            [end - 2.0, seat],
            [end - 2.0, bore],
            [eye, bore],
        ]));
        assert!(hub.mount.as_mut().unwrap().fillet(1, radius));
        let mut shroud = material.shroud.editable_contour();
        let rim = shroud.face.nodes.len() - 1;
        let [z, r] = shroud.face.nodes[rim];
        shroud.face.move_node(rim, [z - 0.25, r]);
        let profiles = MaterialProfiles {
            hub: Some(hub),
            shroud: Some(shroud),
            ..MaterialProfiles::default()
        };
        let w = w
            .with_material_profiles(dims, Some(&profiles))
            .unwrap_or_else(|e| panic!("{:?}: {}", e.field, e.message));
        let project = Project::from_toml(&w.project.to_toml().unwrap()).unwrap();
        let (reopened, _) = Workspace::open(project).unwrap();
        assert_eq!(reopened.project.material_profiles.as_ref(), Some(&profiles));
        let edited = reopened.material(dims).unwrap();
        assert_eq!(material.hub.wall, edited.hub.wall);
        assert_eq!(material.shroud.wall, edited.shroud.wall);
        assert_eq!(reopened.triangles, w.triangles);
        assert!(reopened.mesh.with_material(&edited, true).is_some());
        let mut invalid = profiles.clone();
        invalid.hub.as_mut().unwrap().mount.as_mut().unwrap().nodes[3][1] = bore - 1.0;
        assert!(matches!(
            reopened.material_with_profiles(dims, Some(&invalid)),
            Err(MaterialError {
                field: MaterialField::HubContour,
                ..
            })
        ));
        if hm_cad_occt::occt_linked() {
            let path =
                std::env::temp_dir().join(format!("hmflow-custom-4hh-{}.step", std::process::id()));
            w.write_material_step(&path)
                .expect("STEP del contorno manual");
            let inspection = hm_cad_occt::impeller::inspect_step(&path);
            let fidelity = crate::mesh::step_audit::measure(
                "4hh_editado",
                &w.mesh,
                &path,
                edited.outlet_radius_mm,
                w.analysis.result.selection.blade_count,
            );
            let contents = std::fs::read_to_string(&path);
            let _ = std::fs::remove_file(&path);
            fidelity.expect("fidelidad del STEP del contorno manual");
            let inspection = inspection.expect("STEP reabierto como sólido");
            assert!((inspection.diameter_mm - edited.outlet_radius_mm * 2.0).abs() < 0.01);
            assert!((inspection.bore_diameter_mm - bore * 2.0).abs() < 0.01);
            assert!(
                contents
                    .unwrap()
                    .lines()
                    .filter(|line| line.contains("TOROIDAL_SURFACE"))
                    .any(|line| line.split(',').last().is_some_and(|end| end
                        .trim_end_matches(");")
                        .trim()
                        .parse::<f64>()
                        .is_ok_and(|actual| (actual - radius).abs() < 1e-6)))
            );
        }
    }

    #[test]
    fn impeller_material_exports_as_one_machined_solid() {
        let (name, _, point) = crate::design::SAMPLES[0];
        let w = Workspace::generate(&point, name).expect("proyecto");
        let mut edits = hm_engine::design_edits(&w.project);
        edits.blade_setup.shape = hm_design::BladeShape::Free2d;
        let w = w.with_design(&edits).expect("forma 2D");
        let dims = w.material_dimensions();
        let meridian = w.meridian().unwrap().fingerprint();
        let first = w.material(dims).unwrap();
        let dims = MaterialDimensions {
            shroud_thickness: dims.shroud_thickness + 0.0005,
            ..dims
        };
        let thicker = w.material(dims).unwrap();
        assert_eq!(thicker.hub.outer, first.hub.outer);
        assert_eq!(thicker.shroud.wall, first.shroud.wall);
        assert_ne!(thicker.shroud.outer, first.shroud.outer);
        let w = w.with_material(dims).expect("material");
        assert_eq!(w.meridian().unwrap().fingerprint(), meridian);
        let project = Project::from_toml(&w.project.to_toml().unwrap()).unwrap();
        let (saved, _) = Workspace::open(project).expect("reabre el material");
        assert_eq!(saved.material_dimensions(), dims);
        assert_eq!(saved.meridian().unwrap().fingerprint(), meridian);
        assert_eq!(saved.triangles, w.triangles);
        if hm_cad_occt::occt_linked() {
            let path =
                std::env::temp_dir().join(format!("hmflow-impeller-{}.step", std::process::id()));
            w.write_material_step(&path).expect("STEP válido");
            let read = hm_cad_occt::impeller::inspect_step(&path);
            let fidelity = crate::mesh::step_audit::measure(
                "radial_estandar",
                &w.mesh,
                &path,
                thicker.outlet_radius_mm,
                w.analysis.result.selection.blade_count,
            );
            let _ = std::fs::remove_file(path);
            fidelity.expect("fidelidad del STEP radial estándar");
            let inspection = read.expect("STEP reabierto como un sólido");
            assert!(
                (inspection.diameter_mm - w.analysis.result.d2.si * 1000.0).abs() < 0.01,
                "{inspection:?}"
            );
            assert!(inspection.volume_mm3 > 0.0);
            assert!((inspection.bore_diameter_mm - dims.bore_diameter * 1000.0).abs() < 0.01);
        }
    }

    #[test]
    fn impeller_material_from_another_design_exports() {
        let (name, _, point) = crate::design::SAMPLES[3];
        let w = Workspace::generate(&point, name).expect("proyecto");
        let mut edits = hm_engine::design_edits(&w.project);
        edits.blade_setup.shape = hm_design::BladeShape::Free2d;
        let w = w.with_design(&edits).expect("forma 2D");
        let w = w.with_material(w.material_dimensions()).expect("material");
        if hm_cad_occt::occt_linked() {
            let path = std::env::temp_dir()
                .join(format!("hmflow-impeller-large-{}.step", std::process::id()));
            let result = w.write_material_step(&path).expect("STEP válido");
            let reopened = hm_cad_occt::impeller::inspect_step(&path);
            let fidelity = crate::mesh::step_audit::measure(
                "radial_gran_caudal",
                &w.mesh,
                &path,
                result.diameter_mm / 2.0,
                w.analysis.result.selection.blade_count,
            );
            let _ = std::fs::remove_file(path);
            fidelity.expect("fidelidad del STEP radial de gran caudal");
            assert!((reopened.unwrap().diameter_mm - result.diameter_mm).abs() < 0.01);
        }
    }

    #[test]
    fn impeller_material_previews_mixed_blades_and_allows_solidcore_step() {
        let point = DesignPoint {
            q_m3h: 600.0,
            h_m: 45.0,
            n_rpm: 1750.0,
            ..DesignPoint::default()
        };
        let w = Workspace::generate(&point, "Álabe mixto").expect("proyecto");
        let w = w.with_material(w.material_dimensions()).expect("material");
        assert!(w.triangles > 0);
        // Bloque A.3: los álabes 3D/mixtos ahora exportan STEP directo vía SolidCore (f64).
        assert!(w.material_step_limitation().is_none());
    }

    #[test]
    #[ignore = "exportación CAD experimental del rodete semiaxial"]
    fn export_semiaxial_for_solidcore() {
        assert!(
            hm_cad_occt::occt_linked(),
            "la referencia requiere OpenCascade"
        );
        let workspace = Workspace::generate(
            &DesignPoint {
                q_m3h: 360.0,
                h_m: 15.0,
                n_rpm: 2900.0,
                ..DesignPoint::default()
            },
            "referencia semiaxial",
        )
        .unwrap();
        let mut edits = hm_engine::design_edits(&workspace.project);
        edits.impeller = "semi_axial".into();
        let workspace = workspace.with_design(&edits).unwrap();
        let analysis = &workspace.analysis;
        let model = analysis.meridian.as_ref().unwrap();
        let geometry = analysis.geometry.as_ref().unwrap();
        assert_eq!(geometry.impeller.fibers.len(), 3);
        let outlet = model.outlet();
        assert!(outlet.shroud[1] - outlet.hub[1] > 10.0);
        let material = workspace.material(workspace.material_dimensions()).unwrap();
        let mesh = crate::mesh::impeller_step_prototype(
            &analysis.result,
            geometry,
            model,
            analysis.mechanics.as_ref().ok(),
        )
        .unwrap();
        let count = analysis.result.selection.blade_count;
        let path =
            std::env::temp_dir().join(format!("hmflow-semiaxial-{}.step", std::process::id()));
        // Ambos motores interpolan las mismas 81 estaciones de cuerda.
        // Las sondas mantienen como referencia la malla de 241 estaciones.
        let audit = crate::mesh::step_audit::measure_oblique(
            "semiaxial_360_15",
            &mesh,
            &path,
            &material,
            count,
            || {
                mesh.write_step_with_chord_stride(&material, count, &path, 3)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            },
        );
        let _ = std::fs::remove_file(path);
        audit.expect("referencia OCCT de la descarga semiaxial");
    }

    #[test]
    fn blade_setup_changes_the_4hh_and_survives_reopening() {
        use hm_design::{BladeShape, BlockageMode, DraftAnchor, SlipModel};
        let (name, _, point) = crate::design::SAMPLES[4];
        let base = Workspace::generate(&point, name).expect("4HH");
        assert_eq!(base.project.design.blade_setup.shape, BladeShape::Automatic);
        assert!(base.analysis.result.nq < hm_design::AUTO_BLADE_2D_MAX_NQ);
        assert_eq!(base.analysis.result.selection.blade_shape, BladeShape::Free2d);
        assert!(
            base.analysis
                .geometry
                .as_ref()
                .unwrap()
                .impeller
                .fibers
                .is_empty()
        );
        let text = base.project.to_toml().unwrap();
        let legacy = Project::from_toml(&text.replace("by_application", "automatic")).unwrap();
        let (reopened, _) = Workspace::open(legacy).expect("abre el 4HH con la regla anterior");
        assert_eq!(
            reopened.project.design.blade_setup.shape,
            BladeShape::LegacyByNq
        );
        assert!(
            reopened
                .analysis
                .geometry
                .as_ref()
                .unwrap()
                .impeller
                .fibers
                .is_empty()
        );

        let mut edits = hm_engine::design_edits(&base.project);
        edits.blade_setup.blockage = BlockageMode::None;
        edits.blade_setup.draft_anchor = DraftAnchor::Shroud;
        edits.blade_setup.trailing_hub = Some(0.004);
        edits.blade_setup.trailing_shroud = Some(0.003);
        edits.blade_setup.slip_model = SlipModel::User;
        edits.blade_setup.slip_user = Some(0.81);
        edits.blade_setup.shockless_ratio = Some(1.10);
        edits.thickness_shroud = "7 mm".into();
        edits.draft_angle = "2 deg".into();
        let edited = base.with_design(&edits).expect("configuración del 4HH");
        let result = &edited.analysis.result;
        assert_eq!(result.selection.blade_shape, BladeShape::Free2d);
        assert!(
            edited
                .analysis
                .geometry
                .as_ref()
                .unwrap()
                .impeller
                .fibers
                .is_empty()
        );
        assert_eq!(result.inlet_shroud.tau, 1.0);
        let expected_cu = result.slip * result.u2.si
            - result.cm2.si / result.selection.beta2_deg.to_radians().tan();
        assert!((result.cu2.si - expected_cu).abs() < 1e-9);
        assert_eq!(result.outlet_hub.thickness, 0.004);
        assert_eq!(result.outlet_shroud.thickness, 0.003);
        assert!(result.inlet_hub.thickness > result.inlet_shroud.thickness);
        assert!((result.slip - 0.81).abs() < 1e-10);
        assert!((result.shockless_flow.si - 1.10 * edited.analysis.input.q.si).abs() < 1e-8);
        let project = Project::from_toml(&edited.project.to_toml().unwrap()).unwrap();
        let (reopened, _) = Workspace::open(project).expect("reabre el 4HH configurado");
        assert_eq!(
            hm_engine::design_edits(&reopened.project).blade_setup,
            edits.blade_setup
        );
        assert_eq!(reopened.mesh.indices, edited.mesh.indices);

        let mut edits_3d = hm_engine::design_edits(&base.project);
        edits_3d.blade_setup.shape = BladeShape::Free3d;
        let three_d = base.with_design(&edits_3d).expect("4HH explícito Free3d");
        let three_d_imp = &three_d.analysis.geometry.as_ref().unwrap().impeller;
        assert_eq!(three_d_imp.fibers.len(), 5);
        assert_eq!(three_d_imp.spans.len(), 5);

        edits.blade_setup.blockage = BlockageMode::Orthogonal;
        edits.blade_setup.shape = BladeShape::Free2d;
        let flat = base.with_design(&edits).expect("configuración 2D");
        assert!(
            flat.analysis
                .geometry
                .as_ref()
                .unwrap()
                .impeller
                .fibers
                .is_empty()
        );
        let r = &flat.analysis.result;
        let expected = 1.0
            / (1.0
                - f64::from(r.selection.blade_count) * r.inlet_shroud.thickness
                    / (std::f64::consts::PI * r.d1.si));
        assert!((r.inlet_shroud.tau - expected).abs() < 1e-10);
    }

    #[test]
    fn wastewater_automatic_selects_a_real_two_blade_2d_impeller() {
        use hm_design::{BladeShape, SlipModel};
        let base = Workspace::generate(&DesignPoint::default(), "Aguas residuales").unwrap();
        let mut edits = hm_engine::design_edits(&base.project);
        edits.blade_setup.slip_model = SlipModel::Wastewater;
        edits.beta2 = "30 deg".into();
        edits.blade_count = "1".into();
        let one = base.with_design(&edits).expect("rodete de un álabe");
        edits.blade_count = "2".into();
        let two = base.with_design(&edits).expect("rodete de dos álabes");
        assert_eq!(
            two.analysis.result.selection.blade_shape,
            BladeShape::Free2d
        );
        assert_eq!(two.analysis.result.selection.blade_count, 2);
        assert!(
            two.analysis
                .geometry
                .as_ref()
                .unwrap()
                .impeller
                .fibers
                .is_empty()
        );
        let blade_indices =
            |w: &Workspace| w.mesh.indices.len() - w.mesh.blade_index_start as usize;
        assert_eq!(blade_indices(&two), 2 * blade_indices(&one));
    }

    #[test]
    fn special_rotor_families_preview_their_own_geometry_and_reopen() {
        use hm_design::RotorLaw;
        let (name, _, point) = crate::design::SAMPLES[4];
        let base = Workspace::generate(&point, name).unwrap();
        for family in [
            RotorFamily::Barske,
            RotorFamily::Axial,
            RotorFamily::Inducer,
        ] {
            let rotor = base.suggest_special(family);
            let mut edits = hm_engine::design_edits(&base.project);
            edits.blade_setup.special = Some(rotor);
            let preview = base.blade_preview(&edits).expect(family.label());
            let special = base.with_design(&edits).expect(family.label());
            let source = special_rotor::build(rotor).expect(family.label());
            let begin = source.stations.first().unwrap();
            let end = source.stations.last().unwrap();
            match rotor.law {
                RotorLaw::Barske => {
                    for point in source.stations.iter().flatten() {
                        assert_eq!(point.mean.theta, 0.0);
                        assert!(
                            (point.pressure.r * point.pressure.theta.sin()
                                - rotor.thickness_mm * 0.5)
                                .abs()
                                < 1e-8
                        );
                    }
                    assert!((end[0].pressure.r * 2.0 - rotor.diameter_mm).abs() < 1e-8);
                }
                RotorLaw::Axial { .. } => {
                    assert!(begin[0].beta > begin[special_rotor::SPANS - 1].beta);
                    assert!(end[0].beta > begin[0].beta);
                    let wrap = |span: usize| end[span].mean.theta - begin[span].mean.theta;
                    assert!((wrap(0) - wrap(special_rotor::SPANS - 1)).abs() > 0.05);
                }
                RotorLaw::Inducer {
                    pitch_mm,
                    outlet_pitch_mm,
                    tip_sweep_deg,
                } => {
                    if outlet_pitch_mm.is_none() && tip_sweep_deg.unwrap_or(0.0).abs() < 1e-9 {
                        for point in source.stations.iter().flatten() {
                            assert!(
                                (point.mean.theta
                                    - std::f64::consts::TAU * point.mean.z / pitch_mm)
                                    .abs()
                                    < 1e-10
                            );
                        }
                    } else {
                        // Paso variable progresivo y/o sweep en punta: β crece hacia TE.
                        assert!(end[special_rotor::SPANS - 1].beta >= begin[special_rotor::SPANS - 1].beta);
                    }
                }
            }
            let vertices =
                |mesh: &ImpellerMesh| mesh.vertices.iter().map(|v| v.position).collect::<Vec<_>>();
            assert_eq!(vertices(&preview.mesh), vertices(&special.mesh));
            assert_ne!(special.triangles, base.triangles);
            let text = special.project.to_toml().unwrap();
            let project = Project::from_toml(&text).unwrap();
            let (reopened, _) = Workspace::open(project).expect(family.label());
            assert_eq!(reopened.special_rotor(), Some(rotor));
            assert_eq!(vertices(&reopened.mesh), vertices(&special.mesh));
            assert!(reopened.report(51).is_err());
            let mut invalid = rotor;
            invalid.inner_diameter_mm = invalid.diameter_mm;
            edits.blade_setup.special = Some(invalid);
            assert!(special.with_design(&edits).is_err());
        }
    }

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
    fn the_mixed_outlet_dimensions_survive_preview_and_reopen() {
        let workspace = Workspace::generate(
            &DesignPoint {
                q_m3h: 360.0,
                h_m: 15.0,
                n_rpm: 2900.0,
                ..DesignPoint::default()
            },
            "descarga mixta",
        )
        .unwrap();
        let mut edits = hm_engine::design_edits(&workspace.project);
        edits.impeller = "semi_axial".into();
        let automatic = workspace.with_design(&edits).unwrap();
        let base = &automatic.analysis.result;
        let radius = base.outlet_hub.radius * 0.99;
        edits.outlet_hub_radius = format!("{} mm", radius * 1000.0);
        let reduced_hub = automatic.with_design(&edits).unwrap();
        assert!(reduced_hub.analysis.result.cm2.si > base.cm2.si);
        let width = base.b2.si * 1.03;
        edits.outlet_width = format!("{} mm", width * 1000.0);
        let preview = automatic.blade_preview(&edits).unwrap();
        let applied = automatic.with_design(&edits).unwrap();
        let project = Project::from_toml(&applied.project.to_toml().unwrap()).unwrap();
        let (reopened, _) = Workspace::open(project).unwrap();
        let result = &reopened.analysis.result;
        assert!(result.cm2.si < reduced_hub.analysis.result.cm2.si);
        assert!((result.outlet_hub.radius - radius).abs() < 1e-9);
        assert!((result.b2.si - width).abs() < 1e-9);
        let model = reopened.analysis.meridian.as_ref().unwrap();
        assert_eq!(preview.outlet.unwrap(), model.outlet());
        assert_eq!(
            preview.mesh.blade_line(Some(Fiber::Hub)),
            reopened.mesh.blade_line(Some(Fiber::Hub))
        );
    }

    #[test]
    fn centerline_and_area_edits_rebuild_the_mixed_rotor_and_survive_reopen() {
        let workspace = Workspace::generate(
            &DesignPoint {
                q_m3h: 360.0,
                h_m: 15.0,
                n_rpm: 2900.0,
                ..DesignPoint::default()
            },
            "ley de áreas",
        )
        .unwrap();
        let mut design = hm_engine::design_edits(&workspace.project);
        design.impeller = "semi_axial".into();
        let automatic = workspace.with_design(&design).unwrap();
        let radius = automatic.analysis.result.outlet_hub.radius * 0.99;
        design.outlet_hub_radius = format!("{} mm", radius * 1000.0);
        let workspace = automatic.with_design(&design).unwrap();

        let mut form = MeridianForm::from_project(&workspace.project);
        form.centerline.enabled = true;
        let baseline = workspace.meridian_preview(&form).unwrap();
        let reference = baseline.channel_from(0.0, 0.0);
        let handle = baseline.centerline_handle().unwrap();
        let target = [handle.at[0] + 0.4, handle.at[1] + 0.8];
        let hm_design::meridian::Moved::Point(offset) = baseline.moved(handle.control, target)
        else {
            panic!("el punto central debe escribir un desplazamiento");
        };
        assert!((offset[0] - 0.4).abs() < 1e-9);
        assert!((offset[1] - 0.8).abs() < 1e-9);
        form.centerline.offset_z = "0.4".into();
        form.centerline.offset_r = "0.8".into();
        form.centerline.area_percent = ["95".into(), "106".into(), "98".into()];
        let preview = workspace.meridian_preview(&form).unwrap();
        let stations = preview.channel_from(0.0, 0.0);
        let middle = (stations.len() - 1) / 2;
        assert!((stations[middle].z - reference[middle].z - 0.4).abs() < 1e-9);
        assert!((stations[middle].r - reference[middle].r - 0.8).abs() < 1e-9);
        for (i, expected) in [0.95, 1.06, 0.98].into_iter().enumerate() {
            let k = (stations.len() - 1) * (i + 1) / 4;
            assert!((stations[k].area / reference[k].area - expected).abs() < 1e-9);
        }
        assert_eq!(preview.outlet(), baseline.outlet());
        assert_eq!(stations[0], reference[0]);

        let edited = workspace.with_meridian(&form).unwrap();
        let saved = Project::from_toml(&edited.project.to_toml().unwrap()).unwrap();
        let (reopened, _) = Workspace::open(saved).unwrap();
        assert_eq!(reopened.analysis.meridian.as_ref().unwrap(), &preview);
        let result = &reopened.analysis.result;
        let outlet = preview.outlet();
        let area = stations.last().unwrap().area * 1e-6;
        assert!((area * result.cm2.si - result.qth.si).abs() < 1e-9);
        assert!((outlet.hub[1] * 1e-3 - radius).abs() < 1e-9);
        assert!((outlet.width() * 1e-3 - result.b2.si).abs() < 1e-9);
        let edited_line = reopened.mesh.blade_line(Some(Fiber::Hub));
        assert_eq!(edited_line, edited.mesh.blade_line(Some(Fiber::Hub)));
        assert_ne!(edited_line, workspace.mesh.blade_line(Some(Fiber::Hub)));

        form.centerline.area_percent[1] = "0".into();
        assert!(workspace.meridian_preview(&form).is_err());
        form.centerline.area_percent[1] = "106".into();
        form.centerline.offset_r = "-1000".into();
        assert!(workspace.with_meridian(&form).is_err());
        form.centerline.enabled = false;
        assert_eq!(
            workspace.meridian_preview(&form).unwrap(),
            *workspace.analysis.meridian.as_ref().unwrap()
        );
    }

    #[test]
    fn editing_the_leading_edge_rebuilds_the_mixed_blade_to_the_outlet() {
        let workspace = Workspace::generate(
            &DesignPoint {
                q_m3h: 600.0,
                h_m: 45.0,
                n_rpm: 1750.0,
                ..DesignPoint::default()
            },
            "rodete mixto",
        )
        .expect("diseño válido");
        let base_stations = workspace.analysis.meridian.as_ref().unwrap().channel();
        let mut form = MeridianForm::from_project(&workspace.project);
        form.edge_shroud = "0.1".to_string();
        let edited = workspace.with_meridian(&form).expect("meridiano válido");

        let assert_blade = |workspace: &Workspace| {
            let meridian = workspace
                .analysis
                .meridian
                .as_ref()
                .unwrap()
                .blade_meridian();
            let stations = &meridian.stations;
            assert!(stations.len() < base_stations.len());
            let impeller = &workspace.analysis.geometry.as_ref().unwrap().impeller;
            let fibers = &impeller.fibers;
            let flow = impeller.blade_meridional_flow().unwrap();
            assert_eq!(fibers.len(), 3);
            for fiber in fibers {
                assert_eq!(fiber.points.len(), stations.len());
                for index in [0, stations.len() - 1] {
                    let fraction = fiber.fiber.section_index() as f64 / 4.0;
                    let [z, r] = flow.point(&meridian, index, fraction);
                    let point = &fiber.points[index];
                    assert!((point.z * 1000.0 - z).abs() < 1e-6);
                    assert!((point.r * 1000.0 - r).abs() < 1e-6);
                }
            }
            assert!(!workspace.mesh.indices.is_empty());
        };
        assert_blade(&edited);
        let (reopened, _) = Workspace::open(edited.project.clone()).expect("abre");
        assert_blade(&reopened);
    }

    #[test]
    fn a_meridian_edit_changes_the_cut_and_persists() {
        let workspace =
            Workspace::generate(&DesignPoint::default(), "meridiano").expect("diseño válido");
        let mut form = MeridianForm::from_project(&workspace.project);
        form.hub_diameter = "45".to_string();
        form.axial_length = "42".to_string();
        form.edge_shroud = "0.1".to_string();
        form.edge_extent = MeridianExtent::DeltaZ;
        form.edge_extent_delta = "2".to_string();
        form.shroud.p2_z = "10".to_string();
        form.shroud.p2_r = "65".to_string();
        form.edge.start_length = "3".to_string();
        let edited = workspace.with_meridian(&form).expect("meridiano válido");
        let project = &edited.project;
        let section = project.meridian.as_ref().expect("sección escrita");
        assert_eq!(section.hub_diameter, "45 mm");
        assert_eq!(section.axial_length, "42 mm");
        assert_eq!(section.edge_extent, "delta_z");
        assert_eq!(section.edge_extent_delta, "2 mm");
        let edits = meridian_edits(project);
        assert_eq!(edits.hub_diameter, Some(45.0));
        assert_eq!(edits.axial_length, Some(42.0));
        assert_eq!(edits.edge_shroud, Some(0.1));
        assert_eq!(edits.edge_extent, EdgeExtent::DeltaZ);
        assert_eq!(
            edits.wall(hm_design::meridian::Wall::Shroud).p2,
            Some([10.0, 65.0])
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
    fn the_blade_preview_maps_each_plotted_station_to_the_mesh() {
        let mixed = DesignPoint {
            q_m3h: 600.0,
            h_m: 45.0,
            n_rpm: 1750.0,
            ..DesignPoint::default()
        };
        for (point, expected_curves) in [(DesignPoint::default(), 1), (mixed, 3)] {
            let workspace = Workspace::generate(&point, "vista álabe").expect("diseño válido");
            let mut edits = hm_engine::design_edits(&workspace.project);
            edits.beta_bow1 = "4 deg".into();
            if expected_curves == 1 {
                edits.blade_setup.shape = hm_design::BladeShape::Free2d;
            }
            let preview = workspace.blade_preview(&edits).expect("vista previa");
            assert_eq!(preview.curves.len(), expected_curves);
            let axis_z = (workspace.analysis.result.d2.si * 500.0).max(8.0) as f32 * 1.02 + 1.0;
            for curve in &preview.curves {
                match curve.fiber {
                    Some(Fiber::Hub | Fiber::Shroud) => {
                        assert!(matches!(&curve.flow, Err(BladeFlowError::Wall)));
                    }
                    _ => {
                        let flow = curve.flow.as_ref().expect("flujo de la vista previa");
                        assert!(flow.rows[0].iter().all(|point| point.meridional > 0.0));
                        assert!(
                            (flow.rows.last().unwrap()[0].m - curve.points.last().unwrap().m).abs()
                                < 1e-12
                        );
                    }
                }
                let trace = preview
                    .mesh
                    .blade_line(curve.fiber)
                    .expect("línea en la malla");
                assert_eq!(curve.points.len(), trace.len());
                assert!(trace.len() > 1);
                assert_eq!(curve.points[0].m, 0.0);
                assert!(curve.points.windows(2).all(|pair| pair[0].m < pair[1].m));
                for (point, position) in curve.points.iter().zip(trace) {
                    assert!(point.beta_deg.is_finite());
                    let theta = point.theta_deg.to_radians() as f32;
                    let radial = glam::Vec2::new(position.y, position.z - axis_z).normalize();
                    assert!((radial - glam::Vec2::new(theta.cos(), theta.sin())).length() < 1e-5);
                }
            }
        }
    }

    #[test]
    fn shaped_edges_update_mesh_and_flow_and_round_trip() {
        use hm_design::blade_edges::{BladeEdges, EdgeProfile, EdgeShape};

        for point in [
            DesignPoint::default(),
            DesignPoint {
                q_m3h: 600.0,
                h_m: 45.0,
                n_rpm: 1750.0,
                ..DesignPoint::default()
            },
        ] {
            let workspace = Workspace::generate(&point, "Bordes").unwrap();
            let mut edits = hm_engine::design_edits(&workspace.project);
            // El ataque por defecto ya es Bézier. La comparación es contra el
            // canto recto explícito, que es lo que esta prueba quiere medir.
            edits.blade_edges = Some(BladeEdges {
                leading: EdgeProfile::default(),
                trailing: EdgeProfile::default(),
            });
            let original = workspace.blade_preview(&edits).unwrap();
            assert_blade_diameter(&original);
            let edges = BladeEdges {
                leading: EdgeProfile {
                    shape: EdgeShape::Bezier,
                    ..EdgeProfile::default()
                },
                trailing: EdgeProfile {
                    shape: EdgeShape::Linear,
                    uniform: false,
                    shroud_length: 0.13,
                    ..EdgeProfile::default()
                },
            };
            edits.blade_edges = Some(edges);
            let draft = workspace.blade_preview(&edits).expect("malla con bordes");
            assert_blade_diameter(&draft);
            assert!(draft.mesh.indices.len() > original.mesh.indices.len());
            for (plain, shaped) in original
                .mesh
                .edge_guides
                .iter()
                .zip(&draft.mesh.edge_guides)
            {
                assert!(!plain.sections.is_empty() && plain.rounding.is_empty());
                assert!(!shaped.sections.is_empty() && !shaped.rounding.is_empty());
                assert!(
                    shaped
                        .rounding
                        .iter()
                        .flatten()
                        .all(|point| point.is_finite())
                );
            }
            let areas = |p: &BladePreview| {
                p.curves
                    .iter()
                    .find_map(|c| c.flow.as_ref().ok())
                    .unwrap()
                    .areas
                    .clone()
            };
            assert!(areas(&draft)[0] > areas(&original)[0]);
            assert!(areas(&draft).last().unwrap() > areas(&original).last().unwrap());
            assert!(workspace.project.blade_edges.is_none());
            let applied = workspace.with_design(&edits).unwrap();
            let saved = Project::from_toml(&applied.project.to_toml().unwrap()).unwrap();
            assert_eq!(saved.blade_edges, Some(edges));
            let (reopened, _) = Workspace::open(saved).unwrap();
            assert_eq!(reopened.mesh.indices, draft.mesh.indices);
            assert_eq!(
                reopened
                    .mesh
                    .vertices
                    .iter()
                    .map(|v| v.position)
                    .collect::<Vec<_>>(),
                draft
                    .mesh
                    .vertices
                    .iter()
                    .map(|v| v.position)
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn filing_the_suction_side_opens_the_outlet_throat() {
        use hm_design::blade_edges::{BladeEdges, EdgeProfile, EdgeShape};
        let workspace = Workspace::generate(&DesignPoint::default(), "Garganta").unwrap();
        let mut edits = hm_engine::design_edits(&workspace.project);
        for shape in [EdgeShape::FiledSuction, EdgeShape::FiledPressure] {
            edits.blade_edges = Some(BladeEdges {
                trailing: EdgeProfile {
                    shape,
                    ..EdgeProfile::default()
                },
                ..BladeEdges::default()
            });
            let preview = workspace.blade_preview(&edits).expect("malla con limado");
            assert_blade_diameter(&preview);
            assert_eq!(preview.mesh.outlet_sections.len(), 3);
            for section in &preview.mesh.outlet_sections {
                let variation = section.gap_mm() - section.baseline_mm;
                if shape == EdgeShape::FiledSuction {
                    assert!(variation > 0.10, "Δa₂ = {variation}");
                } else {
                    assert!(variation.abs() < 0.03, "Δa₂ = {variation}");
                }
            }
        }
        let applied = workspace.with_design(&edits).unwrap();
        let saved = Project::from_toml(&applied.project.to_toml().unwrap()).unwrap();
        assert_eq!(saved.blade_edges, edits.blade_edges);
    }

    #[test]
    fn straight_outlet_can_be_cut_at_the_meridional_exit() {
        use hm_design::blade_edges::{BladeEdges, EdgeProfile};
        let workspace = Workspace::generate(&DesignPoint::default(), "Recorte").unwrap();
        let mut edits = hm_engine::design_edits(&workspace.project);
        assert_blade_diameter(
            &workspace
                .blade_preview(&edits)
                .expect("mecanizado predeterminado"),
        );
        edits.blade_edges = Some(BladeEdges {
            trailing: EdgeProfile {
                meridional_cutoff: true,
                ..EdgeProfile::default()
            },
            ..BladeEdges::default()
        });
        assert_blade_diameter(&workspace.blade_preview(&edits).expect("recorte meridional"));
    }

    #[test]
    fn the_nominal_passage_stays_apart_from_the_machined_throat() {
        use hm_design::blade_edges::{BladeEdges, EdgeProfile, EdgeShape};
        use hm_design::geometry::Fiber;

        let radial = crate::design::DesignPoint::default();
        let mixed = crate::design::DesignPoint {
            q_m3h: 360.0,
            h_m: 15.0,
            ..crate::design::DesignPoint::default()
        };
        let preview = |point: &crate::design::DesignPoint, edges: BladeEdges, mixed_flow: bool| {
            let workspace = Workspace::generate(point, "Paso").unwrap();
            let mut edits = hm_engine::design_edits(&workspace.project);
            if mixed_flow {
                edits.impeller = "semi_axial".to_string();
            } else {
                edits.blade_setup.shape = hm_design::BladeShape::Free2d;
            }
            edits.blade_edges = Some(edges);
            workspace.blade_preview(&edits).expect("vista del paso")
        };
        fn passage(preview: &BladePreview) -> &hm_design::blade_flow::BladePassage {
            preview
                .curves
                .iter()
                .find_map(|curve| curve.flow.as_ref().ok())
                .expect("paso nominal")
        }
        let opening = |preview: &BladePreview, fraction: f32| {
            preview
                .mesh
                .machined_opening_mm(fraction)
                .expect("apertura de la malla")
        };
        let mean_gap = |preview: &BladePreview| {
            preview
                .mesh
                .outlet_sections
                .iter()
                .find(|section| section.fiber == Fiber::Mean)
                .expect("garganta media")
                .gap_mm()
        };
        let tips = |preview: &BladePreview| preview.mesh.outlet_mean_tips().expect("canto");
        let blunt = BladeEdges {
            trailing: EdgeProfile::default(),
            ..BladeEdges::default()
        };
        let cutoff = BladeEdges {
            trailing: EdgeProfile {
                meridional_cutoff: true,
                ..EdgeProfile::default()
            },
            ..BladeEdges::default()
        };
        let filed = |shape| BladeEdges {
            trailing: EdgeProfile {
                shape,
                ..EdgeProfile::default()
            },
            ..BladeEdges::default()
        };

        let base = preview(&radial, blunt, false);
        let cut = preview(&radial, cutoff, false);
        let suction = preview(&radial, filed(EdgeShape::FiledSuction), false);
        let pressure = preview(&radial, filed(EdgeShape::FiledPressure), false);
        let mixed_base = preview(&mixed, blunt, true);
        let mixed_cut = preview(&mixed, cutoff, true);

        let same_nominal = |left: &BladePreview, right: &BladePreview| {
            let (a, b) = (passage(left), passage(right));
            assert_eq!(a.areas.len(), a.openings.len());
            assert_eq!(a.areas.len(), b.areas.len());
            for (left, right) in a.areas.iter().zip(&b.areas) {
                assert!((left - right).abs() <= 1e-9 * left.abs().max(1.0));
            }
            for (left, right) in a.openings.iter().zip(&b.openings) {
                assert!((left - right).abs() <= 1e-9 * left.abs().max(1.0));
            }
            let (a_out, b_out) = (a.rows.last().unwrap(), b.rows.last().unwrap());
            assert!((a_out[0].t - b_out[0].t).abs() < 1e-9);
            assert!((a_out[0].absolute_speed - b_out[0].absolute_speed).abs() < 1e-6);
        };
        same_nominal(&base, &cut);
        same_nominal(&mixed_base, &mixed_cut);

        let nominal_at = |flow: &hm_design::blade_flow::BladePassage, radius_mm: f32| {
            let radius = f64::from(radius_mm) * 0.001;
            let last = flow.radii.len() - 1;
            if radius <= flow.radii[0] {
                return flow.openings[0] * 1000.0;
            }
            if radius >= flow.radii[last] {
                return flow.openings[last] * 1000.0;
            }
            let index = flow.radii.partition_point(|value| *value < radius);
            let (left, right) = (index - 1, index);
            let span = flow.radii[right] - flow.radii[left];
            let t = (radius - flow.radii[left]) / span;
            (flow.openings[left] + t * (flow.openings[right] - flow.openings[left])) * 1000.0
        };
        let compare = |preview: &BladePreview, fraction: f32| {
            let (gap, radius) = opening(preview, fraction);
            (gap, nominal_at(passage(preview), radius))
        };
        // Pasada la transición del ataque, a media cuerda y en la salida.
        // El recorte vive en el tramo final: antes, la malla sigue al nominal.
        for (fraction, tolerance) in [(0.30_f32, 3.5), (0.50, 2.5)] {
            let (mesh_gap, nominal_gap) = compare(&base, fraction);
            let delta = (f64::from(mesh_gap) - nominal_gap).abs();
            assert!(
                delta < tolerance,
                "fracción {fraction}: malla {mesh_gap:.3} mm, nominal {nominal_gap:.3} mm"
            );
            for other in [&cut, &suction, &pressure] {
                let (other_gap, _) = opening(other, fraction);
                assert!(
                    (mesh_gap - other_gap).abs() < 0.05,
                    "fracción {fraction}: el borde mueve la apertura {:.3} mm",
                    (mesh_gap - other_gap).abs()
                );
            }
        }
        let (outlet_gap, outlet_nominal) = compare(&base, 1.0);
        assert!(
            (outlet_gap - mean_gap(&base)).abs() < 0.05,
            "a₂ {:.3} no es la apertura de la malla en la salida {outlet_gap:.3}",
            mean_gap(&base)
        );
        assert!(
            outlet_nominal - f64::from(outlet_gap) > 2.0,
            "la salida mecanizada {outlet_gap:.3} mm sigue al nominal {outlet_nominal:.3} mm"
        );

        let travel = |from: &BladePreview, to: &BladePreview| {
            let [a_ps, a_ss] = tips(from);
            let [b_ps, b_ss] = tips(to);
            (a_ps.distance(b_ps), a_ss.distance(b_ss))
        };
        // El limado de presión abre el paso nominal y deja la garganta.
        let (pressure_travel, suction_travel) = travel(&base, &pressure);
        assert!(pressure_travel > 1.0, "presión {pressure_travel:.3} mm");
        assert!(suction_travel < 0.05, "succión {suction_travel:.3} mm");
        let outlet_area = |preview: &BladePreview| *passage(preview).areas.last().unwrap();
        assert!(outlet_area(&pressure) - outlet_area(&base) > 1.0e-5);
        assert!((mean_gap(&pressure) - mean_gap(&base)).abs() < 0.05);
        let (pressure_outlet, _) = opening(&pressure, 1.0);
        assert!((pressure_outlet - outlet_gap).abs() < 0.05);

        // El limado de succión abre la garganta mecanizada.
        let (pressure_travel, suction_travel) = travel(&base, &suction);
        assert!(suction_travel > 1.0, "succión {suction_travel:.3} mm");
        assert!(pressure_travel < 0.05, "presión {pressure_travel:.3} mm");
        assert!(mean_gap(&suction) - mean_gap(&base) > 0.4);
        let (suction_outlet, _) = opening(&suction, 1.0);
        assert!((suction_outlet - mean_gap(&suction)).abs() < 0.05);
        assert!(outlet_area(&suction) - outlet_area(&base) > 1.0e-5);

        // En radial el cilindro ya es la salida: el corte meridional no mueve el canto.
        let (pressure_travel, suction_travel) = travel(&base, &cut);
        assert!(pressure_travel < 0.01 && suction_travel < 0.01);
        assert!((mean_gap(&cut) - mean_gap(&base)).abs() < 0.01);

        // En el mixto el corte llega a las dos caras. a₂ cambia; la línea de
        // base, que no lleva ese corte, y el paso nominal, no.
        for fiber in [Fiber::Hub, Fiber::Mean] {
            let left = mixed_base
                .mesh
                .outlet_sections
                .iter()
                .find(|section| section.fiber == fiber)
                .unwrap();
            let right = mixed_cut
                .mesh
                .outlet_sections
                .iter()
                .find(|section| section.fiber == fiber)
                .unwrap();
            let pressure_move = left.pressure_tip.distance(right.pressure_tip);
            let suction_move = left.suction_tip.distance(right.suction_tip);
            assert!(
                pressure_move > 0.8 && suction_move > 0.8,
                "{fiber:?}: presión {pressure_move:.3} mm, succión {suction_move:.3} mm"
            );
            assert!(right.gap_mm() - left.gap_mm() > 0.2, "{fiber:?}");
            assert!((right.baseline_mm - left.baseline_mm).abs() < 0.01);
        }

        let area_mm2 = outlet_area(&base) * 1e6;
        assert!(
            (area_mm2 - f64::from(mean_gap(&base))).abs() > 100.0,
            "área {area_mm2:.1} mm² y a₂ {:.2} mm",
            mean_gap(&base)
        );
    }

    fn assert_blade_diameter(preview: &BladePreview) {
        let mesh = &preview.mesh;
        let r2 = (preview.outlet_diameter_mm * 0.5) as f32;
        let axis_z = r2.max(8.0) * 1.02 + 1.0;
        let max_radius = mesh.indices[mesh.blade_index_start as usize..]
            .iter()
            .map(|&i| {
                let [_, y, z] = mesh.vertices[i as usize].position;
                y.hypot(z - axis_z)
            })
            .fold(0.0_f32, f32::max);
        assert!(
            (max_radius - r2).abs() < 0.01,
            "radio {max_radius} frente a {r2}"
        );
    }

    #[test]
    fn five_blade_sections_round_trip_with_the_same_preview_and_mesh() {
        let workspace = Workspace::generate(
            &DesignPoint {
                q_m3h: 600.0,
                h_m: 45.0,
                n_rpm: 1750.0,
                ..DesignPoint::default()
            },
            "cinco secciones",
        )
        .expect("diseño válido");
        let mut edits = DesignEdits {
            blade_sections: Some(hm_project::BladeSections::default()),
            ..hm_engine::design_edits(&workspace.project)
        };
        let index = Fiber::ThreeQuarter.section_index();
        let sections = edits.blade_sections.as_mut().unwrap();
        sections.angles[index].leading = "3 deg".to_string();
        sections.angles[index].wrap = "106".to_string();
        let preview = workspace
            .blade_preview(&edits)
            .expect("cinco secciones válidas");
        assert_eq!(preview.curves.len(), 5);
        let expected = preview.mesh.blade_line(Some(Fiber::ThreeQuarter)).unwrap();
        let curve = &preview.curves[index].points;
        assert!((curve.first().unwrap().theta_deg - 3.0).abs() < 1e-9);
        assert!((curve.last().unwrap().theta_deg - 109.0).abs() < 1e-7);
        for index in 1..=3 {
            assert!(preview.curves[index].flow.is_ok(), "fibra {index}");
        }
        let flow = preview.curves[index].flow.as_ref().unwrap();
        assert!(flow.rows[0][0].t > 3.0_f64.to_radians());
        assert!(flow.rows.last().unwrap()[0].t > 109.0_f64.to_radians());
        assert!(workspace.project.blade_sections.is_none());

        let applied = workspace.with_design(&edits).expect("aplica las secciones");
        let loaded = Project::from_toml(&applied.project.to_toml().unwrap()).expect("lee el .hmf");
        assert_eq!(loaded.blade_sections, edits.blade_sections);
        let (opened, _) = Workspace::open(loaded).expect("abre con la malla editada");
        assert_eq!(
            opened.mesh.blade_line(Some(Fiber::ThreeQuarter)).unwrap(),
            expected
        );
        assert!(opened.mesh.blade_line(Some(Fiber::Quarter)).is_some());

        edits.blade_sections.as_mut().unwrap().angles[index].wrap = "1".to_string();
        let error = workspace
            .blade_preview(&edits)
            .err()
            .expect("envolvimiento inviable");
        assert!(error[0].contains("no alcanza el envolvimiento"));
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
