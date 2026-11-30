//! Visibilidad jerárquica del árbol, filtros por tipo, plano de corte y estados de vista.
//!
//! Ocultar una rama padre (`Material`, `Álabes`, `Álabe k`, `Superficie media`,
//! `Meridiano`) nunca borra las elecciones individuales de sus hijos: al volver
//! a mostrar la rama se restauran exactamente como estaban.

use std::collections::BTreeSet;

use glam::Vec3;
use hm_cad_solidcore::{BladePart, DisplayQuality, FaceGroup};
use hm_project::{ClipPlaneRecord, TypeFiltersRecord, ViewStateRecord};

use super::camera::Projection;
use super::scene::{CadScene, CadViewMode, FiberKind, SceneEntity};

/// Ramas principales del árbol del modelo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum BranchId {
    Meridian,
    MeanSurface,
    Blades,
    Material,
}

impl BranchId {
    pub(crate) const fn token(self) -> &'static str {
        match self {
            Self::Meridian => "branch:meridian",
            Self::MeanSurface => "branch:mean_surface",
            Self::Blades => "branch:blades",
            Self::Material => "branch:material",
        }
    }

    pub(crate) fn from_token(token: &str) -> Option<Self> {
        match token {
            "branch:meridian" => Some(Self::Meridian),
            "branch:mean_surface" => Some(Self::MeanSurface),
            "branch:blades" => Some(Self::Blades),
            "branch:material" => Some(Self::Material),
            _ => None,
        }
    }
}

/// Entidades de la rama *Meridiano* en el marco canónico eje Z.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum MeridianItem {
    HubContour,
    ShroudContour,
    LeadingEdge,
    TrailingEdge,
    ControlPoints,
}

impl MeridianItem {
    pub(crate) const ALL: [Self; 5] = [
        Self::HubContour,
        Self::ShroudContour,
        Self::LeadingEdge,
        Self::TrailingEdge,
        Self::ControlPoints,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::HubContour => "Contorno de cubo",
            Self::ShroudContour => "Contorno de corona",
            Self::LeadingEdge => "Curva de ataque",
            Self::TrailingEdge => "Curva de salida",
            Self::ControlPoints => "Puntos de construcción",
        }
    }

    pub(crate) const fn token(self) -> &'static str {
        match self {
            Self::HubContour => "meridian:hub",
            Self::ShroudContour => "meridian:shroud",
            Self::LeadingEdge => "meridian:le",
            Self::TrailingEdge => "meridian:te",
            Self::ControlPoints => "meridian:points",
        }
    }

    pub(crate) fn from_token(token: &str) -> Option<Self> {
        match token {
            "meridian:hub" => Some(Self::HubContour),
            "meridian:shroud" => Some(Self::ShroudContour),
            "meridian:le" => Some(Self::LeadingEdge),
            "meridian:te" => Some(Self::TrailingEdge),
            "meridian:points" => Some(Self::ControlPoints),
            _ => None,
        }
    }

    pub(crate) const fn color(self) -> [f32; 4] {
        match self {
            Self::HubContour => [0.95, 0.62, 0.30, 1.0],
            Self::ShroudContour => [0.35, 0.88, 0.92, 1.0],
            Self::LeadingEdge => [0.98, 0.88, 0.34, 1.0],
            Self::TrailingEdge => [0.62, 0.90, 0.54, 1.0],
            Self::ControlPoints => [1.0, 0.92, 0.48, 1.0],
        }
    }
}

/// Estado tri-estado de una rama o grupo padre en el árbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckState {
    Visible,
    Partial,
    Hidden,
}

/// Filtros globales por tipo de entidad (respetan siempre las ramas ocultas).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TypeFilters {
    pub points: bool,
    pub curves: bool,
    pub surfaces: bool,
    pub solid_faces: bool,
    pub solids: bool,
}

impl Default for TypeFilters {
    fn default() -> Self {
        Self {
            points: true,
            curves: true,
            surfaces: true,
            solid_faces: true,
            solids: true,
        }
    }
}

