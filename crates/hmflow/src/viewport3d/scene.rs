//! Escena CAD del visor 3D en el marco canónico (eje Z, unidades en mm).
//!
//! Mantiene la identidad semántica de cada grupo de caras (`FaceGroup`) y de las
//! fibras de construcción (`FiberKind`), calcula el recorte curvo del modo
//! «Un paso» sin reconstruir el CAD, y resuelve el picking 3D por profundidad
//! sobre caras y fibras.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use hm_cad_solidcore::impeller::{DisplayMesh, ImpellerMetrics, RootFilletReport, TessSource};
use hm_cad_solidcore::{BladePart, DisplayQuality, FaceGroup};
use hm_design::geometry::Fiber;
use hm_design::material::ImpellerMaterial;

use super::visibility::{ClipPlane, MeridianItem, VisibilityState};
use crate::mesh::ImpellerMesh;

/// Identificador centinela cuando no hay ningún grupo seleccionado o bajo el cursor.
pub(crate) const NO_GROUP: u32 = u32::MAX;

/// Número de bandas radiales en la envolvente angular del modo «Un paso».
pub(crate) const PASSAGE_BINS: usize = 64;

/// Tipo de fibra de construcción en la rama *Superficie media*.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum FiberKind {
    Hub,
    Quarter,
    Mean,
    ThreeQuarter,
    Shroud,
    Mean2d,
}

impl FiberKind {
    pub(crate) fn from_design(fiber: Option<Fiber>) -> Self {
        match fiber {
            Some(Fiber::Hub) => Self::Hub,
            Some(Fiber::Quarter) => Self::Quarter,
            Some(Fiber::Mean) => Self::Mean,
            Some(Fiber::ThreeQuarter) => Self::ThreeQuarter,
            Some(Fiber::Shroud) => Self::Shroud,
            None => Self::Mean2d,
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Hub => "Fibra cubo",
            Self::Quarter => "Fibra 25%",
            Self::Mean => "Fibra media",
            Self::ThreeQuarter => "Fibra 75%",
            Self::Shroud => "Fibra tapa",
            Self::Mean2d => "Línea media 2D",
        }
    }

    pub(crate) const fn color(self) -> [f32; 4] {
        match self {
            Self::Hub => [0.98, 0.56, 0.24, 1.0],
            Self::Quarter => [0.98, 0.72, 0.27, 1.0],
            Self::Mean => [0.99, 0.88, 0.30, 1.0],
            Self::ThreeQuarter => [0.64, 0.91, 0.62, 1.0],
            Self::Shroud => [0.35, 0.92, 0.96, 1.0],
            Self::Mean2d => [0.99, 0.86, 0.32, 1.0],
        }
    }
}

/// Entidad seleccionable en el árbol y en el visor 3D.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum SceneEntity {
    Face(FaceGroup),
    Fiber { blade: u32, kind: FiberKind },
}

impl SceneEntity {
    pub(crate) fn label(self) -> String {
        match self {
            Self::Face(group) => group.label(),
            Self::Fiber { blade, kind } => format!("Álabe {blade} → {}", kind.label()),
        }
    }

    pub(crate) const fn blade_index(self) -> Option<u32> {
        match self {
            Self::Face(group) => group.blade_index(),
            Self::Fiber { blade, .. } => Some(blade),
        }
    }
}

/// Vértice de pantalla de la escena CAD.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct SceneVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
    pub group_id: u32,
    /// `1` si pertenece a una pared recortable en modo «Un paso» (cubo/corona/salida), `0` si es álabe.
    pub is_wall: u32,
    pub _pad: [u32; 2],
}

/// Segmento de arista CAD asociado a los grupos de caras que delimita.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CadEdgeSegment {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub group_a: u32,
    pub group_b: u32,
    /// `0` si la arista pertenece únicamente a paredes (cubo/corona/salida); `1..=Z` si toca un álabe.
    pub blade: u32,
    /// `1` si la arista toca únicamente caras de la corona (se atenúa cuando la corona es transparente).
    pub is_shroud: u32,
}

/// Fibra de construcción de un álabe concreto en marco canónico eje Z.
#[derive(Clone, Debug)]
pub(crate) struct FiberCurve {
    pub fiber_id: u32,
    pub blade: u32,
    pub kind: FiberKind,
    pub points: Vec<[f32; 3]>,
    pub aabb_min: Vec3,
    pub aabb_max: Vec3,
}

/// Lote contiguo de índices en el búfer GPU correspondiente a un `FaceGroup`.
#[derive(Clone, Debug)]
pub(crate) struct GroupBatch {
    pub group: FaceGroup,
    pub group_id: u32,
    pub index_start: u32,
    pub index_count: u32,
    pub aabb_min: Vec3,
    pub aabb_max: Vec3,
}

/// Modo de visibilidad de periodicidad sobre la misma revisión CAD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CadViewMode {
    #[default]
    FullImpeller,
    /// Muestra dos álabes vecinos (`blade` y `blade % Z + 1`) con el sector curvo de cubo y corona.
    SinglePassage(u32),
    /// Muestra únicamente las caras del álabe `index` (base 1).
    IsolatedBlade(u32),
}

impl CadViewMode {
    pub(crate) fn neighbor_blade(blade: u32, blade_count: u32) -> u32 {
        if blade_count <= 1 {
            return 1;
        }
        (blade % blade_count) + 1
    }

    pub(crate) fn shows_group(self, group: FaceGroup, blade_count: u32) -> bool {
        match self {
            Self::FullImpeller => true,
            Self::SinglePassage(first) => match group.blade_index() {
                Some(idx) => idx == first || idx == Self::neighbor_blade(first, blade_count),
                None => true,
            },
            Self::IsolatedBlade(target) => group.blade_index() == Some(target),
        }
    }

    pub(crate) fn shows_blade(self, blade: u32, blade_count: u32) -> bool {
        match self {
            Self::FullImpeller => true,
            Self::SinglePassage(first) => {
                blade == first || blade == Self::neighbor_blade(first, blade_count)
            }
            Self::IsolatedBlade(target) => blade == target,
        }
    }
}

/// Envolvente angular curvilínea a lo largo de la coordenada meridional
/// `u = r * cos(axis_angle) + z * sin(axis_angle)` para recortar visualmente cubo
/// y corona alrededor de dos álabes vecinos en el modo «Un paso».
#[derive(Clone, Copy, Debug)]
pub(crate) struct PassageEnvelope {
    pub enabled: bool,
    pub u_min: f32,
    pub u_max: f32,
    /// Dirección meridional en el plano `(r, z)`: `0` = radial puro, `±π/2` = axial puro.
    pub axis_angle: f32,
    /// `[centro_rad, semiancho_rad]` para cada banda meridional `0..PASSAGE_BINS`.
    pub bins: [[f32; 2]; PASSAGE_BINS],
}

