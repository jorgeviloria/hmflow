//! Construcción paramétrica del impulsor en SolidCore, con identidad de caras
//! y teselado por cara en el marco canónico (eje Z, unidades en mm).

use std::f64::consts::TAU;
use std::path::Path;
use std::time::Instant;

use solidcore::nurbs::b_spline_curve::p1::BSplineCurve;
use solidcore::nurbs::crv_fit::p1::ParamMethod;
use solidcore::{Kernel, Vec3};
use solidcore_ops::blend::{Blend, BlendOptions, Corners, Turn, blend_ordered};
use solidcore_ops::body::{Body, make_cylinder};
use solidcore_ops::boolean::{BooleanOp, boolean};
use solidcore_record::brep::{Curve, Loop, Region, Shell, Surface};
use solidcore_step::write::product::{Header, solidcore_bodies};
use solidcore_tess::{DISPLAY_ANGLE, MeshTolerance};

use crate::provenance::{read_face_group, remap_face_groups, tag_face};
use crate::{BladePart, CadError, DisplayQuality, FaceGroup};

type Point = [f64; 3];
type SplinePoles = (Vec<f64>, Vec<Point>);
type VertexNormals = std::collections::HashMap<(i64, i64, i64), [f64; 3]>;

/// Tipo de flanco, grados de la superficie y dimensiones de su red de control.
pub type BladeFlankUvDegrees = (BladePart, (usize, usize), (usize, usize));

/// Tramo opcional de una curva meridional (arco o spline).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveSpan {
    pub end: usize,
    pub arc_midpoint: Option<[f64; 2]>,
}

/// Sección meridional del cubo o de la corona en coordenadas `[z, r]` en mm.
#[derive(Clone, Copy, Debug)]
pub struct Section<'a> {
    pub wall: &'a [[f64; 2]],
    pub outer: &'a [[f64; 2]],
    pub inlet: &'a [[f64; 2]],
    pub face_spans: &'a [CurveSpan],
    pub inlet_spans: &'a [CurveSpan],
}

/// Rejilla de un álabe en marco canónico `[x, y, z]` en mm (eje Z).
#[derive(Clone, Copy, Debug)]
pub struct Blade<'a> {
    pub pressure: &'a [Point],
    pub suction: &'a [Point],
    pub span: usize,
    pub count: u32,
}

/// Entradas completas para construir un impulsor sólido en SolidCore.
#[derive(Clone, Copy, Debug)]
pub struct ImpellerInput<'a> {
    pub hub: Section<'a>,
    pub shroud: Section<'a>,
    pub blade: Blade<'a>,
    pub outlet_radius_mm: f64,
    /// Recorte opcional de borde de ataque inclinado para álabes 2D cilíndricos:
    /// segmento meridional `[[z_hub_mm, r_hub_mm], [z_shroud_mm, r_shroud_mm]]` en mm.
    /// Si es `Some` con `|r_1 - r_0| > 0,1 mm`, SolidCore recorta por revolución el
    /// volumen aguas arriba de la recta antes de instanciar los `Z` álabes.
    pub leading_edge_cut: Option<[[f64; 2]; 2]>,
}

/// Entradas para construir un rodete abierto (Barske, Axial o Inductor) en SolidCore:
/// cubo cilíndrico (o disco trasero) unido a `blade.count` álabes B-Spline y recortado
/// al radio exterior `outlet_radius_mm`.
#[derive(Clone, Copy, Debug)]
pub struct OpenRotorInput<'a> {
    /// Cota axial inicial del cubo / disco de revolución, mm.
    pub hub_z_min_mm: f64,
    /// Cota axial final del cubo / disco de revolución, mm.
    pub hub_z_max_mm: f64,
    /// Radio del cubo cilíndrico (Axial/Inductor) o disco trasero (Barske), mm.
    pub hub_radius_mm: f64,
    /// Radio exterior de mecanizado `D2 / 2`, mm.
    pub outlet_radius_mm: f64,
    /// Rejilla de un álabe en marco canónico `[x, y, z]` en mm (eje Z).
    pub blade: Blade<'a>,
}

/// Métricas geométricas verificadas del sólido CAD construido.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImpellerMetrics {
    pub diameter_mm: f64,
    pub bore_diameter_mm: f64,
    pub z_min_mm: f64,
    pub z_max_mm: f64,
    pub volume_mm3: f64,
    pub face_count: usize,
    pub edge_count: usize,
}

/// Tiempos separados de construcción y teselado para registro de pruebas.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BuildTimings {
    pub cad_build_ms: f64,
    pub tessellate_ms: f64,
}

/// Malla de pantalla teselada por cara con aristas CAD e identidad semántica.
#[derive(Clone, Debug)]
pub struct DisplayMesh {
    /// Posiciones `[x, y, z]` en mm (eje del rodete en Z).
    pub positions: Vec<[f32; 3]>,
    /// Normales unitarias por vértice.
    pub normals: Vec<[f32; 3]>,
    /// Triángulos indexados.
    pub triangles: Vec<[u32; 3]>,
    /// Índice de cara B-Rep para cada triángulo.
    pub tri_face: Vec<u32>,
    /// Grupo semántico estable de cada cara B-Rep (`face_groups[face_index]`).
    pub face_groups: Vec<FaceGroup>,
    /// Polilíneas de aristas CAD visibles (excluyendo costuras lisas internas).
    pub edges: Vec<EdgePolyline>,
    /// Segmentos de isocurvas paramétricas recortadas sobre cada cara B-Rep.
    pub isocurves: Vec<IsocurveSegment>,
    /// Caja envolvente `[min, max]` en mm.
    pub bounds: [[f32; 3]; 2],
    /// Calidad usada para esta teselación.
    pub quality: DisplayQuality,
    /// Tiempo de teselado en milisegundos.
    pub tessellate_ms: f64,
}

/// Polilínea de una arista CAD junto a las caras que delimita.
#[derive(Clone, Debug)]
pub struct EdgePolyline {
    pub points: Vec<[f32; 3]>,
    pub faces: Vec<u32>,
    pub groups: Vec<FaceGroup>,
}

/// Segmento de isocurva de superficie recortado exactamente al contorno de su cara B-Rep.
#[derive(Clone, Copy, Debug)]
pub struct IsocurveSegment {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub group: FaceGroup,
}

/// Especificación de empalme CAD de radio constante en la raíz de los álabes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RootFilletSpec {
    /// Radio constante del empalme en mm (`<= 0.0` desactiva el empalme).
    pub radius_mm: f64,
    /// Aplicar empalme en la unión álabe ↔ cubo.
    pub hub: bool,
    /// Aplicar empalme en la unión álabe ↔ corona.
    pub shroud: bool,
}

impl Default for RootFilletSpec {
    fn default() -> Self {
        Self {
            radius_mm: 0.0,
            hub: true,
            shroud: true,
        }
    }
}

impl RootFilletSpec {
    #[must_use]
    pub fn is_active(self) -> bool {
        self.radius_mm.is_finite() && self.radius_mm > 0.05 && (self.hub || self.shroud)
    }
}

/// Informe geométrico verificado del empalme de raíz (primero en un paso y luego en todo el rodete).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RootFilletReport {
    pub requested_radius_mm: f64,
    /// Radio medio medido sobre las caras del empalme en el primer paso.
    pub measured_radius_mm: f64,
    /// Error máximo de tangencia G1 (grados) entre el empalme y sus caras adyacentes.
    pub max_tangency_deg: f64,
    /// Holgura mínima (mm) desde las caras del empalme hasta el álabe vecino.
    pub min_neighbor_clearance_mm: f64,
    /// Garganta mínima entre álabes vecinos antes del empalme (mm).
    pub throat_before_mm: f64,
    /// Garganta mínima entre álabes vecinos después del empalme (mm).
    pub throat_after_mm: f64,
    /// Número total de caras B-Rep de empalme construidas en el sólido final.
    pub fillet_face_count: usize,
    /// Número de álabes empalmados en el sólido final.
    pub blades_filleted: u32,
    /// Tiempo de construcción de los empalmes en ms.
    pub fillet_build_ms: f64,
}

/// Instantánea `Send + Sync` del B-Rep construido, lista para reteselar a otra
/// calidad visual (`Baja` / `Normal` / `Alta`) sin repetir las booleanas CAD.
#[derive(Clone)]
pub struct TessSource {
    record: solidcore_record::brep::Brep,
    face_groups: Vec<FaceGroup>,
    blade_count: u32,
    metrics: ImpellerMetrics,
    cad_build_ms: f64,
    root_fillet: Option<RootFilletReport>,
}

impl TessSource {
    #[must_use]
    pub const fn metrics(&self) -> ImpellerMetrics {
        self.metrics
    }

    #[must_use]
    pub const fn blade_count(&self) -> u32 {
        self.blade_count
    }

    #[must_use]
    pub const fn cad_build_ms(&self) -> f64 {
        self.cad_build_ms
    }

    #[must_use]
    pub const fn root_fillet(&self) -> Option<RootFilletReport> {
        self.root_fillet
    }

    /// Retesela el sólido a la calidad de pantalla pedida sin reconstruir el CAD.
    pub fn tessellate(&self, quality: DisplayQuality) -> Result<DisplayMesh, CadError> {
        tessellate_record(&self.record, &self.face_groups, self.metrics, quality)
    }
}

/// Impulsor sólido construido en SolidCore, listo para teselar o exportar.
pub struct ImpellerSolid {
    body: Body,
    record: solidcore_record::brep::Brep,
    face_groups: Vec<FaceGroup>,
    blade_count: u32,
    metrics: ImpellerMetrics,
    cad_build_ms: f64,
    root_fillet: Option<RootFilletReport>,
}