impl TypeFilters {
    pub(crate) fn to_record(self) -> TypeFiltersRecord {
        TypeFiltersRecord {
            points: self.points,
            curves: self.curves,
            surfaces: self.surfaces,
            solid_faces: self.solid_faces,
            solids: self.solids,
        }
    }

    pub(crate) fn from_record(r: TypeFiltersRecord) -> Self {
        Self {
            points: r.points,
            curves: r.curves,
            surfaces: r.surfaces,
            solid_faces: r.solid_faces,
            solids: r.solids,
        }
    }

    /// Si se dibujan y seleccionan las caras de sólido B-Rep.
    pub(crate) fn shows_solid_geometry(self) -> bool {
        self.solids && self.solid_faces
    }
}

/// Modo de sombreado estrictamente visual (nunca reconstruye CAD).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ShadingMode {
    #[default]
    ShadedEdges,
    Shaded,
    Wireframe,
}

impl ShadingMode {
    pub(crate) const ALL: [Self; 3] = [Self::ShadedEdges, Self::Shaded, Self::Wireframe];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::ShadedEdges => "Sombreado + aristas",
            Self::Shaded => "Sombreado",
            Self::Wireframe => "Alámbrico",
        }
    }

    pub(crate) const fn token(self) -> &'static str {
        match self {
            Self::ShadedEdges => "shaded_edges",
            Self::Shaded => "shaded",
            Self::Wireframe => "wireframe",
        }
    }

    pub(crate) fn from_token(token: &str) -> Self {
        match token {
            "shaded" => Self::Shaded,
            "wireframe" => Self::Wireframe,
            _ => Self::ShadedEdges,
        }
    }
}

/// Eje o dirección del plano de corte interactivo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ClipAxis {
    X,
    Y,
    #[default]
    Z,
    Free,
}

impl ClipAxis {
    pub(crate) const ALL: [Self; 4] = [Self::X, Self::Y, Self::Z, Self::Free];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Free => "Libre",
        }
    }

    pub(crate) const fn token(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
            Self::Z => "z",
            Self::Free => "free",
        }
    }

    pub(crate) fn from_token(token: &str) -> Self {
        match token {
            "x" => Self::X,
            "y" => Self::Y,
            "free" => Self::Free,
            _ => Self::Z,
        }
    }
}

/// Plano de corte interactivo que actúa en GPU y en el picking 3D.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ClipPlane {
    pub enabled: bool,
    pub axis: ClipAxis,
    /// Posición normalizada `0.0..=1.0` a lo largo de la extensión proyectada del modelo.
    pub fraction: f32,
    /// Invierte el semiespacio visible.
    pub inverted: bool,
    /// Muestra un plano translúcido indicador en la vista.
    pub show_plane: bool,
    /// Normal unitaria del modo `ClipAxis::Free`.
    pub free_normal: Vec3,
}

impl Default for ClipPlane {
    fn default() -> Self {
        Self {
            enabled: false,
            axis: ClipAxis::Z,
            fraction: 0.5,
            inverted: false,
            show_plane: true,
            free_normal: Vec3::new(0.707, 0.0, 0.707),
        }
    }
}

impl ClipPlane {
    pub(crate) fn base_normal(&self) -> Vec3 {
        match self.axis {
            ClipAxis::X => Vec3::X,
            ClipAxis::Y => Vec3::Y,
            ClipAxis::Z => Vec3::Z,
            ClipAxis::Free => {
                let n = self.free_normal.normalize_or_zero();
                if n.length_squared() < 0.5 { Vec3::X } else { n }
            }
        }
    }

    /// Devuelve `(min_proj, max_proj)` de la caja envolvente sobre `base_normal`.
    pub(crate) fn projected_range(&self, bounds: [Vec3; 2]) -> (f32, f32) {
        let n = self.base_normal();
        let [lo, hi] = bounds;
        let mut p_min = f32::INFINITY;
        let mut p_max = f32::NEG_INFINITY;
        for &x in &[lo.x, hi.x] {
            for &y in &[lo.y, hi.y] {
                for &z in &[lo.z, hi.z] {
                    let d = n.dot(Vec3::new(x, y, z));
                    p_min = p_min.min(d);
                    p_max = p_max.max(d);
                }
            }
        }
        (p_min, p_max)
    }