impl Default for PassageEnvelope {
    fn default() -> Self {
        Self {
            enabled: false,
            u_min: 0.0,
            u_max: 1.0,
            axis_angle: 0.0,
            bins: [[0.0, PI]; PASSAGE_BINS],
        }
    }
}

impl PassageEnvelope {
    /// Comprueba en CPU (idéntico al shader WGSL) si un punto de pared queda
    /// dentro del sector curvo del paso.
    pub(crate) fn contains(&self, point: Vec3) -> bool {
        if !self.enabled {
            return true;
        }
        let r = point.x.hypot(point.y);
        let (sin_a, cos_a) = self.axis_angle.sin_cos();
        let u = r * cos_a + point.z * sin_a;
        let span = (self.u_max - self.u_min).max(1e-4);
        let t = ((u - self.u_min) / span).clamp(0.0, 1.0) * (PASSAGE_BINS - 1) as f32;
        let i0 = (t.floor() as usize).min(PASSAGE_BINS - 1);
        let i1 = (i0 + 1).min(PASSAGE_BINS - 1);
        let frac = t - i0 as f32;

        let [c0, w0] = self.bins[i0];
        let [c1, w1] = self.bins[i1];
        let delta_c = wrap_angle(c1 - c0);
        let center = c0 + delta_c * frac;
        let half_width = w0 + (w1 - w0) * frac;

        let theta = point.y.atan2(point.x);
        wrap_angle(theta - center).abs() <= half_width
    }

    /// Empaqueta las 64 bandas en `[ [f32; 4]; PASSAGE_BINS ]` para el uniforme WGSL.
    pub(crate) fn to_gpu_array(&self) -> [[f32; 4]; PASSAGE_BINS] {
        std::array::from_fn(|i| [self.bins[i][0], self.bins[i][1], 0.0, 0.0])
    }
}

fn build_span_profile_segments_from_loft(
    loft: &hm_design::blade_loft::BladeLoftSpec,
    group_id_of: &impl Fn(FaceGroup) -> u32,
) -> Vec<CadEdgeSegment> {
    if loft.spans.is_empty() || loft.blade_count == 0 {
        return Vec::new();
    }
    let base_loops: Vec<Vec<[f32; 3]>> = loft
        .spans
        .iter()
        .map(|span| {
            span.closed_profile_mm()
                .into_iter()
                .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
                .collect()
        })
        .collect();
    let mut segs = Vec::new();
    for blade in 1..=loft.blade_count {
        let angle = TAU * (blade - 1) as f32 / loft.blade_count as f32;
        let (sin_a, cos_a) = angle.sin_cos();
        let rotate = |p: [f32; 3]| [cos_a * p[0] - sin_a * p[1], sin_a * p[0] + cos_a * p[1], p[2]];
        let gid = group_id_of(FaceGroup::Blade {
            index: blade,
            part: BladePart::Pressure,
        });
        for pts in &base_loops {
            for pair in pts.windows(2) {
                segs.push(CadEdgeSegment {
                    start: rotate(pair[0]),
                    end: rotate(pair[1]),
                    group_a: gid,
                    group_b: gid,
                    blade,
                    is_shroud: 0,
                });
            }
        }
    }
    segs
}

fn build_span_profile_segments(
    source_mesh: &ImpellerMesh,
    blade_count: u32,
    group_id_of: &impl Fn(FaceGroup) -> u32,
) -> Vec<CadEdgeSegment> {
    let base_loops = source_mesh.span_profile_loops();
    if base_loops.is_empty() || blade_count == 0 {
        return Vec::new();
    }
    let mut segs = Vec::new();
    for blade in 1..=blade_count {
        let angle = TAU * (blade - 1) as f32 / blade_count as f32;
        let (sin_a, cos_a) = angle.sin_cos();
        let rotate = |p: [f32; 3]| [cos_a * p[0] - sin_a * p[1], sin_a * p[0] + cos_a * p[1], p[2]];
        let gid = group_id_of(FaceGroup::Blade {
            index: blade,
            part: BladePart::Pressure,
        });
        for (_, pts) in &base_loops {
            for pair in pts.windows(2) {
                segs.push(CadEdgeSegment {
                    start: rotate(pair[0]),
                    end: rotate(pair[1]),
                    group_a: gid,
                    group_b: gid,
                    blade,
                    is_shroud: 0,
                });
            }
        }
    }
    segs
}

fn wrap_angle(angle: f32) -> f32 {
    angle.sin().atan2(angle.cos())
}

/// Procedencia de la escena dibujada.
#[derive(Clone, Copy, Debug)]
pub(crate) enum SceneSource {
    SolidCore {
        metrics: ImpellerMetrics,
        cad_build_ms: f64,
        tessellate_ms: f64,
    },
    ProceduralFallback,
}

/// Curva meridional de construcción en marco canónico eje Z (plano `y = 0`).
#[derive(Clone, Debug)]
pub(crate) struct MeridianCurve {
    pub item: MeridianItem,
    pub points: Vec<[f32; 3]>,
}

/// Impacto de un rayo de selección sobre una entidad visible de la escena.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PickHit {
    pub distance: f32,
    pub point: Vec3,
    pub entity: SceneEntity,
}

/// Escena inmutable de pantalla vinculada a una revisión de diseño.
pub(crate) struct CadScene {
    pub revision: u64,
    pub source: SceneSource,
    pub quality: DisplayQuality,
    pub tess_source: Option<Arc<TessSource>>,
    pub root_fillet: Option<RootFilletReport>,
    pub blade_count: u32,
    pub vertices: Vec<SceneVertex>,
    pub indices: Vec<u32>,
    pub batches: Vec<GroupBatch>,
    pub edge_segments: Vec<CadEdgeSegment>,
    pub isocurves: Vec<CadEdgeSegment>,
    /// Contornos cerrados `(PS + LE + SS)` de los perfiles por span en los `Z` álabes (estilo CFturbo).
    pub span_profiles: Vec<CadEdgeSegment>,
    pub fibers: Vec<FiberCurve>,
    pub meridian_curves: Vec<MeridianCurve>,
    pub meridian_points: Vec<[f32; 3]>,
    pub bounds: [Vec3; 2],
    pub center: Vec3,
    pub radius: f32,
    pub triangle_count: usize,
}