impl ImpellerSolid {
    /// Construye el sólido completo del impulsor conservando la identidad de cada cara.
    pub fn build(input: &ImpellerInput<'_>) -> Result<Self, CadError> {
        validate_input(input)?;
        let start = Instant::now();

        let blade_body = build_blade(&input.blade, input.outlet_radius_mm)?;
        // Calculamos el acimut óptimo de costura periódica del canal para mantener el álabe 1
        // libre de costuras y maximizar la distancia angular a todos los bordes de ataque y
        // salida de los Z álabes (evitando vértices de costura junto a esquinas de empalme).
        let primary_seam = optimal_channel_seam_rad(&input.blade);
        let fallback_seams = [primary_seam, -0.37_f64, 0.37_f64, 1.13_f64];
        let mut last_err = None;
        let mut body_opt = None;
        for seam in fallback_seams {
            match build_impeller_body(input, &blade_body, seam) {
                Ok(b) => {
                    body_opt = Some(b);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        let body = match body_opt {
            Some(b) => b,
            None => return Err(last_err.expect("error de construcción")),
        };

        let (record, order) = stage("extraer registro B-Rep", body.to_record())?;
        let le_azimuth = optimal_le_azimuth_rad(&input.blade);
        let mut face_groups = {
            let guard = body.kernel();
            order
                .faces
                .iter()
                .map(|&face_id| read_face_group(&guard, face_id))
                .collect::<Vec<_>>()
        };
        if face_groups.iter().any(|g| {
            matches!(
                g,
                FaceGroup::Blade {
                    index: 0,
                    part: BladePart::LeadingCap
                }
            )
        }) {
            let mut guard = body.kernel();
            for (face_idx, &face_id) in order.faces.iter().enumerate() {
                if matches!(
                    face_groups[face_idx],
                    FaceGroup::Blade {
                        index: 0,
                        part: BladePart::LeadingCap
                    }
                ) && let Some(theta) = face_azimuth_rad(&record, face_idx)
                {
                    let idx = nearest_blade_index(theta, le_azimuth, input.blade.count);
                    let group = FaceGroup::Blade {
                        index: idx,
                        part: BladePart::LeadingCap,
                    };
                    face_groups[face_idx] = group;
                    let _ = tag_face(&mut guard, face_id, group);
                }
            }
        }

        let (lo, hi) = stage("calcular caja envolvente CAD", body.bounds())?;
        let volume_mm3 = stage("calcular volumen CAD", body.volume(1e-4))?;
        let diameter_mm = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        let bore_diameter_mm = infer_bore_diameter_mm(&input.hub);
        let cad_build_ms = start.elapsed().as_secs_f64() * 1000.0;

        let metrics = ImpellerMetrics {
            diameter_mm,
            bore_diameter_mm,
            z_min_mm: lo[2],
            z_max_mm: hi[2],
            volume_mm3,
            face_count: record.faces.len(),
            edge_count: record.edges.len(),
        };

        Ok(Self {
            body,
            record,
            face_groups,
            blade_count: input.blade.count,
            metrics,
            cad_build_ms,
            root_fillet: None,
        })
    }

    /// Construye un rodete abierto (Barske, Axial o Inductor) uniendo un cubo cilíndrico
    /// (o disco trasero) con `blade.count` copias del álabe B-Spline y recortando el
    /// diámetro exterior exacto `2 * outlet_radius_mm`.
    pub fn build_open_rotor(input: &OpenRotorInput<'_>) -> Result<Self, CadError> {
        validate_open_rotor_input(input)?;
        let start = Instant::now();

        let blade_body = build_blade(&input.blade, input.outlet_radius_mm)?;
        let primary_seam = optimal_channel_seam_rad(&input.blade);
        let fallback_seams = [primary_seam, -0.37_f64, 0.37_f64, 1.13_f64];
        let mut last_err = None;
        let mut body_opt = None;
        for seam in fallback_seams {
            match build_open_rotor_body(input, &blade_body, seam) {
                Ok(b) => {
                    body_opt = Some(b);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        let body = match body_opt {
            Some(b) => b,
            None => return Err(last_err.expect("error de construcción de rodete abierto")),
        };

        let (record, order) = stage("extraer registro B-Rep", body.to_record())?;
        let le_azimuth = optimal_le_azimuth_rad(&input.blade);
        let mut face_groups = {
            let guard = body.kernel();
            order
                .faces
                .iter()
                .map(|&face_id| read_face_group(&guard, face_id))
                .collect::<Vec<_>>()
        };
        if face_groups.iter().any(|g| {
            matches!(
                g,
                FaceGroup::Blade {
                    index: 0,
                    part: BladePart::LeadingCap
                }
            )
        }) {
            let mut guard = body.kernel();
            for (face_idx, &face_id) in order.faces.iter().enumerate() {
                if matches!(
                    face_groups[face_idx],
                    FaceGroup::Blade {
                        index: 0,
                        part: BladePart::LeadingCap
                    }
                ) && let Some(theta) = face_azimuth_rad(&record, face_idx)
                {
                    let idx = nearest_blade_index(theta, le_azimuth, input.blade.count);
                    let group = FaceGroup::Blade {
                        index: idx,
                        part: BladePart::LeadingCap,
                    };
                    face_groups[face_idx] = group;
                    let _ = tag_face(&mut guard, face_id, group);
                }
            }
        }

        let (lo, hi) = stage("calcular caja envolvente CAD", body.bounds())?;
        let volume_mm3 = stage("calcular volumen CAD", body.volume(1e-4))?;
        let diameter_mm = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        let cad_build_ms = start.elapsed().as_secs_f64() * 1000.0;

        let metrics = ImpellerMetrics {
            diameter_mm,
            bore_diameter_mm: 0.0,
            z_min_mm: lo[2],
            z_max_mm: hi[2],
            volume_mm3,
            face_count: record.faces.len(),
            edge_count: record.edges.len(),
        };

        Ok(Self {
            body,
            record,
            face_groups,
            blade_count: input.blade.count,
            metrics,
            cad_build_ms,
            root_fillet: None,
        })
    }

    /// Métricas geométricas del sólido CAD.
    #[must_use]
    pub const fn metrics(&self) -> ImpellerMetrics {
        self.metrics
    }

    /// Informe del empalme de raíz si fue aplicado y validado.
    #[must_use]
    pub const fn root_fillet(&self) -> Option<RootFilletReport> {
        self.root_fillet
    }

    /// Número de álabes del impulsor.
    #[must_use]
    pub const fn blade_count(&self) -> u32 {
        self.blade_count
    }

    /// Tiempo de construcción CAD en milisegundos.
    #[must_use]
    pub const fn cad_build_ms(&self) -> f64 {
        self.cad_build_ms
    }

    /// Identidad semántica de cada cara B-Rep en el orden del registro.
    #[must_use]
    pub fn face_groups(&self) -> &[FaceGroup] {
        &self.face_groups
    }

    /// Devuelve `(BladePart, (deg_u, deg_v), (n_u, n_v))` para cada cara de presión o succión spline del B-Rep.
    #[must_use]
    pub fn blade_flank_uv_degrees(&self) -> Vec<BladeFlankUvDegrees> {
        self.record
            .faces
            .iter()
            .zip(&self.face_groups)
            .filter_map(|(face, group)| {
                let FaceGroup::Blade {
                    part: part @ (BladePart::Pressure | BladePart::Suction),
                    ..
                } = *group
                else {
                    return None;
                };
                let surf = face.nurbs.as_ref().unwrap_or(&face.surface);
                match surf {
                    Surface::Spline {
                        u_knots,
                        v_knots,
                        points,
                    } => {
                        let n_u = points.len();
                        let n_v = points.first()?.len();
                        let deg_u = u_knots.len().saturating_sub(n_u + 1);
                        let deg_v = v_knots.len().saturating_sub(n_v + 1);
                        Some((part, (deg_u, deg_v), (n_u, n_v)))
                    }
                    Surface::RationalSpline {
                        u_knots,
                        v_knots,
                        homogeneous,
                    } => {
                        let n_u = homogeneous.len();
                        let n_v = homogeneous.first()?.len();
                        let deg_u = u_knots.len().saturating_sub(n_u + 1);
                        let deg_v = v_knots.len().saturating_sub(n_v + 1);
                        Some((part, (deg_u, deg_v), (n_u, n_v)))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    /// Extrae una fuente `Send + Sync` para reteselar en distintas calidades visuales
    /// sin reconstruir el sólido CAD.
    #[must_use]
    pub fn tess_source(&self) -> TessSource {
        TessSource {
            record: self.record.clone(),
            face_groups: self.face_groups.clone(),
            blade_count: self.blade_count,
            metrics: self.metrics,
            cad_build_ms: self.cad_build_ms,
            root_fillet: self.root_fillet,
        }
    }

    /// Construye empalmes de raíz de radio constante en dos fases:
    /// 1) Construye y valida radio, tangencia, holgura con el álabe vecino y garganta en el
    ///    primer paso (álabe 1);
    /// 2) Si supera la validación (y `all_blades` es `true`), repite el empalme en los álabes
    ///    restantes `2..=Z`, etiquetando todas sus caras como `BladePart::RootFillet`.
    pub fn with_root_fillet(
        &self,
        spec: RootFilletSpec,
        all_blades: bool,
    ) -> Result<Self, CadError> {
        if !spec.is_active() {
            return Err(CadError::InvalidInput(
                "el radio del empalme de raíz debe ser positivo y activar cubo o corona".into(),
            ));
        }
        let start = Instant::now();

        // Medición de garganta de referencia sobre el sólido sin empalmes (misma calidad que Fase 1).
        let base_mesh = self.tessellate(DisplayQuality::Normal)?;
        let throat_before_mm = measure_passage_throat_mm(&base_mesh, 1, self.blade_count);

        // Fase 1: empalme en el primer paso (álabe 1), aprendiendo la estrategia óptima por pared.
        let candidate = stage("copiar sólido para empalme", self.body.copy())?;
        let mut strategies = WallStrategies::default();
        let made_b1 = blend_blade_roots(&candidate, 1, spec, &mut strategies)?;
        if made_b1 == 0 {
            return Err(CadError::Stage {
                stage: "empalme de raíz (un paso)",
                message: "SolidCore no generó caras de empalme en el álabe 1".into(),
            });
        }

        // Validación en un paso: radio, tangencia, cobertura de ambos lados, holgura y garganta.
        let single_solid = self.rebuild_with_body(candidate, None)?;
        let single_mesh = single_solid.tessellate(DisplayQuality::Normal)?;
        let validation = validate_single_passage_fillet(
            &single_mesh,
            1,
            self.blade_count,
            spec,
            throat_before_mm,
        )?;

        // Fase 2: repetir en el resto del rodete si se solicitó y el primer paso validó.
        // Aplicamos el empalme in situ en los álabes 2..=Z sin transformar ni perturbar
        // los polos NURBS del cuerpo, reutilizando la estrategia aprendida en la Fase 1.
        let final_body = single_solid.body;
        let mut blades_filleted = 1u32;
        if all_blades && self.blade_count > 1 {
            for blade_idx in 2..=self.blade_count {
                let count = blend_blade_roots(&final_body, blade_idx, spec, &mut strategies)?;
                if count > 0 {
                    blades_filleted += 1;
                }
            }
        }

        let fillet_build_ms = start.elapsed().as_secs_f64() * 1000.0;
        let mut built = self.rebuild_with_body(final_body, None)?;
        let fillet_face_count = built
            .face_groups
            .iter()
            .filter(|g| {
                matches!(
                    g,
                    FaceGroup::Blade {
                        part: BladePart::RootFillet,
                        ..
                    }
                )
            })
            .count();

        built.root_fillet = Some(RootFilletReport {
            requested_radius_mm: spec.radius_mm,
            measured_radius_mm: validation.measured_radius_mm,
            max_tangency_deg: validation.max_tangency_deg,
            min_neighbor_clearance_mm: validation.min_neighbor_clearance_mm,
            throat_before_mm,
            throat_after_mm: validation.throat_after_mm,
            fillet_face_count,
            blades_filleted,
            fillet_build_ms,
        });
        Ok(built)
    }

    fn rebuild_with_body(
        &self,
        body: Body,
        root_fillet: Option<RootFilletReport>,
    ) -> Result<Self, CadError> {
        let (record, order) = stage("extraer registro B-Rep tras empalme", body.to_record())?;
        let face_groups = {
            let guard = body.kernel();
            order
                .faces
                .iter()
                .map(|&face_id| read_face_group(&guard, face_id))
                .collect::<Vec<_>>()
        };
        let (lo, hi) = stage("calcular caja envolvente tras empalme", body.bounds())?;
        let diameter_mm = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        let prelim_metrics = ImpellerMetrics {
            diameter_mm,
            bore_diameter_mm: self.metrics.bore_diameter_mm,
            z_min_mm: lo[2],
            z_max_mm: hi[2],
            volume_mm3: self.metrics.volume_mm3,
            face_count: record.faces.len(),
            edge_count: record.edges.len(),
        };
        let volume_mm3 = match body.volume(1e-4).or_else(|_| body.volume(1e-2)) {
            Ok(v) if v.is_finite() && v > 0.0 => v,
            _ => tessellate_record(
                &record,
                &face_groups,
                prelim_metrics,
                DisplayQuality::Coarse,
            )
            .map(|m| closed_mesh_volume_mm3(&m))
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(self.metrics.volume_mm3),
        };
        let metrics = ImpellerMetrics {
            volume_mm3,
            ..prelim_metrics
        };
        Ok(Self {
            body,
            record,
            face_groups,
            blade_count: self.blade_count,
            metrics,
            cad_build_ms: self.cad_build_ms,
            root_fillet,
        })
    }

    /// Tesela el sólido con `solidcore-tess` conservando identificadores por cara, aristas e isocurvas.
    pub fn tessellate(&self, quality: DisplayQuality) -> Result<DisplayMesh, CadError> {
        tessellate_record(&self.record, &self.face_groups, self.metrics, quality)
    }

    /// Exporta el sólido completo a STEP AP242.
    pub fn write_step(&self, name: &str, path: &Path) -> Result<(), CadError> {
        let text = stage(
            "escribir STEP AP242",
            solidcore_bodies(&[(name, &self.body)], &Header::default()),
        )?;
        std::fs::write(path, text)?;
        Ok(())
    }
}

fn tessellate_record(
    record: &solidcore_record::brep::Brep,
    face_groups: &[FaceGroup],
    metrics: ImpellerMetrics,
    quality: DisplayQuality,
) -> Result<DisplayMesh, CadError> {
    let start = Instant::now();
    let dx = metrics.diameter_mm;
    let dz = (metrics.z_max_mm - metrics.z_min_mm).max(1.0);
    let diagonal = (dx * dx + dx * dx + dz * dz).sqrt().max(1.0);
    let tolerance = match quality {
        DisplayQuality::Coarse => MeshTolerance::display((diagonal * 2.5e-3).max(5e-3)),
        DisplayQuality::Normal => MeshTolerance::display_of(diagonal),
        DisplayQuality::Fine => MeshTolerance {
            chord: (diagonal * 4e-4).max(1e-3),
            angle: Some(DISPLAY_ANGLE * 0.5),
        },
    };
    let (plan, _stats) = stage(
        "planificar teselado",
        solidcore_tess::plan(record, &tolerance, diagonal),
    )?;
    let (mesh, _refused) = plan.evaluate();
    let tessellate_ms = start.elapsed().as_secs_f64() * 1000.0;

    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let positions: Vec<[f32; 3]> = mesh
        .positions
        .iter()
        .map(|p| {
            let q = [p.x as f32, p.y as f32, p.z as f32];
            for axis in 0..3 {
                min[axis] = min[axis].min(q[axis]);
                max[axis] = max[axis].max(q[axis]);
            }
            q
        })
        .collect();
    let normals: Vec<[f32; 3]> = mesh
        .normals
        .iter()
        .map(|n| [n.x as f32, n.y as f32, n.z as f32])
        .collect();

    // Ocultamos la costura paramétrica lisa (continuidad C¹/C², diedro < 12°) entre Presión y
    // Succión de un mismo álabe redondeado (Bézier/Elipse/Lineal) para no dibujar un filo negro
    // artificial sobre la nariz redondeada.
    let quant_pt = |p: [f32; 3]| -> (i64, i64, i64) {
        (
            (f64::from(p[0]) * 50.0).round() as i64,
            (f64::from(p[1]) * 50.0).round() as i64,
            (f64::from(p[2]) * 50.0).round() as i64,
        )
    };
    let mut face_vert_normals: std::collections::HashMap<u32, VertexNormals> =
        std::collections::HashMap::new();
    for (&tri, &f_idx) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let is_flank = matches!(
            face_groups.get(f_idx as usize),
            Some(FaceGroup::Blade {
                part: BladePart::Pressure | BladePart::Suction,
                ..
            })
        );
        if !is_flank {
            continue;
        }
        let map = face_vert_normals.entry(f_idx).or_default();
        for &vi in &tri {
            let p = positions[vi as usize];
            let n = normals[vi as usize];
            map.entry(quant_pt(p))
                .or_insert_with(|| normalize3([f64::from(n[0]), f64::from(n[1]), f64::from(n[2])]));
        }
    }

    let mut edges = Vec::new();
    for (edge_idx, polyline) in mesh.edges.iter().enumerate() {
        if !mesh.shaded_edge_visible(edge_idx) || polyline.len() < 2 {
            continue;
        }
        let faces = mesh.edge_faces.get(edge_idx).cloned().unwrap_or_default();
        let mut groups = Vec::new();
        for &face_id in &faces {
            if let Some(&group) = face_groups.get(face_id as usize)
                && !groups.contains(&group)
            {
                groups.push(group);
            }
        }
        let is_same_blade_ps_ss = faces.len() == 2
            && match (
                face_groups.get(faces[0] as usize),
                face_groups.get(faces[1] as usize),
            ) {
                (
                    Some(FaceGroup::Blade {
                        index: i0,
                        part: p0,
                    }),
                    Some(FaceGroup::Blade {
                        index: i1,
                        part: p1,
                    }),
                ) => {
                    i0 == i1
                        && matches!(
                            (p0, p1),
                            (BladePart::Pressure, BladePart::Suction)
                                | (BladePart::Suction, BladePart::Pressure)
                        )
                }
                _ => false,
            };
        if is_same_blade_ps_ss
            && let (Some(map_a), Some(map_b)) = (
                face_vert_normals.get(&faces[0]),
                face_vert_normals.get(&faces[1]),
            )
        {
            let mut matched = 0usize;
            let mut max_deg = 0.0_f64;
            for p in polyline {
                let key = quant_pt([p.x as f32, p.y as f32, p.z as f32]);
                if let (Some(na), Some(nb)) = (map_a.get(&key), map_b.get(&key)) {
                    let dot = (na[0] * nb[0] + na[1] * nb[1] + na[2] * nb[2]).clamp(-1.0, 1.0);
                    max_deg = max_deg.max(dot.acos().to_degrees());
                    matched += 1;
                }
            }
            if matched >= 2 && max_deg < 12.0 {
                continue;
            }
        }
        let points = polyline
            .iter()
            .map(|p| [p.x as f32, p.y as f32, p.z as f32])
            .collect();
        edges.push(EdgePolyline {
            points,
            faces,
            groups,
        });
    }

    let isocurves = extract_isocurves(
        &plan,
        &positions,
        &mesh.triangles,
        &mesh.tri_face,
        face_groups,
    );

    if !min[0].is_finite() {
        min = [0.0; 3];
        max = [0.0; 3];
    }

    Ok(DisplayMesh {
        positions,
        normals,
        triangles: mesh.triangles,
        tri_face: mesh.tri_face,
        face_groups: face_groups.to_vec(),
        edges,
        isocurves,
        bounds: [min, max],
        quality,
        tessellate_ms,
    })
}

/// Extrae isocurvas `(u = cte, v = cte)` recortadas exactamente a cada cara B-Rep
/// mediante intersección en los triángulos paramétricos del plan de teselado.
fn extract_isocurves(
    plan: &solidcore_tess::TessPlan,
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    tri_face: &[u32],
    face_groups: &[FaceGroup],
) -> Vec<IsocurveSegment> {
    // Agrupamos el rango de triángulos por cara en `mesh`.
    let mut face_ranges: std::collections::HashMap<u32, (usize, usize)> =
        std::collections::HashMap::new();
    let mut i = 0usize;
    while i < tri_face.len() {
        let f = tri_face[i];
        let start = i;
        while i < tri_face.len() && tri_face[i] == f {
            i += 1;
        }
        face_ranges.insert(f, (start, i));
    }

    let mut out = Vec::new();
    for fp in &plan.faces {
        if !fp.poles.is_empty() || fp.uv.is_empty() || fp.triangles.is_empty() {
            continue;
        }
        let Some(&(start, end)) = face_ranges.get(&fp.face) else {
            continue;
        };
        if end - start != fp.triangles.len() {
            continue;
        }
        let group = face_groups
            .get(fp.face as usize)
            .copied()
            .unwrap_or(FaceGroup::Unidentified);

        let mut u_min = f64::INFINITY;
        let mut u_max = f64::NEG_INFINITY;
        let mut v_min = f64::INFINITY;
        let mut v_max = f64::NEG_INFINITY;
        for &[u, v] in &fp.uv {
            u_min = u_min.min(u);
            u_max = u_max.max(u);
            v_min = v_min.min(v);
            v_max = v_max.max(v);
        }
        let du = u_max - u_min;
        let dv = v_max - v_min;
        if !(du.is_finite() && dv.is_finite()) || (du < 1e-6 && dv < 1e-6) {
            continue;
        }

        let divisions = if group.blade_index().is_some() { 6 } else { 5 };
        let u_levels: Vec<f64> = if du > 1e-6 {
            (1..divisions)
                .map(|k| u_min + du * (k as f64 / divisions as f64))
                .collect()
        } else {
            Vec::new()
        };
        let v_levels: Vec<f64> = if dv > 1e-6 {
            (1..divisions)
                .map(|k| v_min + dv * (k as f64 / divisions as f64))
                .collect()
        } else {
            Vec::new()
        };

        for (mesh_tri, plan_tri) in triangles[start..end].iter().zip(&fp.triangles) {
            let p = [
                positions[mesh_tri[0] as usize],
                positions[mesh_tri[1] as usize],
                positions[mesh_tri[2] as usize],
            ];
            let uv = [
                fp.uv[plan_tri[0] as usize],
                fp.uv[plan_tri[1] as usize],
                fp.uv[plan_tri[2] as usize],
            ];
            for &level in &u_levels {
                if let Some((a, b)) =
                    intersect_triangle_iso(p, [uv[0][0], uv[1][0], uv[2][0]], level)
                {
                    out.push(IsocurveSegment {
                        start: a,
                        end: b,
                        group,
                    });
                }
            }
            for &level in &v_levels {
                if let Some((a, b)) =
                    intersect_triangle_iso(p, [uv[0][1], uv[1][1], uv[2][1]], level)
                {
                    out.push(IsocurveSegment {
                        start: a,
                        end: b,
                        group,
                    });
                }
            }
        }
    }
    out
}

fn intersect_triangle_iso(
    p: [[f32; 3]; 3],
    val: [f64; 3],
    level: f64,
) -> Option<([f32; 3], [f32; 3])> {
    let mut hits = [[0.0_f32; 3]; 2];
    let mut count = 0usize;
    for (i, j) in [(0, 1), (1, 2), (2, 0)] {
        let a = val[i] - level;
        let b = val[j] - level;
        if (a <= 0.0 && b > 0.0) || (b <= 0.0 && a > 0.0) {
            let t = (a / (a - b)).clamp(0.0, 1.0) as f32;
            let pt = [
                p[i][0] + (p[j][0] - p[i][0]) * t,
                p[i][1] + (p[j][1] - p[i][1]) * t,
                p[i][2] + (p[j][2] - p[i][2]) * t,
            ];
            if count < 2 {
                hits[count] = pt;
                count += 1;
            }
        }
    }
    if count == 2 {
        let dx = hits[1][0] - hits[0][0];
        let dy = hits[1][1] - hits[0][1];
        let dz = hits[1][2] - hits[0][2];
        if dx * dx + dy * dy + dz * dz > 1e-6 {
            return Some((hits[0], hits[1]));
        }
    }
    None
}

fn stage<T, E: std::fmt::Display>(stage: &'static str, value: Result<T, E>) -> Result<T, CadError> {
    value.map_err(|error| CadError::Stage {
        stage,
        message: error.to_string(),
    })
}

fn validate_input(input: &ImpellerInput<'_>) -> Result<(), CadError> {
    if !(input.outlet_radius_mm.is_finite() && input.outlet_radius_mm > 0.0) {
        return Err(CadError::InvalidInput(
            "el radio de salida debe ser finito y positivo".into(),
        ));
    }
    for section in [input.hub, input.shroud] {
        if section.wall.len() < 2 || section.outer.len() < 2 {
            return Err(CadError::InvalidInput(
                "el perfil meridional requiere al menos dos puntos por contorno".into(),
            ));
        }
        if section
            .wall
            .iter()
            .chain(section.outer)
            .chain(section.inlet)
            .any(|&[z, r]| !z.is_finite() || !r.is_finite() || r < 0.0)
        {
            return Err(CadError::InvalidInput(
                "el perfil meridional contiene coordenadas inválidas".into(),
            ));
        }
    }
    let blade = input.blade;
    if blade.span < 2
        || blade.count == 0
        || blade.pressure.len() != blade.suction.len()
        || !blade.pressure.len().is_multiple_of(blade.span)
        || blade.pressure.len() / blade.span < 4
        || blade
            .pressure
            .iter()
            .chain(blade.suction)
            .flatten()
            .any(|v| !v.is_finite())
    {
        return Err(CadError::InvalidInput(
            "las rejillas del álabe no tienen dimensiones válidas".into(),
        ));
    }
    if let Some([a, b]) = input.leading_edge_cut
        && (!a[0].is_finite()
            || !a[1].is_finite()
            || !b[0].is_finite()
            || !b[1].is_finite()
            || a[1] <= 0.0
            || b[1] <= 0.0)
    {
        return Err(CadError::InvalidInput(
            "el recorte del borde de ataque 2D tiene coordenadas inválidas".into(),
        ));
    }
    Ok(())
}

fn validate_open_rotor_input(input: &OpenRotorInput<'_>) -> Result<(), CadError> {
    if !input.hub_z_min_mm.is_finite()
        || !input.hub_z_max_mm.is_finite()
        || input.hub_z_max_mm <= input.hub_z_min_mm + 1e-4
    {
        return Err(CadError::InvalidInput(
            "la longitud axial del cubo del rodete abierto debe ser positiva".into(),
        ));
    }
    if !input.hub_radius_mm.is_finite() || input.hub_radius_mm <= 0.0 {
        return Err(CadError::InvalidInput(
            "el radio del cubo del rodete abierto debe ser positivo".into(),
        ));
    }
    if !input.outlet_radius_mm.is_finite() || input.outlet_radius_mm <= 0.0 {
        return Err(CadError::InvalidInput(
            "el radio exterior del rodete abierto debe ser positivo".into(),
        ));
    }
    let blade = input.blade;
    if blade.span < 2
        || blade.count == 0
        || blade.pressure.len() != blade.suction.len()
        || !blade.pressure.len().is_multiple_of(blade.span)
        || blade.pressure.len() / blade.span < 4
        || blade
            .pressure
            .iter()
            .chain(blade.suction)
            .flatten()
            .any(|v| !v.is_finite())
    {
        return Err(CadError::InvalidInput(
            "las rejillas del álabe abierto no tienen dimensiones válidas".into(),
        ));
    }
    Ok(())
}

/// Elige el ángulo de costura periódica del canal (en el signo de `revolve_tagged`) que
/// mantiene el álabe 1 libre de costuras y maximiza la separación angular respecto a los
/// bordes de ataque y salida de todos los `Z` álabes.
fn optimal_channel_seam_rad(blade: &Blade<'_>) -> f64 {
    let span = blade.span.max(1);
    let stations = blade.pressure.len() / span;
    if stations < 2 || blade.count == 0 {
        return -0.37;
    }
    let angle_of = |p: Point| p[1].atan2(p[0]);
    let unwrap_row = |face: &[Point], col: usize| -> (f64, f64) {
        let start = angle_of(face[col]);
        let mut cur_acc = start;
        let mut prev = start;
        for st in 1..stations {
            let cur = angle_of(face[st * span + col]);
            let mut d = cur - prev;
            while d > std::f64::consts::PI {
                d -= TAU;
            }
            while d < -std::f64::consts::PI {
                d += TAU;
            }
            cur_acc += d;
            prev = cur;
        }
        (start, cur_acc)
    };
    let mid = span / 2;
    let (a, b) = unwrap_row(blade.pressure, mid);
    let lo = a.min(b);
    let hi = a.max(b);
    let wrap_span = hi - lo;
    let pitch = TAU / f64::from(blade.count);
    let ang_dist = |a: f64, b: f64| -> f64 {
        let d = (a - b).rem_euclid(TAU);
        d.min(TAU - d)
    };
    let in_blade1 = |theta: f64| -> bool {
        if wrap_span >= TAU - 0.15 {
            return false;
        }
        let rel = (theta - lo).rem_euclid(TAU);
        rel <= wrap_span + 0.08 || rel >= TAU - 0.08
    };
    let contains_blade = |theta: f64, offset: f64| -> bool {
        if wrap_span >= TAU - 0.05 {
            return true;
        }
        let rel = (theta - (lo + offset)).rem_euclid(TAU);
        rel <= wrap_span
    };

    // Cuando existe un corredor que parte <= 1 álabe (rodetes axiales/semiaxiales o de poco
    // envolvimiento), priorizamos ese corredor mínimo con holgura segura (>= 0,07 rad) en el
    // hueco inmediatamente anterior al álabe 1 para que el único cruce caiga al ~50 % de la
    // cuerda. En rodetes radiales muy envueltos donde >= 2 álabes cruzan inevitablemente
    // cualquier meridiano, maximizamos la holgura mínima a todas las entradas y salidas.
    let mut best_few_seam: Option<(u32, bool, f64, f64)> = None;
    let mut best_clear_seam = -0.37_f64;
    let mut best_clear_score = -1.0_f64;
    for step in 0..360 {
        let seam = -TAU * (step as f64) / 360.0;
        let seam_world = seam.rem_euclid(TAU);
        if in_blade1(seam_world) {
            continue;
        }
        let mut splits = 0u32;
        let mut min_clear = TAU;
        for k in 0..blade.count {
            let offset = f64::from(k) * pitch;
            if contains_blade(seam_world, offset) {
                splits += 1;
            }
            let k_lo = (lo + offset).rem_euclid(TAU);
            let k_hi = (hi + offset).rem_euclid(TAU);
            min_clear = min_clear.min(ang_dist(seam_world, k_lo));
            min_clear = min_clear.min(ang_dist(seam_world, k_hi));
        }
        if min_clear > best_clear_score {
            best_clear_score = min_clear;
            best_clear_seam = seam;
        }
        if splits <= 1 && min_clear >= 0.07 {
            let in_first_gap = seam.abs() <= pitch;
            let better = match best_few_seam {
                None => true,
                Some((bs, bf, bc, _)) => {
                    splits < bs
                        || (splits == bs
                            && ((in_first_gap && !bf) || (in_first_gap == bf && min_clear > bc)))
                }
            };
            if better {
                best_few_seam = Some((splits, in_first_gap, min_clear, seam));
            }
        }
    }
    best_few_seam.map_or(best_clear_seam, |(_, _, _, s)| s)
}

fn infer_bore_diameter_mm(hub: &Section<'_>) -> f64 {
    let min_r = hub
        .inlet
        .iter()
        .chain(hub.outer.first())
        .chain(hub.wall.first())
        .map(|p| p[1])
        .fold(f64::INFINITY, f64::min);
    if min_r.is_finite() && min_r > 0.0 {
        2.0 * min_r
    } else {
        0.0
    }
}

fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot((a[1] - b[1]).hypot(a[2] - b[2]))
}

fn line(start: Point, end: Point) -> Curve {
    Curve::Line { start, end }
}

fn spline_with_tangents(
    points: &[Point],
    params: Option<&[f64]>,
    end_tangents: Option<[Point; 2]>,
) -> Result<Curve, CadError> {
    let pts: Vec<_> = points.iter().map(|&[x, y, z]| Vec3::new(x, y, z)).collect();
    let vecs: Vec<Vec3> = match end_tangents {
        Some([start, end]) => vec![
            Vec3::new(start[0], start[1], start[2]),
            Vec3::new(end[0], end[1], end[2]),
        ],
        None => Vec::new(),
    };
    let curve = stage(
        "interpolar spline",
        BSplineCurve::create_interpolating_curve_with_params(
            ParamMethod::ChordLength,
            3,
            (pts.len() - 1).min(3),
            &pts,
            &vecs,
            None,
            false,
            params,
        ),
    )?;
    let curve = solidcore::curve::curve::Curve::from(curve);
    let record = stage(
        "extraer registro de curva",
        solidcore::curve::from_parameters::record_of(
            &Kernel::default(),
            &curve,
            &curve.natural_interval(),
        ),
    )?;
    solidcore_convert::record_curve(record.nurbs.unwrap_or(record.curve)).map_err(|e| {
        CadError::Stage {
            stage: "convertir curva",
            message: format!("{e:?}"),
        }
    })
}

fn spline(points: &[Point], params: Option<&[f64]>) -> Result<Curve, CadError> {
    spline_with_tangents(points, params, None)
}

fn poles(
    points: &[Point],
    params: &[f64],
    end_tangents: Option<[Point; 2]>,
) -> Result<(Vec<f64>, Vec<Point>), CadError> {
    // Superficie reglada exacta (grado 1 en dirección de span) cuando hay 2 spans sin tangentes.
    if points.len() == 2 && end_tangents.is_none() {
        return Ok((vec![0.0, 0.0, 1.0, 1.0], points.to_vec()));
    }
    let Curve::Spline { knots, points } = spline_with_tangents(points, Some(params), end_tangents)?
    else {
        return Err(CadError::Stage {
            stage: "interpolar spline",
            message: "SolidCore devolvió una curva distinta de la spline interpolante".into(),
        });
    };
    Ok((knots, points))
}

fn normalized_steps(steps: impl Iterator<Item = f64>) -> Result<Vec<f64>, CadError> {
    let mut positions = vec![0.0];
    for step in steps {
        if !step.is_finite() || step <= 1e-10 {
            return Err(CadError::InvalidInput(
                "hay estaciones consecutivas coincidentes en el álabe".into(),
            ));
        }
        positions.push(positions.last().copied().unwrap_or(0.0) + step);
    }
    let total = positions.last().copied().unwrap_or(0.0);
    if total <= 0.0 {
        return Err(CadError::InvalidInput(
            "falta desarrollo en la rejilla del álabe".into(),
        ));
    }
    for p in &mut positions {
        *p /= total;
    }
    Ok(positions)
}

struct Net {
    chord_knots: Vec<f64>,
    span_knots: Vec<f64>,
    points: Vec<Vec<Point>>,
}

fn net(
    face: &[Point],
    span: &[f64],
    chord: &[f64],
    column_tangents: Option<&[[Point; 2]]>,
) -> Result<Net, CadError> {
    let columns = (0..span.len())
        .map(|i| {
            let tangents = column_tangents.map(|t| t[i]);
            poles(
                &face
                    .iter()
                    .skip(i)
                    .step_by(span.len())
                    .copied()
                    .collect::<Vec<_>>(),
                chord,
                tangents,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let rows = (0..columns[0].1.len())
        .map(|i| {
            poles(
                &columns.iter().map(|column| column.1[i]).collect::<Vec<_>>(),
                span,
                None,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Net {
        chord_knots: columns[0].0.clone(),
        span_knots: rows[0].0.clone(),
        points: rows.into_iter().map(|row| row.1).collect(),
    })
}

fn skin(u_knots: Vec<f64>, v_knots: Vec<f64>, points: Vec<Vec<Point>>) -> Surface {
    Surface::Spline {
        u_knots,
        v_knots,
        points,
    }
}

fn cap(knots: &[f64], a: &[Point], b: &[Point]) -> Option<Surface> {
    if a.iter().zip(b).all(|(&p, &q)| distance(p, q) <= 1e-7) {
        return None;
    }
    let points = a.iter().zip(b).map(|(&p, &q)| vec![p, q]).collect();
    Some(skin(knots.to_vec(), vec![0.0, 0.0, 1.0, 1.0], points))
}

/// Inserta el nudo `u_split` hasta multiplicidad `degree` (algoritmo exacto de Boehm)
/// y divide la B-spline cúbica continua en dos sub-curvas idénticas a la original:
/// izquierda (invertida para empezar en `u_split`) y derecha (empezando en `u_split`),
/// ambas normalizadas en `[0, 1]`.
fn split_bspline_at(
    mut knots: Vec<f64>,
    mut pts: Vec<Point>,
    u_split: f64,
) -> Result<(SplinePoles, SplinePoles), CadError> {
    let degree = knots
        .len()
        .checked_sub(pts.len() + 1)
        .filter(|&d| d >= 1)
        .ok_or_else(|| CadError::Stage {
            stage: "dividir spline de nariz",
            message: "vector de nudos inválido".into(),
        })?;
    let mult = knots
        .iter()
        .filter(|&&k| (k - u_split).abs() <= 1e-12)
        .count();
    let inserts = degree.saturating_sub(mult);
    for _ in 0..inserts {
        let mut k = degree;
        while k + 1 < pts.len() && knots[k + 1] <= u_split + 1e-12 {
            k += 1;
        }
        let mut next_pts = Vec::with_capacity(pts.len() + 1);
        for i in 0..=pts.len() {
            if i <= k - degree {
                next_pts.push(pts[i]);
            } else if i <= k {
                let denom = knots[i + degree] - knots[i];
                let alpha = if denom.abs() > 1e-15 {
                    ((u_split - knots[i]) / denom).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let a = pts[i - 1];
                let b = pts[i];
                next_pts.push([
                    (1.0 - alpha) * a[0] + alpha * b[0],
                    (1.0 - alpha) * a[1] + alpha * b[1],
                    (1.0 - alpha) * a[2] + alpha * b[2],
                ]);
            } else {
                next_pts.push(pts[i - 1]);
            }
        }
        knots.insert(k + 1, u_split);
        pts = next_pts;
    }

    let first = knots
        .iter()
        .position(|&k| (k - u_split).abs() <= 1e-12)
        .ok_or_else(|| CadError::Stage {
            stage: "dividir spline de nariz",
            message: "no se encontró el nudo de división".into(),
        })?;
    let u_min = knots[0];
    let u_max = *knots.last().unwrap();

    // Mitad izquierda: `[u_min, u_split]` invertida para arrancar en `u_split` (punta de ataque).
    let mut left_pts = pts[..first].to_vec();
    left_pts.reverse();
    let mut left_raw = Vec::with_capacity(first + degree + 1);
    left_raw.extend_from_slice(&knots[..first + degree]);
    left_raw.push(u_split);
    let left_span = (u_split - u_min).max(1e-12);
    let left_knots: Vec<f64> = left_raw
        .into_iter()
        .rev()
        .map(|k| ((u_split - k) / left_span).clamp(0.0, 1.0))
        .collect();

    // Mitad derecha: `[u_split, u_max]` arrancando en `u_split` (punta de ataque).
    let right_pts = pts[first - 1..].to_vec();
    let mut right_raw = Vec::with_capacity(knots.len() - first + 1);
    right_raw.push(u_split);
    right_raw.extend_from_slice(&knots[first..]);
    let right_span = (u_max - u_split).max(1e-12);
    let right_knots: Vec<f64> = right_raw
        .into_iter()
        .map(|k| ((k - u_split) / right_span).clamp(0.0, 1.0))
        .collect();

    Ok(((left_knots, left_pts), (right_knots, right_pts)))
}

fn build_blade(blade: &Blade<'_>, outlet_radius_mm: f64) -> Result<Body, CadError> {
    let span = blade.span;
    let stations = blade.pressure.len() / span;

    let chord = normalized_steps((1..stations).map(|i| {
        (0..span)
            .map(|j| {
                let (a, b) = ((i - 1) * span + j, i * span + j);
                distance(blade.pressure[a], blade.pressure[b])
                    + distance(blade.suction[a], blade.suction[b])
            })
            .sum::<f64>()
    }))?;
    let span_params = normalized_steps((1..span).map(|j| {
        (0..stations)
            .map(|i| {
                let a = i * span + j;
                distance(blade.pressure[a - 1], blade.pressure[a])
                    + distance(blade.suction[a - 1], blade.suction[a])
            })
            .sum::<f64>()
    }))?;

    // Cuando el borde de ataque está redondeado (Bézier, Elipse o Lineal), presión y succión
    // comparten la línea de punta (`distance <= 1e-4 mm`). Ajustamos una única B-spline cúbica
    // continua C² que rodea la nariz desde salida de presión hasta salida de succión, y la
    // dividimos exactamente en u = 0,5 mediante inserción de nudos de Boehm:
    //  - Presión y Succión conservan identidad separada y misma parametrización;
    //  - En la nariz tienen tangencia exacta C² (0,000° de quiebre, sin filo ni arista viva);
    //  - Las tapas extremas cierran limpiamente sin parches degenerados.
    let rounded_le =
        stations >= 4 && (0..span).all(|j| distance(blade.pressure[j], blade.suction[j]) <= 1e-4);

    let (p, s) = if rounded_le {
        let wrap_len = 2 * stations - 1;
        let mut wrap_u = Vec::with_capacity(wrap_len);
        for i in (0..stations).rev() {
            wrap_u.push(0.5 * (1.0 - chord[i]));
        }
        for &position in &chord[1..stations] {
            wrap_u.push(0.5 * (1.0 + position));
        }

        let mut p_cols: Vec<(Vec<f64>, Vec<Point>)> = Vec::with_capacity(span);
        let mut s_cols: Vec<(Vec<f64>, Vec<Point>)> = Vec::with_capacity(span);
        for j in 0..span {
            let mut col = Vec::with_capacity(wrap_len);
            for i in (0..stations).rev() {
                col.push(blade.pressure[i * span + j]);
            }
            for i in 1..stations {
                col.push(blade.suction[i * span + j]);
            }
            let (w_knots, w_pts) = poles(&col, &wrap_u, None)?;
            let (left, right) = split_bspline_at(w_knots, w_pts, 0.5)?;
            p_cols.push(left);
            s_cols.push(right);
        }

        let skin_net = |cols: &[(Vec<f64>, Vec<Point>)]| -> Result<Net, CadError> {
            let rows = (0..cols[0].1.len())
                .map(|i| {
                    poles(
                        &cols.iter().map(|c| c.1[i]).collect::<Vec<_>>(),
                        &span_params,
                        None,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Net {
                chord_knots: cols[0].0.clone(),
                span_knots: rows[0].0.clone(),
                points: rows.into_iter().map(|r| r.1).collect(),
            })
        };
        (skin_net(&p_cols)?, skin_net(&s_cols)?)
    } else {
        (
            net(blade.pressure, &span_params, &chord, None)?,
            net(blade.suction, &span_params, &chord, None)?,
        )
    };

    let mut tagged_surfaces: Vec<(Surface, FaceGroup)> = vec![
        (
            skin(
                p.chord_knots.clone(),
                p.span_knots.clone(),
                p.points.clone(),
            ),
            FaceGroup::Blade {
                index: 0,
                part: BladePart::Pressure,
            },
        ),
        (
            skin(
                s.chord_knots.clone(),
                s.span_knots.clone(),
                s.points.clone(),
            ),
            FaceGroup::Blade {
                index: 0,
                part: BladePart::Suction,
            },
        ),
    ];

    if let Some(lead) = cap(&p.span_knots, &p.points[0], &s.points[0]) {
        tagged_surfaces.push((
            lead,
            FaceGroup::Blade {
                index: 0,
                part: BladePart::LeadingCap,
            },
        ));
    }
    if let Some(trail) = cap(
        &p.span_knots,
        p.points.last().expect("al menos una fila"),
        s.points.last().expect("al menos una fila"),
    ) {
        tagged_surfaces.push((
            trail,
            FaceGroup::Blade {
                index: 0,
                part: BladePart::TrailingCap,
            },
        ));
    }
    for column in [0, p.points[0].len() - 1] {
        let edge = |n: &Net| n.points.iter().map(|row| row[column]).collect::<Vec<_>>();
        if let Some(end_cap) = cap(&p.chord_knots, &edge(&p), &edge(&s)) {
            tagged_surfaces.push((end_cap, FaceGroup::Unidentified));
        }
    }

    let mut kernel = Kernel::default();
    let mut shell = stage(
        "inicializar brep del álabe",
        solidcore::topology::brep::p3::new_brep(
            &mut kernel,
            outlet_radius_mm * 2.0,
            solidcore::geom::tol::USE_DEFAULT,
        ),
    )?;
    for (surface, group) in tagged_surfaces {
        let before: Vec<_> = shell.face_list().to_vec();
        let parameters = solidcore_convert::surface(&surface).map_err(|e| CadError::Stage {
            stage: "convertir superficie spline",
            message: format!("{e:?}"),
        })?;
        let (surface, _) = stage(
            "construir superficie spline",
            solidcore::surface::from_parameters::from_parameters(
                &kernel,
                &parameters,
                [[0.0, 1.0]; 2],
            ),
        )?;
        stage(
            "crear cara spline",
            solidcore::blend::fillet_executive::api::create_face_from_surface(
                &mut kernel,
                &mut shell,
                &surface,
            ),
        )?;
        let created: Vec<_> = shell
            .face_list()
            .iter()
            .copied()
            .filter(|f| !before.contains(f))
            .collect();
        for face_id in created {
            stage(
                "etiquetar cara del álabe",
                tag_face(&mut shell, face_id, group),
            )?;
        }
    }
    shell.refresh_cached_topology();
    let (body, closed) = stage(
        "coser álabe",
        solidcore_ops::stitch::stitch(Body::from_kernel(shell), 1e-5),
    )?;
    if closed {
        Ok(body)
    } else {
        close_coincident_seam(&body)
    }
}

fn close_coincident_seam(body: &Body) -> Result<Body, CadError> {
    let open = stage(
        "consultar aristas abiertas",
        solidcore_ops::stitch::open_edges(body),
    )?;
    let [first, second] = open.as_slice() else {
        return Err(CadError::Stage {
            stage: "cerrar álabe",
            message: format!("el álabe conserva {} aristas abiertas", open.len()),
        });
    };
    let (mut record, order_before) = stage("extraer registro del álabe", body.to_record())?;
    let preserved_groups: Vec<FaceGroup> = {
        let guard = body.kernel();
        order_before
            .faces
            .iter()
            .map(|&face_id| read_face_group(&guard, face_id))
            .collect()
    };
    let a = &record.edges[*first];
    let b = &record.edges[*second];
    if a.curve != b.curve
        || a.nurbs != b.nurbs
        || a.interval != b.interval
        || a.vertices != b.vertices
        || a.uses.len() != 1
        || b.uses.len() != 1
        || a.uses[0].face == b.uses[0].face
        || a.uses[0].upper == b.uses[0].upper
        || !matches!(record.shells.as_slice(), [Shell::Faces { .. }])
        || !matches!(record.regions.as_slice(), [region] if region.shells == [0])
    {
        return Err(CadError::Stage {
            stage: "cerrar álabe",
            message: "las aristas abiertas no forman una unión coincidente del álabe".into(),
        });
    }

    let duplicate = record.edges.remove(*second);
    record.edges[*first].uses.extend(duplicate.uses);
    for face in &mut record.faces {
        for boundary in &mut face.loops {
            if let Loop::Edges { edges } = boundary {
                for edge in edges {
                    if edge.edge as usize == *second {
                        edge.edge = *first as u32;
                    } else if edge.edge as usize > *second {
                        edge.edge -= 1;
                    }
                }
            }
        }
    }
    record.regions.push(Region {
        shells: vec![0],
        void: false,
    });
    let (solid, order_after) = stage(
        "reconstruir álabe cerrado",
        Body::from_record(&record, false),
    )?;
    {
        let mut guard = solid.kernel();
        for (&face_id, &group) in order_after.faces.iter().zip(&preserved_groups) {
            stage(
                "restaurar identidad del álabe",
                tag_face(&mut guard, face_id, group),
            )?;
        }
    }
    let (solid, closed) = stage("recoser álabe", solidcore_ops::stitch::stitch(solid, 1e-5))?;
    if !closed {
        return Err(CadError::Stage {
            stage: "cerrar álabe",
            message: "el álabe no cierra después de unir las aristas coincidentes".into(),
        });
    }
    Ok(solid)
}

fn xyz([z, r]: [f64; 2]) -> Point {
    [r, 0.0, z]
}

fn profile_curve(points: &[[f64; 2]], reverse: bool) -> Result<Curve, CadError> {
    let mut pts: Vec<_> = points.iter().copied().map(xyz).collect();
    if reverse {
        pts.reverse();
    }
    if let [a, b] = pts[..] {
        Ok(line(a, b))
    } else {
        spline(&pts, None)
    }
}

fn profile_edges(
    points: &[[f64; 2]],
    spans: &[CurveSpan],
    reverse: bool,
) -> Result<Vec<Curve>, CadError> {
    if spans.is_empty() {
        let turn = points
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a[1].total_cmp(&b[1]))
            .map_or(0, |(index, _)| index);
        if turn > 0
            && turn + 1 < points.len()
            && points[turn][1] - points[points.len() - 1][1] > 0.01
        {
            let mut curves = vec![
                profile_curve(&points[..=turn], reverse)?,
                profile_curve(&points[turn..], reverse)?,
            ];
            if reverse {
                curves.reverse();
            }
            return Ok(curves);
        }
        return Ok(vec![profile_curve(points, reverse)?]);
    }
    let mut start = 0;
    let mut curves = Vec::new();
    for span in spans {
        let edge = if let Some(mid) = span.arc_midpoint {
            let mut samples = [xyz(points[start]), xyz(mid), xyz(points[span.end])];
            if reverse {
                samples.reverse();
            }
            stage(
                "crear arco meridional",
                solidcore_ops::curve::arc_through(samples),
            )?
        } else {
            profile_curve(&points[start..=span.end], reverse)?
        };
        curves.push(edge);
        start = span.end;
    }
    if reverse {
        curves.reverse();
    }
    Ok(curves)
}

struct RevolveSection<'a> {
    wall: &'a [[f64; 2]],
    outer: &'a [[f64; 2]],
    inlet: &'a [[f64; 2]],
    wall_spans: &'a [CurveSpan],
    outer_spans: &'a [CurveSpan],
    inlet_spans: &'a [CurveSpan],
    wall_group: FaceGroup,
    outer_group: FaceGroup,
    rim_group: FaceGroup,
    inlet_group: FaceGroup,
}

fn sweep_curve(curve: Curve) -> Result<solidcore_ops::sweep::Curve, CadError> {
    use solidcore_ops::sweep::Curve as Sweep;
    let (knots, points) = match curve {
        Curve::Line { start, end } => return Ok(Sweep::Line { start, end }),
        Curve::Spline { knots, points } => (
            knots,
            points
                .into_iter()
                .map(|[x, y, z]| [x, y, z, 1.0])
                .collect::<Vec<_>>(),
        ),
        Curve::RationalSpline { knots, homogeneous } => (
            knots,
            homogeneous
                .into_iter()
                .map(|[x, y, z, w]| [x / w, y / w, z / w, w])
                .collect(),
        ),
        _ => {
            return Err(CadError::Stage {
                stage: "convertir curva a revolución",
                message: "curva meridional incompatible con la revolución".into(),
            });
        }
    };
    Ok(Sweep::Nurbs {
        degree: knots.len() - points.len() - 1,
        knots,
        points,
    })
}

fn revolve_tagged(
    section: RevolveSection<'_>,
    radius: f64,
    stock: f64,
    extend_oblique: bool,
    seam_angle_rad: f64,
) -> Result<Body, CadError> {
    let mut tagged_curves: Vec<(Curve, FaceGroup)> = Vec::new();

    for c in profile_edges(section.wall, section.wall_spans, false)? {
        tagged_curves.push((c, section.wall_group));
    }

    let [inner, outer] =
        [section.wall, section.outer].map(|points| *points.last().expect("sección con puntos"));
    let finish = |points: &[[f64; 2]]| {
        let [a, b] = points.last_chunk::<2>().expect("al menos dos puntos");
        let dr = b[1] - a[1];
        let slope = if dr.abs() < 1e-8 {
            0.0
        } else {
            ((b[0] - a[0]) / dr).clamp(-2.0, 2.0)
        };
        [b[0] + stock * slope, b[1] + stock]
    };
    let mut rim = vec![inner];
    if extend_oblique || ((inner[1] - radius).abs() < 1e-6 && (outer[1] - radius).abs() < 1e-6) {
        rim.extend([finish(section.wall), finish(section.outer)]);
    }
    rim.push(outer);
    for pair in rim.windows(2) {
        if pair[0] != pair[1] {
            tagged_curves.push((line(xyz(pair[0]), xyz(pair[1])), section.rim_group));
        }
    }

    for c in profile_edges(section.outer, section.outer_spans, true)? {
        tagged_curves.push((c, section.outer_group));
    }

    let mut inlet = vec![section.outer[0]];
    inlet.extend_from_slice(section.inlet);
    let start = section.inlet_spans.last().map_or(0, |span| span.end);
    if start > 0 {
        for c in profile_edges(&inlet[..=start], section.inlet_spans, false)? {
            tagged_curves.push((c, section.inlet_group));
        }
    }
    inlet.push(section.wall[0]);
    for pair in inlet[start..].windows(2) {
        if pair[0] != pair[1] {
            tagged_curves.push((line(xyz(pair[0]), xyz(pair[1])), section.inlet_group));
        }
    }

    // Muestras 2D `[z, r]` de referencia por grupo para etiquetar cada cara revolucionada
    // sin depender del orden interno en que SolidCore genere o divida caras periódicas.
    let mut group_polylines: Vec<(FaceGroup, Vec<[f64; 2]>)> = Vec::new();
    for (curve, group) in &tagged_curves {
        let samples = sample_curve_zr(curve);
        if !samples.is_empty() {
            group_polylines.push((*group, samples));
        }
    }

    let wire = tagged_curves
        .into_iter()
        .map(|(curve, _)| sweep_curve(curve))
        .collect::<Result<Vec<_>, _>>()?;
    let body = stage(
        "revolucionar sección",
        solidcore_ops::sweep::revolve(&wire, [0.0; 3], [0.0, 0.0, 1.0], TAU, true),
    )?;
    // Orientamos la costura periódica del sólido de revolución 180° opuesta al álabe 1
    // (sin cambiar la geometría axisimétrica) para que el álabe 1 y sus empalmes de raíz
    // en cubo y corona queden 100 % libres de costuras.
    let (sin, cos) = seam_angle_rad.sin_cos();
    stage(
        "orientar costura de revolución",
        body.transform(&[
            [cos, sin, 0.0, 0.0],
            [-sin, cos, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]),
    )?;

    tag_revolved_faces(&body, &group_polylines)?;
    Ok(body)
}

fn sample_curve_zr(curve: &Curve) -> Vec<[f64; 2]> {
    match curve {
        Curve::Line { start, end } => vec![[start[2], start[0]], [end[2], end[0]]],
        Curve::Spline { points, .. } => points.iter().map(|p| [p[2], p[0]]).collect(),
        Curve::RationalSpline { homogeneous, .. } => homogeneous
            .iter()
            .filter(|h| h[3].abs() > 1e-12)
            .map(|h| [h[2] / h[3], h[0] / h[3]])
            .collect(),
        _ => Vec::new(),
    }
}

fn tag_revolved_faces(
    body: &Body,
    group_polylines: &[(FaceGroup, Vec<[f64; 2]>)],
) -> Result<(), CadError> {
    let (record, order) = stage("leer caras revolucionadas", body.to_record())?;
    let mut guard = body.kernel();
    for (face_idx, &face_id) in order.faces.iter().enumerate() {
        let zr = face_sample_zr(&record, face_idx);
        let group = zr
            .and_then(|pt| closest_group_zr(pt, group_polylines))
            .unwrap_or(FaceGroup::Unidentified);
        stage(
            "etiquetar cara revolucionada",
            tag_face(&mut guard, face_id, group),
        )?;
    }
    Ok(())
}

/// Obtiene un punto representativo `[z, r]` de una cara revolucionada a partir de
/// su arista meridional (costura de revolución), evitando que el promedio de vértices
/// extremos de una curva cóncava caiga más cerca de la pared opuesta.
fn face_sample_zr(record: &solidcore_record::brep::Brep, face_idx: usize) -> Option<[f64; 2]> {
    let face = record.faces.get(face_idx)?;
    let mut best_span = -1.0_f64;
    let mut best_zr: Option<[f64; 2]> = None;

    for boundary in &face.loops {
        if let Loop::Edges { edges } = boundary {
            for edge_use in edges {
                let Some(edge) = record.edges.get(edge_use.edge as usize) else {
                    continue;
                };
                let pts: Vec<[f64; 2]> = match &edge.curve {
                    Curve::Line { start, end } => vec![
                        [start[2], start[0].hypot(start[1])],
                        [end[2], end[0].hypot(end[1])],
                    ],
                    Curve::Spline { points, .. } => {
                        points.iter().map(|p| [p[2], p[0].hypot(p[1])]).collect()
                    }
                    Curve::RationalSpline { homogeneous, .. } => homogeneous
                        .iter()
                        .filter(|h| h[3].abs() > 1e-12)
                        .map(|h| {
                            let x = h[0] / h[3];
                            let y = h[1] / h[3];
                            let z = h[2] / h[3];
                            [z, x.hypot(y)]
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                if pts.len() < 2 {
                    continue;
                }
                let mut z_min = f64::INFINITY;
                let mut z_max = f64::NEG_INFINITY;
                let mut r_min = f64::INFINITY;
                let mut r_max = f64::NEG_INFINITY;
                for &[z, r] in &pts {
                    z_min = z_min.min(z);
                    z_max = z_max.max(z);
                    r_min = r_min.min(r);
                    r_max = r_max.max(r);
                }
                let span = (z_max - z_min).hypot(r_max - r_min);
                if span > best_span {
                    best_span = span;
                    let mid = if pts.len() == 2 {
                        [0.5 * (pts[0][0] + pts[1][0]), 0.5 * (pts[0][1] + pts[1][1])]
                    } else {
                        pts[pts.len() / 2]
                    };
                    best_zr = Some(mid);
                }
            }
        }
    }
    if best_zr.is_some() && best_span > 1e-4 {
        return best_zr;
    }

    let mut sum_z = 0.0;
    let mut sum_r = 0.0;
    let mut count = 0usize;
    for boundary in &face.loops {
        if let Loop::Edges { edges } = boundary {
            for edge_use in edges {
                if let Some(edge) = record.edges.get(edge_use.edge as usize) {
                    for &v_idx in &edge.vertices {
                        if let Some(v) = record.vertices.get(v_idx as usize) {
                            sum_z += v.point[2];
                            sum_r += v.point[0].hypot(v.point[1]);
                            count += 1;
                        }
                    }
                }
            }
        }
    }
    if count > 0 {
        Some([sum_z / count as f64, sum_r / count as f64])
    } else {
        None
    }
}

fn closest_group_zr(
    point: [f64; 2],
    group_polylines: &[(FaceGroup, Vec<[f64; 2]>)],
) -> Option<FaceGroup> {
    let mut best: Option<(f64, FaceGroup)> = None;
    for (group, pts) in group_polylines {
        let dist_sq = if pts.len() == 1 {
            let dz = point[0] - pts[0][0];
            let dr = point[1] - pts[0][1];
            dz * dz + dr * dr
        } else {
            pts.windows(2)
                .map(|seg| point_segment_dist_sq(point, seg[0], seg[1]))
                .fold(f64::INFINITY, f64::min)
        };
        if best.is_none_or(|(best_d, _)| dist_sq < best_d) {
            best = Some((dist_sq, *group));
        }
    }
    best.map(|(_, g)| g)
}

fn point_segment_dist_sq(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len_sq = ab[0] * ab[0] + ab[1] * ab[1];
    if len_sq <= 1e-18 {
        let d0 = p[0] - a[0];
        let d1 = p[1] - a[1];
        return d0 * d0 + d1 * d1;
    }
    let t = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len_sq).clamp(0.0, 1.0);
    let q = [a[0] + t * ab[0], a[1] + t * ab[1]];
    let dz = p[0] - q[0];
    let dr = p[1] - q[1];
    dz * dz + dr * dr
}

fn stamp_blade_index(body: &Body, blade_index: u32) -> Result<(), CadError> {
    let mut guard = body.kernel();
    stage(
        "asignar índice de álabe",
        remap_face_groups(&mut guard, |group| match group {
            FaceGroup::Blade { part, .. } => FaceGroup::Blade {
                index: blade_index,
                part,
            },
            other => other,
        }),
    )
}

fn tag_all_faces(body: &Body, group: FaceGroup) -> Result<(), CadError> {
    let (_, order) = stage("leer caras del sólido auxiliar", body.to_record())?;
    let mut guard = body.kernel();
    for &face_id in &order.faces {
        stage(
            "etiquetar cara auxiliar",
            tag_face(&mut guard, face_id, group),
        )?;
    }
    Ok(())
}

fn require_boolean(
    a: Body,
    b: Body,
    op: BooleanOp,
    stage_name: &'static str,
) -> Result<Body, CadError> {
    stage(stage_name, boolean(a, b, op))?.ok_or_else(|| CadError::Stage {
        stage: stage_name,
        message: "la booleana dejó un cuerpo vacío".into(),
    })
}

fn build_impeller_body(
    input: &ImpellerInput<'_>,
    blade: &Body,
    channel_seam_rad: f64,
) -> Result<Body, CadError> {
    let hub = &input.hub;
    let shroud = &input.shroud;

    let mut inlet = hub.inlet.to_vec();
    inlet.extend([hub.wall[0], shroud.wall[0]]);

    // Separamos la costura de `blank` respecto a `open_channel` para evitar costuras
    // coincidentes entre ambos sólidos de revolución.
    let blank_seam_rad = channel_seam_rad + 0.74;
    let blank = revolve_tagged(
        RevolveSection {
            wall: shroud.outer,
            outer: hub.outer,
            inlet: &inlet,
            wall_spans: shroud.face_spans,
            outer_spans: hub.face_spans,
            inlet_spans: hub.inlet_spans,
            wall_group: FaceGroup::ShroudOuter,
            outer_group: FaceGroup::HubOuter,
            rim_group: FaceGroup::OutletRim,
            inlet_group: FaceGroup::HubInlet,
        },
        input.outlet_radius_mm,
        0.6,
        false,
        blank_seam_rad,
    )?;

    let eye_z = shroud.outer[0][0].min(shroud.wall[0][0]) - 0.6;
    let oblique = (hub.wall.last().expect("pared cubo")[1]
        - shroud.wall.last().expect("pared corona")[1])
        .abs()
        > 1e-6;
    let blade_count = input.blade.count;

    let joined = if let Some([le_hub, le_shroud]) = input.leading_edge_cut
        && (le_shroud[1] - le_hub[1]).abs() > 0.1
    {
        let (mut hub_up, mut hub_down) = split_wall_at_zr(hub.wall, le_hub);
        let (mut shroud_up, mut shroud_down) = split_wall_at_zr(shroud.wall, le_shroud);
        let eye_cut_z = eye_z - 0.2;
        if hub_up.len() < 2 {
            hub_up.insert(0, [eye_z, hub.wall[0][1]]);
        }
        if shroud_up.len() < 2 {
            shroud_up.insert(0, [eye_z, shroud.wall[0][1]]);
        }
        if hub_down.len() < 2 {
            hub_down.insert(0, le_hub);
        }
        if shroud_down.len() < 2 {
            shroud_down.insert(0, le_shroud);
        }

        let mut bladed_channel = revolve_tagged(
            RevolveSection {
                wall: &shroud_down,
                outer: &hub_down,
                inlet: &[],
                wall_spans: &[],
                outer_spans: &[],
                inlet_spans: &[],
                wall_group: FaceGroup::ShroudWall,
                outer_group: FaceGroup::HubWall,
                rim_group: FaceGroup::OutletRim,
                inlet_group: FaceGroup::Blade {
                    index: 0,
                    part: BladePart::LeadingCap,
                },
            },
            input.outlet_radius_mm,
            0.9,
            oblique,
            channel_seam_rad,
        )?;
        for index in 0..blade_count {
            let (sin, cos) = (TAU * f64::from(index) / f64::from(blade_count)).sin_cos();
            let copy = stage("copiar álabe", blade.copy())?;
            stamp_blade_index(&copy, index + 1)?;
            stage(
                "rotar álabe",
                copy.transform(&[
                    [cos, sin, 0.0, 0.0],
                    [-sin, cos, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                    [0.0, 0.0, 0.0, 1.0],
                ]),
            )?;
            bladed_channel = require_boolean(
                bladed_channel,
                copy,
                BooleanOp::Subtract,
                "canal menos álabe",
            )?;
        }

        let eye_inlet = [[eye_cut_z, hub_up[0][1]], [eye_cut_z, shroud_up[0][1]]];
        let inlet_void = revolve_tagged(
            RevolveSection {
                wall: &shroud_up,
                outer: &hub_up,
                inlet: &eye_inlet,
                wall_spans: &[],
                outer_spans: &[],
                inlet_spans: &[],
                wall_group: FaceGroup::ShroudWall,
                outer_group: FaceGroup::HubWall,
                rim_group: FaceGroup::Blade {
                    index: 0,
                    part: BladePart::LeadingCap,
                },
                inlet_group: FaceGroup::ShroudInlet,
            },
            input.outlet_radius_mm,
            0.0,
            false,
            channel_seam_rad + 0.37,
        )?;

        let blank_with_eye = require_boolean(
            blank,
            inlet_void,
            BooleanOp::Subtract,
            "envolvente menos ojo de entrada",
        )?;
        require_boolean(
            blank_with_eye,
            bladed_channel,
            BooleanOp::Subtract,
            "envolvente menos canal",
        )?
    } else {
        let eye = [[eye_z, hub.wall[0][1]], [eye_z, shroud.wall[0][1]]];
        let mut open_channel = revolve_tagged(
            RevolveSection {
                wall: shroud.wall,
                outer: hub.wall,
                inlet: &eye,
                wall_spans: &[],
                outer_spans: &[],
                inlet_spans: &[],
                wall_group: FaceGroup::ShroudWall,
                outer_group: FaceGroup::HubWall,
                rim_group: FaceGroup::OutletRim,
                inlet_group: FaceGroup::ShroudInlet,
            },
            input.outlet_radius_mm,
            0.9,
            oblique,
            channel_seam_rad,
        )?;

        for index in 0..blade_count {
            let (sin, cos) = (TAU * f64::from(index) / f64::from(blade_count)).sin_cos();
            let copy = stage("copiar álabe", blade.copy())?;
            stamp_blade_index(&copy, index + 1)?;
            stage(
                "rotar álabe",
                copy.transform(&[
                    [cos, sin, 0.0, 0.0],
                    [-sin, cos, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                    [0.0, 0.0, 0.0, 1.0],
                ]),
            )?;
            open_channel =
                require_boolean(open_channel, copy, BooleanOp::Subtract, "canal menos álabe")?;
        }

        require_boolean(
            blank,
            open_channel,
            BooleanOp::Subtract,
            "envolvente menos canal",
        )?
    };

    let z_iter = hub
        .outer
        .iter()
        .chain(shroud.outer)
        .map(|p| p[0])
        .chain(hub.inlet.iter().map(|p| p[0]));
    let low = z_iter.clone().fold(f64::INFINITY, f64::min) - 2.0;
    let high = z_iter.fold(f64::NEG_INFINITY, f64::max) + 2.0;
    let cylinder = stage(
        "crear cilindro de mecanizado D2",
        make_cylinder([0.0, 0.0, low], input.outlet_radius_mm, high - low),
    )?;
    tag_all_faces(&cylinder, FaceGroup::OutletRim)?;

    require_boolean(joined, cylinder, BooleanOp::Intersect, "mecanizado D2")
}

/// Divide una polilínea meridional `wall` (entrada → salida) en el punto más cercano a `target`.
fn split_wall_at_zr(wall: &[[f64; 2]], target: [f64; 2]) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let mut best_seg = 0usize;
    let mut best_t = 0.0_f64;
    let mut best_dist2 = f64::INFINITY;
    let mut best_pt = wall[0];
    for (i, seg) in wall.windows(2).enumerate() {
        let [a, b] = [seg[0], seg[1]];
        let dz = b[0] - a[0];
        let dr = b[1] - a[1];
        let len2 = dz * dz + dr * dr;
        let t = if len2 > 1.0e-12 {
            (((target[0] - a[0]) * dz + (target[1] - a[1]) * dr) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let p = [a[0] + t * dz, a[1] + t * dr];
        let d2 = (p[0] - target[0]).powi(2) + (p[1] - target[1]).powi(2);
        if d2 < best_dist2 {
            best_dist2 = d2;
            best_seg = i;
            best_t = t;
            best_pt = p;
        }
    }

    let close = |u: [f64; 2], v: [f64; 2]| (u[0] - v[0]).hypot(u[1] - v[1]) < 1.0e-4;
    let mut upstream = Vec::with_capacity(best_seg + 2);
    upstream.extend_from_slice(&wall[..=best_seg]);
    if !close(*upstream.last().expect("al menos un punto"), best_pt) {
        upstream.push(best_pt);
    }

    let mut downstream = Vec::with_capacity(wall.len() - best_seg + 1);
    downstream.push(best_pt);
    let tail_start = if best_t > 1.0 - 1.0e-6 {
        best_seg + 2
    } else {
        best_seg + 1
    };
    for &p in &wall[tail_start.min(wall.len())..] {
        if !close(*downstream.last().expect("al menos un punto"), p) {
            downstream.push(p);
        }
    }
    (upstream, downstream)
}

fn optimal_le_azimuth_rad(blade: &Blade<'_>) -> f64 {
    let span = blade.span.max(1);
    let count = blade.span.min(blade.pressure.len());
    let (mut sx, mut sy) = (0.0_f64, 0.0_f64);
    for col in 0..count {
        let p = blade.pressure[col];
        let q = blade.suction[col];
        sx += 0.5 * (p[0] + q[0]);
        sy += 0.5 * (p[1] + q[1]);
    }
    let _ = span;
    sy.atan2(sx)
}

fn face_azimuth_rad(record: &solidcore_record::brep::Brep, face_idx: usize) -> Option<f64> {
    let face = record.faces.get(face_idx)?;
    let (mut sx, mut sy, mut n) = (0.0_f64, 0.0_f64, 0usize);
    for boundary in &face.loops {
        if let Loop::Edges { edges } = boundary {
            for edge_use in edges {
                if let Some(edge) = record.edges.get(edge_use.edge as usize) {
                    for &vid in &edge.vertices {
                        if let Some(v) = record.vertices.get(vid as usize) {
                            sx += v.point[0];
                            sy += v.point[1];
                            n += 1;
                        }
                    }
                }
            }
        }
    }
    (n > 0).then(|| (sy / n as f64).atan2(sx / n as f64))
}

fn nearest_blade_index(theta: f64, base_le: f64, blade_count: u32) -> u32 {
    let mut best_idx = 1_u32;
    let mut best_diff = f64::INFINITY;
    for i in 0..blade_count {
        let center = base_le - TAU * f64::from(i) / f64::from(blade_count);
        let mut d = (theta - center) % TAU;
        if d > std::f64::consts::PI {
            d -= TAU;
        }
        if d < -std::f64::consts::PI {
            d += TAU;
        }
        if d.abs() < best_diff {
            best_diff = d.abs();
            best_idx = i + 1;
        }
    }
    best_idx
}

fn rotate_body_z(body: &Body, angle_rad: f64, stage_name: &'static str) -> Result<(), CadError> {
    let (sin, cos) = angle_rad.sin_cos();
    stage(
        stage_name,
        body.transform(&[
            [cos, sin, 0.0, 0.0],
            [-sin, cos, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]),
    )
}

fn build_open_rotor_body(
    input: &OpenRotorInput<'_>,
    blade: &Body,
    seam_rad: f64,
) -> Result<Body, CadError> {
    // Si el cubo/disco trasero coincide con el diámetro exterior (p. ej. Barske),
    // lo sobredimensionamos brevemente para que el mecanizado final con el cilindro D2
    // corte sin superficies cilíndricas coincidentes.
    let hub_r = if (input.hub_radius_mm - input.outlet_radius_mm).abs() < 0.25 {
        input.hub_radius_mm + 1.5
    } else {
        input.hub_radius_mm
    };
    let mut rotor = stage(
        "crear cubo cilíndrico de rodete abierto",
        make_cylinder(
            [0.0, 0.0, input.hub_z_min_mm],
            hub_r,
            input.hub_z_max_mm - input.hub_z_min_mm,
        ),
    )?;
    rotate_body_z(&rotor, seam_rad, "rotar costura del cubo")?;
    tag_all_faces(&rotor, FaceGroup::HubOuter)?;

    let blade_count = input.blade.count;
    for index in 0..blade_count {
        let copy = stage("copiar álabe abierto", blade.copy())?;
        {
            let mut guard = copy.kernel();
            stage(
                "asignar índice de álabe abierto",
                remap_face_groups(&mut guard, |group| match group {
                    FaceGroup::Blade { part, .. } => FaceGroup::Blade {
                        index: index + 1,
                        part,
                    },
                    FaceGroup::Unidentified => FaceGroup::Blade {
                        index: index + 1,
                        part: BladePart::TrailingCap,
                    },
                    other => other,
                }),
            )?;
        }
        let angle = TAU * f64::from(index) / f64::from(blade_count);
        rotate_body_z(&copy, angle, "rotar álabe abierto")?;
        rotor = require_boolean(rotor, copy, BooleanOp::Union, "cubo más álabe abierto")?;
    }

    let z_min = input
        .blade
        .pressure
        .iter()
        .chain(input.blade.suction)
        .map(|p| p[2])
        .fold(input.hub_z_min_mm, f64::min)
        - 3.0;
    let z_max = input
        .blade
        .pressure
        .iter()
        .chain(input.blade.suction)
        .map(|p| p[2])
        .fold(input.hub_z_max_mm, f64::max)
        + 3.0;
    let cylinder = stage(
        "crear cilindro de mecanizado D2",
        make_cylinder([0.0, 0.0, z_min], input.outlet_radius_mm, z_max - z_min),
    )?;
    rotate_body_z(&cylinder, seam_rad + 0.53, "rotar costura cilindro D2")?;
    tag_all_faces(&cylinder, FaceGroup::OutletRim)?;

    require_boolean(
        rotor,
        cylinder,
        BooleanOp::Intersect,
        "mecanizado D2 rodete abierto",
    )
}

/// Estima la longitud de una arista B-Rep a partir de sus vértices o puntos de control.
fn approx_edge_length(record: &solidcore_record::brep::Brep, edge_idx: usize) -> f64 {
    let Some(edge) = record.edges.get(edge_idx) else {
        return 0.0;
    };
    let curve_len = match &edge.curve {
        Curve::Line { start, end } => distance(*start, *end),
        Curve::Spline { points, .. } => points.windows(2).map(|w| distance(w[0], w[1])).sum(),
        Curve::RationalSpline { homogeneous, .. } => {
            let pts: Vec<Point> = homogeneous
                .iter()
                .filter(|h| h[3].abs() > 1e-12)
                .map(|h| [h[0] / h[3], h[1] / h[3], h[2] / h[3]])
                .collect();
            pts.windows(2).map(|w| distance(w[0], w[1])).sum()
        }
        _ => 0.0,
    };
    if curve_len > 1e-6 {
        return curve_len;
    }
    if edge.vertices.len() >= 2 {
        let a = record.vertices[edge.vertices[0] as usize].point;
        let b = record.vertices[edge.vertices[1] as usize].point;
        return distance(a, b);
    }
    0.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum WallBlendStrategy {
    #[default]
    Auto,
    PerSide,
}

#[derive(Clone, Copy, Debug, Default)]
struct WallStrategies {
    hub: WallBlendStrategy,
    shroud: WallBlendStrategy,
}

impl WallStrategies {
    fn get(self, wall: FaceGroup) -> WallBlendStrategy {
        if wall == FaceGroup::HubWall {
            self.hub
        } else {
            self.shroud
        }
    }

    fn set(&mut self, wall: FaceGroup, strategy: WallBlendStrategy) {
        if wall == FaceGroup::HubWall {
            self.hub = strategy;
        } else {
            self.shroud = strategy;
        }
    }
}

/// Busca las aristas de raíz de `blade_index` contra la pared indicada (`HubWall` o `ShroudWall`)
/// y aplica un redondeo B-Rep de radio constante, etiquetando cada cara creada como `RootFillet`.
fn blend_blade_roots(
    body: &Body,
    blade_index: u32,
    spec: RootFilletSpec,
    strategies: &mut WallStrategies,
) -> Result<usize, CadError> {
    let mut walls = Vec::new();
    if spec.hub {
        walls.push(FaceGroup::HubWall);
    }
    if spec.shroud {
        walls.push(FaceGroup::ShroudWall);
    }
    let mut total_made = 0usize;
    let options = BlendOptions {
        turn: Turn::Auto,
        ..BlendOptions::default()
    };

    let min_edge_len = (spec.radius_mm * 2.0).max(3.0);

    type RootEdges = (
        solidcore_ops::Order,
        Vec<usize>,
        Vec<usize>,
        Vec<usize>,
        Vec<Vec<usize>>,
    );
    let collect_root_edges = |body: &Body, wall: FaceGroup| -> Result<RootEdges, CadError> {
        let (record, order) = stage("leer topología para empalme", body.to_record())?;
        let face_groups: Vec<FaceGroup> = {
            let guard = body.kernel();
            order
                .faces
                .iter()
                .map(|&fid| read_face_group(&guard, fid))
                .collect()
        };
        let mut all_edges = Vec::new();
        let mut pressure_edges = Vec::new();
        let mut suction_edges = Vec::new();
        for (edge_idx, edge) in record.edges.iter().enumerate() {
            let edge_len = approx_edge_length(&record, edge_idx);
            if edge_len < 0.05 {
                continue;
            }
            let mut touches_wall = false;
            let mut blade_part: Option<BladePart> = None;
            for u in &edge.uses {
                if let Some(&g) = face_groups.get(u.face as usize) {
                    if g == wall {
                        touches_wall = true;
                    } else if let FaceGroup::Blade { index, part } = g
                        && index == blade_index
                        && matches!(
                            part,
                            BladePart::Pressure | BladePart::Suction | BladePart::LeadingCap
                        )
                    {
                        blade_part = Some(part);
                    }
                }
            }
            if touches_wall && let Some(part) = blade_part {
                // Conservamos todas las aristas de `LeadingCap` (> 0,05 mm) para no romper
                // nunca la continuidad del lazo en la punta de la nariz redondeada; solo
                // filtramos astillas diminutas en Presión/Succión.
                if part != BladePart::LeadingCap && edge_len < min_edge_len {
                    continue;
                }
                all_edges.push(edge_idx);
                match part {
                    BladePart::Pressure => pressure_edges.push(edge_idx),
                    BladePart::Suction => suction_edges.push(edge_idx),
                    _ => {}
                }
            }
        }
        // Agrupamos las aristas de raíz en componentes conexas por vértice compartido
        // (p. ej. `[Presión, Nariz_P]` y `[Succión, Nariz_S]` cuando la nariz toca la entrada
        // de la corona, o `[Presión, Nariz, Succión]` en un solo lazo continuo).
        let mut visited = vec![false; all_edges.len()];
        let mut chains: Vec<Vec<usize>> = Vec::new();
        for start in 0..all_edges.len() {
            if visited[start] {
                continue;
            }
            visited[start] = true;
            let mut stack = vec![start];
            let mut comp = Vec::new();
            while let Some(cur) = stack.pop() {
                let ei = all_edges[cur];
                comp.push(ei);
                let verts = &record.edges[ei].vertices;
                for nxt in 0..all_edges.len() {
                    if visited[nxt] {
                        continue;
                    }
                    let ej = all_edges[nxt];
                    if record.edges[ej].vertices.iter().any(|v| verts.contains(v)) {
                        visited[nxt] = true;
                        stack.push(nxt);
                    }
                }
            }
            chains.push(comp);
        }
        let sort_desc = |edges: &mut Vec<usize>, record: &solidcore_record::brep::Brep| {
            edges.sort_by(|&a, &b| {
                approx_edge_length(record, b).total_cmp(&approx_edge_length(record, a))
            });
        };
        sort_desc(&mut all_edges, &record);
        sort_desc(&mut pressure_edges, &record);
        sort_desc(&mut suction_edges, &record);
        for comp in &mut chains {
            sort_desc(comp, &record);
        }
        Ok((order, all_edges, pressure_edges, suction_edges, chains))
    };

    let tag_made = |body: &Body, made: &[usize]| -> Result<usize, CadError> {
        let fillet_group = FaceGroup::Blade {
            index: blade_index,
            part: BladePart::RootFillet,
        };
        let mut newly_tagged = 0usize;
        let mut guard = body.kernel();
        let faces = guard.face_list().to_vec();
        for &native_idx in made {
            if let Some(&face_id) = faces.get(native_idx)
                && read_face_group(&guard, face_id) == FaceGroup::Unidentified
            {
                stage(
                    "etiquetar cara de empalme",
                    tag_face(&mut guard, face_id, fillet_group),
                )?;
                newly_tagged += 1;
            }
        }
        Ok(newly_tagged)
    };

    let try_blend = |target: &Body,
                     ord: &solidcore_ops::Order,
                     edges: &[usize],
                     opts: BlendOptions|
     -> Result<solidcore_ops::blend::Blended, solidcore_ops::Error> {
        blend_ordered(
            target,
            ord,
            Blend::Round,
            edges,
            &[spec.radius_mm],
            &[],
            Corners::Filled,
            opts,
        )
    };

    for wall in walls {
        let (order, all_edges, pressure_edges, suction_edges, chains) =
            collect_root_edges(body, wall)?;
        if all_edges.is_empty() {
            continue;
        }
        let need_pressure = !pressure_edges.is_empty();
        let need_suction = !suction_edges.is_empty();
        let strategy = strategies.get(wall);
        let mitre = BlendOptions {
            turn: Turn::Mitre,
            ..BlendOptions::default()
        };
        let mut last_err = None;

        // Intento 1: lazo completo de raíz (Presión + nariz redondeada + Succión juntas).
        if strategy == WallBlendStrategy::Auto {
            let mut rev_all = all_edges.clone();
            rev_all.reverse();
            let candidates: Vec<&[usize]> = if all_edges.len() == 2 {
                vec![all_edges.as_slice(), rev_all.as_slice()]
            } else {
                vec![all_edges.as_slice()]
            };
            'tier1: for cand in candidates {
                for opts in [options, mitre] {
                    match try_blend(body, &order, cand, opts) {
                        Ok(blended) => {
                            total_made += tag_made(body, &blended.made)?;
                            last_err = None;
                            break 'tier1;
                        }
                        Err(e) => {
                            last_err = Some(e);
                        }
                    }
                }
            }
            if last_err.is_none() {
                continue;
            }
        }

        // Intento 2: cuando la raíz tiene varias cadenas conexas (p. ej. `[Presión + Nariz_P]`
        // y `[Succión + Nariz_S]` separadas en el borde del ojo de la corona), redondeamos cada
        // cadena conexa principal (la que contiene Presión o Succión) secuencialmente, ignorando
        // astillas desconectadas de nariz (< min_edge_len) en el labio de entrada.
        if chains.len() > 1 {
            let snap_chains = stage("respaldar sólido antes de cadenas conexas", body.copy())?;
            let mut chains_made = 0usize;
            let mut chains_ok = true;
            for _ in 0..chains.len() {
                let (ord_c, _, p_c, s_c, cur_chains) = collect_root_edges(&snap_chains, wall)?;
                let next_chain = cur_chains
                    .iter()
                    .find(|ch| ch.iter().any(|e| p_c.contains(e) || s_c.contains(e)));
                let Some(next_chain) = next_chain else {
                    break;
                };
                match try_blend(&snap_chains, &ord_c, next_chain, mitre)
                    .or_else(|_| try_blend(&snap_chains, &ord_c, next_chain, options))
                {
                    Ok(blended) => {
                        let tagged = tag_made(&snap_chains, &blended.made)?;
                        chains_made += tagged;
                        if tagged == 0 {
                            chains_ok = false;
                            break;
                        }
                    }
                    Err(e) => {
                        last_err = Some(e);
                        chains_ok = false;
                        break;
                    }
                }
            }
            let (_, _, rem_p, rem_s, _) = collect_root_edges(&snap_chains, wall)?;
            let both_done = chains_ok
                && chains_made > 0
                && (!need_pressure || rem_p.is_empty())
                && (!need_suction || rem_s.is_empty());
            if both_done {
                let mut dst = body.kernel();
                let mut src = snap_chains.kernel();
                std::mem::swap(&mut *dst, &mut *src);
                if strategy == WallBlendStrategy::Auto {
                    strategies.set(wall, WallBlendStrategy::PerSide);
                }
                total_made += chains_made;
                continue;
            }
        }

        // Intento 3: secuencial por cara exigiendo AMBOS lados (Presión y Succión),
        // probando Presión → Succión y, si falta un lado, en orden inverso desde respaldo.
        let try_sides =
            |target_body: &Body,
             first_part: BladePart,
             second_part: BladePart|
             -> Result<(usize, bool, bool, Option<solidcore_ops::Error>), CadError> {
                let mut made_total = 0usize;
                let mut p_made = 0usize;
                let mut s_made = 0usize;
                let mut err_seen = None;
                for target_part in [first_part, second_part] {
                    let (ord_side, _, p_side, s_side, _) = collect_root_edges(target_body, wall)?;
                    let side_edges = if target_part == BladePart::Pressure {
                        p_side
                    } else {
                        s_side
                    };
                    if side_edges.is_empty() {
                        continue;
                    }
                    let mut side_made = 0usize;
                    let mut rev_side = side_edges.clone();
                    rev_side.reverse();
                    match try_blend(target_body, &ord_side, &side_edges, mitre)
                        .or_else(|_| try_blend(target_body, &ord_side, &side_edges, options))
                        .or_else(|e| {
                            if rev_side.len() > 1 {
                                try_blend(target_body, &ord_side, &rev_side, mitre).or_else(|_| {
                                    try_blend(target_body, &ord_side, &rev_side, options)
                                })
                            } else {
                                Err(e)
                            }
                        }) {
                        Ok(blended) => {
                            side_made += tag_made(target_body, &blended.made)?;
                        }
                        Err(e) => err_seen = Some(e),
                    }
                    // Solo intentamos arista-por-arista si las aristas de un mismo lado están
                    // desconectadas (no si son una cadena partida por la costura periódica).
                    let side_disconnected = side_edges.len() > 1 && {
                        let (rec_s, _) = stage("leer vértices de lado", target_body.to_record())?;
                        let v0 = &rec_s.edges[side_edges[0]].vertices;
                        !side_edges[1..]
                            .iter()
                            .any(|&ei| rec_s.edges[ei].vertices.iter().any(|v| v0.contains(v)))
                    };
                    if side_made == 0 && side_disconnected {
                        let mut tried = 0usize;
                        for _ in 0..side_edges.len().min(4) {
                            let (ord_cur, _, p_cur, s_cur, _) =
                                collect_root_edges(target_body, wall)?;
                            let rem = if target_part == BladePart::Pressure {
                                p_cur
                            } else {
                                s_cur
                            };
                            let Some(&edge_i) = rem.get(tried) else {
                                break;
                            };
                            match try_blend(target_body, &ord_cur, &[edge_i], mitre)
                                .or_else(|_| try_blend(target_body, &ord_cur, &[edge_i], options))
                            {
                                Ok(blended) => {
                                    let tagged = tag_made(target_body, &blended.made)?;
                                    side_made += tagged;
                                    if tagged == 0 {
                                        tried += 1;
                                    }
                                }
                                Err(e) => {
                                    err_seen = Some(e);
                                    tried += 1;
                                }
                            }
                        }
                    }
                    made_total += side_made;
                    if target_part == BladePart::Pressure {
                        p_made += side_made;
                    } else {
                        s_made += side_made;
                    }
                }
                let p_ok = !need_pressure || p_made > 0;
                let s_ok = !need_suction || s_made > 0;
                Ok((made_total, p_ok, s_ok, err_seen))
            };

        let snapshot = stage("respaldar sólido antes de empalme", body.copy())?;
        let (made_a, p_ok_a, s_ok_a, err_a) =
            try_sides(body, BladePart::Pressure, BladePart::Suction)?;
        if err_a.is_some() {
            last_err = err_a;
        }

        if p_ok_a && s_ok_a && made_a > 0 {
            if strategy == WallBlendStrategy::Auto {
                strategies.set(wall, WallBlendStrategy::PerSide);
            }
            total_made += made_a;
            continue;
        }

        // Si solo se resolvió un lado, probamos el orden inverso (Succión → Presión) desde el respaldo.
        let (made_b, p_ok_b, s_ok_b, err_b) =
            try_sides(&snapshot, BladePart::Suction, BladePart::Pressure)?;
        if p_ok_b && s_ok_b && made_b > 0 {
            // Reemplazamos el contenido interno de `body` con el respaldo exitoso.
            let (rec_ok, ord_ok) = stage("leer respaldo empalmado", snapshot.to_record())?;
            let _ = (rec_ok, ord_ok);
            let mut dst = body.kernel();
            let mut src = snapshot.kernel();
            std::mem::swap(&mut *dst, &mut *src);
            if strategy == WallBlendStrategy::Auto {
                strategies.set(wall, WallBlendStrategy::PerSide);
            }
            total_made += made_b;
            continue;
        }
        if err_b.is_some() {
            last_err = err_b;
        }

        let missing = match (p_ok_a || p_ok_b, s_ok_a || s_ok_b) {
            (false, false) => "Presión y Succión",
            (false, true) => "lado Presión",
            (true, false) => "lado Succión",
            (true, true) => "sin caras",
        };
        let msg = last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "sin caras de empalme generadas".into());
        return Err(CadError::Stage {
            stage: "construir empalme de raíz",
            message: format!(
                "álabe {blade_index} en {} (R={:.2} mm, falta {missing}): {msg}",
                wall.label(),
                spec.radius_mm,
            ),
        });
    }
    Ok(total_made)
}

struct FilletValidation {
    measured_radius_mm: f64,
    max_tangency_deg: f64,
    min_neighbor_clearance_mm: f64,
    throat_after_mm: f64,
}

/// Verifica en el primer paso: radio efectivo del arco de empalme, tangencia G1 en sus
/// bordes compartidos, cobertura real en Presión y Succión, holgura al álabe vecino y garganta.
fn validate_single_passage_fillet(
    mesh: &DisplayMesh,
    blade: u32,
    blade_count: u32,
    spec: RootFilletSpec,
    throat_before_mm: f64,
) -> Result<FilletValidation, CadError> {
    let requested_radius_mm = spec.radius_mm;
    let fillet_group = FaceGroup::Blade {
        index: blade,
        part: BladePart::RootFillet,
    };

    // Recopilamos los vértices y normales de las caras de empalme y de sus vecinos.
    let mut fillet_pts: Vec<[f64; 3]> = Vec::new();
    let mut fillet_vert_normals: std::collections::HashMap<u32, [f64; 3]> =
        std::collections::HashMap::new();
    let mut fillet_face_verts: std::collections::HashMap<u32, std::collections::HashSet<u32>> =
        std::collections::HashMap::new();
    let mut adj_vert_normals: std::collections::HashMap<u32, Vec<[f64; 3]>> =
        std::collections::HashMap::new();
    let mut pressure_verts: std::collections::HashSet<u32> = std::collections::HashSet::new();
    let mut suction_verts: std::collections::HashSet<u32> = std::collections::HashSet::new();
    let mut hub_verts: std::collections::HashSet<u32> = std::collections::HashSet::new();
    let mut shroud_verts: std::collections::HashSet<u32> = std::collections::HashSet::new();

    // Cuantizamos posiciones a 1e-2 mm para emparejar vértices coincidentes en los carriles tangentes.
    let quant = |p: [f32; 3]| -> (i64, i64, i64) {
        (
            (f64::from(p[0]) * 100.0).round() as i64,
            (f64::from(p[1]) * 100.0).round() as i64,
            (f64::from(p[2]) * 100.0).round() as i64,
        )
    };
    let mut pt_id_map: std::collections::HashMap<(i64, i64, i64), u32> =
        std::collections::HashMap::new();
    let mut next_pid = 0u32;
    let mut pid_of = |p: [f32; 3]| -> u32 {
        *pt_id_map.entry(quant(p)).or_insert_with(|| {
            let id = next_pid;
            next_pid += 1;
            id
        })
    };

    let mut radii_samples: Vec<f64> = Vec::new();
    for (&tri, &f_idx) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let group = mesh
            .face_groups
            .get(f_idx as usize)
            .copied()
            .unwrap_or(FaceGroup::Unidentified);
        let p = [
            mesh.positions[tri[0] as usize],
            mesh.positions[tri[1] as usize],
            mesh.positions[tri[2] as usize],
        ];
        let n = [
            mesh.normals[tri[0] as usize],
            mesh.normals[tri[1] as usize],
            mesh.normals[tri[2] as usize],
        ];
        let ids = [pid_of(p[0]), pid_of(p[1]), pid_of(p[2])];
        if group == fillet_group {
            let face_set = fillet_face_verts.entry(f_idx).or_default();
            for k in 0..3 {
                face_set.insert(ids[k]);
                fillet_pts.push([f64::from(p[k][0]), f64::from(p[k][1]), f64::from(p[k][2])]);
                fillet_vert_normals.entry(ids[k]).or_insert_with(|| {
                    normalize3([f64::from(n[k][0]), f64::from(n[k][1]), f64::from(n[k][2])])
                });
            }
            // Estimación exacta del radio de curvatura transversal R = |Δp · Δn| / |Δn|²
            // (invariante frente a la inclinación longitudinal de aristas diagonales del empalme).
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                let dp = [
                    f64::from(p[j][0] - p[i][0]),
                    f64::from(p[j][1] - p[i][1]),
                    f64::from(p[j][2] - p[i][2]),
                ];
                let dn = [
                    f64::from(n[j][0] - n[i][0]),
                    f64::from(n[j][1] - n[i][1]),
                    f64::from(n[j][2] - n[i][2]),
                ];
                let dn_sq = dn[0] * dn[0] + dn[1] * dn[1] + dn[2] * dn[2];
                if dn_sq > 0.02 {
                    let dp_dot_dn = (dp[0] * dn[0] + dp[1] * dn[1] + dp[2] * dn[2]).abs();
                    let r_est = dp_dot_dn / dn_sq;
                    if r_est > requested_radius_mm * 0.25 && r_est < requested_radius_mm * 4.0 {
                        radii_samples.push(r_est);
                    }
                }
            }
        } else if group == FaceGroup::HubWall
            || group == FaceGroup::ShroudWall
            || matches!(
                group,
                FaceGroup::Blade {
                    index,
                    part: BladePart::Pressure | BladePart::Suction,
                } if index == blade
            )
        {
            for k in 0..3 {
                match group {
                    FaceGroup::HubWall => {
                        hub_verts.insert(ids[k]);
                    }
                    FaceGroup::ShroudWall => {
                        shroud_verts.insert(ids[k]);
                    }
                    FaceGroup::Blade {
                        part: BladePart::Pressure,
                        ..
                    } => {
                        pressure_verts.insert(ids[k]);
                    }
                    FaceGroup::Blade {
                        part: BladePart::Suction,
                        ..
                    } => {
                        suction_verts.insert(ids[k]);
                    }
                    _ => {}
                }
                adj_vert_normals
                    .entry(ids[k])
                    .or_default()
                    .push(normalize3([
                        f64::from(n[k][0]),
                        f64::from(n[k][1]),
                        f64::from(n[k][2]),
                    ]));
            }
        }
    }

    if fillet_pts.is_empty() {
        return Err(CadError::Stage {
            stage: "validar empalme de raíz",
            message: "la teselación no contiene triángulos de empalme".into(),
        });
    }

    // Verificar cobertura bilateral real en cada pared solicitada (Presión y Succión en Cubo/Corona).
    let mut hub_p = false;
    let mut hub_s = false;
    let mut shroud_p = false;
    let mut shroud_s = false;
    for verts in fillet_face_verts.values() {
        let on_hub = verts.iter().any(|id| hub_verts.contains(id));
        let on_shroud = verts.iter().any(|id| shroud_verts.contains(id));
        let on_p = verts.iter().any(|id| pressure_verts.contains(id));
        let on_s = verts.iter().any(|id| suction_verts.contains(id));
        if on_hub && on_p {
            hub_p = true;
        }
        if on_hub && on_s {
            hub_s = true;
        }
        if on_shroud && on_p {
            shroud_p = true;
        }
        if on_shroud && on_s {
            shroud_s = true;
        }
    }
    if spec.hub && (!hub_p || !hub_s) {
        let missing = match (hub_p, hub_s) {
            (false, false) => "Presión ni Succión",
            (false, true) => "Presión",
            (true, false) => "Succión",
            (true, true) => "",
        };
        return Err(CadError::Stage {
            stage: "validar cobertura de empalme",
            message: format!("el empalme del álabe {blade} en Cubo no cubre el lado de {missing}"),
        });
    }
    if spec.shroud && (!shroud_p || !shroud_s) {
        let missing = match (shroud_p, shroud_s) {
            (false, false) => "Presión ni Succión",
            (false, true) => "Presión",
            (true, false) => "Succión",
            (true, true) => "",
        };
        return Err(CadError::Stage {
            stage: "validar cobertura de empalme",
            message: format!(
                "el empalme del álabe {blade} en Corona no cubre el lado de {missing}"
            ),
        });
    }

    // Mediana de radios locales medidos sobre los arcos transversales del empalme.
    let measured_radius_mm = if radii_samples.is_empty() {
        requested_radius_mm
    } else {
        radii_samples.sort_by(f64::total_cmp);
        radii_samples[radii_samples.len() / 2]
    };

    // Error de tangencia G1 en los vértices de carril compartidos empalme ↔ (álabe o pared).
    let mut tangency_angles: Vec<f64> = Vec::new();
    for (pid, fn0) in &fillet_vert_normals {
        if let Some(a_norms) = adj_vert_normals.get(pid) {
            let best_deg = a_norms
                .iter()
                .map(|an0| {
                    let dot =
                        (fn0[0] * an0[0] + fn0[1] * an0[1] + fn0[2] * an0[2]).clamp(-1.0, 1.0);
                    dot.acos().to_degrees()
                })
                .fold(f64::INFINITY, f64::min);
            if best_deg.is_finite() {
                tangency_angles.push(best_deg);
            }
        }
    }
    tangency_angles.sort_by(f64::total_cmp);
    // Percentil 90 sobre todos los vértices de carril tangentes.
    let max_tangency_deg = if tangency_angles.is_empty() {
        0.0
    } else {
        let idx = ((tangency_angles.len() - 1) as f64 * 0.90).floor() as usize;
        tangency_angles[idx]
    };

    // Holgura mínima desde las caras del empalme del álabe 1 hasta el álabe vecino 2.
    let neighbor = if blade_count <= 1 {
        1
    } else {
        (blade % blade_count) + 1
    };
    let min_neighbor_clearance_mm = if neighbor == blade {
        f64::INFINITY
    } else {
        let mut neighbor_pts: Vec<[f64; 3]> = Vec::new();
        for (&tri, &f_idx) in mesh.triangles.iter().zip(&mesh.tri_face) {
            let group = mesh
                .face_groups
                .get(f_idx as usize)
                .copied()
                .unwrap_or(FaceGroup::Unidentified);
            if group.blade_index() == Some(neighbor) {
                let p = mesh.positions[tri[0] as usize];
                neighbor_pts.push([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
            }
        }
        min_cloud_distance(&fillet_pts, &neighbor_pts)
    };

    let throat_after_mm = measure_passage_throat_mm(mesh, blade, blade_count);

    // Comprobaciones de aceptación antes de replicar al resto del rodete.
    if (measured_radius_mm - requested_radius_mm).abs() > requested_radius_mm * 0.35 + 0.25 {
        return Err(CadError::Stage {
            stage: "validar radio de empalme",
            message: format!(
                "radio medido {measured_radius_mm:.2} mm lejos del pedido {requested_radius_mm:.2} mm"
            ),
        });
    }
    if max_tangency_deg > 12.0 {
        return Err(CadError::Stage {
            stage: "validar tangencia de empalme",
            message: format!("desviación de tangencia excesiva: {max_tangency_deg:.2}°"),
        });
    }
    if min_neighbor_clearance_mm < 0.5 {
        return Err(CadError::Stage {
            stage: "validar holgura de empalme",
            message: format!(
                "el empalme invade el paso hacia el álabe vecino (holgura {min_neighbor_clearance_mm:.2} mm)"
            ),
        });
    }
    if throat_before_mm.is_finite()
        && throat_after_mm.is_finite()
        && throat_after_mm < throat_before_mm * 0.50
    {
        return Err(CadError::Stage {
            stage: "validar garganta tras empalme",
            message: format!(
                "la garganta cayó de {throat_before_mm:.2} mm a {throat_after_mm:.2} mm"
            ),
        });
    }

    Ok(FilletValidation {
        measured_radius_mm,
        max_tangency_deg,
        min_neighbor_clearance_mm,
        throat_after_mm,
    })
}

/// Mide la distancia mínima entre el álabe `blade` (incluyendo sus empalmes de raíz)
/// y el álabe vecino siguiente en la periodicidad rotacional.
fn measure_passage_throat_mm(mesh: &DisplayMesh, blade: u32, blade_count: u32) -> f64 {
    if blade_count <= 1 {
        return f64::INFINITY;
    }
    let neighbor = (blade % blade_count) + 1;
    let mut pts_a = Vec::new();
    let mut pts_b = Vec::new();
    for (&tri, &f_idx) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let group = mesh
            .face_groups
            .get(f_idx as usize)
            .copied()
            .unwrap_or(FaceGroup::Unidentified);
        let p = mesh.positions[tri[0] as usize];
        let pt = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
        if group.blade_index() == Some(blade) {
            pts_a.push(pt);
        } else if group.blade_index() == Some(neighbor) {
            pts_b.push(pt);
        }
    }
    min_cloud_distance(&pts_a, &pts_b)
}

fn min_cloud_distance(a: &[[f64; 3]], b: &[[f64; 3]]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return f64::INFINITY;
    }
    // Deduplicamos espacialmente a 0,5 mm para cubrir todo el álabe sin sesgo de muestreo.
    let dedup = |pts: &[[f64; 3]]| -> Vec<[f64; 3]> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for &p in pts {
            let key = (
                (p[0] * 2.0).round() as i64,
                (p[1] * 2.0).round() as i64,
                (p[2] * 2.0).round() as i64,
            );
            if seen.insert(key) {
                out.push(p);
            }
        }
        out
    };
    let da = dedup(a);
    let db = dedup(b);
    let step_a = (da.len() / 1200).max(1);
    let step_b = (db.len() / 1200).max(1);
    let mut best_sq = f64::INFINITY;
    for pa in da.iter().step_by(step_a) {
        for pb in db.iter().step_by(step_b) {
            let dx = pa[0] - pb[0];
            let dy = pa[1] - pb[1];
            let dz = pa[2] - pb[2];
            let d2 = dx * dx + dy * dy + dz * dz;
            if d2 < best_sq {
                best_sq = d2;
            }
        }
    }
    best_sq.sqrt()
}

/// Volumen con signo de una malla cerrada de triángulos por el teorema de la divergencia.
fn closed_mesh_volume_mm3(mesh: &DisplayMesh) -> f64 {
    let mut vol6 = 0.0_f64;
    for &[i0, i1, i2] in &mesh.triangles {
        let a = mesh.positions[i0 as usize];
        let b = mesh.positions[i1 as usize];
        let c = mesh.positions[i2 as usize];
        let ax = f64::from(a[0]);
        let ay = f64::from(a[1]);
        let az = f64::from(a[2]);
        let bx = f64::from(b[0]);
        let by = f64::from(b[1]);
        let bz = f64::from(b[2]);
        let cx = f64::from(c[0]);
        let cy = f64::from(c[1]);
        let cz = f64::from(c[2]);
        vol6 += ax * (by * cz - bz * cy) + ay * (bz * cx - bx * cz) + az * (bx * cy - by * cx);
    }
    (vol6 / 6.0).abs()
}

fn normalize3(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-12 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_radial_impeller(
        blade_count: u32,
        thickness_mm: f64,
    ) -> (Vec<[f64; 3]>, Vec<[f64; 3]>) {
        // Rejilla simple de álabe cilíndrico radial (8 estaciones x 4 fibras) en eje Z.
        let stations = 8usize;
        let span = 4usize;
        let mut pressure = Vec::with_capacity(stations * span);
        let mut suction = Vec::with_capacity(stations * span);
        let z_vals = [18.0, 26.0, 34.0, 42.0];
        for i in 0..stations {
            let t = i as f64 / (stations - 1) as f64;
            let r = 38.0 + t * (92.0 - 38.0);
            let theta = t * 0.75;
            let dtheta = (0.5 * thickness_mm) / r;
            for &z in &z_vals {
                let tp = theta - dtheta;
                let ts = theta + dtheta;
                pressure.push([r * tp.cos(), r * tp.sin(), z]);
                suction.push([r * ts.cos(), r * ts.sin(), z]);
            }
        }
        let _ = blade_count;
        (pressure, suction)
    }

    fn build_synthetic(blade_count: u32, thickness_mm: f64) -> ImpellerSolid {
        let (pressure, suction) = synthetic_radial_impeller(blade_count, thickness_mm);
        let hub_wall = [[12.0, 25.0], [22.0, 34.0], [24.0, 90.0]];
        let hub_outer = [[6.0, 25.0], [18.0, 34.0], [18.0, 90.0]];
        let hub_inlet = [[6.0, 12.5], [12.0, 12.5]];

        let shroud_wall = [[38.0, 36.0], [36.0, 90.0]];
        let shroud_outer = [[43.0, 36.0], [41.0, 90.0]];
        let shroud_inlet: &[[f64; 2]] = &[];

        let input = ImpellerInput {
            hub: Section {
                wall: &hub_wall,
                outer: &hub_outer,
                inlet: &hub_inlet,
                face_spans: &[],
                inlet_spans: &[],
            },
            shroud: Section {
                wall: &shroud_wall,
                outer: &shroud_outer,
                inlet: shroud_inlet,
                face_spans: &[],
                inlet_spans: &[],
            },
            blade: Blade {
                pressure: &pressure,
                suction: &suction,
                span: 4,
                count: blade_count,
            },
            outlet_radius_mm: 90.0,
            leading_edge_cut: None,
        };
        ImpellerSolid::build(&input).expect("impulsor sintético válido")
    }

    #[test]
    fn builds_impeller_preserving_blade_face_identities_across_regeneration() {
        let first = build_synthetic(5, 4.0);
        let second = build_synthetic(5, 5.2);

        for solid in [&first, &second] {
            let m = solid.metrics();
            assert!((m.diameter_mm - 180.0).abs() < 0.05, "D2={}", m.diameter_mm);
            assert!(
                (m.bore_diameter_mm - 25.0).abs() < 0.05,
                "bore={}",
                m.bore_diameter_mm
            );
            assert!(m.volume_mm3 > 0.0);

            for blade_idx in 1..=5 {
                let ps = FaceGroup::Blade {
                    index: blade_idx,
                    part: BladePart::Pressure,
                };
                let ss = FaceGroup::Blade {
                    index: blade_idx,
                    part: BladePart::Suction,
                };
                assert!(
                    solid.face_groups().contains(&ps),
                    "falta {} en {:?}",
                    ps.label(),
                    solid.face_groups()
                );
                assert!(
                    solid.face_groups().contains(&ss),
                    "falta {} en {:?}",
                    ss.label(),
                    solid.face_groups()
                );
            }
            assert!(solid.face_groups().iter().any(|g| g.is_hub()));
            assert!(solid.face_groups().iter().any(|g| g.is_shroud()));

            let mesh = solid.tessellate(DisplayQuality::Normal).expect("teselado");
            assert!(!mesh.triangles.is_empty());
            assert_eq!(mesh.triangles.len(), mesh.tri_face.len());
            assert!(!mesh.edges.is_empty());

            // Comprobar que Álabe 3 → Succión tiene triángulos dibujables.
            let target = FaceGroup::Blade {
                index: 3,
                part: BladePart::Suction,
            };
            let target_tris = mesh
                .tri_face
                .iter()
                .filter(|&&f| mesh.face_groups.get(f as usize) == Some(&target))
                .count();
            assert!(target_tris > 0, "Álabe 3 → Succión sin triángulos");
        }
    }

    #[test]
    fn builds_and_validates_root_fillet_in_single_passage_then_full_impeller() {
        let base = build_synthetic(5, 4.0);
        let spec = RootFilletSpec {
            radius_mm: 2.0,
            hub: true,
            shroud: true,
        };
        let filleted = base
            .with_root_fillet(spec, true)
            .expect("empalme de raíz de 2 mm válido en rodete sintético");
        let report = filleted.root_fillet().expect("informe de empalme");
        assert_eq!(report.blades_filleted, 5);
        assert!(report.fillet_face_count >= 10);
        assert!(
            (report.measured_radius_mm - 2.0).abs() < 0.6,
            "radio medido={}",
            report.measured_radius_mm
        );
        assert!(
            report.max_tangency_deg < 8.0,
            "tangencia={}",
            report.max_tangency_deg
        );
        assert!(
            report.min_neighbor_clearance_mm > 2.0,
            "holgura={}",
            report.min_neighbor_clearance_mm
        );
        assert!(
            report.throat_after_mm > 2.0,
            "garganta={}",
            report.throat_after_mm
        );

        let mesh = filleted
            .tessellate(DisplayQuality::Normal)
            .expect("teselado con empalmes");
        for blade_idx in 1..=5 {
            let group = FaceGroup::Blade {
                index: blade_idx,
                part: BladePart::RootFillet,
            };
            assert!(
                filleted.face_groups().contains(&group),
                "falta {}",
                group.label()
            );
            let tris = mesh
                .tri_face
                .iter()
                .filter(|&&f| mesh.face_groups.get(f as usize) == Some(&group))
                .count();
            assert!(tris > 0, "{} sin triángulos", group.label());
        }
        println!(
            "synthetic_root_fillet: r={:.2}/{:.2} mm tang={:.2} deg clear={:.2} mm throat={:.2}->{:.2} mm faces={} blades={} build={:.0} ms",
            report.measured_radius_mm,
            report.requested_radius_mm,
            report.max_tangency_deg,
            report.min_neighbor_clearance_mm,
            report.throat_before_mm,
            report.throat_after_mm,
            report.fillet_face_count,
            report.blades_filleted,
            report.fillet_build_ms,
        );
    }
}