    /// Posición escalar en mm a lo largo de `base_normal`.
    pub(crate) fn position_mm(&self, bounds: [Vec3; 2]) -> f32 {
        let (p_min, p_max) = self.projected_range(bounds);
        p_min + (p_max - p_min) * self.fraction.clamp(0.0, 1.0)
    }

    /// Ecuación del plano `[nx, ny, nz, d]` donde `dot(n, p) - d >= 0` es el lado visible.
    /// Si está desactivado devuelve `[0, 0, 0, 0]`.
    pub(crate) fn plane_equation(&self, bounds: [Vec3; 2]) -> [f32; 4] {
        if !self.enabled {
            return [0.0; 4];
        }
        let base = self.base_normal();
        let pos = self.position_mm(bounds);
        if self.inverted {
            [-base.x, -base.y, -base.z, -pos]
        } else {
            [base.x, base.y, base.z, pos]
        }
    }

    /// Comprueba en CPU (idéntico al shader WGSL) si `point` queda del lado visible.
    pub(crate) fn keeps_point(&self, point: Vec3, bounds: [Vec3; 2]) -> bool {
        if !self.enabled {
            return true;
        }
        let eq = self.plane_equation(bounds);
        eq[0] * point.x + eq[1] * point.y + eq[2] * point.z - eq[3] >= 0.0
    }

    /// Centro 3D y tangentes `(u, v)` de un cuadrado visual para dibujar el plano de corte.
    pub(crate) fn visual_quad(&self, bounds: [Vec3; 2]) -> [Vec3; 4] {
        let n = self.base_normal();
        let center_box = (bounds[0] + bounds[1]) * 0.5;
        let pos = self.position_mm(bounds);
        let center = center_box + n * (pos - n.dot(center_box));
        let half = ((bounds[1] - bounds[0]).length() * 0.60).max(20.0);
        let ref_axis = if n.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
        let u = n.cross(ref_axis).normalize_or_zero() * half;
        let v = n.cross(u).normalize_or_zero() * half;
        [
            center - u - v,
            center + u - v,
            center + u + v,
            center - u + v,
        ]
    }

    pub(crate) fn to_record(&self) -> ClipPlaneRecord {
        ClipPlaneRecord {
            enabled: self.enabled,
            axis: self.axis.token().to_string(),
            fraction: self.fraction,
            inverted: self.inverted,
            show_plane: self.show_plane,
            free_normal: self.free_normal.to_array(),
        }
    }

    pub(crate) fn from_record(r: &ClipPlaneRecord) -> Self {
        Self {
            enabled: r.enabled,
            axis: ClipAxis::from_token(&r.axis),
            fraction: r.fraction.clamp(0.0, 1.0),
            inverted: r.inverted,
            show_plane: r.show_plane,
            free_normal: Vec3::from_array(r.free_normal).normalize_or_zero(),
        }
    }
}

/// Instantánea previa a aislar una entidad para poder restaurar exactamente el estado anterior.
#[derive(Clone, Debug)]
pub(crate) struct PreIsolateSnapshot {
    pub view_mode: CadViewMode,
    pub hidden_branches: BTreeSet<BranchId>,
    pub hidden_blades: BTreeSet<u32>,
    pub hidden_faces: BTreeSet<FaceGroup>,
    pub hidden_fibers: BTreeSet<(u32, FiberKind)>,
    pub hidden_meridian: BTreeSet<MeridianItem>,
    pub show_fibers: bool,
    pub show_meridian: bool,
}

/// Estado jerárquico de visibilidad del árbol del modelo.
#[derive(Clone, Debug, Default)]
pub(crate) struct VisibilityState {
    pub hidden_branches: BTreeSet<BranchId>,
    pub hidden_blades: BTreeSet<u32>,
    pub hidden_faces: BTreeSet<FaceGroup>,
    pub hidden_fibers: BTreeSet<(u32, FiberKind)>,
    pub hidden_meridian: BTreeSet<MeridianItem>,
    pub type_filters: TypeFilters,
    pub pre_isolate: Option<PreIsolateSnapshot>,
}