impl CadScene {
    /// Construye la escena de pantalla a partir de una malla teselada por SolidCore,
    /// las curvas de fibra de construcción de `mesh` y el contorno meridional opcional.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_solidcore(
        revision: u64,
        blade_count: u32,
        metrics: ImpellerMetrics,
        cad_build_ms: f64,
        display: &DisplayMesh,
        source_mesh: &ImpellerMesh,
        material: Option<&ImpellerMaterial>,
        tess_source: Option<Arc<TessSource>>,
    ) -> Self {
        let mut unique_groups: Vec<FaceGroup> = Vec::new();
        for &g in &display.face_groups {
            if !unique_groups.contains(&g) {
                unique_groups.push(g);
            }
        }
        unique_groups.sort();

        let group_id_of = |group: FaceGroup| -> u32 {
            unique_groups
                .binary_search(&group)
                .map_or(NO_GROUP, |idx| idx as u32)
        };

        let mut per_group_tris: Vec<Vec<[u32; 3]>> = vec![Vec::new(); unique_groups.len()];
        for (&tri, &face_idx) in display.triangles.iter().zip(&display.tri_face) {
            let group = display
                .face_groups
                .get(face_idx as usize)
                .copied()
                .unwrap_or(FaceGroup::Unidentified);
            let gid = group_id_of(group);
            if let Some(bucket) = per_group_tris.get_mut(gid as usize) {
                bucket.push(tri);
            }
        }

        let mut vertices = Vec::with_capacity(display.positions.len());
        let mut indices = Vec::with_capacity(display.triangles.len() * 3);
        let mut batches = Vec::with_capacity(unique_groups.len());

        for (gid, (&group, tris)) in unique_groups.iter().zip(&per_group_tris).enumerate() {
            if tris.is_empty() {
                continue;
            }
            let color = group_color(group);
            let is_wall = u32::from(group.blade_index().is_none());
            let index_start = indices.len() as u32;
            let mut aabb_min = Vec3::splat(f32::INFINITY);
            let mut aabb_max = Vec3::splat(f32::NEG_INFINITY);
            let mut remap = std::collections::HashMap::<u32, u32>::new();

            for &[i0, i1, i2] in tris {
                for src in [i0, i1, i2] {
                    let dst = *remap.entry(src).or_insert_with(|| {
                        let pos = display
                            .positions
                            .get(src as usize)
                            .copied()
                            .unwrap_or([0.0; 3]);
                        let norm = display
                            .normals
                            .get(src as usize)
                            .copied()
                            .unwrap_or([0.0, 0.0, 1.0]);
                        let v = Vec3::from_array(pos);
                        aabb_min = aabb_min.min(v);
                        aabb_max = aabb_max.max(v);
                        let next_idx = vertices.len() as u32;
                        vertices.push(SceneVertex {
                            position: pos,
                            normal: norm,
                            color,
                            group_id: gid as u32,
                            is_wall,
                            _pad: [0; 2],
                        });
                        next_idx
                    });
                    indices.push(dst);
                }
            }

            let index_count = indices.len() as u32 - index_start;
            batches.push(GroupBatch {
                group,
                group_id: gid as u32,
                index_start,
                index_count,
                aabb_min,
                aabb_max,
            });
        }

        let mut edge_segments = Vec::new();
        for edge in &display.edges {
            let blade_group = edge
                .groups
                .iter()
                .copied()
                .find(|g| g.blade_index().is_some());
            let (group_a, group_b) = if let Some(bg) = blade_group {
                let other = edge.groups.iter().copied().find(|&g| g != bg).unwrap_or(bg);
                (group_id_of(bg), group_id_of(other))
            } else {
                let a = edge.groups.first().copied().map_or(NO_GROUP, group_id_of);
                let b = edge.groups.get(1).copied().map_or(a, group_id_of);
                (a, b)
            };
            let blade = blade_group.and_then(|g| g.blade_index()).unwrap_or(0);
            let is_shroud =
                u32::from(!edge.groups.is_empty() && edge.groups.iter().all(|g| g.is_shroud()));
            for pair in edge.points.windows(2) {
                edge_segments.push(CadEdgeSegment {
                    start: pair[0],
                    end: pair[1],
                    group_a,
                    group_b,
                    blade,
                    is_shroud,
                });
            }
        }

        let isocurves: Vec<CadEdgeSegment> = display
            .isocurves
            .iter()
            .map(|seg| {
                let gid = group_id_of(seg.group);
                CadEdgeSegment {
                    start: seg.start,
                    end: seg.end,
                    group_a: gid,
                    group_b: gid,
                    blade: seg.group.blade_index().unwrap_or(0),
                    is_shroud: u32::from(seg.group.is_shroud()),
                }
            })
            .collect();

        let fibers = build_fiber_curves(source_mesh, blade_count);
        let span_profiles = build_span_profile_segments(source_mesh, blade_count, &group_id_of);
        let (meridian_curves, meridian_points) = build_meridian_geometry(material, &fibers);

        let min = Vec3::from_array(display.bounds[0]);
        let max = Vec3::from_array(display.bounds[1]);
        let center = (min + max) * 0.5;
        let radius = ((max - min).length() * 0.5).max(1.0);
        let triangle_count = indices.len() / 3;

        let root_fillet = tess_source.as_ref().and_then(|t| t.root_fillet());
        Self {
            revision,
            source: SceneSource::SolidCore {
                metrics,
                cad_build_ms,
                tessellate_ms: display.tessellate_ms,
            },
            quality: display.quality,
            tess_source,
            root_fillet,
            blade_count,
            vertices,
            indices,
            batches,
            edge_segments,
            isocurves,
            span_profiles,
            fibers,
            meridian_curves,
            meridian_points,
            bounds: [min, max],
            center,
            radius,
            triangle_count,
        }
    }

    /// Sustituye la capa «Perfiles span» por los *N* contornos analíticos exactos en `f64`
    /// de [`hm_design::blade_loft::BladeLoftSpec`] (2..=9 spans reales en los *Z* álabes).
    pub(crate) fn with_loft_span_profiles(
        mut self,
        loft: &hm_design::blade_loft::BladeLoftSpec,
    ) -> Self {
        let group_id_of = |target: FaceGroup| -> u32 {
            self.batches
                .iter()
                .find(|b| b.group == target)
                .map_or(NO_GROUP, |b| b.group_id)
        };
        let segs = build_span_profile_segments_from_loft(loft, &group_id_of);
        if !segs.is_empty() {
            self.span_profiles = segs;
        }
        self
    }

    /// Retesela esta misma revisión CAD en otra calidad visual (`Baja` / `Normal` / `Alta`)
    /// sin repetir las operaciones booleanas de SolidCore.
    pub(crate) fn retessellate(
        &self,
        quality: DisplayQuality,
        source_mesh: &ImpellerMesh,
        material: Option<&ImpellerMaterial>,
    ) -> Result<Self, String> {
        let Some(tess_source) = &self.tess_source else {
            return Err("No hay sólido CAD en caché para reteselar.".into());
        };
        let display = tess_source.tessellate(quality).map_err(|e| e.to_string())?;
        Ok(Self::from_solidcore(
            self.revision,
            self.blade_count,
            tess_source.metrics(),
            tess_source.cad_build_ms(),
            &display,
            source_mesh,
            material,
            Some(Arc::clone(tess_source)),
        ))
    }

    /// Respaldo ligero en eje Z cuando aún no se construyó el sólido SolidCore.
    pub(crate) fn from_procedural_fallback(
        revision: u64,
        blade_count: u32,
        mesh: &ImpellerMesh,
        material: Option<&ImpellerMaterial>,
    ) -> Self {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let vertices: Vec<SceneVertex> = mesh
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.to_canonical_z(Vec3::from_array(v.position));
                let n = mesh.normal_to_canonical_z(Vec3::from_array(v.normal));
                min = min.min(p);
                max = max.max(p);
                SceneVertex {
                    position: p.to_array(),
                    normal: n.to_array(),
                    color: v.color,
                    group_id: 0,
                    is_wall: 0,
                    _pad: [0; 2],
                }
            })
            .collect();
        if !min.x.is_finite() {
            min = Vec3::ZERO;
            max = Vec3::ZERO;
        }
        let center = (min + max) * 0.5;
        let radius = ((max - min).length() * 0.5).max(1.0);
        let indices = mesh.indices.clone();
        let triangle_count = indices.len() / 3;
        let batches = if indices.is_empty() {
            Vec::new()
        } else {
            vec![GroupBatch {
                group: FaceGroup::Unidentified,
                group_id: 0,
                index_start: 0,
                index_count: indices.len() as u32,
                aabb_min: min,
                aabb_max: max,
            }]
        };
        let fibers = build_fiber_curves(mesh, blade_count);
        let span_profiles = build_span_profile_segments(mesh, blade_count, &|_| 0);
        let (meridian_curves, meridian_points) = build_meridian_geometry(material, &fibers);
        Self {
            revision,
            source: SceneSource::ProceduralFallback,
            quality: DisplayQuality::Normal,
            tess_source: None,
            root_fillet: None,
            blade_count,
            vertices,
            indices,
            batches,
            edge_segments: Vec::new(),
            isocurves: Vec::new(),
            span_profiles,
            fibers,
            meridian_curves,
            meridian_points,
            bounds: [min, max],
            center,
            radius,
            triangle_count,
        }
    }

    /// Devuelve el `group_id` de GPU asociado a `group`, o `NO_GROUP` si no está presente.
    pub(crate) fn group_id(&self, group: FaceGroup) -> u32 {
        self.batches
            .iter()
            .find(|b| b.group == group)
            .map_or(NO_GROUP, |b| b.group_id)
    }

    /// Devuelve el `fiber_id` de GPU asociado a `(blade, kind)` o `NO_GROUP`.
    pub(crate) fn fiber_id(&self, blade: u32, kind: FiberKind) -> u32 {
        self.fibers
            .iter()
            .find(|f| f.blade == blade && f.kind == kind)
            .map_or(NO_GROUP, |f| f.fiber_id)
    }

    /// Comprueba si `group` tiene geometría dibujable en esta escena.
    pub(crate) fn has_group(&self, group: FaceGroup) -> bool {
        self.group_id(group) != NO_GROUP
    }

    /// Comprueba si una entidad (cara o fibra) existe en esta revisión de escena.
    pub(crate) fn has_entity(&self, entity: SceneEntity) -> bool {
        match entity {
            SceneEntity::Face(group) => self.has_group(group),
            SceneEntity::Fiber { blade, kind } => self.fiber_id(blade, kind) != NO_GROUP,
        }
    }

    /// Caja envolvente de un álabe completo (todas sus partes).
    pub(crate) fn blade_bounds(&self, blade_index: u32) -> Option<(Vec3, f32)> {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let mut found = false;
        for batch in &self.batches {
            if batch.group.blade_index() == Some(blade_index) {
                min = min.min(batch.aabb_min);
                max = max.max(batch.aabb_max);
                found = true;
            }
        }
        if !found {
            return None;
        }
        let center = (min + max) * 0.5;
        let radius = ((max - min).length() * 0.5).max(5.0);
        Some((center, radius))
    }

    /// Caja envolvente de un paso entre dos álabes vecinos (`blade_index` y su vecino).
    pub(crate) fn passage_bounds(&self, blade_index: u32) -> Option<(Vec3, f32)> {
        let neighbor = CadViewMode::neighbor_blade(blade_index, self.blade_count);
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let mut found = false;
        for batch in &self.batches {
            if matches!(batch.group.blade_index(), Some(idx) if idx == blade_index || idx == neighbor)
            {
                min = min.min(batch.aabb_min);
                max = max.max(batch.aabb_max);
                found = true;
            }
        }
        if !found {
            return None;
        }
        let center = (min + max) * 0.5;
        let radius = ((max - min).length() * 0.5).max(8.0);
        Some((center, radius))
    }

    /// Calcula una envolvente angular espiral suave (C¹) alrededor de `blade_a`
    /// y su vecino `blade_b` para el modo «Un paso».
    ///
    /// Sigue la curva continua desenrollada de las fibras de construcción del álabe
    /// con semiancho uniforme garantizado sobre el 100 % de los vértices de ambos
    /// álabes, evitando bordes dentados en cubo y corona.
    pub(crate) fn passage_envelope(&self, view_mode: CadViewMode) -> PassageEnvelope {
        let CadViewMode::SinglePassage(blade_a) = view_mode else {
            return PassageEnvelope::default();
        };
        let blade_b = CadViewMode::neighbor_blade(blade_a, self.blade_count);
        let pitch = TAU / self.blade_count.max(1) as f32;

        let blade_fibers: Vec<&FiberCurve> =
            self.fibers.iter().filter(|f| f.blade == blade_a).collect();

        // Dirección meridional `(dr, dz)` desde el borde de ataque al de salida.
        let axis_angle = blade_fibers
            .iter()
            .copied()
            .find(|f| matches!(f.kind, FiberKind::Mean | FiberKind::Mean2d))
            .or_else(|| blade_fibers.first().copied())
            .and_then(|f| {
                let first = f.points.first()?;
                let last = f.points.last()?;
                let dr = last[0].hypot(last[1]) - first[0].hypot(first[1]);
                let dz = last[2] - first[2];
                (dr.hypot(dz) > 1e-3).then(|| dz.atan2(dr))
            })
            .unwrap_or(0.0);
        let (sin_a, cos_a) = axis_angle.sin_cos();
        let merid_u = |p: [f32; 3]| p[0].hypot(p[1]) * cos_a + p[2] * sin_a;

        // Rango meridional global del impulsor.
        let mut u_min = f32::INFINITY;
        let mut u_max = f32::NEG_INFINITY;
        for v in &self.vertices {
            let u = merid_u(v.position);
            u_min = u_min.min(u);
            u_max = u_max.max(u);
        }
        if !u_min.is_finite() || u_max <= u_min + 1e-3 {
            return PassageEnvelope::default();
        }
        let span = u_max - u_min;

        // 1) Construimos la curva angular desenrollada `theta_a(u)` de `blade_a`
        // muestreando sus fibras continuas en cada banda meridional.
        let mut bin_min = [f32::INFINITY; PASSAGE_BINS];
        let mut bin_max = [f32::NEG_INFINITY; PASSAGE_BINS];
        let mut record_sample = |u: f32, theta_unwrapped: f32| {
            let b =
                (((u - u_min) / span).clamp(0.0, 1.0) * (PASSAGE_BINS - 1) as f32).round() as usize;
            let idx = b.min(PASSAGE_BINS - 1);
            bin_min[idx] = bin_min[idx].min(theta_unwrapped);
            bin_max[idx] = bin_max[idx].max(theta_unwrapped);
        };

        if !blade_fibers.is_empty() {
            // Elegimos la fibra media como referencia de rama angular.
            let anchor = blade_fibers
                .iter()
                .copied()
                .find(|f| matches!(f.kind, FiberKind::Mean | FiberKind::Mean2d))
                .unwrap_or(blade_fibers[0]);
            let anchor_mid = anchor.points[anchor.points.len() / 2];
            let anchor_theta = anchor_mid[1].atan2(anchor_mid[0]);

            for fiber in &blade_fibers {
                if fiber.points.len() < 2 {
                    continue;
                }
                // Desenrollamos la fibra anclando su punto medio cerca de `anchor_theta`.
                let mid_idx = fiber.points.len() / 2;
                let mut unwrapped = vec![0.0_f32; fiber.points.len()];
                let mid_raw = fiber.points[mid_idx][1].atan2(fiber.points[mid_idx][0]);
                unwrapped[mid_idx] = anchor_theta + wrap_angle(mid_raw - anchor_theta);
                for k in (mid_idx + 1)..fiber.points.len() {
                    let raw = fiber.points[k][1].atan2(fiber.points[k][0]);
                    unwrapped[k] = unwrapped[k - 1] + wrap_angle(raw - unwrapped[k - 1]);
                }
                for k in (0..mid_idx).rev() {
                    let raw = fiber.points[k][1].atan2(fiber.points[k][0]);
                    unwrapped[k] = unwrapped[k + 1] + wrap_angle(raw - unwrapped[k + 1]);
                }

                // Interpolamos cada segmento sobre todas las bandas meridionales que cruza.
                for w in 0..(fiber.points.len() - 1) {
                    let u0 = merid_u(fiber.points[w]);
                    let u1 = merid_u(fiber.points[w + 1]);
                    let t0 = unwrapped[w];
                    let t1 = unwrapped[w + 1];
                    record_sample(u0, t0);
                    record_sample(u1, t1);
                    let f0 = ((u0 - u_min) / span).clamp(0.0, 1.0) * (PASSAGE_BINS - 1) as f32;
                    let f1 = ((u1 - u_min) / span).clamp(0.0, 1.0) * (PASSAGE_BINS - 1) as f32;
                    let lo = f0.min(f1).ceil().max(0.0) as usize;
                    let hi = f0.max(f1).floor().min((PASSAGE_BINS - 1) as f32) as usize;
                    let du = u1 - u0;
                    if du.abs() > 1e-5 {
                        for b in lo..=hi {
                            let ub = u_min + span * (b as f32 / (PASSAGE_BINS - 1) as f32);
                            let s = ((ub - u0) / du).clamp(0.0, 1.0);
                            let tb = t0 + (t1 - t0) * s;
                            record_sample(ub, tb);
                        }
                    }
                }
            }
        } else {
            // Respaldo sin fibras: usamos los vértices de `blade_a`.
            let mut ref_theta: Option<f32> = None;
            for batch in &self.batches {
                if batch.group.blade_index() != Some(blade_a) {
                    continue;
                }
                let start = batch.index_start as usize;
                let end = start + batch.index_count as usize;
                for &vi in &self.indices[start..end] {
                    let p = self.vertices[vi as usize].position;
                    if p[0].hypot(p[1]) < 1e-4 {
                        continue;
                    }
                    let raw = p[1].atan2(p[0]);
                    let base = *ref_theta.get_or_insert(raw);
                    record_sample(merid_u(p), base + wrap_angle(raw - base));
                }
            }
        }

        let mut populated: [Option<f32>; PASSAGE_BINS] = [None; PASSAGE_BINS];
        for i in 0..PASSAGE_BINS {
            if bin_min[i].is_finite() {
                populated[i] = Some(0.5 * (bin_min[i] + bin_max[i]));
            }
        }
        let Some(first_pop) = populated.iter().position(Option::is_some) else {
            return PassageEnvelope::default();
        };
        let last_pop = populated
            .iter()
            .rposition(Option::is_some)
            .unwrap_or(first_pop);

        // Rellenamos en espacio desenrollado (sin saltos ±π) y suavizamos.
        let mut theta_a = [0.0_f32; PASSAGE_BINS];
        let first_val = populated[first_pop].unwrap();
        let last_val = populated[last_pop].unwrap();
        for slot in theta_a.iter_mut().take(first_pop) {
            *slot = first_val;
        }
        for slot in theta_a.iter_mut().skip(last_pop + 1) {
            *slot = last_val;
        }
        let mut prev = first_pop;
        theta_a[first_pop] = first_val;
        for i in (first_pop + 1)..=last_pop {
            if let Some(val) = populated[i] {
                let a = theta_a[prev];
                let steps = (i - prev) as f32;
                for j in (prev + 1)..=i {
                    let f = (j - prev) as f32 / steps;
                    theta_a[j] = a + (val - a) * f;
                }
                prev = i;
            }
        }
        for _ in 0..8 {
            let src = theta_a;
            for i in 1..(PASSAGE_BINS - 1) {
                theta_a[i] = 0.25 * src[i - 1] + 0.5 * src[i] + 0.25 * src[i + 1];
            }
        }

        // 2) Recopilamos los vértices de ambos álabes vecinos y elegimos el signo de `±pitch/2`
        // que centra la espiral exactamente entre `blade_a` y `blade_b`.
        let mut blade_pts = Vec::new();
        for batch in &self.batches {
            if !matches!(batch.group.blade_index(), Some(idx) if idx == blade_a || idx == blade_b) {
                continue;
            }
            let start = batch.index_start as usize;
            let end = start + batch.index_count as usize;
            for &vi in &self.indices[start..end] {
                let p = self.vertices[vi as usize].position;
                if p[0].hypot(p[1]) >= 1e-4 {
                    blade_pts.push((merid_u(p), p[1].atan2(p[0])));
                }
            }
        }

        let eval_center = |centers: &[f32; PASSAGE_BINS], u: f32| -> f32 {
            let t = ((u - u_min) / span).clamp(0.0, 1.0) * (PASSAGE_BINS - 1) as f32;
            let i0 = (t.floor() as usize).min(PASSAGE_BINS - 1);
            let i1 = (i0 + 1).min(PASSAGE_BINS - 1);
            let frac = t - i0 as f32;
            centers[i0] + (centers[i1] - centers[i0]) * frac
        };

        let mut best_centers = [0.0_f32; PASSAGE_BINS];
        let mut best_max_delta = f32::INFINITY;
        for sign in [1.0_f32, -1.0_f32] {
            let shift = 0.5 * pitch * sign;
            let cand: [f32; PASSAGE_BINS] = std::array::from_fn(|i| theta_a[i] + shift);
            let mut max_delta = 0.0_f32;
            for &(u, theta) in &blade_pts {
                let c = eval_center(&cand, u);
                let d = wrap_angle(theta - c).abs();
                max_delta = max_delta.max(d);
            }
            if max_delta < best_max_delta {
                best_max_delta = max_delta;
                best_centers = cand;
            }
        }

        // Semiancho uniforme a lo largo de la espiral: cortes paralelos limpios sin dientes.
        let margin = (pitch * 0.14).max(0.06);
        let half_w = (best_max_delta + margin).min(PI * 0.94);
        let bins = std::array::from_fn(|i| [wrap_angle(best_centers[i]), half_w]);

        PassageEnvelope {
            enabled: true,
            u_min,
            u_max,
            axis_angle,
            bins,
        }
    }

    /// Caja envolvente de una entidad individual (cara o fibra) para encuadrar selección.
    pub(crate) fn entity_bounds(&self, entity: SceneEntity) -> Option<(Vec3, f32)> {
        match entity {
            SceneEntity::Face(group) => self.batches.iter().find(|b| b.group == group).map(|b| {
                let center = (b.aabb_min + b.aabb_max) * 0.5;
                let radius = ((b.aabb_max - b.aabb_min).length() * 0.5).max(5.0);
                (center, radius)
            }),
            SceneEntity::Fiber { blade, kind } => self
                .fibers
                .iter()
                .find(|f| f.blade == blade && f.kind == kind)
                .map(|f| {
                    let center = (f.aabb_min + f.aabb_max) * 0.5;
                    let radius = ((f.aabb_max - f.aabb_min).length() * 0.5).max(5.0);
                    (center, radius)
                }),
        }
    }

    /// Consulta espacial de picking 3D: devuelve los impactos sobre caras y fibras
    /// visibles (respetando visibilidad jerárquica, filtros por tipo, «Un paso» y
    /// plano de corte) ordenados por profundidad creciente.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pick_ray(
        &self,
        origin: Vec3,
        direction: Vec3,
        view_mode: CadViewMode,
        visibility: &VisibilityState,
        clip: &ClipPlane,
        show_fibers: bool,
        fiber_radius_mm: f32,
    ) -> Vec<PickHit> {
        let dir = direction.normalize_or_zero();
        if dir.length_squared() < 1e-8 {
            return Vec::new();
        }
        let inv_dir = Vec3::new(
            if dir.x.abs() > 1e-9 {
                1.0 / dir.x
            } else {
                f32::INFINITY
            },
            if dir.y.abs() > 1e-9 {
                1.0 / dir.y
            } else {
                f32::INFINITY
            },
            if dir.z.abs() > 1e-9 {
                1.0 / dir.z
            } else {
                f32::INFINITY
            },
        );
        let envelope = self.passage_envelope(view_mode);

        let mut hits = Vec::new();
        for batch in &self.batches {
            if !visibility.shows_face(batch.group, view_mode, self.blade_count) {
                continue;
            }
            if !ray_aabb(origin, inv_dir, batch.aabb_min, batch.aabb_max) {
                continue;
            }
            let clip_wall = envelope.enabled && batch.group.blade_index().is_none();
            let start = batch.index_start as usize;
            let end = start + batch.index_count as usize;
            let mut best_t = f32::INFINITY;
            for tri in self.indices[start..end].as_chunks::<3>().0 {
                let a = Vec3::from_array(self.vertices[tri[0] as usize].position);
                let b = Vec3::from_array(self.vertices[tri[1] as usize].position);
                let c = Vec3::from_array(self.vertices[tri[2] as usize].position);
                if let Some(t) = ray_triangle(origin, dir, a, b, c)
                    && t < best_t
                {
                    let hit_pt = origin + dir * t;
                    if !clip.keeps_point(hit_pt, self.bounds) {
                        continue;
                    }
                    if clip_wall && !envelope.contains(hit_pt) {
                        continue;
                    }
                    best_t = t;
                }
            }
            if best_t.is_finite() {
                hits.push(PickHit {
                    distance: best_t,
                    point: origin + dir * best_t,
                    entity: SceneEntity::Face(batch.group),
                });
            }
        }

        if show_fibers && visibility.type_filters.curves {
            let tol = fiber_radius_mm.max(0.5);
            let pad = Vec3::splat(tol);
            for fiber in &self.fibers {
                if !visibility.shows_fiber(
                    fiber.blade,
                    fiber.kind,
                    show_fibers,
                    view_mode,
                    self.blade_count,
                ) {
                    continue;
                }
                if !ray_aabb(origin, inv_dir, fiber.aabb_min - pad, fiber.aabb_max + pad) {
                    continue;
                }
                let mut best_t = f32::INFINITY;
                for seg in fiber.points.windows(2) {
                    let a = Vec3::from_array(seg[0]);
                    let b = Vec3::from_array(seg[1]);
                    if let Some((t, dist)) = ray_segment_distance(origin, dir, a, b)
                        && dist <= tol
                        && t < best_t
                    {
                        let hit_pt = origin + dir * t;
                        if !clip.keeps_point(hit_pt, self.bounds) {
                            continue;
                        }
                        best_t = t;
                    }
                }
                if best_t.is_finite() {
                    hits.push(PickHit {
                        distance: best_t,
                        point: origin + dir * best_t,
                        entity: SceneEntity::Fiber {
                            blade: fiber.blade,
                            kind: fiber.kind,
                        },
                    });
                }
            }
        }

        hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        hits
    }

    /// Mide el espesor CAD real del álabe `blade` en la fracción de cuerda `station_fraction`
    /// lanzando una sonda normal a la superficie media hacia las caras de Presión y Succión.
    #[cfg(test)]
    pub(crate) fn probe_blade_thickness_mm(
        &self,
        blade: u32,
        station_fraction: f32,
    ) -> Option<f32> {
        let mean_fiber = self
            .fibers
            .iter()
            .find(|f| f.blade == blade && matches!(f.kind, FiberKind::Mean | FiberKind::Mean2d))?;
        if mean_fiber.points.len() < 3 {
            return None;
        }
        let n = mean_fiber.points.len();
        let idx = ((n - 1) as f32 * station_fraction.clamp(0.1, 0.9)).round() as usize;
        let idx = idx.clamp(1, n - 2);
        let p = Vec3::from_array(mean_fiber.points[idx]);
        let tangent = (Vec3::from_array(mean_fiber.points[idx + 1])
            - Vec3::from_array(mean_fiber.points[idx - 1]))
        .normalize_or_zero();
        // Dirección transversal (hub -> shroud) si existen ambas fibras; si no, eje Z.
        let span_dir = match (
            self.fibers
                .iter()
                .find(|f| f.blade == blade && f.kind == FiberKind::Hub),
            self.fibers
                .iter()
                .find(|f| f.blade == blade && f.kind == FiberKind::Shroud),
        ) {
            (Some(hub), Some(shroud)) if !hub.points.is_empty() && !shroud.points.is_empty() => {
                let hi = ((hub.points.len() - 1) as f32 * station_fraction).round() as usize;
                let si = ((shroud.points.len() - 1) as f32 * station_fraction).round() as usize;
                (Vec3::from_array(shroud.points[si.min(shroud.points.len() - 1)])
                    - Vec3::from_array(hub.points[hi.min(hub.points.len() - 1)]))
                .normalize_or_zero()
            }
            _ => Vec3::Z,
        };
        let normal = tangent.cross(span_dir).normalize_or_zero();
        if normal.length_squared() < 0.5 {
            return None;
        }

        let cast_to_part = |part: BladePart| -> Option<f32> {
            let group = FaceGroup::Blade { index: blade, part };
            let batch = self.batches.iter().find(|b| b.group == group)?;
            let start = batch.index_start as usize;
            let end = start + batch.index_count as usize;
            let mut best = f32::INFINITY;
            for &sign in &[1.0_f32, -1.0_f32] {
                let d = normal * sign;
                for tri in self.indices[start..end].as_chunks::<3>().0 {
                    let a = Vec3::from_array(self.vertices[tri[0] as usize].position);
                    let b = Vec3::from_array(self.vertices[tri[1] as usize].position);
                    let c = Vec3::from_array(self.vertices[tri[2] as usize].position);
                    if let Some(t) = ray_triangle(p, d, a, b, c)
                        && t < best
                    {
                        best = t;
                    }
                }
            }
            best.is_finite().then_some(best)
        };

        let dp = cast_to_part(BladePart::Pressure)?;
        let ds = cast_to_part(BladePart::Suction)?;
        Some(dp + ds)
    }

    /// Si esta escena proviene de SolidCore, devuelve sus métricas CAD.
    pub(crate) fn cad_metrics(&self) -> Option<(ImpellerMetrics, f64, f64)> {
        match self.source {
            SceneSource::SolidCore {
                metrics,
                cad_build_ms,
                tessellate_ms,
            } => Some((metrics, cad_build_ms, tessellate_ms)),
            SceneSource::ProceduralFallback => None,
        }
    }

    /// Memoria estimada en bytes de los buffers de geometría de esta escena.
    pub(crate) fn memory_bytes(&self) -> usize {
        self.vertices.len() * std::mem::size_of::<SceneVertex>()
            + self.indices.len() * std::mem::size_of::<u32>()
            + self.edge_segments.len() * std::mem::size_of::<CadEdgeSegment>()
            + self.isocurves.len() * std::mem::size_of::<CadEdgeSegment>()
            + self
                .fibers
                .iter()
                .map(|f| f.points.len() * std::mem::size_of::<[f32; 3]>())
                .sum::<usize>()
    }
}

