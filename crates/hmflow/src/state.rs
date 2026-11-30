//! Estado de la ventana: proyecto, formulario, modal y journal.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use glam::Vec3;
use hm_cad_solidcore::DisplayQuality;
use hm_cad_solidcore::impeller::RootFilletSpec;
use hm_core::Diagnostic;
use hm_design::geometry::Fiber;
use hm_design::meridian::{ControlPoint, MeridionalModel};
use hm_design::plan::PlanModel;
use hm_engine::{DesignEdits, design_edits};
use hm_project::{ViewStateRecord, ViewerConfig};

use crate::aspiration::AspirationReview;
use crate::catalogue::{Tab, Workspace as WorkspaceTab};
use crate::design::{self, DesignPoint, PointForm};
use crate::material::MaterialEditor;
use crate::project::{
    BladePreview, Journal, MeridianForm, Workspace, normalized_blade_edits, pick_export, pick_open,
    pick_save,
};
use crate::viewport3d::camera::Projection;
use crate::viewport3d::perf::PerfMonitor;
use crate::viewport3d::scene::{CadScene, CadViewMode, PassageEnvelope, SceneEntity};
use crate::viewport3d::visibility::{
    ClipPlane, ShadingMode, TypeFilters, VisibilityState, parse_projection, parse_quality,
    parse_view_mode, snapshot_view_state,
};

/// Lo que espera a que el usuario decida si guarda.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Pending {
    Open,
    Locate(PathBuf),
    OpenPath(PathBuf),
    Sample(usize),
    New(DesignPoint),
    Quit,
}

enum ProjectLoad {
    Open {
        path: PathBuf,
        replaced: Option<PathBuf>,
    },
    Sample,
    New,
}

impl ProjectLoad {
    fn label(&self) -> &'static str {
        match self {
            Self::Open { .. } => "Abriendo proyecto…",
            Self::Sample => "Generando plantilla…",
            Self::New => "Generando diseño…",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiagnosticFilter {
    All,
    Warnings,
    Errors,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GeometryTab {
    Meridian,
    Plan,
}

pub(crate) struct UiError {
    pub title: String,
    pub message: String,
    pub diagnostics: Vec<Diagnostic>,
}

impl UiError {
    pub(crate) fn message(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            diagnostics: Vec::new(),
        }
    }

    pub(crate) fn with_diagnostics(
        title: impl Into<String>,
        message: impl Into<String>,
        diagnostics: Vec<Diagnostic>,
    ) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            diagnostics,
        }
    }
}

pub(crate) struct State {
    pub workspace: WorkspaceTab,
    pub tab: Tab,
    pub browser_open: bool,
    pub start: bool,
    pub status: Option<String>,

    pub project: Option<Workspace>,
    pub path: Option<PathBuf>,
    pub recents: Vec<PathBuf>,
    recent_availability: Vec<(PathBuf, bool)>,
    recent_check: Option<mpsc::Receiver<Vec<(PathBuf, bool)>>>,
    project_job: Option<(ProjectLoad, mpsc::Receiver<Result<Workspace, UiError>>)>,
    pub error: Option<UiError>,
    pub pending: Option<Pending>,
    pub allow_close: bool,
    pub last_action: String,

    pub form: Option<PointForm>,
    pub form_errors: Vec<String>,
    pub point_modal: bool,
    pub form_for_new: bool,
    pub impeller_open: bool,
    pub impeller_blades: String,
    pub impeller_beta: String,
    pub impeller_errors: Vec<String>,
    pub sketch_open: bool,
    pub sketch_zoom: f32,
    pub sketch_origin: [f32; 2],
    pub sketch_need_fit: bool,
    pub sketch_selected: Option<ControlPoint>,
    pub sketch_drag: Option<ControlPoint>,
    pub sketch_grid: bool,
    pub sketch_cursor: Option<[f64; 2]>,
    pub meridian_form: MeridianForm,
    pub meridian_errors: Vec<String>,
    pub meridian_preview: Option<MeridionalModel>,
    pub material_editor: Option<MaterialEditor>,
    material_export: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    pub blade_open: bool,
    pub blade_tab: crate::shell::blade::BladeTab,
    pub blade_edits: DesignEdits,
    pub blade_errors: Vec<String>,
    pub blade_preview: Option<BladePreview>,
    pub blade_fiber: Option<Fiber>,
    pub blade_station: Option<usize>,
    pub results_open: bool,
    pub curves_open: bool,
    pub aspiration: Option<AspirationReview>,
    pub diagnostics_open: bool,
    pub diagnostic_filter: DiagnosticFilter,
    pub report_open: bool,
    pub report_points: usize,
    pub report_json: Option<String>,
    pub geometry_open: bool,
    pub geometry_tab: GeometryTab,
    pub meridian: Option<MeridionalModel>,
    pub plan: Option<PlanModel>,
    pub summary_open: bool,
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_selected: usize,
    pub palette_focus: bool,
    pub show_impeller: bool,
    pub cad_scene: Option<Arc<CadScene>>,
    cad_job: Option<(u64, std::sync::mpsc::Receiver<Result<CadScene, String>>)>,
    pub cad_view_mode: CadViewMode,
    pub visibility: VisibilityState,
    pub clip_plane: ClipPlane,
    pub shading: ShadingMode,
    pub display_quality: DisplayQuality,
    pub root_fillet: RootFilletSpec,
    pub root_fillet_all_blades: bool,
    pub root_fillet_radius_draft: String,
    pub passage_envelope: PassageEnvelope,
    pub shroud_opacity: f32,
    pub show_fibers: bool,
    pub show_meridian: bool,
    pub show_isocurves: bool,
    pub show_span_profiles: bool,
    pub show_triangulation: bool,
    pub show_bbox: bool,
    pub show_axes: bool,
    pub show_grid: bool,
    pub spin_z: bool,
    pub edge_width: f32,
    pub point_size: f32,
    pub orbit_pivot: Option<(Vec3, Instant)>,
    pub pending_projection: Option<Projection>,
    pub clip_panel_open: bool,
    pub visual_panel_open: bool,
    pub selected_entity: Option<SceneEntity>,
    pub hovered_entity: Option<SceneEntity>,
    pub cad_error: Option<String>,
    pub cad_needs_frame: bool,
    pub meridian_branch_open: bool,
    pub material_branch_open: bool,
    pub mean_surface_branch_open: bool,
    pub blades_branch_open: bool,
    pub expanded_blades: BTreeSet<u32>,
    pub view_states: Vec<ViewStateRecord>,
    pub active_view_state: String,
    pub view_state_draft: String,
    pub rename_state_from: Option<String>,
    pub perf: PerfMonitor,
    pub journal: Journal,

    next_revision: u64,
    saved_revision: Option<u64>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            workspace: WorkspaceTab::Diseno,
            tab: Tab::Punto,
            browser_open: true,
            start: true,
            status: None,
            project: None,
            path: None,
            recents: Vec::new(),
            recent_availability: Vec::new(),
            recent_check: None,
            project_job: None,
            error: None,
            pending: None,
            allow_close: false,
            last_action: "Punto".to_string(),
            form: None,
            form_errors: Vec::new(),
            point_modal: false,
            form_for_new: false,
            impeller_open: false,
            impeller_blades: String::new(),
            impeller_beta: String::new(),
            impeller_errors: Vec::new(),
            sketch_open: false,
            sketch_zoom: 4.0,
            sketch_origin: [0.0, 0.0],
            sketch_need_fit: true,
            sketch_selected: None,
            sketch_drag: None,
            sketch_grid: true,
            sketch_cursor: None,
            meridian_form: MeridianForm::default(),
            meridian_errors: Vec::new(),
            meridian_preview: None,
            material_editor: None,
            material_export: None,
            blade_open: false,
            blade_tab: crate::shell::blade::BladeTab::default(),
            blade_edits: DesignEdits::default(),
            blade_errors: Vec::new(),
            blade_preview: None,
            blade_fiber: None,
            blade_station: None,
            results_open: false,
            curves_open: false,
            aspiration: None,
            diagnostics_open: false,
            diagnostic_filter: DiagnosticFilter::All,
            report_open: false,
            report_points: 21,
            report_json: None,
            geometry_open: false,
            geometry_tab: GeometryTab::Meridian,
            meridian: None,
            plan: None,
            summary_open: false,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_focus: false,
            show_impeller: true,
            cad_scene: None,
            cad_job: None,
            cad_view_mode: CadViewMode::FullImpeller,
            visibility: VisibilityState::default(),
            clip_plane: ClipPlane::default(),
            shading: ShadingMode::ShadedEdges,
            display_quality: DisplayQuality::Normal,
            root_fillet: RootFilletSpec::default(),
            root_fillet_all_blades: false,
            root_fillet_radius_draft: "1.5".to_string(),
            passage_envelope: PassageEnvelope::default(),
            shroud_opacity: 1.0,
            show_fibers: false,
            show_meridian: false,
            show_isocurves: false,
            show_span_profiles: false,
            show_triangulation: false,
            show_bbox: false,
            show_axes: true,
            show_grid: true,
            spin_z: false,
            edge_width: 1.0,
            point_size: 4.0,
            orbit_pivot: None,
            pending_projection: None,
            clip_panel_open: false,
            visual_panel_open: false,
            selected_entity: None,
            hovered_entity: None,
            cad_error: None,
            cad_needs_frame: false,
            meridian_branch_open: false,
            material_branch_open: true,
            mean_surface_branch_open: true,
            blades_branch_open: true,
            expanded_blades: BTreeSet::new(),
            view_states: Vec::new(),
            active_view_state: String::new(),
            view_state_draft: String::new(),
            rename_state_from: None,
            perf: PerfMonitor::default(),
            journal: Journal::default(),
            next_revision: 1,
            saved_revision: None,
        }
    }
}

impl State {
    pub(crate) fn select_workspace(&mut self, workspace: WorkspaceTab) {
        self.workspace = workspace;
        self.tab = workspace.first_tab();
    }