impl VisibilityState {
    /// Visibilidad efectiva de una cara B-Rep considerando periodicidad,
    /// filtros globales por tipo, rama padre, álabe padre e interruptor propio.
    pub(crate) fn shows_face(
        &self,
        group: FaceGroup,
        view_mode: CadViewMode,
        blade_count: u32,
    ) -> bool {
        if !self.type_filters.shows_solid_geometry() {
            return false;
        }
        if !view_mode.shows_group(group, blade_count) {
            return false;
        }
        if self.hidden_faces.contains(&group) {
            return false;
        }
        match group.blade_index() {
            Some(blade) => {
                !self.hidden_branches.contains(&BranchId::Blades)
                    && !self.hidden_blades.contains(&blade)
            }
            None => !self.hidden_branches.contains(&BranchId::Material),
        }
    }

    /// Visibilidad efectiva de una fibra de construcción.
    pub(crate) fn shows_fiber(
        &self,
        blade: u32,
        kind: FiberKind,
        show_fibers: bool,
        view_mode: CadViewMode,
        blade_count: u32,
    ) -> bool {
        if !show_fibers || !self.type_filters.curves {
            return false;
        }
        if !view_mode.shows_blade(blade, blade_count) {
            return false;
        }
        if self.hidden_branches.contains(&BranchId::MeanSurface) {
            return false;
        }
        !self.hidden_fibers.contains(&(blade, kind))
    }

    /// Visibilidad efectiva de un elemento de la rama *Meridiano*.
    pub(crate) fn shows_meridian(&self, item: MeridianItem, show_meridian: bool) -> bool {
        if !show_meridian || self.hidden_branches.contains(&BranchId::Meridian) {
            return false;
        }
        let type_ok = match item {
            MeridianItem::ControlPoints => self.type_filters.points,
            _ => self.type_filters.curves,
        };
        type_ok && !self.hidden_meridian.contains(&item)
    }

    /// Estado tri-estado de un álabe individual `blade` (conservando hijos ocultos).
    pub(crate) fn blade_state(&self, scene: &CadScene, blade: u32) -> CheckState {
        if self.hidden_branches.contains(&BranchId::Blades) || self.hidden_blades.contains(&blade) {
            return CheckState::Hidden;
        }
        let mut total = 0usize;
        let mut visible = 0usize;
        for batch in &scene.batches {
            if batch.group.blade_index() == Some(blade) {
                total += 1;
                if !self.hidden_faces.contains(&batch.group) {
                    visible += 1;
                }
            }
        }
        if total == 0 || visible == total {
            CheckState::Visible
        } else if visible == 0 {
            CheckState::Hidden
        } else {
            CheckState::Partial
        }
    }

    /// Estado tri-estado de una rama principal del árbol.
    pub(crate) fn branch_state(
        &self,
        scene: &CadScene,
        branch: BranchId,
        show_fibers: bool,
        show_meridian: bool,
    ) -> CheckState {
        if self.hidden_branches.contains(&branch) {
            return CheckState::Hidden;
        }
        match branch {
            BranchId::Material => {
                let mut total = 0usize;
                let mut visible = 0usize;
                for batch in &scene.batches {
                    if batch.group.blade_index().is_none() {
                        total += 1;
                        if !self.hidden_faces.contains(&batch.group) {
                            visible += 1;
                        }
                    }
                }
                tri_state(visible, total)
            }
            BranchId::Blades => {
                let mut total = 0usize;
                let mut visible = 0usize;
                for batch in &scene.batches {
                    if let Some(blade) = batch.group.blade_index() {
                        total += 1;
                        if !self.hidden_blades.contains(&blade)
                            && !self.hidden_faces.contains(&batch.group)
                        {
                            visible += 1;
                        }
                    }
                }
                tri_state(visible, total)
            }
            BranchId::MeanSurface => {
                if !show_fibers {
                    return CheckState::Hidden;
                }
                let total = scene.fibers.len();
                let visible = scene
                    .fibers
                    .iter()
                    .filter(|f| !self.hidden_fibers.contains(&(f.blade, f.kind)))
                    .count();
                tri_state(visible, total)
            }
            BranchId::Meridian => {
                if !show_meridian {
                    return CheckState::Hidden;
                }
                let total = MeridianItem::ALL.len();
                let visible = MeridianItem::ALL
                    .iter()
                    .filter(|item| !self.hidden_meridian.contains(item))
                    .count();
                tri_state(visible, total)
            }
        }
    }