/// Construye las curvas y puntos de control de la rama *Meridiano* en el plano `y = 0`
/// dentro del marco canónico eje Z (`[r, 0.0, z]` en mm).
fn build_meridian_geometry(
    material: Option<&ImpellerMaterial>,
    fibers: &[FiberCurve],
) -> (Vec<MeridianCurve>, Vec<[f32; 3]>) {
    let mut curves = Vec::new();
    let mut points = Vec::new();
    if let Some(mat) = material {
        let to_3d = |pts: &[[f64; 2]]| -> Vec<[f32; 3]> {
            pts.iter()
                .map(|&[z, r]| [r as f32, 0.0, z as f32])
                .collect()
        };
        let hub = to_3d(&mat.hub.wall);
        if hub.len() >= 2 {
            points.push(hub[0]);
            points.push(hub[hub.len() / 2]);
            points.push(*hub.last().unwrap());
            curves.push(MeridianCurve {
                item: MeridianItem::HubContour,
                points: hub,
            });
        }
        let shroud = to_3d(&mat.shroud.wall);
        if shroud.len() >= 2 {
            points.push(shroud[0]);
            points.push(shroud[shroud.len() / 2]);
            points.push(*shroud.last().unwrap());
            curves.push(MeridianCurve {
                item: MeridianItem::ShroudContour,
                points: shroud,
            });
        }
    }
    // Curvas de borde de ataque y salida proyectadas en el plano meridional `(r, 0, z)` a partir
    // de las fibras del álabe 1.
    let b1: Vec<&FiberCurve> = fibers.iter().filter(|f| f.blade == 1).collect();
    if b1.len() >= 2 {
        let mut le = Vec::with_capacity(b1.len());
        let mut te = Vec::with_capacity(b1.len());
        for f in &b1 {
            if let Some(&first) = f.points.first() {
                let p = [first[0].hypot(first[1]), 0.0, first[2]];
                le.push(p);
                points.push(p);
            }
            if let Some(&last) = f.points.last() {
                let p = [last[0].hypot(last[1]), 0.0, last[2]];
                te.push(p);
                points.push(p);
            }
        }
        if le.len() >= 2 {
            curves.push(MeridianCurve {
                item: MeridianItem::LeadingEdge,
                points: le,
            });
        }
        if te.len() >= 2 {
            curves.push(MeridianCurve {
                item: MeridianItem::TrailingEdge,
                points: te,
            });
        }
    }
    (curves, points)
}