    pub(crate) fn select_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }

    pub(crate) fn say(&mut self, text: impl Into<String>) {
        self.status = Some(text.into());
    }

    pub(crate) fn dirty(&self) -> bool {
        self.project.is_some() && self.saved_revision != Some(self.revision())
    }

    pub(crate) fn revision(&self) -> u64 {
        self.journal
            .current()
            .map_or(0, |snapshot| snapshot.revision)
    }

    pub(crate) fn cad_building(&self) -> bool {
        self.cad_job.is_some()
    }

    /// Selecciona una cara o fibra y despliega su rama del árbol automáticamente.
    pub(crate) fn select_entity(&mut self, entity: Option<SceneEntity>) {
        self.selected_entity = entity;
        if let Some(entity) = entity {
            match entity {
                SceneEntity::Face(group) => {
                    if let Some(blade) = group.blade_index() {
                        self.blades_branch_open = true;
                        self.expanded_blades.insert(blade);
                    } else {
                        self.material_branch_open = true;
                    }
                }
                SceneEntity::Fiber { blade, .. } => {
                    self.mean_surface_branch_open = true;
                    self.expanded_blades.insert(blade);
                }
            }
        }
    }

    /// Cambia el modo de periodicidad (`FullImpeller` / `SinglePassage` / `IsolatedBlade`)
    /// sobre la misma revisión CAD sin reconstruir el sólido ni resubir buffers GPU.
    pub(crate) fn set_cad_view_mode(&mut self, mode: CadViewMode) {
        self.perf.mark_tree_action();
        self.cad_view_mode = mode;
        self.refresh_passage_envelope();
        match mode {
            CadViewMode::IsolatedBlade(blade) => {
                self.blades_branch_open = true;
                self.expanded_blades.insert(blade);
                if let Some(sel) = self.selected_entity {
                    let keep = match sel {
                        SceneEntity::Face(g) => {
                            let count = self.cad_scene.as_ref().map_or(1, |s| s.blade_count);
                            mode.shows_group(g, count)
                        }
                        SceneEntity::Fiber { blade: b, .. } => b == blade,
                    };
                    if !keep {
                        self.selected_entity = None;
                    }
                }
            }
            CadViewMode::SinglePassage(blade) => {
                self.blades_branch_open = true;
                self.expanded_blades.insert(blade);
            }
            CadViewMode::FullImpeller => {}
        }
    }

    pub(crate) fn refresh_passage_envelope(&mut self) {
        self.passage_envelope = self
            .cad_scene
            .as_ref()
            .map(|scene| scene.passage_envelope(self.cad_view_mode))
            .unwrap_or_default();
    }

    /// Alterna la corona entre opaca (`1.0`) y transparente (`0.26`).
    pub(crate) fn toggle_shroud_transparent(&mut self) {
        self.perf.mark_tree_action();
        self.shroud_opacity = if self.shroud_opacity < 0.99 {
            1.0
        } else {
            0.26
        };
    }

    /// Activa o desactiva el estado de vista «Corona transparente con fibras».
    pub(crate) fn toggle_transparent_shroud_with_fibers(&mut self) {
        self.perf.mark_tree_action();
        if self.shroud_opacity < 0.99 && self.show_fibers {
            self.shroud_opacity = 1.0;
            self.show_fibers = false;
        } else {
            self.shroud_opacity = 0.26;
            self.show_fibers = true;
            self.mean_surface_branch_open = true;
        }
    }

    /// Cambia la calidad visual del teselado de pantalla (`Baja` / `Normal` / `Alta`)
    /// reteselando sobre el sólido B-Rep en caché sin reconstruir las booleanas CAD.
    pub(crate) fn set_display_quality(&mut self, quality: DisplayQuality) -> bool {
        if self.display_quality == quality
            && self.cad_scene.as_ref().is_none_or(|s| s.quality == quality)
        {
            return true;
        }
        self.perf.mark_tree_action();
        self.display_quality = quality;
        let (Some(scene), Some(workspace)) = (&self.cad_scene, &self.project) else {
            return false;
        };
        let material = workspace.material(workspace.material_dimensions()).ok();
        match scene.retessellate(quality, &workspace.mesh, material.as_ref()) {
            Ok(updated) => {
                self.cad_scene = Some(Arc::new(updated));
                self.refresh_passage_envelope();
                true
            }
            Err(_) => false,
        }
    }

    /// Guarda o actualiza un estado de vista personalizado en memoria y en el proyecto `.hmf`.
    pub(crate) fn save_view_state(&mut self, name: String, projection: Projection) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let record = snapshot_view_state(
            name.clone(),
            self.cad_view_mode,
            self.shading,
            self.display_quality,
            self.shroud_opacity,
            self.show_fibers,
            self.show_meridian,
            self.show_isocurves,
            self.show_triangulation,
            self.show_bbox,
            self.show_axes,
            self.edge_width,
            self.point_size,
            projection,
            &self.visibility,
            &self.clip_plane,
        );
        if let Some(existing) = self.view_states.iter_mut().find(|s| s.name == name) {
            *existing = record;
        } else {
            self.view_states.push(record);
        }
        self.active_view_state = name;
        self.sync_viewer_to_project();
    }

    /// Aplica un estado de vista guardado por nombre y devuelve la proyección de cámara asociada.
    pub(crate) fn load_view_state(&mut self, name: &str) -> Option<Projection> {
        let record = self.view_states.iter().find(|s| s.name == name)?.clone();
        self.perf.mark_tree_action();
        self.cad_view_mode = parse_view_mode(&record.view_mode);
        self.shading = ShadingMode::from_token(&record.shading);
        self.shroud_opacity = record.shroud_opacity.clamp(0.10, 1.0);
        self.show_fibers = record.show_fibers;
        self.show_meridian = record.show_meridian;
        self.show_isocurves = record.show_isocurves;
        self.show_triangulation = record.show_triangulation;
        self.show_bbox = record.show_bbox;
        self.show_axes = record.show_axes;
        self.edge_width = record.edge_width.clamp(0.4, 3.0);
        self.point_size = record.point_size.clamp(2.0, 9.0);
        self.visibility.type_filters = TypeFilters::from_record(record.type_filters);
        self.visibility.apply_hidden_tokens(&record.hidden_tokens);
        self.visibility.pre_isolate = None;
        self.clip_plane = ClipPlane::from_record(&record.clip);
        self.active_view_state = record.name.clone();
        let quality = parse_quality(&record.quality);
        if self.cad_scene.is_some() {
            let _ = self.set_display_quality(quality);
        } else {
            self.display_quality = quality;
        }
        self.refresh_passage_envelope();
        let proj = parse_projection(&record.projection);
        self.pending_projection = Some(proj);
        self.sync_viewer_to_project();
        Some(proj)
    }

    pub(crate) fn rename_view_state(&mut self, old_name: &str, new_name: String) {
        let new_name = new_name.trim().to_string();
        if new_name.is_empty() || old_name == new_name {
            return;
        }
        if let Some(state) = self.view_states.iter_mut().find(|s| s.name == old_name) {
            state.name = new_name.clone();
            if self.active_view_state == old_name {
                self.active_view_state = new_name;
            }
            self.sync_viewer_to_project();
        }
    }

    pub(crate) fn delete_view_state(&mut self, name: &str) {
        self.view_states.retain(|s| s.name != name);
        if self.active_view_state == name {
            self.active_view_state.clear();
        }
        self.sync_viewer_to_project();
    }

    fn sync_viewer_to_project(&mut self) {
        if let Some(workspace) = self.project.as_mut() {
            let config = ViewerConfig {
                active_state: self.active_view_state.clone(),
                states: self.view_states.clone(),
            };
            workspace.project.viewer = (!config.is_empty()).then_some(config);
        }
    }

    /// Solicita construir empalmes de raíz CAD de radio constante (primero validados en un paso,
    /// y opcionalmente replicados a todo el rodete).
    pub(crate) fn apply_root_fillet(&mut self, spec: RootFilletSpec, all_blades: bool) {
        self.root_fillet = spec;
        self.root_fillet_all_blades = all_blades;
        if spec.is_active() && !all_blades {
            self.set_cad_view_mode(CadViewMode::SinglePassage(1));
        }
        self.schedule_cad_rebuild();
    }

    /// Quita los empalmes de raíz y reconstruye el sólido base.
    pub(crate) fn clear_root_fillet(&mut self) {
        self.root_fillet.radius_mm = 0.0;
        self.root_fillet_all_blades = false;
        self.schedule_cad_rebuild();
    }

    /// Construye la escena CAD de SolidCore de forma síncrona (útil en pruebas).
    #[cfg(test)]
    pub(crate) fn build_cad_scene_sync(&self) -> Result<Arc<CadScene>, String> {
        let workspace = self
            .project
            .as_ref()
            .ok_or_else(|| "No hay proyecto abierto.".to_string())?;
        let scene = build_cad_scene_for_workspace(
            self.revision(),
            workspace,
            self.display_quality,
            self.root_fillet,
            self.root_fillet_all_blades,
        )?;
        Ok(Arc::new(scene))
    }

    /// Lanza la reconstrucción CAD en segundo plano para la revisión actual,
    /// reteniendo la última escena válida mientras termina.
    pub(crate) fn schedule_cad_rebuild(&mut self) {
        let Some(workspace) = self.project.clone() else {
            self.cad_scene = None;
            self.cad_job = None;
            self.cad_error = None;
            return;
        };
        let revision = self.revision();
        let quality = self.display_quality;
        let blade_count = workspace.analysis.result.selection.blade_count;
        let material_opt = workspace.material(workspace.material_dimensions()).ok();
        if self.cad_scene.is_none() {
            self.cad_scene = Some(Arc::new(CadScene::from_procedural_fallback(
                revision,
                blade_count,
                &workspace.mesh,
                material_opt.as_ref(),
            )));
            self.cad_needs_frame = true;
        }
        self.cad_error = None;

        // Si el rodete centrífugo no tiene perfiles CAD válidos, usamos respaldo en eje Z.
        // Los rodetes especiales (Barske/Axial/Inductor) se construyen ahora directo vía SolidCore (Bloque C.1).
        if workspace.special_rotor().is_none() && !workspace.mesh.has_solidcore_profiles() {
            self.cad_job = None;
            self.cad_scene = Some(Arc::new(CadScene::from_procedural_fallback(
                revision,
                blade_count,
                &workspace.mesh,
                material_opt.as_ref(),
            )));
            self.cad_needs_frame = true;
            return;
        }

        // En pruebas unitarias evitamos lanzar hilos CAD no esperados en cada edición;
        // las pruebas del visor CAD invocan `build_cad_scene_sync()` directamente.
        if cfg!(test) {
            self.cad_job = None;
            self.cad_scene = Some(Arc::new(CadScene::from_procedural_fallback(
                revision,
                blade_count,
                &workspace.mesh,
                material_opt.as_ref(),
            )));
            return;
        }

        let root_fillet = self.root_fillet;
        let root_fillet_all = self.root_fillet_all_blades;
        let (send, receive) = std::sync::mpsc::channel();
        let job = std::thread::Builder::new()
            .name("hmflow-solidcore".into())
            .spawn(move || {
                let result = build_cad_scene_for_workspace(
                    revision,
                    &workspace,
                    quality,
                    root_fillet,
                    root_fillet_all,
                );
                let _ = send.send(result);
            });
        match job {
            Ok(_) => self.cad_job = Some((revision, receive)),
            Err(error) => {
                self.cad_job = None;
                self.cad_error = Some(error.to_string());
            }
        }
    }

    /// Recoge el resultado del hilo SolidCore y publica solo si pertenece a la revisión vigente.
    pub(crate) fn poll_cad_build(&mut self, ctx: &eframe::egui::Context) -> bool {
        use std::sync::mpsc::TryRecvError;
        let Some((job_rev, receiver)) = &self.cad_job else {
            return false;
        };
        let job_rev = *job_rev;
        let outcome = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
                return false;
            }
            Err(TryRecvError::Disconnected) => {
                Err("Se interrumpió la construcción del sólido SolidCore.".into())
            }
        };
        self.cad_job = None;
        if job_rev != self.revision() {
            return false;
        }
        match outcome {
            Ok(scene) => {
                let first_cad = self
                    .cad_scene
                    .as_ref()
                    .is_none_or(|prev| prev.cad_metrics().is_none());
                let scene = Arc::new(scene);
                // Conservar la identidad seleccionada si sigue existiendo tras regenerar.
                if let Some(sel) = self.selected_entity
                    && !scene.has_entity(sel)
                {
                    self.selected_entity = None;
                }
                match self.cad_view_mode {
                    CadViewMode::IsolatedBlade(blade) | CadViewMode::SinglePassage(blade)
                        if blade > scene.blade_count =>
                    {
                        self.cad_view_mode = CadViewMode::FullImpeller;
                    }
                    _ => {}
                }
                self.cad_scene = Some(scene);
                self.refresh_passage_envelope();
                self.cad_error = None;
                if first_cad {
                    self.cad_needs_frame = true;
                }
                true
            }
            Err(error) => {
                self.cad_error = Some(error);
                if let Some(workspace) = &self.project {
                    let mat = workspace.material(workspace.material_dimensions()).ok();
                    self.cad_scene = Some(Arc::new(CadScene::from_procedural_fallback(
                        self.revision(),
                        workspace.analysis.result.selection.blade_count,
                        &workspace.mesh,
                        mat.as_ref(),
                    )));
                }
                false
            }
        }
    }

    /// Genera el caso de referencia semiaxial (360 m³/h, 15 m, 2900 rpm, 7 álabes).
    pub(crate) fn generate_semiaxial_sample(&mut self) -> bool {
        let point = DesignPoint {
            q_m3h: 360.0,
            h_m: 15.0,
            n_rpm: 2900.0,
            ..DesignPoint::default()
        };
        match Workspace::generate(&point, "Semiaxial 360/15") {
            Ok(base) => {
                let mut edits = design_edits(&base.project);
                edits.impeller = "semi_axial".into();
                match base.with_design(&edits) {
                    Ok(semi) => {
                        self.install_new(semi, "Semiaxial");
                        true
                    }
                    Err(errors) => {
                        self.error = Some(UiError::with_diagnostics(
                            "El semiaxial no calcula",
                            errors.join(" · "),
                            Vec::new(),
                        ));
                        false
                    }
                }
            }
            Err(errors) => {
                self.error = Some(UiError::with_diagnostics(
                    "El semiaxial no calcula",
                    errors.join(" · "),
                    Vec::new(),
                ));
                false
            }
        }
    }

    pub(crate) fn load_recents(&mut self) {
        self.recents = crate::project::recents();
    }

    pub(crate) fn recent_available(&self, path: &std::path::Path) -> Option<bool> {
        self.recent_availability
            .iter()
            .find(|(candidate, _)| candidate == path)
            .map(|(_, found)| *found)
    }

    pub(crate) fn check_recent_paths(&mut self, ctx: &eframe::egui::Context) {
        if self.recents.is_empty() {
            self.recent_check = None;
            self.recent_availability.clear();
            return;
        }
        if self.recent_check.is_some() {
            return;
        }
        let paths = self.recents.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        if std::thread::Builder::new()
            .name("hmflow-recents".into())
            .spawn(move || {
                let availability = paths
                    .into_iter()
                    .map(|path| {
                        let found = path.try_exists().ok();
                        (path, found)
                    })
                    .filter_map(|(path, found)| found.map(|found| (path, found)))
                    .collect();
                let _ = sender.send(availability);
                ctx.request_repaint();
            })
            .is_ok()
        {
            self.recent_check = Some(receiver);
        }
    }

    pub(crate) fn poll_recent_paths(&mut self) {
        if let Some(receiver) = &self.recent_check {
            match receiver.try_recv() {
                Ok(availability) => {
                    self.recent_availability = availability;
                    self.recent_check = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.recent_check = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    pub(crate) fn remove_recent(&mut self, path: &std::path::Path) {
        crate::project::forget(path);
        self.recents.retain(|candidate| candidate != path);
        self.recent_availability
            .retain(|(candidate, _)| candidate != path);
    }

    pub(crate) fn open_start(&mut self) {
        self.start = true;
        self.form = None;
        self.form_errors.clear();
        self.point_modal = false;
        self.form_for_new = false;
        self.dismiss_sheets();
    }

    fn dismiss_sheets(&mut self) {
        self.impeller_open = false;
        self.close_sketch();
        self.material_editor = None;
        self.close_blade_editor();
        self.results_open = false;
        self.curves_open = false;
        self.aspiration = None;
        self.diagnostics_open = false;
        self.report_open = false;
        self.geometry_open = false;
        self.summary_open = false;
        self.palette_open = false;
        self.impeller_errors.clear();
    }

    pub(crate) fn open_palette(&mut self) {
        self.palette_open = true;
        self.palette_query.clear();
        self.palette_selected = 0;
        self.palette_focus = true;
    }

    pub(crate) fn open_impeller(&mut self) {
        let Some(project) = &self.project else {
            self.open_new_project();
            return;
        };
        let edits = design_edits(&project.project);
        self.dismiss_sheets();
        self.point_modal = false;
        self.form = None;
        self.form_for_new = false;
        self.impeller_blades = edits.blade_count;
        self.impeller_beta = edits.beta2;
        self.impeller_errors.clear();
        self.impeller_open = true;
        self.start = false;
    }

    pub(crate) fn open_meridian_sketch(&mut self) {
        if self.sketch_open {
            self.workspace = WorkspaceTab::Diseno;
            self.tab = Tab::Meridiano;
            return;
        }
        let Some(project) = &self.project else {
            self.open_new_project();
            return;
        };
        self.meridian_form = MeridianForm::from_project(&project.project);
        self.meridian_errors.clear();
        self.meridian_preview = None;
        self.dismiss_sheets();
        self.form = None;
        self.form_errors.clear();
        self.point_modal = false;
        self.form_for_new = false;
        self.sketch_open = true;
        self.workspace = WorkspaceTab::Diseno;
        self.tab = Tab::Meridiano;
        self.sketch_need_fit = true;
        self.sketch_selected = None;
        self.sketch_drag = None;
        self.start = false;
        self.preview_meridian();
    }

    pub(crate) fn close_sketch(&mut self) {
        self.sketch_open = false;
        self.sketch_drag = None;
        self.sketch_selected = None;
        self.sketch_cursor = None;
        if self.tab == Tab::Meridiano {
            self.tab = if self.workspace == WorkspaceTab::Diseno {
                Tab::Rodete
            } else {
                self.workspace.first_tab()
            };
        }
    }

    pub(crate) fn meridian_has_draft(&self) -> bool {
        self.sketch_open
            && self.project.as_ref().is_some_and(|workspace| {
                self.meridian_form != MeridianForm::from_project(&workspace.project)
            })
    }

    pub(crate) fn preview_meridian(&mut self) {
        let Some(workspace) = &self.project else {
            return;
        };
        match workspace.meridian_preview(&self.meridian_form) {
            Ok(model) => {
                self.meridian_preview = Some(model);
                self.meridian_errors.clear();
            }
            Err(errors) => {
                // Se conserva la última vista válida para no borrar el croquis
                // mientras se teclea un valor intermedio.
                self.meridian_errors = errors;
            }
        }
    }

    pub(crate) fn apply_meridian(&mut self) -> bool {
        let Some(workspace) = &self.project else {
            return false;
        };
        match workspace.with_meridian(&self.meridian_form) {
            Ok(edited) => {
                self.install_edit(edited, "Meridiano");
                self.close_sketch();
                true
            }
            Err(errors) => {
                self.meridian_errors = errors;
                false
            }
        }
    }

    pub(crate) fn open_material(&mut self) {
        if self.material_editor.is_some() {
            self.workspace = WorkspaceTab::Diseno;
            self.tab = Tab::Meridiano;
            return;
        }
        let Some(workspace) = &self.project else {
            self.open_new_project();
            return;
        };
        let editor = MaterialEditor::new(workspace);
        self.dismiss_sheets();
        self.material_editor = Some(editor);
        self.form = None;
        self.form_errors.clear();
        self.point_modal = false;
        self.form_for_new = false;
        self.workspace = WorkspaceTab::Diseno;
        self.tab = Tab::Meridiano;
        self.start = false;
    }

    pub(crate) fn material_has_draft(&self) -> bool {
        self.material_editor
            .as_ref()
            .zip(self.project.as_ref())
            .is_some_and(|(editor, workspace)| editor.has_changes(workspace))
    }

    pub(crate) fn apply_material(&mut self) -> bool {
        let (Some(workspace), Some(editor)) = (&self.project, &mut self.material_editor) else {
            return false;
        };
        match editor
            .dimensions()
            .and_then(|dims| workspace.with_material_profiles(dims, Some(&editor.profiles)))
        {
            Ok(edited) => {
                self.install_edit(edited, "Material");
                self.select_workspace(WorkspaceTab::Diseno);
                self.select_tab(Tab::Rodete);
                true
            }
            Err(error) => {
                editor.error = Some(error);
                false
            }
        }
    }

    pub(crate) fn export_material_step(&mut self) {
        if self.material_export.is_some() {
            self.say("Generando el STEP del rodete…");
            return;
        }
        let Some(workspace) = &self.project else {
            return;
        };
        if workspace.special_rotor().is_none() && workspace.project.impeller_material.is_none() {
            self.open_material();
            self.say("Aplica el material antes de exportar STEP.");
            return;
        }
        if let Some(reason) = workspace.material_step_limitation() {
            self.error = Some(UiError::message("Exportar STEP", reason));
            return;
        }
        if workspace.special_rotor().is_none()
            && let Err(error) = workspace.material(workspace.material_dimensions())
        {
            self.error = Some(UiError::message(
                "Revisa el material del rodete",
                error.message,
            ));
            return;
        }
        let Some(path) = pick_export(
            &format!("{}-rodete", workspace.name()),
            "step",
            "Sólido STEP",
        ) else {
            return;
        };
        let workspace = workspace.clone();
        let (send, receive) = std::sync::mpsc::channel();
        let job = std::thread::Builder::new()
            .name("hmflow-step".into())
            .spawn(move || {
                let result = workspace.write_material_step(&path).map(|solid| {
                    format!(
                        "STEP exportado · Ø {:.2} mm · {}",
                        solid.diameter_mm,
                        path.display()
                    )
                });
                let _ = send.send(result);
            });
        match job {
            Ok(_) => {
                self.material_export = Some(receive);
                self.say("Generando el STEP del rodete…");
            }
            Err(error) => self.error = Some(UiError::message("Exportar STEP", error.to_string())),
        }
    }

    pub(crate) fn poll_material_export(&mut self, ctx: &eframe::egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let Some(job) = &self.material_export else {
            return;
        };
        let result = match job.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                return;
            }
            Err(TryRecvError::Disconnected) => {
                Err("Se interrumpió la generación del sólido.".into())
            }
        };
        self.material_export = None;
        match result {
            Ok(message) => self.say(message),
            Err(error) => {
                self.status = None;
                self.error = Some(UiError::message("No se pudo exportar el rodete", error));
            }
        }
    }

    pub(crate) fn open_blade_tab(&mut self, tab: crate::shell::blade::BladeTab) {
        self.blade_tab = tab;
        self.open_blade_editor();
    }

    pub(crate) fn open_blade_editor(&mut self) {
        let Some(project) = &self.project else {
            self.open_new_project();
            return;
        };
        self.blade_edits = design_edits(&project.project);
        // Convertir silenciosamente `LegacyByNq` de proyectos antiguos a su forma moderna.
        if self.blade_edits.blade_setup.shape == hm_design::BladeShape::LegacyByNq {
            self.blade_edits.blade_setup.shape = hm_design::resolve_blade_shape(
                hm_design::BladeShape::LegacyByNq,
                project.analysis.result.nq,
                self.blade_edits.blade_setup.slip_model,
            );
        }
        if self.blade_edits.blade_setup.mean_line.is_none() {
            self.blade_edits.blade_setup.mean_line = Some(hm_design::MeanLineSetup::default());
        }
        self.blade_errors.clear();
        self.blade_fiber = Some(Fiber::Mean);
        self.dismiss_sheets();
        self.tab = crate::catalogue::Tab::Rodete;
        self.blade_open = true;
        self.start = false;
        self.preview_blade();
    }

    pub(crate) fn preview_blade(&mut self) {
        let Some(workspace) = &self.project else {
            return;
        };
        let edits = normalized_blade_edits(&self.blade_edits);
        self.blade_station = None;
        match workspace.blade_preview(&edits) {
            Ok(preview) => {
                if !preview
                    .curves
                    .iter()
                    .any(|curve| curve.fiber == self.blade_fiber)
                {
                    self.blade_fiber = preview.curves.first().and_then(|curve| curve.fiber);
                }
                self.blade_preview = Some(preview);
                self.blade_errors.clear();
            }
            Err(errors) => {
                self.blade_preview = None;
                self.blade_errors = errors;
            }
        }
    }

    pub(crate) fn close_blade_editor(&mut self) {
        self.blade_open = false;
        self.blade_preview = None;
    }

    pub(crate) fn apply_blade(&mut self) -> bool {
        let Some(workspace) = &self.project else {
            return false;
        };
        let edits = normalized_blade_edits(&self.blade_edits);
        match workspace.with_design(&edits) {
            Ok(edited) => {
                self.install_edit(edited, "Álabe");
                true
            }
            Err(errors) => {
                self.blade_errors = errors;
                false
            }
        }
    }

    pub(crate) fn reset_blade(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        let sections_enabled = self.blade_edits.blade_sections.is_some();
        let blade_edges = self.blade_edits.blade_edges;
        self.blade_edits = design_edits(&project.project);
        // Convertir silenciosamente `LegacyByNq` de proyectos antiguos a su forma moderna.
        if self.blade_edits.blade_setup.shape == hm_design::BladeShape::LegacyByNq {
            self.blade_edits.blade_setup.shape = hm_design::resolve_blade_shape(
                hm_design::BladeShape::LegacyByNq,
                project.analysis.result.nq,
                self.blade_edits.blade_setup.slip_model,
            );
        }
        if self.blade_edits.blade_setup.mean_line.is_none() {
            self.blade_edits.blade_setup.mean_line = Some(hm_design::MeanLineSetup::default());
        }
        self.blade_edits.blade_sections = sections_enabled.then(hm_project::BladeSections::default);
        self.blade_edits.blade_edges = blade_edges;
        self.blade_edits.beta_bow1.clear();
        self.blade_edits.beta_bow2.clear();
        self.blade_edits.beta_bow1_hub.clear();
        self.blade_edits.beta_bow2_hub.clear();
        self.blade_edits.beta_bow1_shroud.clear();
        self.blade_edits.beta_bow2_shroud.clear();
        self.blade_edits.beta_hold1.clear();
        self.blade_edits.beta_hold2.clear();
        self.blade_edits.thickness_hub.clear();
        self.blade_edits.thickness_shroud.clear();
        self.blade_edits.draft_angle.clear();
        self.blade_edits.outlet_hub_radius.clear();
        self.blade_edits.outlet_width.clear();
        self.blade_edits.beta_abscissa.clear();
        self.blade_edits.incidence.clear();
        self.blade_edits.blade_setup = hm_design::BladeSetup {
            shape: hm_design::BladeShape::Automatic,
            mean_line: Some(hm_design::MeanLineSetup::default()),
            slip_model: if self.blade_edits.blade_setup.slip_model
                == hm_design::SlipModel::Wastewater
            {
                hm_design::SlipModel::Wastewater
            } else {
                hm_design::SlipModel::GulichWiesner
            },
            ..Default::default()
        };
        self.preview_blade();
    }

    pub(crate) fn open_results(&mut self) {
        if self.project.is_none() {
            self.open_new_project();
            return;
        }
        self.dismiss_sheets();
        self.point_modal = false;
        self.form = None;
        self.form_for_new = false;
        self.results_open = true;
        self.start = false;
    }

    pub(crate) fn open_curves(&mut self) {
        if self.project.is_none() {
            self.open_new_project();
            return;
        }
        self.dismiss_sheets();
        self.point_modal = false;
        self.form = None;
        self.form_for_new = false;
        self.curves_open = true;
        self.start = false;
    }

    pub(crate) fn open_aspiration(&mut self) {
        if self.project.is_none() {
            self.open_new_project();
            return;
        }
        self.dismiss_sheets();
        self.point_modal = false;
        self.form = None;
        self.form_for_new = false;
        self.start = false;
        self.aspiration = self.project.as_ref().map(AspirationReview::open);
    }

    pub(crate) fn apply_aspiration(&mut self) -> bool {
        let Some(review) = self.aspiration.as_mut() else {
            return false;
        };
        if !self
            .project
            .as_ref()
            .is_some_and(|p| std::sync::Arc::ptr_eq(&p.analysis, &review.baseline))
        {
            self.aspiration = None;
            return false;
        }
        let Some(workspace) = review.take_selected() else {
            return false;
        };
        self.install_edit(workspace, "Aspiración");
        true
    }

    pub(crate) fn open_diagnostics(&mut self) {
        if self.project.is_none() {
            self.open_new_project();
            return;
        }
        self.dismiss_sheets();
        self.diagnostics_open = true;
        self.start = false;
    }

    pub(crate) fn open_report(&mut self) {
        if self.project.is_none() {
            self.open_new_project();
            return;
        }
        self.dismiss_sheets();
        self.report_open = true;
        self.start = false;
        self.refresh_report();
    }

    pub(crate) fn set_report_points(&mut self, points: usize) {
        self.report_points = points;
        self.refresh_report();
    }

    fn refresh_report(&mut self) {
        let Some(workspace) = &self.project else {
            self.report_json = None;
            return;
        };
        match workspace.report(self.report_points) {
            Ok(report) => match serde_json::to_string_pretty(&report) {
                Ok(json) => {
                    self.report_json = Some(json);
                    self.error = None;
                }
                Err(error) => {
                    self.report_json = None;
                    self.error = Some(UiError::message(
                        "No se pudo preparar el informe",
                        error.to_string(),
                    ));
                }
            },
            Err(errors) => {
                self.report_json = None;
                self.error = Some(UiError::with_diagnostics(
                    "No se pudo preparar el informe",
                    errors.join(" · "),
                    Vec::new(),
                ));
            }
        }
    }

    pub(crate) fn export_report(&mut self) {
        let Some(workspace) = &self.project else {
            self.say("No hay proyecto que informar.");
            return;
        };
        let report = match workspace.report(self.report_points) {
            Ok(report) => report,
            Err(errors) => {
                self.error = Some(UiError::with_diagnostics(
                    "No se pudo preparar el informe",
                    errors.join(" · "),
                    Vec::new(),
                ));
                return;
            }
        };
        let json = match serde_json::to_string_pretty(&report) {
            Ok(json) => json,
            Err(error) => {
                self.error = Some(UiError::message(
                    "No se pudo escribir el informe",
                    error.to_string(),
                ));
                return;
            }
        };
        let Some(path) = pick_export(
            &format!("{}-informe", workspace.name()),
            "json",
            "Informe JSON",
        ) else {
            return;
        };
        match std::fs::write(&path, json) {
            Ok(()) => {
                self.report_json = Some(
                    serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string()),
                );
                self.say(format!("Informe exportado: {}", path.display()));
            }
            Err(error) => {
                self.error = Some(UiError::message(
                    "No se pudo exportar el informe",
                    format!("{}: {error}", path.display()),
                ));
            }
        }
    }

    pub(crate) fn open_geometry(&mut self, tab: GeometryTab) {
        let Some(workspace) = &self.project else {
            self.open_new_project();
            return;
        };
        let mut errors = Vec::new();
        self.meridian = match workspace.meridian() {
            Ok(model) => Some(model),
            Err(error) => {
                errors.extend(error);
                None
            }
        };
        self.plan = match workspace.plan() {
            Ok(model) => Some(model),
            Err(error) => {
                errors.extend(error);
                None
            }
        };
        if self.meridian.is_none() && self.plan.is_none() {
            self.error = Some(UiError::with_diagnostics(
                "No se pudo dibujar la geometría",
                errors.join(" · "),
                Vec::new(),
            ));
            return;
        }
        self.geometry_tab = tab;
        self.dismiss_sheets();
        self.geometry_open = true;
        self.start = false;
        if !errors.is_empty() {
            self.say(errors.join(" · "));
        }
    }

    pub(crate) fn select_geometry(&mut self, tab: GeometryTab) {
        self.geometry_tab = tab;
    }

    pub(crate) fn export_geometry(&mut self, tab: GeometryTab) {
        let Some(workspace) = &self.project else {
            return;
        };
        let (csv, fingerprint, suffix, extension, label) = match tab {
            GeometryTab::Meridian => {
                let Some(model) = &self.meridian else {
                    return;
                };
                (
                    model.to_csv(),
                    model.fingerprint_text(),
                    "meridiano",
                    "csv",
                    "Meridiano CSV",
                )
            }
            GeometryTab::Plan => {
                let Some(model) = &self.plan else {
                    return;
                };
                let model = crate::project::impeller_plan(model);
                (
                    model.to_csv(),
                    model.fingerprint_text(),
                    "planta",
                    "csv",
                    "Planta del impulsor CSV",
                )
            }
        };
        let Some(path) = pick_export(&format!("{}-{suffix}", workspace.name()), extension, label)
        else {
            return;
        };
        match std::fs::write(&path, csv) {
            Ok(()) => self.say(format!(
                "{} exportado: {} · huella {fingerprint}",
                if tab == GeometryTab::Plan {
                    "Planta"
                } else {
                    "Meridiano"
                },
                path.display()
            )),
            Err(error) => {
                self.error = Some(UiError::message(
                    "No se pudo exportar la geometría",
                    format!("{}: {error}", path.display()),
                ));
            }
        }
    }

    pub(crate) fn export_both_geometry(&mut self) {
        self.export_geometry(GeometryTab::Meridian);
        if self.error.is_none() {
            self.export_geometry(GeometryTab::Plan);
        }
    }

    pub(crate) fn open_summary(&mut self) {
        if self.project.is_none() {
            self.open_new_project();
            return;
        }
        self.dismiss_sheets();
        self.summary_open = true;
        self.start = false;
    }

    pub(crate) fn filtered_diagnostics(&self) -> Vec<&Diagnostic> {
        let Some(workspace) = &self.project else {
            return Vec::new();
        };
        workspace
            .diagnostics
            .iter()
            .filter(|diagnostic| match self.diagnostic_filter {
                DiagnosticFilter::All => true,
                DiagnosticFilter::Warnings => diagnostic.severity == hm_core::Severity::Warning,
                DiagnosticFilter::Errors => diagnostic.is_error(),
            })
            .collect()
    }

    pub(crate) fn apply_impeller_locks(&mut self, blades: &str, beta: &str) -> bool {
        let Some(workspace) = &self.project else {
            self.open_new_project();
            return false;
        };
        let edits = DesignEdits {
            blade_count: blades.trim().to_string(),
            beta2: beta.trim().to_string(),
            ..design_edits(&workspace.project)
        };
        match workspace.with_design(&edits) {
            Ok(edited) => {
                self.install_edit(edited, "Rodete");
                self.impeller_open = false;
                true
            }
            Err(errors) => {
                self.impeller_errors = errors;
                false
            }
        }
    }

    pub(crate) fn open_new_project(&mut self) {
        let point = self
            .project
            .as_ref()
            .and_then(|project| project.point().ok())
            .unwrap_or_default();
        self.form = Some(PointForm::from_point(&point));
        self.form_errors.clear();
        self.start = false;
        self.point_modal = false;
        self.form_for_new = true;
        self.browser_open = false;
        self.dismiss_sheets();
    }

    pub(crate) fn open_point_modal(&mut self) {
        let Some(project) = &self.project else {
            self.open_new_project();
            return;
        };
        let point = match project.point() {
            Ok(point) => point,
            Err(error) => {
                self.error = Some(UiError::message("Punto de diseño", error));
                return;
            }
        };
        self.form = Some(PointForm::from_point(&point));
        self.form_errors.clear();
        self.dismiss_sheets();
        self.point_modal = true;
        self.form_for_new = false;
        self.start = false;
    }

    pub(crate) fn close_form(&mut self) {
        self.form = None;
        self.form_errors.clear();
        self.point_modal = false;
        self.form_for_new = false;
        if self.project.is_none() {
            self.start = true;
        } else {
            self.browser_open = true;
        }
    }

    fn form_point(&mut self) -> Option<DesignPoint> {
        let Some(form) = &self.form else {
            self.open_new_project();
            return None;
        };
        match form.parse() {
            Ok(point) => Some(point),
            Err(errors) => {
                self.form_errors = errors;
                None
            }
        }
    }

    fn install_design(&mut self, workspace: Workspace) {
        self.install_new(workspace, "Punto");
        self.open_meridian_sketch();
    }

    pub(crate) fn generate_from_form(&mut self) -> bool {
        let Some(point) = self.form_point() else {
            return false;
        };
        if self.form_for_new || self.project.is_none() {
            self.request_replacement(Pending::New(point));
            return false;
        }
        let Some(workspace) = &self.project else {
            return false;
        };
        match workspace.with_point(&point) {
            Ok(edited) => {
                self.install_edit(edited, "Punto");
                true
            }
            Err(errors) => {
                self.form_errors = errors;
                false
            }
        }
    }

    pub(crate) fn generate_sample(&mut self, point: DesignPoint) -> bool {
        match generate_workspace(point) {
            Ok(workspace) => {
                self.install_new(workspace, "Punto");
                true
            }
            Err(errors) => {
                self.error = Some(UiError::with_diagnostics(
                    "El ejemplo no calcula",
                    errors.join(" · "),
                    Vec::new(),
                ));
                false
            }
        }
    }

    pub(crate) fn recalculate(&mut self, reselect: bool) -> bool {
        let Some(workspace) = &self.project else {
            self.open_new_project();
            return false;
        };
        match workspace.recalculated(reselect) {
            Ok(edited) => {
                let action = if reselect {
                    "Reseleccionar"
                } else {
                    "Recalcular"
                };
                self.install_edit(edited, action);
                self.say(if reselect {
                    "Selecciones rehechas y proyecto recalculado."
                } else {
                    "Parámetros automáticos puestos al día."
                });
                true
            }
            Err(errors) => {
                self.error = Some(UiError::with_diagnostics(
                    "No se pudo recalcular",
                    errors.join(" · "),
                    Vec::new(),
                ));
                false
            }
        }
    }

    pub(crate) fn request_open(&mut self) {
        self.request_replacement(Pending::Open);
    }

    pub(crate) fn request_open_path(&mut self, path: PathBuf) {
        self.request_replacement(Pending::OpenPath(path));
    }

    pub(crate) fn request_locate(&mut self, path: PathBuf) {
        self.request_replacement(Pending::Locate(path));
    }

    pub(crate) fn request_sample(&mut self, index: usize) {
        self.request_replacement(Pending::Sample(index));
    }

    fn request_replacement(&mut self, request: Pending) {
        if self.project_job.is_some() {
            return;
        }
        if self.dirty() {
            self.pending = Some(request);
        } else {
            self.start_replacement(request);
        }
    }

    fn start_replacement(&mut self, request: Pending) {
        match request {
            Pending::Open => {
                if let Some(path) = pick_open() {
                    self.start_open(path, None);
                }
            }
            Pending::Locate(previous) => {
                if let Some(path) = pick_open() {
                    self.start_open(path, Some(previous));
                }
            }
            Pending::OpenPath(path) => self.start_open(path, None),
            Pending::Sample(index) => {
                if let Some((_, _, point)) = design::SAMPLES.get(index) {
                    self.start_generation(ProjectLoad::Sample, *point);
                }
            }
            Pending::New(point) => self.start_generation(ProjectLoad::New, point),
            Pending::Quit => unreachable!("cerrar no carga un proyecto"),
        }
    }

    fn start_open(&mut self, path: PathBuf, replaced: Option<PathBuf>) {
        let source = path.clone();
        self.start_project_job(ProjectLoad::Open { path, replaced }, move || {
            load_workspace(&source)
        });
    }

    fn start_generation(&mut self, load: ProjectLoad, point: DesignPoint) {
        self.start_project_job(load, move || {
            generate_workspace(point).map_err(|errors| {
                UiError::message("No se pudo generar el diseño", errors.join(" · "))
            })
        });
    }

    fn start_project_job(
        &mut self,
        load: ProjectLoad,
        run: impl FnOnce() -> Result<Workspace, UiError> + Send + 'static,
    ) {
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new()
            .name("hmflow-project".into())
            .spawn(move || {
                let _ = sender.send(run());
            }) {
            Ok(_) => self.project_job = Some((load, receiver)),
            Err(error) => {
                self.error = Some(UiError::message(
                    "No se pudo iniciar la operación",
                    error.to_string(),
                ))
            }
        }
    }

    pub(crate) fn project_loading(&self) -> Option<&'static str> {
        self.project_job.as_ref().map(|(load, _)| load.label())
    }

    pub(crate) fn cancel_project_load(&mut self) {
        self.project_job = None;
    }

    pub(crate) fn poll_project_load(&mut self, ctx: &eframe::egui::Context) -> bool {
        let Some((_, receiver)) = &self.project_job else {
            return false;
        };
        let outcome = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
                return false;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err(UiError::message(
                "Se interrumpió la carga",
                "Vuelve a intentar la operación.",
            )),
        };
        let (load, _) = self.project_job.take().expect("la operación sigue activa");
        match (load, outcome) {
            (ProjectLoad::Open { path, replaced }, Ok(workspace)) => {
                if let Some(previous) = replaced.filter(|previous| previous != &path) {
                    self.remove_recent(&previous);
                }
                self.install_opened(workspace, path);
            }
            (ProjectLoad::Sample, Ok(workspace)) => self.install_new(workspace, "Punto"),
            (ProjectLoad::New, Ok(workspace)) => self.install_design(workspace),
            (ProjectLoad::New, Err(error)) => {
                self.form_errors = vec![error.message];
                return false;
            }
            (_, Err(error)) => {
                self.error = Some(error);
                return false;
            }
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn open_path(&mut self, path: PathBuf) -> bool {
        match load_workspace(&path) {
            Ok(workspace) => {
                self.install_opened(workspace, path);
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }

    pub(crate) fn save(&mut self) -> bool {
        match self.path.clone() {
            Some(path) => self.save_to(path),
            None => self.save_as(),
        }
    }

    pub(crate) fn save_as(&mut self) -> bool {
        let Some(workspace) = &self.project else {
            self.say("No hay proyecto que guardar.");
            return false;
        };
        let Some(path) = pick_save(self.path.as_deref(), workspace.name()) else {
            return false;
        };
        self.save_to(path)
    }

    fn save_to(&mut self, path: PathBuf) -> bool {
        self.sync_viewer_to_project();
        let Some(workspace) = &self.project else {
            self.say("No hay proyecto que guardar.");
            return false;
        };
        match workspace.save(&path) {
            Ok(()) => {
                crate::project::remember(&path);
                self.recents = crate::project::recents();
                self.path = Some(path);
                self.saved_revision = Some(self.revision());
                self.say("Proyecto guardado.");
                true
            }
            Err(error) => {
                self.error = Some(UiError::message(
                    "No se pudo guardar el proyecto",
                    format!("{}: {error}", path.display()),
                ));
                false
            }
        }
    }

    /// Guarda si hace falta y sigue con lo que estaba esperando.
    pub(crate) fn save_then_pending(&mut self, ctx: &eframe::egui::Context) -> bool {
        let saved = if self.path.is_some() {
            self.save()
        } else {
            self.save_as()
        };
        if saved {
            self.continue_pending(ctx);
        }
        saved
    }

    pub(crate) fn continue_pending(&mut self, ctx: &eframe::egui::Context) {
        match self.pending.take() {
            Some(Pending::Quit) => {
                self.allow_close = true;
                ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
            }
            Some(request) => self.start_replacement(request),
            None => {}
        }
    }

    pub(crate) fn cancel_pending(&mut self) {
        self.pending = None;
    }

    pub(crate) fn undo(&mut self) -> bool {
        if !self.journal.can_undo() {
            self.say("No hay nada que deshacer.");
            return false;
        }
        let Some(snapshot) = self.journal.undo() else {
            return false;
        };
        self.project = Some(Workspace::from_snapshot(snapshot));
        self.last_action = "Deshacer".to_string();
        self.close_sheets();
        self.schedule_cad_rebuild();
        true
    }

    pub(crate) fn redo(&mut self) -> bool {
        if !self.journal.can_redo() {
            self.say("No hay nada que rehacer.");
            return false;
        }
        let Some(snapshot) = self.journal.redo() else {
            return false;
        };
        self.project = Some(Workspace::from_snapshot(snapshot));
        self.last_action = "Rehacer".to_string();
        self.close_sheets();
        self.schedule_cad_rebuild();
        true
    }

    fn install_new(&mut self, workspace: Workspace, action: &str) {
        self.next_revision = 1;
        self.saved_revision = None;
        self.path = None;
        let snapshot = workspace.snapshot(0);
        self.journal.reset(snapshot);
        self.finish_install(workspace, action);
    }

    fn install_opened(&mut self, workspace: Workspace, path: PathBuf) {
        self.next_revision = 1;
        self.saved_revision = Some(0);
        self.path = Some(path.clone());
        let viewer = workspace.project.viewer.clone();
        let snapshot = workspace.snapshot(0);
        self.journal.reset(snapshot);
        crate::project::remember(&path);
        self.recents = crate::project::recents();
        self.finish_install(workspace, "Abrir");
        if let Some(cfg) = viewer {
            self.view_states = cfg.states;
            self.active_view_state = cfg.active_state.clone();
            if !cfg.active_state.is_empty() {
                let _ = self.load_view_state(&cfg.active_state);
            }
        } else {
            self.view_states.clear();
            self.active_view_state.clear();
        }
    }

    fn install_edit(&mut self, workspace: Workspace, action: &str) {
        let revision = self.next_revision;
        self.next_revision += 1;
        let snapshot = workspace.snapshot(revision);
        self.journal.push(snapshot);
        self.finish_install(workspace, action);
    }

    fn finish_install(&mut self, workspace: Workspace, action: &str) {
        self.project = Some(workspace);
        self.last_action = action.to_string();
        self.form = None;
        self.form_errors.clear();
        self.point_modal = false;
        self.form_for_new = false;
        self.start = false;
        self.browser_open = true;
        self.status = None;
        self.close_sheets();
        self.schedule_cad_rebuild();
    }

    fn close_sheets(&mut self) {
        self.impeller_open = false;
        self.close_sketch();
        self.material_editor = None;
        self.close_blade_editor();
        self.results_open = false;
        self.curves_open = false;
        self.aspiration = None;
        self.diagnostics_open = false;
        self.report_open = false;
        self.geometry_open = false;
        self.summary_open = false;
        self.palette_open = false;
        self.impeller_errors.clear();
    }

    pub(crate) fn project_name(&self) -> &str {
        self.project.as_ref().map_or("Sin título", Workspace::name)
    }

    pub(crate) fn title(&self) -> String {
        if self.project.is_none() {
            return "HidroMac Flow".to_string();
        }
        let mark = if self.dirty() { " ●" } else { "" };
        format!("{}{} — HidroMac Flow", self.project_name(), mark)
    }

    pub(crate) fn metrics(&self) -> Vec<(String, String)> {
        self.project
            .as_ref()
            .map(|project| project.metrics().to_vec())
            .unwrap_or_default()
    }

    pub(crate) fn warnings(&self) -> Vec<String> {
        self.project
            .as_ref()
            .map(Workspace::warnings)
            .unwrap_or_default()
    }
}

fn build_cad_scene_for_workspace(
    revision: u64,
    workspace: &Workspace,
    quality: DisplayQuality,
    root_fillet: RootFilletSpec,
    root_fillet_all_blades: bool,
) -> Result<CadScene, String> {
    // Bloque C.1: rodetes especiales (Barske, Axial, Inductor) en SolidCore B-Rep directo.
    if let Some(rotor) = workspace.special_rotor() {
        let (loft, solid) = crate::mesh::ImpellerMesh::build_solidcore_special_rotor(rotor)?;
        let tess_source = Arc::new(solid.tess_source());
        let display = tess_source.tessellate(quality).map_err(|e| e.to_string())?;
        let scene = CadScene::from_solidcore(
            revision,
            rotor.blade_count,
            tess_source.metrics(),
            tess_source.cad_build_ms(),
            &display,
            &workspace.mesh,
            None,
            Some(tess_source),
        )
        .with_loft_span_profiles(&loft);
        return Ok(scene);
    }

    let material = workspace
        .material(workspace.material_dimensions())
        .map_err(|e| e.message.to_owned())?;
    let count = workspace.analysis.result.selection.blade_count;
    let mut last_error = String::new();
    let mut built = None;
    let mut built_loft = None;

    // Fase 4 / Bloque A.2: construir el sólido B-Rep y los perfiles por span directamente
    // desde `BladeLoftSpec` (`f64` puro), sin pasar por la malla visual `f32`.
    if let Ok(geometry) = workspace.analysis.geometry.as_ref() {
        let meridian = workspace.analysis.meridian.as_ref().ok();
        match hm_design::blade_loft::build_blade_loft(
            &workspace.analysis.result,
            &geometry.impeller,
            meridian,
        ) {
            Ok(loft) => {
                match crate::mesh::ImpellerMesh::build_solidcore_impeller_from_loft(
                    &loft, &material,
                ) {
                    Ok(solid) => {
                        built = Some(solid);
                    }
                    Err(error) => {
                        last_error = error;
                    }
                }
                built_loft = Some(loft);
            }
            Err(error) => {
                last_error = error.to_string();
            }
        }
    }

    if built.is_none() {
        let stations = workspace.mesh.chord_station_count();
        // Respaldo sobre la malla del visor si el loft directo f64 encuentra un caso atípico.
        let strides: &[usize] = if stations > 100 {
            &[3, 6]
        } else if stations > 20 {
            &[1, 2, 3]
        } else {
            &[1]
        };
        for &chord_stride in strides {
            match workspace
                .mesh
                .build_solidcore_impeller(&material, count, chord_stride)
            {
                Ok(solid) => {
                    built = Some(solid);
                    break;
                }
                Err(error) => {
                    last_error = error;
                }
            }
        }
    }
    let mut solid = built.ok_or(last_error)?;
    if root_fillet.is_active() {
        solid = solid
            .with_root_fillet(root_fillet, root_fillet_all_blades)
            .map_err(|e| e.to_string())?;
    }
    let tess_source = Arc::new(solid.tess_source());
    let display = tess_source.tessellate(quality).map_err(|e| e.to_string())?;
    let mut scene = CadScene::from_solidcore(
        revision,
        count,
        tess_source.metrics(),
        tess_source.cad_build_ms(),
        &display,
        &workspace.mesh,
        Some(&material),
        Some(tess_source),
    );
    if let Some(loft) = &built_loft {
        scene = scene.with_loft_span_profiles(loft);
    }
    Ok(scene)
}

fn generate_workspace(point: DesignPoint) -> Result<Workspace, Vec<String>> {
    Workspace::generate(&point, &name_for(&point))
}

fn load_workspace(path: &std::path::Path) -> Result<Workspace, UiError> {
    let project = hm_project::Project::load(path).map_err(|error| {
        UiError::message(
            "No se pudo abrir el proyecto",
            format!("{}: {error}", path.display()),
        )
    })?;
    Workspace::open(project)
        .map(|(workspace, _)| workspace)
        .map_err(|errors| UiError::message("El proyecto no se puede editar", errors.join(" · ")))
}

fn name_for(point: &DesignPoint) -> String {
    design::SAMPLES
        .iter()
        .find(|(_, _, sample)| sample == point)
        .map(|(title, _, _)| (*title).to_string())
        .unwrap_or_else(|| format!("Bomba {:.0}/{:.0}", point.q_m3h, point.h_m))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finish_project_job(state: &mut State) -> bool {
        let ctx = eframe::egui::Context::default();
        let until = Instant::now() + std::time::Duration::from_secs(10);
        while state.project_loading().is_some() {
            assert!(Instant::now() < until, "la operación no terminó");
            if state.poll_project_load(&ctx) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn startup_load_error_and_cancel_keep_the_current_project() {
        let mut state = State::default();
        assert!(state.generate_sample(design::SAMPLES[0].2));
        let previous = state.project_name().to_owned();
        state.request_open_path(PathBuf::from("archivo-inexistente-para-prueba.hmf"));
        assert!(matches!(state.pending, Some(Pending::OpenPath(_))));
        assert!(state.project_loading().is_none());

        let ctx = eframe::egui::Context::default();
        state.continue_pending(&ctx);
        assert_eq!(state.project_loading(), Some("Abriendo proyecto…"));
        assert!(!finish_project_job(&mut state));
        assert!(state.error.is_some());
        assert_eq!(state.project_name(), previous);
        assert!(state.dirty());

        state.request_sample(1);
        state.continue_pending(&ctx);
        assert_eq!(state.project_loading(), Some("Generando plantilla…"));
        state.cancel_project_load();
        assert!(!finish_project_job(&mut state));
        assert_eq!(state.project_name(), previous);
    }

    #[test]
    fn startup_opens_a_saved_hmf_through_the_worker() {
        let mut source = State::default();
        assert!(source.generate_sample(design::SAMPLES[0].2));
        let path =
            std::env::temp_dir().join(format!("hmflow-state-startup-{}.hmf", std::process::id()));
        assert!(source.save_to(path.clone()));

        let mut opened = State::default();
        opened.request_open_path(path.clone());
        let loaded = finish_project_job(&mut opened);
        std::fs::remove_file(&path).unwrap();
        assert!(loaded);
        assert_eq!(opened.path, Some(path));
        assert_eq!(opened.project_name(), source.project_name());
        assert!(!opened.dirty());
    }

    #[test]
    fn startup_sample_replaces_the_project_only_after_completion() {
        let mut state = State::default();
        state.request_sample(0);
        assert!(state.project.is_none());
        assert_eq!(state.project_loading(), Some("Generando plantilla…"));
        assert!(finish_project_job(&mut state));
        assert!(state.project.is_some());
        assert!(!state.start);
    }

    #[test]
    fn generating_a_sample_fills_the_project_and_the_journal() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        assert!(state.project.is_some());
        assert!(!state.start);
        assert!(state.browser_open);
        assert_eq!(state.journal.len(), 1);
        assert!(!state.project_name().is_empty());
        assert!(state.dirty());
    }

    #[test]
    fn applying_material_records_one_edit_and_undo_restores_the_bare_impeller() {
        use hm_design::material::MaterialField;
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.open_material();
        let editor = state.material_editor.as_mut().unwrap();
        *editor.field(MaterialField::HubThickness) = "-3".into();
        assert!(!state.apply_material());
        assert_eq!(state.journal.len(), 1);
        let editor = state.material_editor.as_mut().unwrap();
        assert_eq!(
            editor.error.as_ref().unwrap().field,
            MaterialField::HubThickness
        );
        *editor.field(MaterialField::HubThickness) = "5,25".into();
        assert!(state.apply_material());
        assert_eq!(state.journal.len(), 2);
        assert_eq!(state.tab, Tab::Rodete);
        let stored = state
            .project
            .as_ref()
            .unwrap()
            .project
            .impeller_material
            .unwrap();
        assert!((stored.hub_thickness - 0.00525).abs() < 1e-9);
        assert!(state.undo());
        assert!(
            state
                .project
                .as_ref()
                .unwrap()
                .project
                .impeller_material
                .is_none()
        );
    }

    #[test]
    fn undo_and_redo_walk_the_journal() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.open_point_modal();
        state.form.as_mut().unwrap().h = "50".to_string();
        assert!(state.generate_from_form());
        assert_eq!(state.project.as_ref().unwrap().point().unwrap().h_m, 50.0);
        assert!(state.undo());
        assert_eq!(state.project.as_ref().unwrap().point().unwrap().h_m, 45.0);
        assert!(state.redo());
        assert_eq!(state.project.as_ref().unwrap().point().unwrap().h_m, 50.0);
    }

    #[test]
    fn the_new_project_form_generates_and_reports_errors() {
        let mut state = State::default();
        state.open_new_project();
        assert!(!state.generate_from_form());
        assert_eq!(state.project_loading(), Some("Generando diseño…"));
        assert!(finish_project_job(&mut state));
        assert!(state.project.is_some());
        assert!(state.form.is_none());
        assert!(state.sketch_open);
        assert_eq!(state.tab, Tab::Meridiano);

        state.open_new_project();
        state.form.as_mut().unwrap().q = "no es un número".to_string();
        assert!(!state.generate_from_form());
        assert!(!state.form_errors.is_empty());
        assert!(state.form.is_some());
    }

    #[test]
    fn opening_a_new_project_hides_the_old_mesh_until_it_is_regenerated() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.open_new_project();
        assert!(state.form_for_new);
        assert!(state.form.is_some());
        assert!(!state.browser_open);
    }

    #[test]
    fn opening_the_impeller_without_a_project_asks_for_the_point() {
        let mut state = State::default();
        state.open_impeller();
        assert!(state.form_for_new);
        assert!(!state.impeller_open);
    }

    #[test]
    fn opening_the_impeller_copies_a_locked_blade_count() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint {
            blade_count: Some(6),
            ..DesignPoint::default()
        }));
        state.open_impeller();
        assert!(state.impeller_open);
        assert_eq!(state.impeller_blades, "6");
        assert!(state.impeller_beta.is_empty());
    }

    #[test]
    fn editing_the_point_keeps_a_locked_blade_count() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint {
            blade_count: Some(6),
            ..DesignPoint::default()
        }));
        state.open_point_modal();
        assert!(state.generate_from_form());
        assert_eq!(
            state
                .project
                .as_ref()
                .unwrap()
                .analysis
                .result
                .selection
                .blade_count,
            6
        );
    }

    #[test]
    fn the_meridian_editor_previews_and_applies() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.open_meridian_sketch();
        assert!(state.sketch_open);
        assert!(state.meridian_preview.is_some());
        state.meridian_form.hub_diameter = "40".to_string();
        state.preview_meridian();
        assert!(state.meridian_errors.is_empty());
        assert!(state.apply_meridian());
        assert!(!state.sketch_open);
        let edits = hm_engine::meridian_edits(&state.project.as_ref().unwrap().project);
        assert_eq!(edits.hub_diameter, Some(40.0));
        assert!(state.undo());
    }

    #[test]
    fn the_blade_editor_previews_and_applies() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.open_blade_editor();
        assert!(state.blade_open);
        assert!(state.blade_preview.is_some());
        state.blade_edits.beta_bow1 = "8".to_string();
        state.preview_blade();
        assert!(state.blade_errors.is_empty());
        assert!(state.apply_blade());
        assert!(!state.blade_open);
        let result = &state.project.as_ref().unwrap().analysis.result;
        assert!((result.selection.blade_bow_deg.0 - 8.0).abs() < 1.0e-9);
        assert!(state.undo());
    }

    #[test]
    fn aspiration_compares_then_applies_the_selected_geometry() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        let baseline = state.project.as_ref().unwrap().analysis.clone();
        state.open_aspiration();
        let review = state.aspiration.as_mut().expect("comparador de aspiración");
        assert_eq!(review.candidates.len(), 3);
        let limits = review.limits().unwrap();
        let actual = crate::aspiration::Evaluation::new(&baseline, limits);
        review.available = (actual.worst.required + 0.2).to_string();
        let limits = review.limits().unwrap();
        assert!((actual.margin(limits).unwrap() - 0.2).abs() < 1e-9);
        assert_eq!(actual.meets(limits), Some(true));
        review.minimum_margin = 0.25;
        assert_eq!(actual.meets(review.limits().unwrap()), Some(false));
        review.minimum_margin = 0.0;
        review.target = (actual.max_npsh3 * 0.95).to_string();
        assert_eq!(actual.meets(review.limits().unwrap()), Some(false));
        review.target.clear();

        let workspace = state.project.as_ref().unwrap();
        assert!(std::sync::Arc::ptr_eq(&workspace.analysis, &baseline));
        review.eye = baseline.result.d1.si * 1010.0;
        let expected_eye = review.eye * 0.001;
        review.incidence = 0.0;
        review.evaluate_custom(workspace);
        let result = &review
            .selected()
            .unwrap()
            .project
            .as_ref()
            .expect("ojo manual")
            .analysis
            .result;
        assert!((result.d1.si - expected_eye).abs() < 1e-10);
        assert_eq!(result.inlet_shroud.incidence, 0.0);
        assert!(state.apply_aspiration());
        let workspace = state.project.as_ref().unwrap();
        assert!(workspace.project.operating.npsha.is_empty());
        assert!(matches!(
            workspace.project.params.get("eye_diameter"),
            Some(hm_project::Param::Locked { .. })
        ));
        let saved = hm_project::Project::from_toml(&workspace.project.to_toml().unwrap()).unwrap();
        let (reopened, _) = Workspace::open(saved).unwrap();
        assert!((reopened.analysis.result.d1.si - expected_eye).abs() < 1e-10);
        assert!(state.undo());
        assert!(
            (state.project.as_ref().unwrap().analysis.result.d1.si - baseline.result.d1.si).abs()
                < 1e-10
        );
    }

    #[test]
    fn the_diagnostic_filters_split_warnings_and_errors() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.diagnostic_filter = DiagnosticFilter::All;
        let all = state.filtered_diagnostics().len();
        state.diagnostic_filter = DiagnosticFilter::Warnings;
        let warnings = state.filtered_diagnostics().len();
        state.diagnostic_filter = DiagnosticFilter::Errors;
        let errors = state.filtered_diagnostics().len();
        assert!(warnings + errors <= all);
        assert!(all > 0);
    }

    #[test]
    fn opening_the_report_stores_json_and_respects_the_points() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.open_report();
        let json = state.report_json.as_ref().expect("informe preparado");
        assert!(json.contains(hm_engine::REPORT_FORMAT));
        state.set_report_points(11);
        let json = state.report_json.as_ref().expect("informe preparado");
        let value: serde_json::Value = serde_json::from_str(json).expect("json válido");
        assert_eq!(value["curve"].as_array().expect("curva").len(), 11);
    }

    #[test]
    fn saving_and_opening_restores_the_project() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        let path = std::env::temp_dir().join(format!(
            "hmflow-state-{}-{}.hmf",
            std::process::id(),
            state.journal.len()
        ));
        assert!(state.save_to(path.clone()));
        assert!(!state.dirty());
        let mut opened = State::default();
        assert!(opened.open_path(path.clone()));
        assert_eq!(opened.project_name(), state.project_name());
        assert!(!opened.dirty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn an_edit_marks_the_project_dirty_and_undo_cleans_it() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        let path = std::env::temp_dir().join(format!(
            "hmflow-dirty-{}-{}.hmf",
            std::process::id(),
            state.journal.len()
        ));
        assert!(state.save_to(path.clone()));
        assert!(!state.dirty());
        state.open_point_modal();
        state.form.as_mut().unwrap().h = "50".to_string();
        assert!(state.generate_from_form());
        assert!(state.dirty());
        assert!(state.undo());
        assert!(!state.dirty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn primera_prueba_impulsor_cad_4hh_y_semiaxial() {
        use glam::Vec3;
        use hm_cad_solidcore::{BladePart, FaceGroup};

        let verify_case = |label: &str, state: &mut State, expected_blades: u32| {
            let scene = state.build_cad_scene_sync().expect(label);
            let (metrics, cad_ms, tess_ms) = scene.cad_metrics().expect("métricas SolidCore");
            let expected_d2_mm = state.project.as_ref().unwrap().analysis.result.d2.si * 1000.0;
            let [min, max] = scene.bounds;

            // Eje Z canónico: el diámetro en X e Y coincide con D2 y está centrado en el eje.
            assert!(
                (metrics.diameter_mm - expected_d2_mm).abs() < 0.15,
                "{label}: D2 CAD {:.3} vs diseño {:.3}",
                metrics.diameter_mm,
                expected_d2_mm
            );
            assert!(
                (min.x + max.x).abs() < 0.5 && (min.y + max.y).abs() < 0.5,
                "{label}: no está centrado en eje Z: min={min:?} max={max:?}"
            );
            assert!(
                metrics.bore_diameter_mm > 5.0,
                "{label}: falta agujero del eje"
            );
            assert_eq!(scene.blade_count, expected_blades);
            assert!(scene.triangle_count > 500, "{label}: pocos triángulos");
            assert!(
                !scene.edge_segments.is_empty(),
                "{label}: faltan aristas CAD"
            );

            // Todas las caras de presión y succión de cada álabe 1..=Z existen.
            for idx in 1..=expected_blades {
                let ps = FaceGroup::Blade {
                    index: idx,
                    part: BladePart::Pressure,
                };
                let ss = FaceGroup::Blade {
                    index: idx,
                    part: BladePart::Suction,
                };
                assert!(scene.has_group(ps), "{label}: falta {}", ps.label());
                assert!(scene.has_group(ss), "{label}: falta {}", ss.label());
            }

            // Selección bidireccional: aislar álabe 3 sobre la misma revisión CAD y
            // verificar picking directo de Presión y Succión.
            state.cad_scene = Some(Arc::clone(&scene));
            let rev_before = scene.revision;
            state.set_cad_view_mode(CadViewMode::IsolatedBlade(3));
            assert_eq!(state.cad_scene.as_ref().unwrap().revision, rev_before);
            assert!(Arc::ptr_eq(state.cad_scene.as_ref().unwrap(), &scene));

            for part in [BladePart::Pressure, BladePart::Suction] {
                let target = FaceGroup::Blade { index: 3, part };
                let batch = scene
                    .batches
                    .iter()
                    .find(|b| b.group == target)
                    .expect("lote de cara del álabe 3");
                let i0 = scene.indices[batch.index_start as usize] as usize;
                let i1 = scene.indices[batch.index_start as usize + 1] as usize;
                let i2 = scene.indices[batch.index_start as usize + 2] as usize;
                let tri_center = (Vec3::from_array(scene.vertices[i0].position)
                    + Vec3::from_array(scene.vertices[i1].position)
                    + Vec3::from_array(scene.vertices[i2].position))
                    / 3.0;
                let normal = Vec3::from_array(scene.vertices[i0].normal).normalize_or_zero();
                let origin = tri_center + normal * 25.0;
                let hits = scene.pick_ray(
                    origin,
                    -normal,
                    CadViewMode::IsolatedBlade(3),
                    &VisibilityState::default(),
                    &ClipPlane::default(),
                    false,
                    2.0,
                );
                assert!(
                    hits.iter().any(|h| h.entity == SceneEntity::Face(target)),
                    "{label}: rayo no alcanzó {} (hits={hits:?})",
                    target.label()
                );
                assert!(
                    hits.iter().all(|h| h.entity.blade_index() == Some(3)),
                    "{label}: en modo aislado solo deben seleccionarse caras del álabe 3"
                );
                // 3D -> árbol: seleccionar despliega el álabe 3.
                state.select_entity(Some(SceneEntity::Face(target)));
                assert_eq!(state.selected_entity, Some(SceneEntity::Face(target)));
                assert!(state.expanded_blades.contains(&3));
            }

            // Recuperar el rodete completo sobre la misma revisión CAD (sin reconstrucción).
            state.set_cad_view_mode(CadViewMode::FullImpeller);
            assert!(Arc::ptr_eq(state.cad_scene.as_ref().unwrap(), &scene));
            assert_eq!(state.cad_scene.as_ref().unwrap().revision, rev_before);

            println!(
                "primera_prueba {label}: D2={:.2} mm bore={:.2} mm vol={:.0} mm3 faces={} edges={} tris={} cad={:.1} ms tess={:.1} ms",
                metrics.diameter_mm,
                metrics.bore_diameter_mm,
                metrics.volume_mm3,
                metrics.face_count,
                metrics.edge_count,
                scene.triangle_count,
                cad_ms,
                tess_ms,
            );
            scene
        };

        // 1) Caso radial 4HH 1800 (6 álabes, forma 2D validada) + estabilidad de «Álabe 3 → Succión».
        let (_, _, point_4hh) = design::SAMPLES
            .iter()
            .find(|(name, _, _)| *name == "4HH 1800")
            .expect("4HH 1800 en muestras");
        let mut state_4hh = State::default();
        assert!(state_4hh.generate_sample(*point_4hh));
        {
            let w = state_4hh.project.as_ref().unwrap().clone();
            let mut edits = design_edits(&w.project);
            edits.blade_setup.shape = hm_design::BladeShape::Free2d;
            let w2d = w.with_design(&edits).expect("4HH 2D");
            state_4hh.install_edit(w2d, "4HH 2D");
        }
        let scene_v0 = verify_case("4HH_1800", &mut state_4hh, 6);

        let target_suction = FaceGroup::Blade {
            index: 3,
            part: BladePart::Suction,
        };
        state_4hh.select_entity(Some(SceneEntity::Face(target_suction)));
        let cur_beta = state_4hh
            .project
            .as_ref()
            .unwrap()
            .analysis
            .result
            .selection
            .beta2_deg;
        assert!(
            state_4hh.apply_impeller_locks("6", &format!("{:.1} deg", cur_beta + 2.0)),
            "errores al regenerar 4HH: {:?}",
            state_4hh.impeller_errors
        );
        let scene_v1 = state_4hh.build_cad_scene_sync().expect("4HH regenerado");
        assert_ne!(scene_v1.revision, scene_v0.revision);
        assert!(
            scene_v1.has_group(target_suction),
            "Álabe 3 → Succión perdió su identidad tras regenerar"
        );
        assert_eq!(
            state_4hh.selected_entity,
            Some(SceneEntity::Face(target_suction))
        );

        // 2) Caso semiaxial 360 m3/h, 15 m, 2900 rpm (7 álabes).
        let mut state_semi = State::default();
        assert!(state_semi.generate_semiaxial_sample());
        verify_case("Semiaxial_360_15", &mut state_semi, 7);
    }

    #[test]
    fn segunda_prueba_inspeccion_del_paso() {
        use std::time::Instant;

        use glam::Vec3;

        let verify_passage = |label: &str, state: &mut State, expected_blades: u32| {
            let scene = state.build_cad_scene_sync().expect(label);
            state.cad_scene = Some(Arc::clone(&scene));
            state.refresh_passage_envelope();

            // 1) Estado «Corona transparente con fibras» y alineación de fibras en eje Z.
            state.toggle_transparent_shroud_with_fibers();
            assert!(
                state.shroud_opacity < 0.5,
                "{label}: la corona debe quedar transparente"
            );
            assert!(
                state.show_fibers,
                "{label}: las fibras deben quedar activas"
            );
            assert!(
                scene.fibers.len() >= expected_blades as usize,
                "{label}: faltan fibras de construcción (hay {})",
                scene.fibers.len()
            );

            // Comprobamos que cada fibra del álabe 1 cae dentro de la caja del álabe 1 (+ margen).
            let mut b1_min = Vec3::splat(f32::INFINITY);
            let mut b1_max = Vec3::splat(f32::NEG_INFINITY);
            for batch in &scene.batches {
                if batch.group.blade_index() == Some(1) {
                    b1_min = b1_min.min(batch.aabb_min);
                    b1_max = b1_max.max(batch.aabb_max);
                }
            }
            let b1_fibers: Vec<_> = scene.fibers.iter().filter(|f| f.blade == 1).collect();
            assert!(!b1_fibers.is_empty(), "{label}: el álabe 1 no tiene fibras");
            for f in &b1_fibers {
                for &pt in &f.points {
                    let p = Vec3::from_array(pt);
                    assert!(
                        p.x >= b1_min.x - 6.0
                            && p.x <= b1_max.x + 6.0
                            && p.y >= b1_min.y - 6.0
                            && p.y <= b1_max.y + 6.0
                            && p.z >= b1_min.z - 6.0
                            && p.z <= b1_max.z + 6.0,
                        "{label}: punto de fibra {:?} fuera de la caja del álabe 1 [{b1_min:?}, {b1_max:?}]",
                        f.kind
                    );
                }
            }

            // 2) Picking detrás de la corona transparente (Alt/Opción): un rayo desde fuera de
            // la corona hacia un punto interior de fibra del álabe 1 debe atravesar primero la
            // corona y después la fibra y/o el álabe en orden de profundidad.
            let sample_fiber = b1_fibers[b1_fibers.len() / 2];
            let mid_pt = Vec3::from_array(sample_fiber.points[sample_fiber.points.len() / 2]);
            let radial_in = Vec3::new(-mid_pt.x, -mid_pt.y, 0.0).normalize_or_zero();
            let candidate_dirs = [
                Vec3::NEG_Z,
                Vec3::Z,
                radial_in,
                (radial_in + Vec3::NEG_Z).normalize_or_zero(),
                (radial_in + Vec3::Z).normalize_or_zero(),
            ];
            let mut saw_shroud_before_interior = false;
            for dir in candidate_dirs {
                if dir.length_squared() < 0.5 {
                    continue;
                }
                let origin = mid_pt - dir * (scene.radius * 2.0);
                let hits = scene.pick_ray(
                    origin,
                    dir,
                    CadViewMode::FullImpeller,
                    &state.visibility,
                    &state.clip_plane,
                    true,
                    3.0,
                );
                let shroud_idx = hits
                    .iter()
                    .position(|h| matches!(h.entity, SceneEntity::Face(g) if g.is_shroud()));
                let fiber_idx = hits
                    .iter()
                    .position(|h| matches!(h.entity, SceneEntity::Fiber { blade: 1, .. }));
                let blade_idx = hits.iter().position(
                    |h| matches!(h.entity, SceneEntity::Face(g) if g.blade_index() == Some(1)),
                );
                if let (Some(si), Some(fi), Some(bi)) = (shroud_idx, fiber_idx, blade_idx)
                    && si < fi
                    && si < bi
                {
                    saw_shroud_before_interior = true;
                    break;
                }
            }
            assert!(
                saw_shroud_before_interior,
                "{label}: el picking con corona transparente no ordenó corona antes de fibra y álabe"
            );

            // 3) Modo «Un paso» (álabe 2 y su vecino) sin reconstruir CAD ni cambiar Arc.
            let rev_before = scene.revision;
            state.set_cad_view_mode(CadViewMode::SinglePassage(2));
            assert!(Arc::ptr_eq(state.cad_scene.as_ref().unwrap(), &scene));
            assert_eq!(state.cad_scene.as_ref().unwrap().revision, rev_before);
            assert!(state.passage_envelope.enabled);
            // Comprobamos que la envolvente espiral sea suave (sin bordes dentados).
            for w in state.passage_envelope.bins.windows(2) {
                let d_center = (w[1][0] - w[0][0])
                    .sin()
                    .atan2((w[1][0] - w[0][0]).cos())
                    .abs();
                let d_half = (w[1][1] - w[0][1]).abs();
                assert!(
                    d_center < 0.12 && d_half < 1e-4,
                    "{label}: envolvente de Un paso con salto brusco (d_center={d_center:.4}, d_half={d_half:.4})"
                );
            }

            let neighbor = CadViewMode::neighbor_blade(2, expected_blades);
            let mut blade_verts = 0usize;
            for batch in &scene.batches {
                if !matches!(batch.group.blade_index(), Some(idx) if idx == 2 || idx == neighbor) {
                    continue;
                }
                let start = batch.index_start as usize;
                let end = start + batch.index_count as usize;
                for &vi in &scene.indices[start..end] {
                    let p = Vec3::from_array(scene.vertices[vi as usize].position);
                    blade_verts += 1;
                    assert!(
                        state.passage_envelope.contains(p),
                        "{label}: el vértice {p:?} de {} quedó recortado en modo Un paso",
                        batch.group.label()
                    );
                }
            }
            assert!(blade_verts > 0);

            // Comprobamos que las paredes (cubo y corona) sí quedan recortadas a un sector.
            let mut wall_total = 0usize;
            let mut wall_inside = 0usize;
            for v in &scene.vertices {
                if v.is_wall == 1 {
                    wall_total += 1;
                    if state
                        .passage_envelope
                        .contains(Vec3::from_array(v.position))
                    {
                        wall_inside += 1;
                    }
                }
            }
            let wall_ratio = wall_inside as f32 / wall_total.max(1) as f32;
            assert!(
                wall_ratio > 0.12 && wall_ratio < 0.70,
                "{label}: proporción de pared visible en Un paso inesperada: {:.1}% ({wall_inside}/{wall_total})",
                wall_ratio * 100.0
            );

            // El picking en «Un paso» nunca selecciona álabes ajenos al paso.
            let pass_hits = scene.pick_ray(
                mid_pt + Vec3::Z * (scene.radius * 2.0),
                Vec3::NEG_Z,
                CadViewMode::SinglePassage(2),
                &state.visibility,
                &state.clip_plane,
                true,
                3.0,
            );
            assert!(pass_hits.iter().all(|h| match h.entity.blade_index() {
                Some(idx) => idx == 2 || idx == neighbor,
                None => true,
            }));

            // 4) Rendimiento caché caliente: 60 cambios rápidos de modo/visibilidad + 24 rayos.
            let mut toggle_ms = Vec::with_capacity(60);
            for step in 0..60 {
                let t0 = Instant::now();
                match step % 4 {
                    0 => state.set_cad_view_mode(CadViewMode::SinglePassage(2)),
                    1 => state.set_cad_view_mode(CadViewMode::IsolatedBlade(2)),
                    2 => state.toggle_shroud_transparent(),
                    _ => state.set_cad_view_mode(CadViewMode::FullImpeller),
                }
                toggle_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
                assert!(Arc::ptr_eq(state.cad_scene.as_ref().unwrap(), &scene));
            }
            toggle_ms.sort_by(f64::total_cmp);
            let toggle_p95 = toggle_ms[(toggle_ms.len() as f64 * 0.95).ceil() as usize - 1];
            assert!(
                toggle_p95 < 15.0,
                "{label}: p95 de cambio en árbol demasiado lento: {toggle_p95:.2} ms"
            );

            let mut pick_ms = Vec::with_capacity(24);
            for k in 0..24 {
                let ang = k as f32 * 0.25;
                let dir = Vec3::new(ang.cos() * 0.3, ang.sin() * 0.3, -1.0).normalize();
                let origin = scene.center - dir * (scene.radius * 2.0);
                let t0 = Instant::now();
                let _ = scene.pick_ray(
                    origin,
                    dir,
                    CadViewMode::FullImpeller,
                    &state.visibility,
                    &state.clip_plane,
                    true,
                    2.5,
                );
                pick_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            pick_ms.sort_by(f64::total_cmp);
            let pick_p95 = pick_ms[(pick_ms.len() as f64 * 0.95).ceil() as usize - 1];
            assert!(
                pick_p95 < 35.0,
                "{label}: p95 de picking demasiado lento: {pick_p95:.2} ms"
            );

            println!(
                "segunda_prueba {label}: tris={} edges={} fibers={} ram={:.0} KB wall_sector={:.1}% tree_p95={:.3} ms pick_p95={:.2} ms",
                scene.triangle_count,
                scene.edge_segments.len(),
                scene.fibers.len(),
                scene.memory_bytes() as f64 / 1024.0,
                wall_ratio * 100.0,
                toggle_p95,
                pick_p95,
            );
        };

        // 1) Caso radial 4HH 1800 en modo automático (6 álabes, fibras 3D).
        let (_, _, point_4hh) = design::SAMPLES
            .iter()
            .find(|(name, _, _)| *name == "4HH 1800")
            .expect("4HH 1800 en muestras");
        let mut state_4hh = State::default();
        assert!(state_4hh.generate_sample(*point_4hh));
        verify_passage("4HH_1800_auto", &mut state_4hh, 6);

        // 2) Caso semiaxial 360 m3/h, 15 m, 2900 rpm (7 álabes).
        let mut state_semi = State::default();
        assert!(state_semi.generate_semiaxial_sample());
        verify_passage("Semiaxial_360_15", &mut state_semi, 7);
    }

    #[test]
    fn primera_prueba_4hh_automatico_construye_solido_cad() {
        use hm_cad_solidcore::{BladePart, FaceGroup};
        let (_, _, point_4hh) = design::SAMPLES
            .iter()
            .find(|(name, _, _)| *name == "4HH 1800")
            .expect("4HH 1800");
        let mut state = State::default();
        assert!(state.generate_sample(*point_4hh));
        let scene = state
            .build_cad_scene_sync()
            .expect("4HH automático en SolidCore");
        let (m, cad_ms, tess_ms) = scene.cad_metrics().expect("métricas SolidCore");
        assert!((m.diameter_mm - 375.22).abs() < 0.2, "D2={}", m.diameter_mm);
        for idx in 1..=6 {
            assert!(scene.has_group(FaceGroup::Blade {
                index: idx,
                part: BladePart::Pressure,
            }));
            assert!(scene.has_group(FaceGroup::Blade {
                index: idx,
                part: BladePart::Suction,
            }));
        }
        println!(
            "4HH_automatico: D2={:.2} mm bore={:.2} mm faces={} tris={} cad={:.0} ms tess={:.1} ms",
            m.diameter_mm, m.bore_diameter_mm, m.face_count, scene.triangle_count, cad_ms, tess_ms
        );
    }

    #[test]
    fn hito3_controles_del_arbol_y_cortes() {
        use hm_cad_solidcore::{BladePart, FaceGroup};

        use crate::viewport3d::visibility::{BranchId, CheckState, ClipAxis};

        let verify_case = |label: &str, state: &mut State, expected_blades: u32| {
            let scene = state.build_cad_scene_sync().expect(label);
            state.cad_scene = Some(Arc::clone(&scene));
            state.refresh_passage_envelope();
            let rev_initial = scene.revision;
            let (_, cad_ms_initial, _) = scene.cad_metrics().expect("métricas SolidCore");

            // 1) Visibilidad jerárquica: estado parcial y restauración de hijos al ocultar/mostrar rama.
            let target_suction = FaceGroup::Blade {
                index: 3,
                part: BladePart::Suction,
            };
            let target_pressure = FaceGroup::Blade {
                index: 3,
                part: BladePart::Pressure,
            };
            assert_eq!(
                state
                    .visibility
                    .branch_state(&scene, BranchId::Blades, false, false),
                CheckState::Visible
            );
            state.visibility.toggle_face(target_suction);
            assert_eq!(state.visibility.blade_state(&scene, 3), CheckState::Partial);
            assert_eq!(
                state
                    .visibility
                    .branch_state(&scene, BranchId::Blades, false, false),
                CheckState::Partial
            );
            // Ocultamos la rama Álabes y la volvemos a mostrar: Succión del álabe 3 sigue oculta.
            state.visibility.toggle_branch(BranchId::Blades);
            assert_eq!(
                state
                    .visibility
                    .branch_state(&scene, BranchId::Blades, false, false),
                CheckState::Hidden
            );
            assert!(!state.visibility.shows_face(
                target_pressure,
                CadViewMode::FullImpeller,
                expected_blades
            ));
            state.visibility.toggle_branch(BranchId::Blades);
            assert!(state.visibility.shows_face(
                target_pressure,
                CadViewMode::FullImpeller,
                expected_blades
            ));
            assert!(!state.visibility.shows_face(
                target_suction,
                CadViewMode::FullImpeller,
                expected_blades
            ));
            assert_eq!(state.visibility.blade_state(&scene, 3), CheckState::Partial);
            state.visibility.toggle_face(target_suction);

            // 2) Filtros globales por tipo respetan las ramas ocultas.
            state.visibility.type_filters.solids = false;
            assert!(!state.visibility.shows_face(
                target_pressure,
                CadViewMode::FullImpeller,
                expected_blades
            ));
            state.visibility.type_filters.solids = true;
            state.visibility.toggle_branch(BranchId::Material);
            assert!(!state.visibility.shows_face(
                FaceGroup::HubWall,
                CadViewMode::FullImpeller,
                expected_blades
            ));
            state.visibility.toggle_branch(BranchId::Material);

            // 3) Plano de corte + inversión de lado + exclusión en picking.
            state.clip_plane.enabled = true;
            state.clip_plane.axis = ClipAxis::Z;
            state.clip_plane.fraction = 0.5;
            state.clip_plane.inverted = false;
            let z_mid = state.clip_plane.position_mm(scene.bounds);
            let kept_normal = scene
                .vertices
                .iter()
                .filter(|v| {
                    state
                        .clip_plane
                        .keeps_point(Vec3::from_array(v.position), scene.bounds)
                })
                .count();
            assert!(
                kept_normal > 0 && kept_normal < scene.vertices.len(),
                "{label}: el plano de corte Z no dividió el sólido ({kept_normal}/{})",
                scene.vertices.len()
            );
            // Picking con corte activo nunca devuelve puntos del lado recortado.
            let clipped_hits = scene.pick_ray(
                Vec3::new(scene.radius * 0.5, 0.0, scene.bounds[0].z - 50.0),
                Vec3::Z,
                CadViewMode::FullImpeller,
                &state.visibility,
                &state.clip_plane,
                true,
                2.5,
            );
            assert!(
                clipped_hits.iter().all(|h| h.point.z >= z_mid - 1e-3),
                "{label}: el picking devolvió entidades del lado recortado"
            );
            // Al invertir el lado visible, cambia al semiespacio complementario.
            state.clip_plane.inverted = true;
            let kept_inverted = scene
                .vertices
                .iter()
                .filter(|v| {
                    state
                        .clip_plane
                        .keeps_point(Vec3::from_array(v.position), scene.bounds)
                })
                .count();
            assert!(
                kept_inverted > 0 && kept_inverted < scene.vertices.len(),
                "{label}: la inversión del corte no dejó geometría visible"
            );
            state.clip_plane.enabled = false;
            state.clip_plane.inverted = false;

            // 4) Isocurvas y calidad visual (Baja / Normal / Alta) sin reconstruir el CAD.
            assert!(
                !scene.isocurves.is_empty(),
                "{label}: no se generaron isocurvas de superficie"
            );
            let normal_tris = scene.triangle_count;
            assert!(state.set_display_quality(DisplayQuality::Coarse));
            let coarse_scene = state.cad_scene.clone().unwrap();
            let coarse_tris = coarse_scene.triangle_count;
            assert_eq!(coarse_scene.revision, rev_initial);
            assert_eq!(coarse_scene.cad_metrics().unwrap().1, cad_ms_initial);

            assert!(state.set_display_quality(DisplayQuality::Fine));
            let fine_scene = state.cad_scene.clone().unwrap();
            let fine_tris = fine_scene.triangle_count;
            assert_eq!(fine_scene.revision, rev_initial);
            assert_eq!(fine_scene.cad_metrics().unwrap().1, cad_ms_initial);
            assert!(
                coarse_tris < normal_tris && normal_tris < fine_tris,
                "{label}: la calidad de pantalla no refinó la malla ({coarse_tris} < {normal_tris} < {fine_tris})"
            );
            assert!(state.set_display_quality(DisplayQuality::Normal));
            let scene = state.cad_scene.clone().unwrap();

            // 5) Fidelidad de fibras vs diseño y sondas de espesor entre Presión y Succión.
            let mesh = &state.project.as_ref().unwrap().mesh;
            let mut max_fiber_err = 0.0_f32;
            for (raw_kind, raw_pts) in mesh.blade_lines() {
                let kind = crate::viewport3d::scene::FiberKind::from_design(*raw_kind);
                let curve = scene
                    .fibers
                    .iter()
                    .find(|f| f.blade == 1 && f.kind == kind)
                    .expect("fibra del álabe 1");
                assert_eq!(curve.points.len(), raw_pts.len());
                for (&p_scene, &p_raw) in curve.points.iter().zip(raw_pts) {
                    let expected = mesh.to_canonical_z(p_raw);
                    let err = Vec3::from_array(p_scene).distance(expected);
                    max_fiber_err = max_fiber_err.max(err);
                }
            }
            assert!(
                max_fiber_err < 1e-3,
                "{label}: las fibras se desvían {max_fiber_err} mm de las curvas de construcción"
            );

            let expected_thick = state.project.as_ref().unwrap().blade_thickness_mm as f32;
            let mut probes = Vec::new();
            for frac in [0.25_f32, 0.40, 0.55, 0.70, 0.85] {
                if let Some(thick) = scene.probe_blade_thickness_mm(1, frac) {
                    probes.push(thick);
                }
            }
            assert!(
                probes.len() >= 3,
                "{label}: pocas sondas válidas de espesor ({:?})",
                probes
            );
            let mean_probe = probes.iter().sum::<f32>() / probes.len() as f32;
            assert!(
                (mean_probe - expected_thick).abs() <= expected_thick * 0.30 + 0.6,
                "{label}: espesor medio en sondas {mean_probe:.2} mm vs diseño {expected_thick:.2} mm (sondas={probes:?})"
            );

            // 6) Persistencia de un estado de vista personalizado al guardar y reabrir el `.hmf`.
            state.set_cad_view_mode(CadViewMode::SinglePassage(2));
            state.shading = ShadingMode::Wireframe;
            state.show_isocurves = true;
            state.show_meridian = true;
            state.clip_plane.enabled = true;
            state.clip_plane.axis = ClipAxis::X;
            state.clip_plane.fraction = 0.42;
            state.clip_plane.inverted = true;
            state.visibility.toggle_face(FaceGroup::Blade {
                index: 2,
                part: BladePart::Pressure,
            });
            state.save_view_state("Corte paso X".to_string(), Projection::Orthographic);

            let path = std::env::temp_dir().join(format!(
                "hmflow-hito3-{}-{}.hmf",
                label,
                std::process::id()
            ));
            assert!(
                state.save_to(path.clone()),
                "{label}: fallo al guardar .hmf"
            );
            let mut reopened = State::default();
            assert!(
                reopened.open_path(path.clone()),
                "{label}: fallo al reabrir .hmf"
            );
            let _ = std::fs::remove_file(&path);

            assert_eq!(reopened.active_view_state, "Corte paso X");
            assert_eq!(reopened.cad_view_mode, CadViewMode::SinglePassage(2));
            assert_eq!(reopened.shading, ShadingMode::Wireframe);
            assert!(reopened.show_isocurves);
            assert!(reopened.show_meridian);
            assert!(reopened.clip_plane.enabled);
            assert_eq!(reopened.clip_plane.axis, ClipAxis::X);
            assert!((reopened.clip_plane.fraction - 0.42).abs() < 1e-4);
            assert!(reopened.clip_plane.inverted);
            assert_eq!(reopened.pending_projection, Some(Projection::Orthographic));
            assert!(
                reopened
                    .visibility
                    .hidden_faces
                    .contains(&FaceGroup::Blade {
                        index: 2,
                        part: BladePart::Pressure,
                    })
            );

            println!(
                "hito3 {label}: isocurves={} tris=[Baja:{coarse_tris}, Normal:{normal_tris}, Alta:{fine_tris}] fiber_err={max_fiber_err:.5} mm thick_probe={mean_probe:.2}/{expected_thick:.2} mm hmf_roundtrip=ok",
                scene.isocurves.len()
            );
        };

        // 1) Caso radial 4HH 1800 (Automático, 6 álabes).
        let (_, _, point_4hh) = design::SAMPLES
            .iter()
            .find(|(name, _, _)| *name == "4HH 1800")
            .expect("4HH 1800");
        let mut state_4hh = State::default();
        assert!(state_4hh.generate_sample(*point_4hh));
        verify_case("4HH_1800", &mut state_4hh, 6);

        // 2) Caso semiaxial 360/15 (7 álabes).
        let mut state_semi = State::default();
        assert!(state_semi.generate_semiaxial_sample());
        verify_case("Semiaxial_360_15", &mut state_semi, 7);
    }

    #[test]
    fn hito4_empalmes_de_raiz_en_un_paso_y_rodete_completo() {
        use hm_cad_solidcore::{BladePart, FaceGroup};

        let verify_case = |label: &str, state: &mut State, expected_blades: u32, radius_mm: f64| {
            let spec = RootFilletSpec {
                radius_mm,
                hub: true,
                shroud: true,
            };

            // Fase 1: construir y validar en un solo paso (álabe 1) antes de replicar.
            state.root_fillet = spec;
            state.root_fillet_all_blades = false;
            let single_scene = state
                .build_cad_scene_sync()
                .unwrap_or_else(|e| panic!("{label} [1 paso]: {e}"));
            let single_report = single_scene
                .root_fillet
                .expect("informe de empalme en 1 paso");
            assert_eq!(single_report.blades_filleted, 1);
            assert!(single_report.fillet_face_count >= 2);
            assert!(
                (single_report.measured_radius_mm - radius_mm).abs() < radius_mm * 0.25 + 0.15,
                "{label}: radio medido {:.2} vs {:.2}",
                single_report.measured_radius_mm,
                radius_mm
            );
            assert!(
                single_report.max_tangency_deg < 8.0,
                "{label}: tangencia {:.2}°",
                single_report.max_tangency_deg
            );
            assert!(
                single_report.min_neighbor_clearance_mm > 1.0,
                "{label}: holgura {:.2} mm",
                single_report.min_neighbor_clearance_mm
            );
            assert!(
                single_report.throat_after_mm > 1.0,
                "{label}: garganta {:.2} mm",
                single_report.throat_after_mm
            );
            println!(
                "hito4 {label} [1 paso]: r={:.2}/{:.2} mm tang={:.2} deg clear={:.2} mm throat={:.2}->{:.2} mm fillet_faces={} build={:.0} ms",
                single_report.measured_radius_mm,
                single_report.requested_radius_mm,
                single_report.max_tangency_deg,
                single_report.min_neighbor_clearance_mm,
                single_report.throat_before_mm,
                single_report.throat_after_mm,
                single_report.fillet_face_count,
                single_report.fillet_build_ms,
            );

            // Fase 2: repetir en el rodete completo y verificar selección 3D y árbol.
            state.root_fillet_all_blades = true;
            let full_scene = state
                .build_cad_scene_sync()
                .unwrap_or_else(|e| panic!("{label} [completo]: {e}"));
            let full_report = full_scene.root_fillet.expect("informe de empalme completo");
            assert_eq!(full_report.blades_filleted, expected_blades);
            assert!(full_report.fillet_face_count >= expected_blades as usize * 2);
            for blade_idx in 1..=expected_blades {
                let target = FaceGroup::Blade {
                    index: blade_idx,
                    part: BladePart::RootFillet,
                };
                assert!(
                    full_scene.has_group(target),
                    "{label}: falta {}",
                    target.label()
                );
            }

            let fillet_b1 = FaceGroup::Blade {
                index: 1,
                part: BladePart::RootFillet,
            };
            let batch = full_scene
                .batches
                .iter()
                .find(|b| b.group == fillet_b1)
                .expect("lote de empalme álabe 1");
            let i0 = full_scene.indices[batch.index_start as usize] as usize;
            let i1 = full_scene.indices[batch.index_start as usize + 1] as usize;
            let i2 = full_scene.indices[batch.index_start as usize + 2] as usize;
            let tri_center = (Vec3::from_array(full_scene.vertices[i0].position)
                + Vec3::from_array(full_scene.vertices[i1].position)
                + Vec3::from_array(full_scene.vertices[i2].position))
                / 3.0;
            let normal = Vec3::from_array(full_scene.vertices[i0].normal).normalize_or_zero();
            let hits = full_scene.pick_ray(
                tri_center + normal * 12.0,
                -normal,
                CadViewMode::IsolatedBlade(1),
                &VisibilityState::default(),
                &ClipPlane::default(),
                false,
                2.0,
            );
            assert!(
                hits.iter()
                    .any(|h| h.entity == SceneEntity::Face(fillet_b1)),
                "{label}: no se pudo seleccionar Álabe 1 → Empalme de raíz (hits={hits:?})"
            );
            state.select_entity(Some(SceneEntity::Face(fillet_b1)));
            assert_eq!(state.selected_entity, Some(SceneEntity::Face(fillet_b1)));
            assert!(state.expanded_blades.contains(&1));

            println!(
                "hito4 {label} [completo]: r={:.2}/{:.2} mm tang={:.2} deg clear={:.2} mm throat={:.2}->{:.2} mm fillet_faces={} blades={}/{} build={:.0} ms",
                full_report.measured_radius_mm,
                full_report.requested_radius_mm,
                full_report.max_tangency_deg,
                full_report.min_neighbor_clearance_mm,
                full_report.throat_before_mm,
                full_report.throat_after_mm,
                full_report.fillet_face_count,
                full_report.blades_filleted,
                expected_blades,
                full_report.fillet_build_ms,
            );
        };

        let (_, _, point_4hh) = design::SAMPLES
            .iter()
            .find(|(name, _, _)| *name == "4HH 1800")
            .expect("4HH 1800");
        let mut state_4hh = State::default();
        assert!(state_4hh.generate_sample(*point_4hh));
        verify_case("4HH_1800", &mut state_4hh, 6, 1.0);

        let mut state_semi = State::default();
        assert!(state_semi.generate_semiaxial_sample());
        verify_case("Semiaxial_360_15", &mut state_semi, 7, 1.5);
    }

    #[test]
    fn hito4_borde_de_ataque_fiel_al_perfil_y_empalme_bilateral() {
        use hm_cad_solidcore::{BladePart, FaceGroup};
        use hm_geometry::blade_edges::EdgeShape;
        use std::collections::HashMap;

        // Mide el ángulo diedro (p90) entre las normales de Presión y Succión en la línea de
        // punta de ataque (para bordes redondeados Bézier/Elipse/Lineal debe ser ~0°, continuidad C²;
        // en un álabe afilado erróneo supera los 90°).
        let leading_nose_dihedral_deg = |scene: &CadScene| -> (f64, usize) {
            let ps_group = FaceGroup::Blade {
                index: 1,
                part: BladePart::Pressure,
            };
            let ss_group = FaceGroup::Blade {
                index: 1,
                part: BladePart::Suction,
            };
            let quant = |p: [f32; 3]| -> (i64, i64, i64) {
                (
                    (f64::from(p[0]) * 50.0).round() as i64,
                    (f64::from(p[1]) * 50.0).round() as i64,
                    (f64::from(p[2]) * 50.0).round() as i64,
                )
            };
            let mut ps_normals: HashMap<(i64, i64, i64), Vec3> = HashMap::new();
            let mut ss_normals: HashMap<(i64, i64, i64), Vec3> = HashMap::new();
            for batch in &scene.batches {
                let target = if batch.group == ps_group {
                    &mut ps_normals
                } else if batch.group == ss_group {
                    &mut ss_normals
                } else {
                    continue;
                };
                let start = batch.index_start as usize;
                let end = start + batch.index_count as usize;
                for &idx in &scene.indices[start..end] {
                    let v = scene.vertices[idx as usize];
                    target
                        .entry(quant(v.position))
                        .or_insert_with(|| Vec3::from_array(v.normal).normalize_or_zero());
                }
            }
            let mut angles = Vec::new();
            for (k, np) in &ps_normals {
                if let Some(ns) = ss_normals.get(k) {
                    let deg = f64::from(np.dot(*ns).clamp(-1.0, 1.0)).acos().to_degrees();
                    angles.push(deg);
                }
            }
            angles.sort_by(f64::total_cmp);
            let p90 = if angles.is_empty() {
                180.0
            } else {
                angles[((angles.len() - 1) as f64 * 0.90).floor() as usize]
            };
            (p90, angles.len())
        };

        let has_visible_ps_ss_crease = |scene: &CadScene| -> bool {
            let ps_id = scene
                .batches
                .iter()
                .find(|b| {
                    b.group
                        == FaceGroup::Blade {
                            index: 1,
                            part: BladePart::Pressure,
                        }
                })
                .map(|b| b.group_id);
            let ss_id = scene
                .batches
                .iter()
                .find(|b| {
                    b.group
                        == FaceGroup::Blade {
                            index: 1,
                            part: BladePart::Suction,
                        }
                })
                .map(|b| b.group_id);
            let (Some(ps_id), Some(ss_id)) = (ps_id, ss_id) else {
                return false;
            };
            scene.edge_segments.iter().any(|e| {
                (e.group_a == ps_id && e.group_b == ss_id)
                    || (e.group_a == ss_id && e.group_b == ps_id)
            })
        };

        let (_, _, point_4hh) = design::SAMPLES
            .iter()
            .find(|(name, _, _)| *name == "4HH 1800")
            .expect("4HH 1800");
        let mut state = State::default();
        assert!(state.generate_sample(*point_4hh));

        // 1) Todos los perfiles de borde de ataque en 4HH:
        //    - Bézier / Elipse / Lineal: nariz redondeada continua C² (diedro < 5°, sin arista viva).
        //    - Simple (recto): conserva la cara plana LeadingCap.
        for shape in [
            EdgeShape::Bezier,
            EdgeShape::Ellipse,
            EdgeShape::Linear,
            EdgeShape::Blunt,
        ] {
            state.root_fillet = RootFilletSpec::default();
            state.open_blade_editor();
            state
                .blade_edits
                .blade_edges
                .get_or_insert_default()
                .leading
                .shape = shape;
            assert!(state.apply_blade(), "4HH apply_blade({shape:?})");
            let scene = state
                .build_cad_scene_sync()
                .unwrap_or_else(|e| panic!("4HH {shape:?}: {e}"));
            let has_lead_cap = scene.has_group(FaceGroup::Blade {
                index: 1,
                part: BladePart::LeadingCap,
            });
            if shape.rounded() {
                let (dihedral, shared) = leading_nose_dihedral_deg(&scene);
                let visible_crease = has_visible_ps_ss_crease(&scene);
                println!(
                    "4HH {shape:?}: diedro nariz C² p90={dihedral:.2}° (vértices={shared}), arista_viva={visible_crease}"
                );
                assert!(shared >= 4, "4HH {shape:?}: sin vértices compartidos");
                assert!(
                    dihedral < 5.0,
                    "4HH {shape:?}: borde sigue afilado (diedro={dihedral:.2}°)"
                );
                assert!(
                    !visible_crease,
                    "4HH {shape:?}: arista negra visible en la nariz redondeada"
                );
                assert!(!has_lead_cap, "4HH {shape:?}: no debe tener tapa plana");
            } else {
                let faces = scene.tess_source.as_ref().unwrap().metrics().face_count;
                println!("4HH {shape:?}: LeadingCap={has_lead_cap}, faces={faces}");
                assert!(has_lead_cap, "4HH {shape:?}: falta cara LeadingCap");
            }
        }

        // 1b) Bordes de salida limados (FiledSuction / FiledPressure) en 4HH.
        for trail_shape in [EdgeShape::FiledSuction, EdgeShape::FiledPressure] {
            state.root_fillet = RootFilletSpec::default();
            state.open_blade_editor();
            let be = state.blade_edits.blade_edges.get_or_insert_default();
            be.leading.shape = EdgeShape::Bezier;
            be.trailing.shape = trail_shape;
            assert!(
                state.apply_blade(),
                "4HH apply_blade(trailing={trail_shape:?})"
            );
            let scene = state
                .build_cad_scene_sync()
                .unwrap_or_else(|e| panic!("4HH trailing={trail_shape:?}: {e}"));
            println!(
                "4HH salida {trail_shape:?}: faces={}",
                scene.tess_source.as_ref().unwrap().metrics().face_count
            );
        }

        // 2) Cambiar curvatura/longitud en Bézier modifica realmente el sólido 3D.
        state.open_blade_editor();
        {
            let le = &mut state
                .blade_edits
                .blade_edges
                .get_or_insert_default()
                .leading;
            le.shape = EdgeShape::Bezier;
            le.hub_length = 0.04;
            le.shroud_length = 0.04;
            le.roundness = 0.80;
            le.shroud_roundness = 0.80;
        }
        assert!(state.apply_blade());
        let plump_scene = state.build_cad_scene_sync().expect("4HH Bézier romo 80%");
        state.open_blade_editor();
        {
            let le = &mut state
                .blade_edits
                .blade_edges
                .get_or_insert_default()
                .leading;
            le.shape = EdgeShape::Bezier;
            le.hub_length = 0.16;
            le.shroud_length = 0.16;
            le.roundness = 0.20;
            le.shroud_roundness = 0.20;
        }
        assert!(state.apply_blade());
        let slender_scene = state
            .build_cad_scene_sync()
            .expect("4HH Bézier alargado 20%");
        let plump_vol = plump_scene
            .tess_source
            .as_ref()
            .unwrap()
            .metrics()
            .volume_mm3;
        let slender_vol = slender_scene
            .tess_source
            .as_ref()
            .unwrap()
            .metrics()
            .volume_mm3;
        println!(
            "4HH Bézier romo(4%/80%) vol={plump_vol:.0} mm³ vs alargado(16%/20%) vol={slender_vol:.0} mm³"
        );
        assert!(
            plump_vol > slender_vol + 500.0,
            "cambiar Longitud/Curvatura en Bézier no cambió el volumen 3D ({plump_vol:.0} vs {slender_vol:.0})"
        );

        // 3) Empalme bilateral en 4HH (Bézier por defecto, R = 1,5 mm por defecto en UI).
        let mut state_4hh_def = State::default();
        assert!(state_4hh_def.generate_sample(*point_4hh));
        state_4hh_def.root_fillet = RootFilletSpec {
            radius_mm: 1.5,
            hub: true,
            shroud: true,
        };
        state_4hh_def.root_fillet_all_blades = false;
        let filleted_4hh = state_4hh_def
            .build_cad_scene_sync()
            .expect("empalme bilateral R=1,5 mm en 4HH");
        let rep_4hh = filleted_4hh.root_fillet.expect("informe 4HH");
        println!(
            "4HH Bézier empalme bilateral [1 paso R=1.5]: r={:.2}/{:.2} mm tang={:.2}° clear={:.2} mm throat={:.2}->{:.2} mm faces={} build={:.0} ms",
            rep_4hh.measured_radius_mm,
            rep_4hh.requested_radius_mm,
            rep_4hh.max_tangency_deg,
            rep_4hh.min_neighbor_clearance_mm,
            rep_4hh.throat_before_mm,
            rep_4hh.throat_after_mm,
            rep_4hh.fillet_face_count,
            rep_4hh.fillet_build_ms,
        );

        // 4) Semiaxial 360/15: Bézier (sin tapa plana ni arista viva) + Blunt (LeadingCap) + empalme bilateral R=1,5 mm.
        let mut state_semi = State::default();
        assert!(state_semi.generate_semiaxial_sample());
        let semi_bezier = state_semi
            .build_cad_scene_sync()
            .expect("Semiaxial ataque Bézier");
        let semi_crease = has_visible_ps_ss_crease(&semi_bezier);
        let semi_bez_cap = semi_bezier.has_group(FaceGroup::Blade {
            index: 1,
            part: BladePart::LeadingCap,
        });
        let semi_bez_vol = semi_bezier
            .tess_source
            .as_ref()
            .unwrap()
            .metrics()
            .volume_mm3;
        println!(
            "Semiaxial Bézier: LeadingCap={semi_bez_cap}, arista_viva={semi_crease}, vol={semi_bez_vol:.0} mm³"
        );
        assert!(!semi_bez_cap, "Semiaxial Bézier no debe tener LeadingCap");
        assert!(!semi_crease, "Semiaxial Bézier con arista viva en la nariz");

        state_semi.root_fillet = RootFilletSpec {
            radius_mm: 1.5,
            hub: true,
            shroud: true,
        };
        state_semi.root_fillet_all_blades = false;
        let filleted_semi = state_semi
            .build_cad_scene_sync()
            .expect("empalme bilateral 1 paso en Semiaxial");
        let rep_semi = filleted_semi.root_fillet.expect("informe Semiaxial");
        println!(
            "Semiaxial empalme bilateral [1 paso R=1.5]: r={:.2}/{:.2} mm tang={:.2}° clear={:.2} mm throat={:.2}->{:.2} mm faces={} build={:.0} ms",
            rep_semi.measured_radius_mm,
            rep_semi.requested_radius_mm,
            rep_semi.max_tangency_deg,
            rep_semi.min_neighbor_clearance_mm,
            rep_semi.throat_before_mm,
            rep_semi.throat_after_mm,
            rep_semi.fillet_face_count,
            rep_semi.fillet_build_ms,
        );

        state_semi.root_fillet = RootFilletSpec::default();
        state_semi.open_blade_editor();
        state_semi
            .blade_edits
            .blade_edges
            .get_or_insert_default()
            .leading
            .shape = EdgeShape::Blunt;
        assert!(state_semi.apply_blade());
        let semi_blunt = state_semi
            .build_cad_scene_sync()
            .expect("Semiaxial ataque Simple (recto)");
        let semi_blunt_vol = semi_blunt
            .tess_source
            .as_ref()
            .unwrap()
            .metrics()
            .volume_mm3;
        println!("Semiaxial Simple (recto): LeadingCap=true, vol={semi_blunt_vol:.0} mm³");
        assert!(
            semi_blunt.has_group(FaceGroup::Blade {
                index: 1,
                part: BladePart::LeadingCap,
            }),
            "Semiaxial Blunt sin LeadingCap"
        );
        assert!(
            semi_blunt_vol > semi_bez_vol + 100.0,
            "Semiaxial Blunt debe tener más volumen que Bézier ({semi_blunt_vol:.0} vs {semi_bez_vol:.0})"
        );
    }

    #[test]
    fn fase4_loft_directo_f64_y_perfiles_por_span() {
        use hm_cad_solidcore::DisplayQuality;
        use hm_design::blade_loft::build_blade_loft;
        use hm_design::{BladeShape, MeanLineSetup};

        // 1) R1 (120/45, Free3d ConformalTM) y M1 (360/15, SemiAxial Free3d):
        //    construcción directa de sólido B-Rep en SolidCore desde BladeLoftSpec (f64 puro).
        for (label, semi_axial, shape) in [
            ("R1_Free3d_f64", false, BladeShape::Free3d),
            ("R1_Ruled3d_f64", false, BladeShape::Ruled3d),
            ("M1_SemiAxial_f64", true, BladeShape::Free3d),
        ] {
            let mut state = State::default();
            if semi_axial {
                assert!(state.generate_semiaxial_sample());
            } else {
                let (_, _, pt) = design::SAMPLES[0];
                assert!(state.generate_sample(pt));
            }
            let w = state.project.as_ref().unwrap().clone();
            let mut edits = hm_engine::design_edits(&w.project);
            edits.blade_setup.shape = shape;
            if shape == BladeShape::Free3d {
                edits.blade_setup.mean_line = Some(MeanLineSetup::default());
            }
            let updated = w.with_design(&edits).expect(label);
            let geometry = updated.analysis.geometry.as_ref().expect(label);
            let meridian = updated.analysis.meridian.as_ref().ok();
            let material = updated
                .material(updated.material_dimensions())
                .map_err(|e| e.message.to_owned())
                .expect(label);
            let loft = build_blade_loft(&updated.analysis.result, &geometry.impeller, meridian)
                .expect(label);
            let solid = crate::mesh::ImpellerMesh::build_solidcore_impeller_from_loft(
                &loft, &material,
            )
            .expect(label);
            let metrics = solid.metrics();
            assert!(metrics.volume_mm3 > 1000.0, "{label}: volumen inválido");
            assert!(
                (metrics.diameter_mm - material.outlet_radius_mm * 2.0).abs() < 0.15,
                "{label}: D2={:.3} vs {:.3}",
                metrics.diameter_mm,
                material.outlet_radius_mm * 2.0
            );
            let tess = solid.tess_source();
            let display = tess.tessellate(DisplayQuality::Normal).expect(label);
            assert!(!display.triangles.is_empty(), "{label}: sin triángulos");
            // Verificar exportación STEP válida desde el sólido f64 directo.
            let step_path = std::env::temp_dir().join(format!(
                "hmflow-fase4-{label}-{}.step",
                std::process::id()
            ));
            solid.write_step(label, &step_path).expect(label);
            let step_len = std::fs::metadata(&step_path).expect(label).len();
            let _ = std::fs::remove_file(&step_path);
            assert!(step_len > 10_000, "{label}: STEP demasiado pequeño ({step_len} B)");

            // Verificar capa «Perfiles por span» en CadScene para los Z álabes.
            let scene = crate::viewport3d::scene::CadScene::from_solidcore(
                1,
                loft.blade_count,
                metrics,
                tess.cad_build_ms(),
                &display,
                &updated.mesh,
                Some(&material),
                Some(Arc::new(tess)),
            );
            assert!(
                !scene.span_profiles.is_empty(),
                "{label}: CadScene sin perfiles por span"
            );
            for b in 1..=loft.blade_count {
                assert!(
                    scene.span_profiles.iter().any(|s| s.blade == b),
                    "{label}: falta perfil por span en álabe {b}"
                );
            }
            println!(
                "fase4 {label}: D2={:.2} mm vol={:.0} mm³ faces={} span_profile_segs={} step={} KB build={:.0} ms",
                metrics.diameter_mm,
                metrics.volume_mm3,
                metrics.face_count,
                scene.span_profiles.len(),
                step_len / 1024,
                metrics.face_count as f64 * 0.0 + solid.tess_source().cad_build_ms(),
            );
        }
    }

    #[test]
    fn bloque_a_conformal_default_spans_2_a_9_y_step_f64() {
        use hm_design::blade_loft::build_blade_loft;
        use hm_design::{BladeShape, MeanLineSetup};

        // A.1: proyecto nuevo usa ConformalTM por defecto.
        let (_, _, pt) = design::SAMPLES[0];
        let base = crate::project::Workspace::generate(&pt, "BloqueA").expect("base");
        assert!(
            base.project.design.blade_setup.mean_line.is_some(),
            "proyecto nuevo debe activar MeanLineSetup por defecto"
        );

        // A.2: todos los span_count 2..=9 (incluidos pares 2, 4, 6, 8) construyen malla,
        // vista previa, BladeLoftSpec y CadScene::span_profiles exactos sin error.
        for n_spans in 2..=9usize {
            let mut edits = hm_engine::design_edits(&base.project);
            edits.blade_setup.shape = BladeShape::Free3d;
            edits.blade_setup.mean_line = Some(MeanLineSetup {
                span_count: Some(n_spans),
                ..MeanLineSetup::default()
            });
            let w = base
                .with_design(&edits)
                .unwrap_or_else(|e| panic!("span_count={n_spans}: {e:?}"));
            let preview = w
                .blade_preview(&edits)
                .unwrap_or_else(|e| panic!("preview span_count={n_spans}: {e:?}"));
            assert_eq!(preview.curves.len(), n_spans, "curves para {n_spans} spans");
            let geom = w.analysis.geometry.as_ref().unwrap();
            let loft = build_blade_loft(
                &w.analysis.result,
                &geom.impeller,
                w.analysis.meridian.as_ref().ok(),
            )
            .unwrap();
            assert_eq!(loft.spans.len(), n_spans);
            let scene = crate::viewport3d::scene::CadScene::from_procedural_fallback(
                1,
                loft.blade_count,
                &w.mesh,
                None,
            )
            .with_loft_span_profiles(&loft);
            let expected_segs: usize = loft
                .spans
                .iter()
                .map(|s| s.closed_profile_mm().len().saturating_sub(1))
                .sum::<usize>()
                * loft.blade_count as usize;
            assert_eq!(scene.span_profiles.len(), expected_segs);
        }

        // A.3: Workspace::write_material_step exporta STEP válido en 3D con bordes Bézier vía SolidCore f64.
        let mut edits = hm_engine::design_edits(&base.project);
        edits.blade_setup.shape = BladeShape::Free3d;
        let w3d = base.with_design(&edits).expect("3D");
        let w3d = w3d
            .with_material(w3d.material_dimensions())
            .expect("material 3D");
        assert!(w3d.material_step_limitation().is_none());
        let step_path = std::env::temp_dir().join(format!(
            "hmflow-bloque-a-3d-{}.step",
            std::process::id()
        ));
        let insp = w3d.write_material_step(&step_path).expect("export STEP 3D");
        let len = std::fs::metadata(&step_path).expect("step").len();
        let _ = std::fs::remove_file(&step_path);
        assert!(insp.volume_mm3 > 1000.0 && len > 10_000);
        println!(
            "bloque_a STEP 3D f64: D2={:.2} mm vol={:.0} mm³ file={} KB",
            insp.diameter_mm,
            insp.volume_mm3,
            len / 1024
        );
    }

    #[test]
    fn bloque_c_rodetes_especiales_solidcore_brep_y_step() {
        use hm_cad_solidcore::{DisplayQuality, impeller::RootFilletSpec};
        use hm_design::{RotorFamily, special_rotor};

        let (_, _, pt) = design::SAMPLES[0];
        let base = crate::project::Workspace::generate(&pt, "BloqueC").expect("base");

        for family in [RotorFamily::Barske, RotorFamily::Axial, RotorFamily::Inducer] {
            let rotor = special_rotor::suggest(
                family,
                pt.q_m3h / 3600.0,
                pt.h_m,
                pt.n_rpm,
            );
            let mut edits = hm_engine::design_edits(&base.project);
            edits.blade_setup.special = Some(rotor);
            let w = base
                .with_design(&edits)
                .unwrap_or_else(|e| panic!("special {family:?}: {e:?}"));

            // C.1: sin limitación STEP y sin requerir material centrífugo previo.
            assert!(
                w.material_step_limitation().is_none(),
                "material_step_limitation debe ser None para {family:?}"
            );

            // Escena CAD SolidCore real (no fallback) + perfiles analíticos por span.
            let scene = build_cad_scene_for_workspace(
                1,
                &w,
                DisplayQuality::Coarse,
                RootFilletSpec::default(),
                false,
            )
            .unwrap_or_else(|e| panic!("CAD SolidCore falló para {family:?}: {e}"));
            assert!(
                scene.tess_source.is_some(),
                "la escena 3D de {family:?} debe provenir de SolidCore B-Rep"
            );
            assert!(
                !scene.span_profiles.is_empty(),
                "la escena 3D de {family:?} debe incluir perfiles analíticos por span"
            );

            // Exportación STEP real vía SolidCore f64.
            let step_path = std::env::temp_dir().join(format!(
                "hmflow-bloque-c-{:?}-{}.step",
                family,
                std::process::id()
            ));
            let insp = w
                .write_material_step(&step_path)
                .unwrap_or_else(|e| panic!("export STEP falló para {family:?}: {e}"));
            let len = std::fs::metadata(&step_path).expect("step file").len();
            let _ = std::fs::remove_file(&step_path);

            assert!(
                (insp.diameter_mm - rotor.diameter_mm).abs() < 0.5,
                "{family:?}: D2={:.2} mm vs esperado {:.2} mm",
                insp.diameter_mm,
                rotor.diameter_mm
            );
            assert!(
                insp.volume_mm3 > 100.0 && len > 5_000,
                "{family:?}: vol={:.1} mm³, bytes={len}",
                insp.volume_mm3
            );
            println!(
                "bloque_c STEP {:?}: D2={:.2} mm (obj {:.2}) vol={:.0} mm³ file={} KB",
                family,
                insp.diameter_mm,
                rotor.diameter_mm,
                insp.volume_mm3,
                len / 1024
            );
        }
    }

    #[test]
    fn f1_solidcore_2d_d2_411_sin_cintura_concava() {
        use hm_cad_solidcore::{DisplayQuality, impeller::RootFilletSpec};
        use hm_design::{BladeShape, blade_loft::build_blade_loft};

        // Caso reportado por el usuario (baja nq, D2 ≈ 411 mm, Z = 5, β2 ≈ 16.8°, φ ≈ 189°).
        let pt = design::DesignPoint {
            q_m3h: 120.0,
            h_m: 45.0,
            n_rpm: 1450.0,
            ..design::DesignPoint::default()
        };
        let base = crate::project::Workspace::generate(&pt, "F1D2_411").expect("base");
        let mut edits = hm_engine::design_edits(&base.project);
        edits.blade_setup.shape = BladeShape::Free2d;
        let w = base.with_design(&edits).expect("Free2d");

        let geom = w.analysis.geometry.as_ref().expect("geometry");
        let meridian = w.analysis.meridian.as_ref().ok();
        let loft = build_blade_loft(&w.analysis.result, &geom.impeller, meridian)
            .expect("loft 2D");
        assert!(loft.ruled && loft.spans.len() == 2);
        let s0 = &loft.spans[0];
        let s1 = &loft.spans[1];
        for j in 0..s0.pressure.len() {
            assert!(
                (s0.pressure[j][0] - s1.pressure[j][0]).abs() < 1e-9
                    && (s0.pressure[j][1] - s1.pressure[j][1]).abs() < 1e-9,
                "PS estación {j} no es vertical"
            );
            assert!(
                (s0.suction[j][0] - s1.suction[j][0]).abs() < 1e-9
                    && (s0.suction[j][1] - s1.suction[j][1]).abs() < 1e-9,
                "SS estación {j} no es vertical"
            );
        }

        let w = w
            .with_material(w.material_dimensions())
            .expect("material 2D");
        assert!(w.material_step_limitation().is_none());

        let scene = build_cad_scene_for_workspace(
            1,
            &w,
            DisplayQuality::Coarse,
            RootFilletSpec::default(),
            false,
        )
        .expect("CAD SolidCore 2D D2≈411");
        assert!(scene.tess_source.is_some());

        let step_path = std::env::temp_dir().join(format!(
            "hmflow-f1-2d-411-{}.step",
            std::process::id()
        ));
        let insp = w.write_material_step(&step_path).expect("export STEP 2D");
        let len = std::fs::metadata(&step_path).expect("step file").len();
        let _ = std::fs::remove_file(&step_path);

        let d2_expected = w.analysis.result.d2.si * 1000.0;
        assert!(
            (insp.diameter_mm - d2_expected).abs() < 0.5,
            "D2={:.2} mm vs esperado {:.2} mm",
            insp.diameter_mm,
            d2_expected
        );
        assert!(insp.volume_mm3 > 1000.0 && len > 10_000);
        println!(
            "f1 2D D2≈411 SolidCore STEP: D2={:.2} mm vol={:.0} mm³ file={} KB",
            insp.diameter_mm,
            insp.volume_mm3,
            len / 1024
        );
    }

    #[test]
    fn f2_recorte_borde_ataque_inclinado_2d_vertical_y_lineal() {
        use hm_cad_solidcore::{BladePart, DisplayQuality, FaceGroup};
        use hm_design::{BladeShape, blade_loft::build_blade_loft};

        let check_cylindrical_solid = |w: &crate::project::Workspace, expect_cut: bool, tag: &str| {
            let geom = w.analysis.geometry.as_ref().expect("geometry");
            let meridian = w.analysis.meridian.as_ref().ok();
            let loft = build_blade_loft(&w.analysis.result, &geom.impeller, meridian)
                .expect("loft 2D");
            let cut_opt = loft.inclined_leading_cut();
            assert_eq!(cut_opt.is_some(), expect_cut, "{tag}: cut_opt = {cut_opt:?}");

            let material = w
                .material(w.material_dimensions())
                .expect("material válido");
            let solid = crate::mesh::ImpellerMesh::build_solidcore_impeller_from_loft(
                &loft, &material,
            )
            .unwrap_or_else(|e| panic!("{tag}: build_solidcore_impeller_from_loft falló: {e}"));
            let tess_source = solid.tess_source();
            let display = tess_source.tessellate(DisplayQuality::Normal).expect("tess");

            let mut ps_ss_tris = 0usize;
            let mut max_surf_nz = 0.0_f64;
            let mut sum_abs_cr_z = 0.0_f64;
            let mut sum_cr_len = 0.0_f64;
            let mut le_verts = 0usize;
            let mut max_le_err = 0.0_f64;

            for (tri_idx, &tri) in display.triangles.iter().enumerate() {
                let face_idx = display.tri_face[tri_idx] as usize;
                let group = display.face_groups[face_idx];
                match group {
                    FaceGroup::Blade {
                        index: 1,
                        part: BladePart::Pressure | BladePart::Suction,
                    } => {
                        for &vid in &tri {
                            let n_surf = display.normals[vid as usize];
                            max_surf_nz = max_surf_nz.max(f64::from(n_surf[2]).abs());
                        }
                        let a = display.positions[tri[0] as usize];
                        let b = display.positions[tri[1] as usize];
                        let c = display.positions[tri[2] as usize];
                        let ab = [
                            f64::from(b[0] - a[0]),
                            f64::from(b[1] - a[1]),
                            f64::from(b[2] - a[2]),
                        ];
                        let ac = [
                            f64::from(c[0] - a[0]),
                            f64::from(c[1] - a[1]),
                            f64::from(c[2] - a[2]),
                        ];
                        let cr = [
                            ab[1] * ac[2] - ab[2] * ac[1],
                            ab[2] * ac[0] - ab[0] * ac[2],
                            ab[0] * ac[1] - ab[1] * ac[0],
                        ];
                        let len = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
                        sum_abs_cr_z += cr[2].abs();
                        sum_cr_len += len;
                        ps_ss_tris += 1;
                    }
                    FaceGroup::Blade {
                        index: 1,
                        part: BladePart::LeadingCap,
                    } if expect_cut => {
                        let [p0, p1] = cut_opt.expect("cut");
                        let dv = [p1[0] - p0[0], p1[1] - p0[1]];
                        let dlen = dv[0].hypot(dv[1]).max(1.0e-9);
                        let n_zr = [-dv[1] / dlen, dv[0] / dlen];
                        for &vid in &tri {
                            let p = display.positions[vid as usize];
                            let z = f64::from(p[2]);
                            let r = f64::from(p[0]).hypot(f64::from(p[1]));
                            let dist = ((z - p0[0]) * n_zr[0] + (r - p0[1]) * n_zr[1]).abs();
                            max_le_err = max_le_err.max(dist);
                            le_verts += 1;
                        }
                    }
                    _ => {}
                }
            }

            let area_weighted_tri_nz = if sum_cr_len > 0.0 {
                sum_abs_cr_z / sum_cr_len
            } else {
                1.0
            };
            assert!(ps_ss_tris > 10, "{tag}: faltan triángulos PS/SS");
            assert!(
                max_surf_nz < 1.0e-3,
                "{tag}: superficie B-Rep PS/SS no vertical (max_surf_nz = {max_surf_nz:.6})"
            );
            assert!(
                area_weighted_tri_nz < 0.03,
                "{tag}: verticalidad global PS/SS fuera de tolerancia (area_weighted_tri_nz = {area_weighted_tri_nz:.5})"
            );
            if expect_cut {
                assert!(le_verts > 0, "{tag}: falta LeadingCap recortado");
                assert!(
                    max_le_err < 0.3,
                    "{tag}: LeadingCap no lineal hacia cubo (max err = {max_le_err:.4} mm)"
                );
            }
            println!(
                "{tag}: ps_ss_tris={ps_ss_tris}, max_surf_nz={max_surf_nz:.6}, area_weighted_tri_nz={area_weighted_tri_nz:.6}, le_verts={le_verts}, max_le_err={max_le_err:.4} mm"
            );
        };

        // Caso 1: Free2d con borde de ataque inclinado y nariz Bézier (120 m³/h, 45 m, 1450 rpm, D2 ≈ 411 mm):
        // la nariz redondeada recorre todo el borde inclinado sin ser rebanada por el corte cónico.
        let pt = design::DesignPoint {
            q_m3h: 120.0,
            h_m: 45.0,
            n_rpm: 1450.0,
            ..design::DesignPoint::default()
        };
        let base = crate::project::Workspace::generate(&pt, "F2Inclinado").expect("base");
        let mut edits = hm_engine::design_edits(&base.project);
        edits.blade_setup.shape = BladeShape::Free2d;
        let w1 = base
            .with_design(&edits)
            .expect("Free2d")
            .with_material(base.material_dimensions())
            .expect("material");
        {
            let geom = w1.analysis.geometry.as_ref().expect("geometry");
            let meridian = w1.analysis.meridian.as_ref().ok();
            let loft = build_blade_loft(&w1.analysis.result, &geom.impeller, meridian).expect("loft");
            assert!(loft.rounded_le);
            assert!(loft.inclined_leading_cut().is_none());
            assert_eq!(loft.spans.len(), 5);
            for sp in &loft.spans {
                let tip_gap = ((sp.pressure[0][0] - sp.suction[0][0]).powi(2)
                    + (sp.pressure[0][1] - sp.suction[0][1]).powi(2))
                .sqrt();
                assert!(tip_gap < 1e-6, "cada span conserva punta redondeada: {tip_gap}");
            }
            let material = w1.material(w1.material_dimensions()).expect("material");
            let solid = crate::mesh::ImpellerMesh::build_solidcore_impeller_from_loft(&loft, &material)
                .expect("SolidCore 2D inclinado con nariz Bézier");
            let display = solid
                .tess_source()
                .tessellate(DisplayQuality::Normal)
                .expect("tess");
            assert!(!display.triangles.is_empty());
        }

        // Caso 2: Free2d con borde de ataque inclinado y entrada roma (Blunt -> recorte cónico lineal).
        edits.blade_edges.get_or_insert_default().leading.shape =
            hm_geometry::blade_edges::EdgeShape::Blunt;
        let w_blunt = base
            .with_design(&edits)
            .expect("Free2d Blunt")
            .with_material(base.material_dimensions())
            .expect("material");
        check_cylindrical_solid(&w_blunt, true, "f2_inclinado_blunt_D2_411");

        // Caso 3: Free2d con borde de ataque vertical (DeltaR = 0 -> cilindro 2D puro con nariz Bézier).
        let mut form = crate::project::MeridianForm::from_project(&w1.project);
        form.edge_extent = crate::project::MeridianExtent::DeltaR;
        form.edge_extent_delta = "0.0".to_string();
        let w2 = w1.with_meridian(&form).expect("Free2d vertical");
        check_cylindrical_solid(&w2, false, "f2_vertical");
    }

    #[test]
    fn f3_solidcore_ruled_3d_generatrices_rectas_sin_concavidad() {
        use hm_cad_solidcore::{BladePart, DisplayQuality};
        use hm_design::{BladeShape, blade_loft::build_blade_loft};

        let check_ruled = |pt: &design::DesignPoint, impeller_kind: &str, kind_tag: &str, name: &str| {
            let base = crate::project::Workspace::generate(pt, name).expect("base");
            let mut edits = hm_engine::design_edits(&base.project);
            edits.impeller = impeller_kind.to_string();
            edits.blade_setup.shape = BladeShape::Ruled3d;
            let w = base
                .with_design(&edits)
                .expect("Ruled3d");
            let w = w
                .with_material(w.material_dimensions())
                .expect("material");

            let geom = w.analysis.geometry.as_ref().expect("geometry");
            let meridian = w.analysis.meridian.as_ref().ok();
            let loft = build_blade_loft(&w.analysis.result, &geom.impeller, meridian)
                .expect("loft Ruled3d");
            assert!(loft.ruled, "{kind_tag}: loft.ruled debe ser true");
            assert_eq!(loft.spans.len(), 2, "{kind_tag}: loft debe tener 2 spans");
            let grid = loft.to_cad_grid(5.0).expect("cad grid");
            assert!(grid.ruled, "{kind_tag}: grid.ruled debe ser true");
            assert_eq!(grid.span, 2, "{kind_tag}: grid debe tener 2 columnas");

            let material = w
                .material(w.material_dimensions())
                .expect("material válido");
            let solid = crate::mesh::ImpellerMesh::build_solidcore_impeller_from_loft(
                &loft, &material,
            )
            .unwrap_or_else(|e| {
                panic!("{kind_tag}: build_solidcore_impeller_from_loft falló: {e}")
            });

            let flanks = solid.blade_flank_uv_degrees();
            assert!(!flanks.is_empty(), "{kind_tag}: faltan caras PS/SS");
            let ps_count = flanks
                .iter()
                .filter(|(p, _, _)| *p == BladePart::Pressure)
                .count();
            let ss_count = flanks
                .iter()
                .filter(|(p, _, _)| *p == BladePart::Suction)
                .count();
            assert!(ps_count >= 1 && ss_count >= 1, "{kind_tag}: ps={ps_count}, ss={ss_count}");
            for &(part, (deg_u, deg_v), (n_u, n_v)) in &flanks {
                let ruled_single_span = (deg_v == 1 && n_v == 2) || (deg_u == 1 && n_u == 2);
                assert!(
                    ruled_single_span,
                    "{kind_tag}: cara {part:?} no es reglada grado 1 de 2 polos: deg=({deg_u},{deg_v}), n=({n_u},{n_v})"
                );
            }

            let display = solid
                .tess_source()
                .tessellate(DisplayQuality::Normal)
                .expect("teselado Ruled3d");
            assert!(!display.triangles.is_empty());
            assert!(solid.metrics().volume_mm3 > 0.0);

            let step_path = std::env::temp_dir().join(format!("hmflow_f3_{kind_tag}.step"));
            solid
                .write_step("Impulsor", &step_path)
                .expect("exportar STEP Ruled3d");
            let bytes = std::fs::metadata(&step_path).expect("metadata STEP").len();
            let _ = std::fs::remove_file(&step_path);
            assert!(bytes > 10_000, "{kind_tag}: STEP demasiado pequeño ({bytes} B)");

            println!(
                "{kind_tag}: D2={:.2} mm, vol={:.0} mm3, flanks={} (ps={ps_count}, ss={ss_count}, todas reglada grado 1 / 2 polos), STEP={} KB",
                solid.metrics().diameter_mm,
                solid.metrics().volume_mm3,
                flanks.len(),
                bytes / 1024
            );
        };

        let radial_pt = design::DesignPoint {
            q_m3h: 120.0,
            h_m: 45.0,
            n_rpm: 1450.0,
            ..design::DesignPoint::default()
        };
        check_ruled(&radial_pt, "radial", "radial_120_45_1450", "F3Radial");

        let semiaxial_pt = design::DesignPoint {
            q_m3h: 400.0,
            h_m: 18.0,
            n_rpm: 1450.0,
            ..design::DesignPoint::default()
        };
        check_ruled(&semiaxial_pt, "semi_axial", "semiaxial_400_18_1450", "F3SemiAxial");
    }

    #[test]
    fn f5_fabricabilidad_integral_2d_ruled3d_free3d_y_hm_des_061() {
        use hm_cad_solidcore::{BladePart, DisplayQuality, FaceGroup};
        use hm_design::{
            BladeShape,
            blade_diagnostics::{analyze_span_demolding, geometry_diagnostics},
            blade_loft::build_blade_loft,
        };

        let check_ruled_or_2d = |pt: &design::DesignPoint,
                                 shape: BladeShape,
                                 meridian_overrides: Option<(f64, f64)>,
                                 tag: &str| {
            let mut w = crate::project::Workspace::generate(pt, tag).expect("base");
            if let Some((e_shroud, e_hub)) = meridian_overrides {
                let mut form = crate::project::MeridianForm::from_project(&w.project);
                form.edge_extent = crate::project::MeridianExtent::Independent;
                form.edge_shroud = format!("{e_shroud}");
                form.edge_hub = format!("{e_hub}");
                w = w.with_meridian(&form).expect(tag);
            }
            let mut edits = hm_engine::design_edits(&w.project);
            edits.blade_setup.shape = shape;
            w = w.with_design(&edits).expect(tag);
            w = w.with_material(w.material_dimensions()).expect("material");
            assert!(
                !w.analysis.diagnostics.iter().any(|d| d.code == "HM-DES-061"),
                "{tag}: diseño reglado/2D no debe emitir HM-DES-061"
            );

            let geom = w.analysis.geometry.as_ref().expect("geometry");
            let demold = analyze_span_demolding(&w.analysis.result, &geom.impeller);
            assert!(demold.guaranteed_ruled && !demold.has_undercut_risk, "{tag}: {demold:?}");

            let meridian = w.analysis.meridian.as_ref().ok();
            let loft = build_blade_loft(&w.analysis.result, &geom.impeller, meridian).expect(tag);
            let material = w.material(w.material_dimensions()).expect("material");
            let solid = crate::mesh::ImpellerMesh::build_solidcore_impeller_from_loft(
                &loft, &material,
            )
            .unwrap_or_else(|e| panic!("{tag}: SolidCore falló: {e}"));

            for &(part, (du, dv), (nu, nv)) in &solid.blade_flank_uv_degrees() {
                assert!(
                    (dv == 1 && nv == 2) || (du == 1 && nu == 2),
                    "{tag}: cara {part:?} no es grado 1 / 2 polos: deg=({du},{dv}), n=({nu},{nv})"
                );
            }

            let mut max_surf_nz = 0.0_f64;
            if !shape.is_2d() {
                println!(
                    "{tag}: vol={:.0} mm3, flanks={} (grado 1 / 2 polos), demold=RegladoOK",
                    solid.metrics().volume_mm3,
                    solid.blade_flank_uv_degrees().len()
                );
                return;
            }
            let display = solid
                .tess_source()
                .tessellate(DisplayQuality::Normal)
                .expect("teselado");
            for (tri_idx, &tri) in display.triangles.iter().enumerate() {
                let fidx = display.tri_face[tri_idx] as usize;
                if matches!(
                    display.face_groups[fidx],
                    FaceGroup::Blade {
                        part: BladePart::Pressure | BladePart::Suction,
                        ..
                    }
                ) {
                    for &vid in &tri {
                        max_surf_nz =
                            max_surf_nz.max(f64::from(display.normals[vid as usize][2]).abs());
                    }
                }
            }
            assert!(
                max_surf_nz < 1.0e-3,
                "{tag}: normal B-Rep no vertical en 2D (max_surf_nz = {max_surf_nz:.6})"
            );
            println!(
                "{tag}: vol={:.0} mm3, max_surf_nz={max_surf_nz:.6}, demold=RegladoOK",
                solid.metrics().volume_mm3
            );
        };

        let pt_411 = design::DesignPoint {
            q_m3h: 120.0,
            h_m: 45.0,
            n_rpm: 1450.0,
            ..design::DesignPoint::default()
        };
        let pt_2900 = design::DesignPoint {
            q_m3h: 120.0,
            h_m: 45.0,
            n_rpm: 2900.0,
            ..design::DesignPoint::default()
        };
        check_ruled_or_2d(&pt_411, BladeShape::Free2d, None, "f5_free2d_411");
        check_ruled_or_2d(&pt_411, BladeShape::LogSpiral2d, None, "f5_logspiral2d_411");
        // En CircularArc2d se usa meridiano alcanzable y velocidad nominal estándar 2900 rpm.
        check_ruled_or_2d(
            &pt_2900,
            BladeShape::CircularArc2d,
            Some((0.35, 0.55)),
            "f5_circular2d_2900",
        );
        check_ruled_or_2d(&pt_411, BladeShape::Ruled3d, None, "f5_ruled3d_411");

        // Free3d radial y SemiAxial por defecto: sin contrasalida ni HM-DES-061.
        for (imp_kind, tag) in [("radial", "f5_free3d_r1"), ("semi_axial", "f5_free3d_m1")] {
            let pt = if imp_kind == "semi_axial" {
                design::DesignPoint {
                    q_m3h: 400.0,
                    h_m: 18.0,
                    n_rpm: 1450.0,
                    ..design::DesignPoint::default()
                }
            } else {
                pt_411.clone()
            };
            let base = crate::project::Workspace::generate(&pt, tag).expect("base");
            let mut edits = hm_engine::design_edits(&base.project);
            edits.impeller = imp_kind.to_string();
            edits.blade_setup.shape = BladeShape::Free3d;
            let w = base.with_design(&edits).expect(tag);
            assert!(
                !w.analysis.diagnostics.iter().any(|d| d.code == "HM-DES-061"),
                "{tag}: diseño válido disparó HM-DES-061"
            );
            let geom = w.analysis.geometry.as_ref().expect("geometry");
            let rep = analyze_span_demolding(&w.analysis.result, &geom.impeller);
            assert!(!rep.has_undercut_risk, "{tag}: {rep:?}");
        }

        // Inyectar concavidad en el span medio -> HM-DES-061 debe dispararse en hmflow.
        let base = crate::project::Workspace::generate(&pt_2900, "f5_undercut").expect("base");
        let mut edits = hm_engine::design_edits(&base.project);
        edits.blade_setup.shape = BladeShape::Free3d;
        let w = base.with_design(&edits).expect("Free3d");
        let mut bowed = w.analysis.geometry.as_ref().expect("geometry").impeller.clone();
        for span in &mut bowed.spans {
            let bow = 5.5_f64.to_radians() * (std::f64::consts::PI * span.span_fraction).sin();
            for p in &mut span.points {
                p.theta += bow;
            }
        }
        let diags = geometry_diagnostics(
            &w.analysis.input,
            &w.analysis.result,
            &bowed,
            w.analysis.meridian.as_ref().ok(),
        );
        assert!(
            diags.iter().any(|d| d.code == "HM-DES-061"),
            "debe emitir HM-DES-061 al inyectar arco cóncavo en el span medio"
        );
    }

    #[test]
    fn f6_free3d_motor_moderno_sin_cintura_concava_en_d2_375_y_411() {
        use hm_design::{
            blade_diagnostics::analyze_span_demolding,
            blade_loft::build_blade_loft,
        };

        let sample_at_r = |pts: &[[f64; 3]], r_target_mm: f64| -> Option<(f64, f64)> {
            for w in pts.windows(2) {
                let ra = w[0][0].hypot(w[0][1]);
                let rb = w[1][0].hypot(w[1][1]);
                if (ra - r_target_mm) * (rb - r_target_mm) <= 0.0 {
                    let dr = rb - ra;
                    let t = if dr.abs() > 1.0e-9 {
                        ((r_target_mm - ra) / dr).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let x = w[0][0] + t * (w[1][0] - w[0][0]);
                    let y = w[0][1] + t * (w[1][1] - w[0][1]);
                    let z = w[0][2] + t * (w[1][2] - w[0][2]);
                    return Some((z, y.atan2(x)));
                }
            }
            None
        };

        for (q_m3h, h_m, n_rpm, tag) in [
            (120.0, 45.0, 1450.0, "default_120_45_1450"),
            (240.0, 45.0, 1450.0, "default_240_45_1450"),
        ] {
            let pt = design::DesignPoint {
                q_m3h,
                h_m,
                n_rpm,
                ..design::DesignPoint::default()
            };
            let base = crate::project::Workspace::generate(&pt, tag).expect("base");
            assert_eq!(
                base.analysis.result.selection.blade_shape,
                hm_design::BladeShape::Free2d,
                "{tag}: M.4 debe resolver bajo nq automático como Free2d"
            );
            let auto_geom = base.analysis.geometry.as_ref().expect("auto geom");
            let auto_demold =
                analyze_span_demolding(&base.analysis.result, &auto_geom.impeller);
            assert!(
                auto_demold.guaranteed_ruled && !auto_demold.has_undercut_risk,
                "{tag}: automático 2D debe garantizar desmoldeo sin riesgo: {auto_demold:?}"
            );
            let base_mat = base
                .with_material(base.material_dimensions())
                .expect("auto material");
            let auto_mer = base_mat.analysis.meridian.as_ref().ok();
            let auto_loft = build_blade_loft(
                &base_mat.analysis.result,
                &base_mat.analysis.geometry.as_ref().unwrap().impeller,
                auto_mer,
            )
            .expect("auto loft");
            let auto_solid = crate::mesh::ImpellerMesh::build_solidcore_impeller_from_loft(
                &auto_loft,
                &base_mat
                    .material(base_mat.material_dimensions())
                    .expect("mat"),
            )
            .unwrap_or_else(|e| panic!("{tag}: SolidCore automático 2D falló: {e}"));
            assert!(auto_solid.metrics().volume_mm3 > 0.0);

            let mut edits = hm_engine::design_edits(&base.project);
            edits.blade_setup.shape = hm_design::BladeShape::Free3d;
            let w = base.with_design(&edits).expect("free3d");
            let w = w.with_material(w.material_dimensions()).expect("material");
            assert!(
                w.analysis.result.selection.mean_line.is_some(),
                "{tag}: Motor moderno debe estar activo por defecto"
            );

            let geom = w.analysis.geometry.as_ref().expect("geometry");
            let demold = analyze_span_demolding(&w.analysis.result, &geom.impeller);
            let wraps_deg: Vec<String> = geom
                .impeller
                .spans
                .iter()
                .map(|s| format!("{:.1}°(inf={})", s.wrap_angle.to_degrees(), s.has_inflection))
                .collect();
            println!(
                "{tag}: nq={:.1}, wraps=[{}], demold=({:.2}mm,{:.2}°,risk={})",
                w.analysis.result.nq,
                wraps_deg.join(", "),
                demold.max_sagitta_mm,
                demold.max_undercut_angle_deg,
                demold.has_undercut_risk
            );

            let meridian = w.analysis.meridian.as_ref().ok();
            let loft = build_blade_loft(&w.analysis.result, &geom.impeller, meridian).expect("loft");
            let r2_mm = loft.outlet_radius_mm;
            let r_lo = loft
                .spans
                .iter()
                .map(|s| {
                    s.pressure
                        .iter()
                        .chain(&s.suction)
                        .map(|p| p[0].hypot(p[1]))
                        .fold(f64::INFINITY, f64::min)
                })
                .fold(f64::NEG_INFINITY, f64::max);

            let mut max_reversal_deg = 0.0_f64;
            let mut max_flank_sagitta_mm = 0.0_f64;
            let mut max_undercut_overshoot_mm = 0.0_f64;
            let mut max_outlet_rev_deg = 0.0_f64;
            for step in 0..17 {
                let frac = 0.60 + 0.40 * (step as f64 / 16.0);
                let r_s = r_lo + frac * (r2_mm * 0.995 - r_lo);
                for (face_name, getter) in [
                    ("PS", (|s: &hm_design::blade_loft::BladeLoftSpan| s.pressure.as_slice())
                        as fn(&hm_design::blade_loft::BladeLoftSpan) -> &[[f64; 3]]),
                    ("SS", |s| s.suction.as_slice()),
                ] {
                    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(loft.spans.len());
                    for (k, sp) in loft.spans.iter().enumerate() {
                        let Some((z, mut th)) = sample_at_r(getter(sp), r_s) else {
                            pts.clear();
                            break;
                        };
                        if k > 0 {
                            let prev = pts[k - 1].1;
                            th += ((prev - th) / std::f64::consts::TAU).round()
                                * std::f64::consts::TAU;
                        }
                        pts.push((z, th));
                    }
                    if pts.len() != loft.spans.len() {
                        continue;
                    }
                    let (mut pos_d, mut neg_d) = (0.0_f64, 0.0_f64);
                    for pair in pts.windows(2) {
                        let d = (pair[1].1 - pair[0].1).to_degrees();
                        if d >= 0.0 {
                            pos_d += d;
                        } else {
                            neg_d += -d;
                        }
                    }
                    let rev = pos_d.min(neg_d);
                    max_reversal_deg = max_reversal_deg.max(rev);
                    if step == 16 {
                        max_outlet_rev_deg = max_outlet_rev_deg.max(rev);
                    }

                    let (th_lo, th_hi) = (
                        pts[0].1.min(pts.last().unwrap().1),
                        pts[0].1.max(pts.last().unwrap().1),
                    );
                    let dz = pts.last().unwrap().0 - pts[0].0;
                    for &(_, thk) in &pts[1..pts.len() - 1] {
                        let over = (thk - thk.clamp(th_lo, th_hi)).abs();
                        max_undercut_overshoot_mm =
                            max_undercut_overshoot_mm.max(r_s * over * 0.35);
                    }
                    if dz.abs() > 1e-4 {
                        let dth = pts.last().unwrap().1 - pts[0].1;
                        for &(zk, thk) in &pts[1..pts.len() - 1] {
                            let t = ((zk - pts[0].0) / dz).clamp(0.0, 1.0);
                            let sag = r_s * (thk - (pts[0].1 + t * dth)).abs() * 0.35;
                            max_flank_sagitta_mm = max_flank_sagitta_mm.max(sag);
                        }
                    }
                    if step == 0 || step == 6 || step == 16 {
                        let prof: Vec<String> = pts
                            .iter()
                            .map(|&(z, th)| format!("({z:.2}mm,{:.2}°)", th.to_degrees()))
                            .collect();
                        println!("  {tag} r={r_s:.1}mm {face_name} rev={rev:.2}°: [{}]", prof.join(", "));
                    }
                }
            }

            let material = w.material(w.material_dimensions()).expect("material");
            let solid = crate::mesh::ImpellerMesh::build_solidcore_impeller_from_loft(
                &loft, &material,
            )
            .unwrap_or_else(|e| panic!("{tag}: SolidCore falló: {e}"));
            assert!(solid.metrics().volume_mm3 > 0.0);
            println!(
                "{tag}: D2={:.2} mm, nq={:.1}, vol={:.0} mm3, demold=({:.2} mm, {:.2}°), max_rev_caras={:.3}°, max_overshoot={:.3} mm, te_rev={:.3}°, max_sag_caras={:.3} mm",
                solid.metrics().diameter_mm,
                w.analysis.result.nq,
                solid.metrics().volume_mm3,
                demold.max_sagitta_mm,
                demold.max_undercut_angle_deg,
                max_reversal_deg,
                max_undercut_overshoot_mm,
                max_outlet_rev_deg,
                max_flank_sagitta_mm
            );
            assert!(
                !w.analysis.diagnostics.iter().any(|d| d.code == "HM-DES-061"),
                "{tag}: diseño por defecto emitió HM-DES-061"
            );
            assert!(
                !demold.has_undercut_risk,
                "{tag}: analyze_span_demolding reportó contrasalida: {demold:?}"
            );
            for (k, sp) in geom.impeller.spans.iter().enumerate() {
                assert!(
                    !sp.has_inflection,
                    "{tag}: span {k} presentó inflexión en S con Motor moderno"
                );
            }
            assert!(
                max_reversal_deg < 1.0 && max_undercut_overshoot_mm < 0.8 && max_outlet_rev_deg < 0.15,
                "{tag}: cara PS/SS conservó cintura cóncava (rev={max_reversal_deg:.3}°, overshoot={max_undercut_overshoot_mm:.3} mm, te_rev={max_outlet_rev_deg:.3}°, sag_cuerda={max_flank_sagitta_mm:.3} mm)"
            );
        }
    }
}