    /// Alterna una rama padre sin destruir las elecciones individuales de sus hijos.
    pub(crate) fn toggle_branch(&mut self, branch: BranchId) {
        if !self.hidden_branches.remove(&branch) {
            self.hidden_branches.insert(branch);
        }
    }

    /// Alterna un álabe padre sin destruir las elecciones individuales de sus caras.
    pub(crate) fn toggle_blade(&mut self, blade: u32) {
        if !self.hidden_blades.remove(&blade) {
            self.hidden_blades.insert(blade);
        }
    }

    /// Alterna una cara individual.
    pub(crate) fn toggle_face(&mut self, group: FaceGroup) {
        if !self.hidden_faces.remove(&group) {
            self.hidden_faces.insert(group);
        }
    }

    /// Alterna una fibra individual.
    pub(crate) fn toggle_fiber(&mut self, blade: u32, kind: FiberKind) {
        if !self.hidden_fibers.remove(&(blade, kind)) {
            self.hidden_fibers.insert((blade, kind));
        }
    }

    /// Alterna un elemento meridional individual.
    pub(crate) fn toggle_meridian_item(&mut self, item: MeridianItem) {
        if !self.hidden_meridian.remove(&item) {
            self.hidden_meridian.insert(item);
        }
    }

    /// Aísla una única entidad guardando la instantánea previa para restaurarla después.
    pub(crate) fn isolate_entity(
        &mut self,
        scene: &CadScene,
        entity: SceneEntity,
        current_mode: CadViewMode,
        show_fibers: &mut bool,
        show_meridian: &mut bool,
    ) {
        if self.pre_isolate.is_none() {
            self.pre_isolate = Some(PreIsolateSnapshot {
                view_mode: current_mode,
                hidden_branches: self.hidden_branches.clone(),
                hidden_blades: self.hidden_blades.clone(),
                hidden_faces: self.hidden_faces.clone(),
                hidden_fibers: self.hidden_fibers.clone(),
                hidden_meridian: self.hidden_meridian.clone(),
                show_fibers: *show_fibers,
                show_meridian: *show_meridian,
            });
        }
        self.hidden_branches.clear();
        self.hidden_blades.clear();
        self.hidden_faces.clear();
        self.hidden_fibers.clear();
        self.hidden_meridian.clear();
        match entity {
            SceneEntity::Face(target) => {
                *show_fibers = false;
                *show_meridian = false;
                for batch in &scene.batches {
                    if batch.group != target {
                        self.hidden_faces.insert(batch.group);
                    }
                }
            }
            SceneEntity::Fiber { blade, kind } => {
                *show_fibers = true;
                *show_meridian = false;
                self.hidden_branches.insert(BranchId::Material);
                self.hidden_branches.insert(BranchId::Blades);
                for f in &scene.fibers {
                    if f.blade != blade || f.kind != kind {
                        self.hidden_fibers.insert((f.blade, f.kind));
                    }
                }
            }
        }
    }

    /// Restaura la visibilidad y modo previos al último aislamiento.
    pub(crate) fn restore_pre_isolate(
        &mut self,
        show_fibers: &mut bool,
        show_meridian: &mut bool,
    ) -> Option<CadViewMode> {
        let snap = self.pre_isolate.take()?;
        self.hidden_branches = snap.hidden_branches;
        self.hidden_blades = snap.hidden_blades;
        self.hidden_faces = snap.hidden_faces;
        self.hidden_fibers = snap.hidden_fibers;
        self.hidden_meridian = snap.hidden_meridian;
        *show_fibers = snap.show_fibers;
        *show_meridian = snap.show_meridian;
        Some(snap.view_mode)
    }