/// Construye las curvas de fibra para todos los álabes `1..=blade_count` rotando
/// las fibras del álabe 1 alrededor del eje Z con la misma periodicidad del CAD.
fn build_fiber_curves(mesh: &ImpellerMesh, blade_count: u32) -> Vec<FiberCurve> {
    let base_lines = mesh.blade_lines();
    if base_lines.is_empty() || blade_count == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(base_lines.len() * blade_count as usize);
    let mut next_id = 0u32;
    for blade in 1..=blade_count {
        let angle = TAU * (blade - 1) as f32 / blade_count as f32;
        let (sin, cos) = angle.sin_cos();
        for (fiber_opt, raw_points) in base_lines {
            if raw_points.len() < 2 {
                continue;
            }
            let kind = FiberKind::from_design(*fiber_opt);
            let mut min = Vec3::splat(f32::INFINITY);
            let mut max = Vec3::splat(f32::NEG_INFINITY);
            let points: Vec<[f32; 3]> = raw_points
                .iter()
                .map(|&p| {
                    let c = mesh.to_canonical_z(p);
                    // Rotación de SolidCore alrededor de Z (misma convención que Body::transform).
                    let rotated = Vec3::new(c.x * cos - c.y * sin, c.x * sin + c.y * cos, c.z);
                    min = min.min(rotated);
                    max = max.max(rotated);
                    rotated.to_array()
                })
                .collect();
            out.push(FiberCurve {
                fiber_id: next_id,
                blade,
                kind,
                points,
                aabb_min: min,
                aabb_max: max,
            });
            next_id += 1;
        }
    }
    out
}