    /// Serializa todos los nodos ocultos en tokens estables independientes de la revisión CAD.
    pub(crate) fn hidden_tokens(&self) -> Vec<String> {
        let mut out = Vec::new();
        for &b in &self.hidden_branches {
            out.push(b.token().to_string());
        }
        for &blade in &self.hidden_blades {
            out.push(format!("blade:{blade}"));
        }
        for &face in &self.hidden_faces {
            out.push(face_group_token(face));
        }
        for &(blade, kind) in &self.hidden_fibers {
            out.push(format!("fiber:{blade}:{}", fiber_kind_token(kind)));
        }
        for &item in &self.hidden_meridian {
            out.push(item.token().to_string());
        }
        out
    }

    /// Restaura los nodos ocultos a partir de sus tokens persistidos en `.hmf`.
    pub(crate) fn apply_hidden_tokens(&mut self, tokens: &[String]) {
        self.hidden_branches.clear();
        self.hidden_blades.clear();
        self.hidden_faces.clear();
        self.hidden_fibers.clear();
        self.hidden_meridian.clear();
        for tok in tokens {
            if let Some(branch) = BranchId::from_token(tok) {
                self.hidden_branches.insert(branch);
            } else if let Some(item) = MeridianItem::from_token(tok) {
                self.hidden_meridian.insert(item);
            } else if let Some(rest) = tok.strip_prefix("blade:") {
                if let Some((idx_s, part_s)) = rest.split_once(':') {
                    if let (Ok(index), Some(part)) =
                        (idx_s.parse::<u32>(), parse_blade_part(part_s))
                    {
                        self.hidden_faces.insert(FaceGroup::Blade { index, part });
                    }
                } else if let Ok(index) = rest.parse::<u32>() {
                    self.hidden_blades.insert(index);
                }
            } else if let Some(rest) = tok.strip_prefix("fiber:") {
                if let Some((idx_s, kind_s)) = rest.split_once(':')
                    && let (Ok(blade), Some(kind)) =
                        (idx_s.parse::<u32>(), parse_fiber_kind(kind_s))
                {
                    self.hidden_fibers.insert((blade, kind));
                }
            } else if let Some(group) = parse_material_group(tok) {
                self.hidden_faces.insert(group);
            }
        }
    }
}

fn tri_state(visible: usize, total: usize) -> CheckState {
    if total == 0 || visible == total {
        CheckState::Visible
    } else if visible == 0 {
        CheckState::Hidden
    } else {
        CheckState::Partial
    }
}

pub(crate) fn view_mode_token(mode: CadViewMode) -> String {
    match mode {
        CadViewMode::FullImpeller => "full".to_string(),
        CadViewMode::SinglePassage(b) => format!("passage:{b}"),
        CadViewMode::IsolatedBlade(b) => format!("blade:{b}"),
    }
}

pub(crate) fn parse_view_mode(token: &str) -> CadViewMode {
    if let Some(rest) = token.strip_prefix("passage:")
        && let Ok(b) = rest.parse::<u32>()
    {
        return CadViewMode::SinglePassage(b.max(1));
    }
    if let Some(rest) = token.strip_prefix("blade:")
        && let Ok(b) = rest.parse::<u32>()
    {
        return CadViewMode::IsolatedBlade(b.max(1));
    }
    CadViewMode::FullImpeller
}

pub(crate) fn quality_token(q: DisplayQuality) -> &'static str {
    match q {
        DisplayQuality::Coarse => "low",
        DisplayQuality::Normal => "normal",
        DisplayQuality::Fine => "high",
    }
}

pub(crate) fn parse_quality(token: &str) -> DisplayQuality {
    match token {
        "low" => DisplayQuality::Coarse,
        "high" => DisplayQuality::Fine,
        _ => DisplayQuality::Normal,
    }
}

pub(crate) fn projection_token(p: Projection) -> &'static str {
    match p {
        Projection::Perspective => "perspective",
        Projection::Orthographic => "orthographic",
    }
}

pub(crate) fn parse_projection(token: &str) -> Projection {
    match token {
        "orthographic" => Projection::Orthographic,
        _ => Projection::Perspective,
    }
}