fn group_color(group: FaceGroup) -> [f32; 4] {
    match group {
        FaceGroup::HubWall | FaceGroup::HubOuter | FaceGroup::HubInlet => [0.58, 0.43, 0.30, 1.0],
        FaceGroup::ShroudWall | FaceGroup::ShroudOuter | FaceGroup::ShroudInlet => {
            [0.30, 0.60, 0.62, 1.0]
        }
        FaceGroup::OutletRim => [0.48, 0.53, 0.58, 1.0],
        FaceGroup::Blade { part, .. } => match part {
            BladePart::Pressure => [0.84, 0.53, 0.25, 1.0],
            BladePart::Suction => [0.76, 0.42, 0.22, 1.0],
            BladePart::LeadingCap | BladePart::TrailingCap => [0.64, 0.36, 0.18, 1.0],
            BladePart::RootFillet => [0.92, 0.78, 0.42, 1.0],
        },
        FaceGroup::Unidentified => [0.65, 0.65, 0.68, 1.0],
    }
}

fn ray_aabb(origin: Vec3, inv_dir: Vec3, min: Vec3, max: Vec3) -> bool {
    let t1 = (min.x - origin.x) * inv_dir.x;
    let t2 = (max.x - origin.x) * inv_dir.x;
    let mut tmin = t1.min(t2);
    let mut tmax = t1.max(t2);

    let t3 = (min.y - origin.y) * inv_dir.y;
    let t4 = (max.y - origin.y) * inv_dir.y;
    tmin = tmin.max(t3.min(t4));
    tmax = tmax.min(t3.max(t4));

    let t5 = (min.z - origin.z) * inv_dir.z;
    let t6 = (max.z - origin.z) * inv_dir.z;
    tmin = tmin.max(t5.min(t6));
    tmax = tmax.min(t5.max(t6));

    tmax >= tmin.max(0.0)
}