fn face_group_token(group: FaceGroup) -> String {
    match group {
        FaceGroup::Blade { index, part } => format!("blade:{index}:{}", blade_part_token(part)),
        FaceGroup::HubWall => "face:hub_wall".to_string(),
        FaceGroup::HubOuter => "face:hub_outer".to_string(),
        FaceGroup::HubInlet => "face:hub_inlet".to_string(),
        FaceGroup::ShroudWall => "face:shroud_wall".to_string(),
        FaceGroup::ShroudOuter => "face:shroud_outer".to_string(),
        FaceGroup::ShroudInlet => "face:shroud_inlet".to_string(),
        FaceGroup::OutletRim => "face:outlet_rim".to_string(),
        FaceGroup::Unidentified => "face:unidentified".to_string(),
    }
}

fn parse_material_group(token: &str) -> Option<FaceGroup> {
    match token {
        "face:hub_wall" => Some(FaceGroup::HubWall),
        "face:hub_outer" => Some(FaceGroup::HubOuter),
        "face:hub_inlet" => Some(FaceGroup::HubInlet),
        "face:shroud_wall" => Some(FaceGroup::ShroudWall),
        "face:shroud_outer" => Some(FaceGroup::ShroudOuter),
        "face:shroud_inlet" => Some(FaceGroup::ShroudInlet),
        "face:outlet_rim" => Some(FaceGroup::OutletRim),
        "face:unidentified" => Some(FaceGroup::Unidentified),
        _ => None,
    }
}

fn blade_part_token(part: BladePart) -> &'static str {
    match part {
        BladePart::Pressure => "pressure",
        BladePart::Suction => "suction",
        BladePart::LeadingCap => "leading",
        BladePart::TrailingCap => "trailing",
        BladePart::RootFillet => "fillet",
    }
}

fn parse_blade_part(token: &str) -> Option<BladePart> {
    match token {
        "pressure" => Some(BladePart::Pressure),
        "suction" => Some(BladePart::Suction),
        "leading" => Some(BladePart::LeadingCap),
        "trailing" => Some(BladePart::TrailingCap),
        "fillet" => Some(BladePart::RootFillet),
        _ => None,
    }
}

fn fiber_kind_token(kind: FiberKind) -> &'static str {
    match kind {
        FiberKind::Hub => "hub",
        FiberKind::Quarter => "quarter",
        FiberKind::Mean => "mean",
        FiberKind::ThreeQuarter => "three_quarter",
        FiberKind::Shroud => "shroud",
        FiberKind::Mean2d => "mean_2d",
    }
}

fn parse_fiber_kind(token: &str) -> Option<FiberKind> {
    match token {
        "hub" => Some(FiberKind::Hub),
        "quarter" => Some(FiberKind::Quarter),
        "mean" => Some(FiberKind::Mean),
        "three_quarter" => Some(FiberKind::ThreeQuarter),
        "shroud" => Some(FiberKind::Shroud),
        "mean_2d" => Some(FiberKind::Mean2d),
        _ => None,
    }
}

/// Construye un registro `.hmf` de estado de vista a partir del estado vivo del visor.
#[allow(clippy::too_many_arguments)]
pub(crate) fn snapshot_view_state(
    name: String,
    view_mode: CadViewMode,
    shading: ShadingMode,
    quality: DisplayQuality,
    shroud_opacity: f32,
    show_fibers: bool,
    show_meridian: bool,
    show_isocurves: bool,
    show_triangulation: bool,
    show_bbox: bool,
    show_axes: bool,
    edge_width: f32,
    point_size: f32,
    projection: Projection,
    visibility: &VisibilityState,
    clip: &ClipPlane,
) -> ViewStateRecord {
    ViewStateRecord {
        name,
        view_mode: view_mode_token(view_mode),
        shading: shading.token().to_string(),
        quality: quality_token(quality).to_string(),
        shroud_opacity,
        show_fibers,
        show_meridian,
        show_isocurves,
        show_triangulation,
        show_bbox,
        show_axes,
        edge_width,
        point_size,
        projection: projection_token(projection).to_string(),
        type_filters: visibility.type_filters.to_record(),
        hidden_tokens: visibility.hidden_tokens(),
        clip: clip.to_record(),
    }
}