/// Intersección rayo-triángulo de Möller-Trumbore (ambas caras).
fn ray_triangle(origin: Vec3, dir: Vec3, v0: Vec3, v1: Vec3, v2: Vec3) -> Option<f32> {
    const EPS: f32 = 1e-6;
    let e1 = v1 - v0;
    let e2 = v2 - v0;
    let h = dir.cross(e2);
    let a = e1.dot(h);
    if a.abs() < EPS {
        return None;
    }
    let f = 1.0 / a;
    let s = origin - v0;
    let u = f * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = f * dir.dot(q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * e2.dot(q);
    (t > EPS).then_some(t)
}

/// Distancia mínima entre un rayo `(origin, dir)` (`t > 0`) y un segmento `[a, b]`.
/// Devuelve `Some((t_en_rayo, distancia_3d))`.
fn ray_segment_distance(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3) -> Option<(f32, f32)> {
    let u = dir;
    let v = b - a;
    let w = origin - a;
    let uu = u.dot(u);
    let uv = u.dot(v);
    let vv = v.dot(v);
    let uw = u.dot(w);
    let vw = v.dot(w);
    let denom = uu * vv - uv * uv;

    let (mut t, mut s) = if denom < 1e-8 {
        (
            0.0,
            if vv > 1e-8 {
                (vw / vv).clamp(0.0, 1.0)
            } else {
                0.0
            },
        )
    } else {
        let t = (uv * vw - vv * uw) / denom;
        let s = (uu * vw - uv * uw) / denom;
        (t, s)
    };
    if s < 0.0 {
        s = 0.0;
        t = (-uw / uu).max(0.0);
    } else if s > 1.0 {
        s = 1.0;
        t = ((uv - uw) / uu).max(0.0);
    } else if t < 0.0 {
        t = 0.0;
        s = if vv > 1e-8 {
            (vw / vv).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
    if t <= 1e-4 {
        return None;
    }
    let p_ray = origin + u * t;
    let p_seg = a + v * s;
    Some((t, p_ray.distance(p_seg)))
}
