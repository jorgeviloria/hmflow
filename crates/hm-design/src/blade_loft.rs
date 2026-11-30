//! Rejilla analítica neutra [`BladeLoftSpec`] en `f64` para loft NURBS directo
//! (SolidCore / OCCT) y croquis de perfiles por span en el visor 3D.
//!
//! Todos los puntos están en el marco canónico del impulsor (eje en `Z`,
//! coordenadas cartesianas `[x, y, z]` en milímetros, precisión `f64`).

use std::f64::consts::FRAC_PI_2;

use hm_geometry::blade_edges::BladeEdges;
use hm_geometry::blade_setup::{BladeShape, ThicknessDirection};

use crate::geometry::{
    ConformalPoint, Fiber, ImpellerGeometry, analytic_thickness_normal, developed_chord,
};
use crate::meanline::SpanCamber;
use crate::meridian::MeridionalModel;
use crate::{DesignError, DesignResult};

/// Radio mínimo seguro (mm) al extender la raíz del álabe más allá del cubo,
/// evitando cruzar el eje o invertir radios.
const MIN_EXTENDED_ROOT_RADIUS_MM: f64 = 1.0;

/// Perfil 3D analítico de un span del álabe en marco canónico eje `Z` (mm, `f64`).
#[derive(Debug, Clone, PartialEq)]
pub struct BladeLoftSpan {
    /// Fracción de caudal de cubo (`0.0`) a tapa (`1.0`).
    pub span_fraction: f64,
    /// Fibra estándar equivalente si coincide con 0, 25 %, 50 %, 75 % o 100 %.
    pub fiber: Option<Fiber>,
    /// Línea media `[x, y, z]` en mm.
    pub mean: Vec<[f64; 3]>,
    /// Cara de presión `[x, y, z]` en mm.
    pub pressure: Vec<[f64; 3]>,
    /// Cara de succión `[x, y, z]` en mm.
    pub suction: Vec<[f64; 3]>,
    /// Ángulo de salida β2B del span, rad (para prolongación conforme en salida).
    pub beta2_rad: f64,
    /// Espesor de cuerpo en el borde de salida, mm.
    pub trailing_thickness_mm: f64,
    /// Tangente meridional unitaria `[dz/dM, dr/dM]` en el borde de salida.
    pub exit_meridian_unit: [f64; 2],
}

impl BladeLoftSpan {
    /// Contorno cerrado `[PS(LE→TE), SS(TE→LE), PS(LE)]` en mm para dibujar los
    /// croquis de perfiles por span en el visor 3D.
    #[must_use]
    pub fn closed_profile_mm(&self) -> Vec<[f64; 3]> {
        if self.pressure.is_empty() || self.suction.is_empty() {
            return Vec::new();
        }
        let mut loop_pts = Vec::with_capacity(self.pressure.len() + self.suction.len() + 1);
        loop_pts.extend_from_slice(&self.pressure);
        // Si PS y SS coinciden en TE (borde redondeado), evitar punto duplicado.
        let skip_te = usize::from(
            dist3(
                *self.pressure.last().unwrap(),
                *self.suction.last().unwrap(),
            ) < 1.0e-5,
        );
        for &p in self.suction.iter().rev().skip(skip_te) {
            loop_pts.push(p);
        }
        if dist3(*loop_pts.last().unwrap(), self.pressure[0]) > 1.0e-5 {
            loop_pts.push(self.pressure[0]);
        }
        loop_pts
    }
}

/// Rejilla extendida y lista para recorte B-Rep en SolidCore / OCCT (`f64`, mm, eje `Z`).
#[derive(Debug, Clone, PartialEq)]
pub struct CadBladeGrid {
    /// Puntos de la cara de presión en orden `[station * span + row]`, mm.
    pub pressure: Vec<[f64; 3]>,
    /// Puntos de la cara de succión en orden `[station * span + row]`, mm.
    pub suction: Vec<[f64; 3]>,
    /// Número de columnas de span (`N + 2` con extensión de raíz y punta, o `2` en reglada).
    pub span: usize,
    /// Número de estaciones a lo largo de la cuerda.
    pub stations: usize,
    /// `true` cuando las superficies deben generarse regladas (grado 1 en dirección de span).
    pub ruled: bool,
}

/// Especificación neutra completa de loft del álabe en `f64` (mm, eje `Z`).
#[derive(Debug, Clone, PartialEq)]
pub struct BladeLoftSpec {
    pub spans: Vec<BladeLoftSpan>,
    pub blade_count: u32,
    pub outlet_radius_mm: f64,
    pub ruled: bool,
    pub rounded_le: bool,
    pub rounded_te: bool,
    /// Segmento meridional del borde de ataque `[[z_hub_mm, r_hub_mm], [z_shroud_mm, r_shroud_mm]]`
    /// para álabes 2D cilíndricos con meridiano conocido (recorte inclinado CAD en F.2 y
    /// cálculo exacto de altura de garganta `b1`).
    pub leading_edge_zr_mm: Option<[[f64; 2]; 2]>,
}

impl BladeLoftSpec {
    /// Devuelve el segmento meridional del borde de ataque si el álabe 2D tiene
    /// entrada inclinada (`|r_shroud - r_hub| > 0,1 mm`) y borde romo (`!rounded_le`),
    /// requiriendo recorte por revolución. Cuando `rounded_le` está activo, cada span
    /// nace en su radio real `r_LE(span)` con nariz redondeada completa.
    #[must_use]
    pub fn inclined_leading_cut(&self) -> Option<[[f64; 2]; 2]> {
        if self.rounded_le {
            return None;
        }
        let seg = self.leading_edge_zr_mm?;
        ((seg[1][1] - seg[0][1]).abs() > 0.1).then_some(seg)
    }

    /// Prolonga la salida conformemente a `β = β2B` constante (`Δs ≈ 1.5 · e_TE`) y
    /// extiende raíz (cubo) y punta (tapa) siguiendo la tangente local de span con
    /// salvaguarda `r ≥ 1 mm`, devolviendo una [`CadBladeGrid`] lista para SolidCore.
    pub fn to_cad_grid(&self, root_tip_overlap_mm: f64) -> Result<CadBladeGrid, DesignError> {
        if self.spans.len() < 2 {
            return Err(DesignError::Input(
                "el loft del álabe requiere al menos 2 spans".into(),
            ));
        }
        let span_indices: Vec<usize> = if self.ruled && self.spans.len() > 2 {
            vec![0, self.spans.len() - 1]
        } else {
            (0..self.spans.len()).collect()
        };
        let n_spans = span_indices.len();
        let base_stations = self.spans[0].pressure.len();
        if base_stations < 2
            || self
                .spans
                .iter()
                .any(|s| s.pressure.len() != base_stations || s.suction.len() != base_stations)
        {
            return Err(DesignError::Input(
                "los spans del loft deben tener el mismo número de estaciones".into(),
            ));
        }

        // Prolongación conforme en la salida (Δs = 1.5 · e_TE) cuando el borde de salida
        // no es redondeado (para recorte limpio contra D2 o el cono oblicuo de descarga).
        let extend_outlet = !self.rounded_te;
        let out_stations = base_stations + usize::from(extend_outlet);
        let (mut r_min_te, mut r_max_te) = (f64::INFINITY, f64::NEG_INFINITY);
        for &idx in &span_indices {
            if let Some(p) = self.spans[idx].mean.last() {
                let r = p[0].hypot(p[1]);
                r_min_te = r_min_te.min(r);
                r_max_te = r_max_te.max(r);
            }
        }
        // En descargas radiales (|r_max - r_min| < 0,1 mm), prolongamos puramente en dirección
        // radial [0, 1] con Δs homogéneo para no introducir combadura axial entre spans.
        let radial_outlet = r_min_te.is_finite() && (r_max_te - r_min_te) < 0.1;
        let common_delta_s = span_indices
            .iter()
            .map(|&idx| (1.5 * self.spans[idx].trailing_thickness_mm).clamp(0.8, 12.0))
            .fold(0.8_f64, f64::max);

        let mut ext_pressure: Vec<Vec<[f64; 3]>> = Vec::with_capacity(n_spans);
        let mut ext_suction: Vec<Vec<[f64; 3]>> = Vec::with_capacity(n_spans);
        for &idx in &span_indices {
            let span = &self.spans[idx];
            let mut p_col = span.pressure.clone();
            let mut s_col = span.suction.clone();
            if extend_outlet {
                let (p_ext, s_ext) = conformal_outlet_extension(
                    span,
                    common_delta_s,
                    radial_outlet.then_some([0.0, 1.0]),
                );
                p_col.push(p_ext);
                s_col.push(s_ext);
            }
            ext_pressure.push(p_col);
            ext_suction.push(s_col);
        }

        let overlap = root_tip_overlap_mm.max(2.0);
        // En `Ruled3d` mantenemos exactamente 2 columnas (cubo extendido y tapa extendida)
        // para que SolidCore genere superficies regladas exactas de grado 1 en v.
        let out_span_count = if self.ruled && n_spans == 2 {
            2
        } else {
            n_spans + 2
        };
        let mut flat_p = Vec::with_capacity(out_stations * out_span_count);
        let mut flat_s = Vec::with_capacity(out_stations * out_span_count);

        for st in 0..out_stations {
            let row_p: Vec<[f64; 3]> = (0..n_spans).map(|k| ext_pressure[k][st]).collect();
            let row_s: Vec<[f64; 3]> = (0..n_spans).map(|k| ext_suction[k][st]).collect();
            let (root_p, tip_p) = extend_row_tangentially(&row_p, overlap);
            let (root_s, tip_s) = extend_row_tangentially(&row_s, overlap);
            if self.ruled && n_spans == 2 {
                flat_p.push(root_p);
                flat_p.push(tip_p);
                flat_s.push(root_s);
                flat_s.push(tip_s);
            } else {
                flat_p.push(root_p);
                flat_p.extend_from_slice(&row_p);
                flat_p.push(tip_p);
                flat_s.push(root_s);
                flat_s.extend_from_slice(&row_s);
                flat_s.push(tip_s);
            }
        }

        Ok(CadBladeGrid {
            pressure: flat_p,
            suction: flat_s,
            span: out_span_count,
            stations: out_stations,
            ruled: self.ruled,
        })
    }
}

/// Construye [`BladeLoftSpec`] en `f64` puro directamente desde `DesignResult` e
/// `ImpellerGeometry`, con muestreo adaptativo escalado por el espesor (`~0.10 · e`)
/// en los bordes redondeados y normales analíticas exactas.
pub fn build_blade_loft(
    result: &DesignResult,
    impeller: &ImpellerGeometry,
    meridian: Option<&MeridionalModel>,
) -> Result<BladeLoftSpec, DesignError> {
    let edges = result.selection.blade_edges;
    let direction = result.selection.thickness_direction;
    let shape = result.selection.blade_shape;

    // Fase F.1 (Fabricabilidad 2D — Gülich §7.2.2 · rodete radial 2D):
    // Un álabe 2D es una extrusión cilíndrica axial exacta (generatrices rectas paralelas
    // al eje Z, grado 1 en v, normal de espesor puramente plana dz = 0, dr = 1).
    if !result.selection.uses_blade_fibers() {
        return build_2d_cylindrical_loft(result, impeller, meridian, edges, direction);
    }

    let ruled = shape == BladeShape::Ruled3d;

    // Seleccionar los spans base en 3D y blindar Ruled3d siempre a exactamente 2 spans (Cubo y Tapa),
    // incluso cuando se recurra al respaldo desde `impeller.fibers`.
    let mut raw_spans: Vec<SpanCamber> = if !impeller.spans.is_empty() {
        impeller.spans.clone()
    } else {
        impeller
            .fibers
            .iter()
            .map(|f| SpanCamber {
                span_fraction: f.fiber.section_index() as f64 / 4.0,
                fiber: Some(f.fiber),
                points: f.points.clone(),
                curvature_tm: Vec::new(),
                has_inflection: false,
                wrap_angle: f.wrap_angle,
                overlap: f.overlap,
                length: f.length,
                warnings: Vec::new(),
            })
            .collect()
    };
    if ruled && raw_spans.len() >= 2 {
        raw_spans = vec![raw_spans[0].clone(), raw_spans[raw_spans.len() - 1].clone()];
    }

    if raw_spans.len() < 2 {
        return Err(DesignError::Input(
            "se necesitan al menos dos spans para construir BladeLoftSpec".into(),
        ));
    }

    // Construir parámetros normalizados de muestreo adaptativo comunes a todos los spans
    // (denso ~0.10·e en transiciones de bordes redondeados y uniforme en el cuerpo).
    let ref_span = &raw_spans[raw_spans.len() / 2];
    let sample_s = adaptive_chord_parameters(ref_span, edges);

    // En `Free3d` (`!ruled`) alineamos todos los spans por la misma fracción de estación
    // meridional de `ref_span`, evitando el desfase entre cubo, media y tapa causado por
    // diferencias de longitud de cuerda 3D al variar β1 o el envolvimiento con el span.
    let sampled: Vec<Vec<SampledPoint>> = if ruled {
        raw_spans
            .iter()
            .map(|span| resample_span_by_chord(span, &sample_s))
            .collect()
    } else {
        let sample_u = station_fractions_from_chord(ref_span, &sample_s);
        raw_spans
            .iter()
            .map(|span| resample_span_by_station_fraction(span, &sample_u))
            .collect()
    };

    // En descargas radiales de álabe 3D libre (`!ruled`), la normal meridional en S1 (`PerpendicularToMeanLine`)
    // apunta axialmente en sentidos opuestos entre cubo y tapa; usar la normal real de la superficie 3D
    // (`PerpendicularToSurface`) evita pellizcos cóncavos en PS/SS hacia la salida D₂.
    let (mut r_min_te, mut r_max_te) = (f64::INFINITY, f64::NEG_INFINITY);
    for span in &raw_spans {
        if let Some(p) = span.points.last() {
            let r_mm = p.r * 1000.0;
            r_min_te = r_min_te.min(r_mm);
            r_max_te = r_max_te.max(r_mm);
        }
    }
    let radial_outlet = r_min_te.is_finite() && (r_max_te - r_min_te) < 0.1;
    let eff_direction =
        if !ruled && radial_outlet && direction == ThicknessDirection::PerpendicularToMeanLine {
            ThicknessDirection::PerpendicularToSurface
        } else {
            direction
        };

    let n_spans = sampled.len();
    let n_st = sample_s.len();
    let mut loft_spans = Vec::with_capacity(n_spans);

    for k in 0..n_spans {
        let span = &raw_spans[k];
        let col = &sampled[k];
        let chord_mm = col.last().map_or(0.0, |p| p.chord_mm);
        let outlet_thick_mm = col.last().map_or(0.0, |p| p.thickness_mm);
        let beta2 = col
            .last()
            .map_or(result.selection.beta2_deg.to_radians(), |p| p.beta);

        let mut mean = Vec::with_capacity(n_st);
        let mut pressure = Vec::with_capacity(n_st);
        let mut suction = Vec::with_capacity(n_st);
        let mut exit_meridian_unit = [0.0, 1.0];

        for j in 0..n_st {
            let p = col[j];
            let prev = col[j.saturating_sub(1)];
            let next = col[(j + 1).min(n_st - 1)];
            let dz = next.z_mm - prev.z_mm;
            let dr = next.r_mm - prev.r_mm;
            let dlen = dz.hypot(dr);
            let m_unit = if dlen > 1.0e-12 {
                [dz / dlen, dr / dlen]
            } else {
                [0.0, 1.0]
            };
            if j + 1 == n_st {
                exit_meridian_unit = m_unit;
            }
            let span_tangent_xyz = (eff_direction == ThicknessDirection::PerpendicularToSurface)
                .then(|| {
                    let k_lo = k.saturating_sub(1);
                    let k_hi = (k + 1).min(n_spans - 1);
                    let a = sampled[k_lo][j].xyz_mm();
                    let b = sampled[k_hi][j].xyz_mm();
                    [b[0] - a[0], b[1] - a[1], b[2] - a[2]]
                });
            let normal =
                analytic_thickness_normal(eff_direction, p.theta, p.beta, m_unit, span_tangent_xyz);
            let [ps_off, ss_off] = edges.offsets_with_tip(
                p.chord_mm,
                chord_mm,
                span.span_fraction,
                [p.thickness_mm, outlet_thick_mm],
            );
            let c = p.xyz_mm();
            mean.push(c);
            pressure.push([
                c[0] + normal[0] * ps_off,
                c[1] + normal[1] * ps_off,
                c[2] + normal[2] * ps_off,
            ]);
            suction.push([
                c[0] + normal[0] * ss_off,
                c[1] + normal[1] * ss_off,
                c[2] + normal[2] * ss_off,
            ]);
        }

        loft_spans.push(BladeLoftSpan {
            span_fraction: span.span_fraction,
            fiber: span.fiber,
            mean,
            pressure,
            suction,
            beta2_rad: beta2,
            trailing_thickness_mm: outlet_thick_mm,
            exit_meridian_unit,
        });
    }

    // Bloque A.4: si el borde de salida pide recorte meridional inclinado (`meridional_cutoff`),
    // recortar/prolongar en f64 las caras PS y SS exactamente hasta el cono/plano de salida.
    if edges.trailing.meridional_cutoff && loft_spans.len() >= 2 {
        apply_meridional_cutoff(&mut loft_spans);
    }

    Ok(BladeLoftSpec {
        spans: loft_spans,
        blade_count: result.selection.blade_count,
        outlet_radius_mm: result.d2.si * 500.0,
        ruled,
        rounded_le: edges.leading.shape.rounded(),
        rounded_te: edges.trailing.shape.rounded(),
        leading_edge_zr_mm: None,
    })
}

/// Construye un [`BladeLoftSpec`] estrictamente cilíndrico (extrusión axial de grado 1
/// paralela al eje `Z`) para cualquier álabe 2D (`Free2d`, `CircularArc2d`, `LogSpiral2d`).
///
/// - Una única curva plana `(r, θ, β, e)` evaluada en `z = 0` con normal plana `[0, 1]`.
/// - Exactamente 2 spans (`Hub` y `Shroud`) con coordenadas `(x, y)` idénticas bit a bit,
///   garantizando que SolidCore genere superficies regladas verticales sin cintura cóncava
///   ni contrasalida de desmoldeo.
/// - Conserva en `leading_edge_zr_mm` el segmento meridional real del borde de ataque.
fn build_2d_cylindrical_loft(
    result: &DesignResult,
    impeller: &ImpellerGeometry,
    meridian: Option<&MeridionalModel>,
    edges: BladeEdges,
    direction: ThicknessDirection,
) -> Result<BladeLoftSpec, DesignError> {
    // 1. Determinar rango radial real [r_min, r_max], rango axial [z_span0, z_span1]
    //    (preservando la orientación Hub → Shroud) y segmento meridional de ataque.
    let (r_min_m, r_max_m, z_span0_mm, z_span1_mm, leading_edge_zr_mm) =
        if impeller.projected_2d_spans.len() >= 2 {
            let hub = &impeller.projected_2d_spans[0];
            let shroud = impeller
                .projected_2d_spans
                .last()
                .expect("al menos 2 spans proyectados");
            let mut r_min = f64::INFINITY;
            let mut r_max = 0.0_f64;
            let mut z_min = f64::INFINITY;
            let mut z_max = f64::NEG_INFINITY;
            for sp in &impeller.projected_2d_spans {
                for p in &sp.points {
                    r_min = r_min.min(p.r);
                    r_max = r_max.max(p.r);
                    z_min = z_min.min(p.z * 1000.0);
                    z_max = z_max.max(p.z * 1000.0);
                }
            }
            if (z_max - z_min).abs() < 1.0 {
                let b2_mm = (result.b2.si * 1000.0).max(1.0);
                z_max = z_min + b2_mm;
            }
            let hub_z_avg =
                hub.points.iter().map(|p| p.z).sum::<f64>() / hub.points.len().max(1) as f64;
            let shroud_z_avg =
                shroud.points.iter().map(|p| p.z).sum::<f64>() / shroud.points.len().max(1) as f64;
            let (z0, z1) = if hub_z_avg >= shroud_z_avg {
                (z_max, z_min)
            } else {
                (z_min, z_max)
            };
            let le_seg = hub
                .points
                .first()
                .zip(shroud.points.first())
                .map(|(h, s)| [[h.z * 1000.0, h.r * 1000.0], [s.z * 1000.0, s.r * 1000.0]]);
            (r_min, r_max, z0, z1, le_seg)
        } else {
            let r_min = impeller.blade.first().map_or(result.d1.si * 0.5, |p| p.r);
            let r_max = impeller.blade.last().map_or(result.d2.si * 0.5, |p| p.r);
            let z_shroud = meridian
                .and_then(|m| m.blade_meridian().stations.last().map(|s| s.width))
                .unwrap_or(result.b2.si * 1000.0)
                .max(1.0);
            (r_min, r_max, 0.0, z_shroud, None)
        };

    // 1b. Si es cilíndrica 2D con borde de ataque inclinado y nariz redondeada
    //     (Bézier, Elipse o Lineal), generamos cada span sobre la misma curva plana 2D
    //     arrancando en su propio radio `r_LE(span)` para que la nariz redondeada recorra
    //     todo el borde de ataque de cubo a tapa sin ser rebanada por el corte cónico.
    if edges.leading.shape.rounded()
        && leading_edge_zr_mm.is_some_and(|[a, b]| (b[1] - a[1]).abs() > 0.1)
        && impeller.projected_2d_spans.len() >= 2
        && let Some(curve) = &impeller.plan_curve_2d
    {
        return build_2d_inclined_rounded_loft(
            result,
            impeller,
            curve,
            edges,
            direction,
            leading_edge_zr_mm,
        );
    }

    // 2. Construir la curva plana única en z = 0 cubriendo [r_min_m, r_max_m].
    //    Si hay recorte inclinado en el borde de ataque (|r_shroud - r_hub| > 0,1 mm),
    //    prolongamos el arranque 2 mm hacia radios menores para que la extrusión vertical
    //    atraviese limpiamente todo el cono de entrada sin tangencia rasante en la raíz.
    let mut plan_points: Vec<ConformalPoint> = if let Some(curve) = &impeller.plan_curve_2d
        && r_max_m > r_min_m + 1.0e-6
    {
        const PLAN_STEPS: usize = 64;
        let mut pts: Vec<ConformalPoint> = Vec::with_capacity(PLAN_STEPS + 1);
        let mut ok = true;
        let mut arc = 0.0_f64;
        let mut m = 0.0_f64;
        for i in 0..=PLAN_STEPS {
            let f = i as f64 / PLAN_STEPS as f64;
            let r = r_min_m + f * (r_max_m - r_min_m);
            let Some((theta, beta)) = curve.eval_at_radius(r) else {
                ok = false;
                break;
            };
            if i > 0 {
                let prev_r = pts[i - 1usize].r;
                let dr = (r - prev_r).abs();
                arc += dr;
                m += 0.5 * (1.0 / prev_r.max(1.0e-6) + 1.0 / r.max(1.0e-6)) * dr;
            }
            pts.push(ConformalPoint {
                r,
                z: 0.0,
                arc,
                m,
                beta,
                theta,
                thickness: 0.0,
            });
        }
        if ok && pts.len() >= 2 {
            let lengths = developed_chord(pts.iter().map(|p| [0.0, p.r, p.theta]));
            let total = lengths.last().copied().unwrap_or(0.0);
            for (pt, &len) in pts.iter_mut().zip(&lengths) {
                let frac = if total > 0.0 {
                    (len / total).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                pt.thickness = crate::geometry::body_thickness_at(
                    &result.selection,
                    result.inlet_shroud.thickness,
                    result.outlet_shroud.thickness,
                    frac,
                );
            }
            pts
        } else {
            plan_points_from_blade(&impeller.blade)
        }
    } else {
        plan_points_from_blade(&impeller.blade)
    };

    if plan_points.len() >= 2 && leading_edge_zr_mm.is_some_and(|[a, b]| (b[1] - a[1]).abs() > 0.1)
    {
        let p0 = plan_points[0].clone();
        let ext_r = (p0.r - 0.002).max(0.002);
        let dr = p0.r - ext_r;
        if dr > 1.0e-5 {
            let ext_pt = if let Some(curve) = &impeller.plan_curve_2d
                && let Some((th, b)) = curve.eval_at_radius(ext_r)
            {
                ConformalPoint {
                    r: ext_r,
                    z: 0.0,
                    arc: 0.0,
                    m: 0.0,
                    beta: b,
                    theta: th,
                    thickness: p0.thickness,
                }
            } else {
                let dm = 0.5 * (1.0 / ext_r + 1.0 / p0.r.max(1.0e-6)) * dr;
                let dtheta = dm / p0.beta.tan().max(1.0e-4);
                ConformalPoint {
                    r: ext_r,
                    z: 0.0,
                    arc: 0.0,
                    m: 0.0,
                    beta: p0.beta,
                    theta: p0.theta - dtheta,
                    thickness: p0.thickness,
                }
            };
            plan_points.insert(0, ext_pt);
            let mut acc_arc = 0.0_f64;
            let mut acc_m = 0.0_f64;
            for i in 0..plan_points.len() {
                if i > 0 {
                    let prev_r = plan_points[i - 1].r;
                    let cur_r = plan_points[i].r;
                    let d = (cur_r - prev_r).abs();
                    acc_arc += d;
                    acc_m += 0.5 * (1.0 / prev_r.max(1.0e-6) + 1.0 / cur_r.max(1.0e-6)) * d;
                }
                plan_points[i].arc = acc_arc;
                plan_points[i].m = acc_m;
            }
        }
    }

    if plan_points.len() < 2 {
        return Err(DesignError::Input(
            "la curva plana 2D requiere al menos dos estaciones para construir el loft".into(),
        ));
    }

    let plan_span = SpanCamber {
        span_fraction: 0.5,
        fiber: Some(Fiber::Mean),
        points: plan_points,
        curvature_tm: Vec::new(),
        has_inflection: false,
        wrap_angle: impeller.wrap_angle,
        overlap: f64::from(result.selection.blade_count) * impeller.wrap_angle
            / std::f64::consts::TAU,
        length: crate::geometry::blade_length(&impeller.blade),
        warnings: Vec::new(),
    };

    // 3. Muestreo adaptativo único + normales estrictamente planas (dz = 0, dr = 1).
    let sample_s = adaptive_chord_parameters(&plan_span, edges);
    let col = resample_span_by_chord(&plan_span, &sample_s);
    let n_st = col.len();
    let chord_mm = col.last().map_or(0.0, |p| p.chord_mm);
    let outlet_thick_mm = col.last().map_or(0.0, |p| p.thickness_mm);
    let beta2 = col
        .last()
        .map_or(result.selection.beta2_deg.to_radians(), |p| p.beta);

    let mut mean_xy = Vec::with_capacity(n_st);
    let mut ps_xy = Vec::with_capacity(n_st);
    let mut ss_xy = Vec::with_capacity(n_st);

    let planar_dir = match direction {
        ThicknessDirection::Tangential => ThicknessDirection::Tangential,
        ThicknessDirection::PerpendicularToMeanLine
        | ThicknessDirection::PerpendicularToSurface => ThicknessDirection::PerpendicularToMeanLine,
    };

    for p in &col {
        let normal = analytic_thickness_normal(planar_dir, p.theta, p.beta, [0.0, 1.0], None);
        let [ps_off, ss_off] =
            edges.offsets_with_tip(p.chord_mm, chord_mm, 0.5, [p.thickness_mm, outlet_thick_mm]);
        let cx = p.r_mm * p.theta.cos();
        let cy = p.r_mm * p.theta.sin();
        mean_xy.push([cx, cy]);
        ps_xy.push([cx + normal[0] * ps_off, cy + normal[1] * ps_off]);
        ss_xy.push([cx + normal[0] * ss_off, cy + normal[1] * ss_off]);
    }

    let make_span = |span_fraction: f64, fiber: Fiber, z_mm: f64| BladeLoftSpan {
        span_fraction,
        fiber: Some(fiber),
        mean: mean_xy.iter().map(|&[x, y]| [x, y, z_mm]).collect(),
        pressure: ps_xy.iter().map(|&[x, y]| [x, y, z_mm]).collect(),
        suction: ss_xy.iter().map(|&[x, y]| [x, y, z_mm]).collect(),
        beta2_rad: beta2,
        trailing_thickness_mm: outlet_thick_mm,
        exit_meridian_unit: [0.0, 1.0],
    };

    Ok(BladeLoftSpec {
        spans: vec![
            make_span(0.0, Fiber::Hub, z_span0_mm),
            make_span(1.0, Fiber::Shroud, z_span1_mm),
        ],
        blade_count: result.selection.blade_count,
        outlet_radius_mm: result.d2.si * 500.0,
        ruled: true,
        rounded_le: edges.leading.shape.rounded(),
        rounded_te: edges.trailing.shape.rounded(),
        leading_edge_zr_mm,
    })
}

fn build_2d_inclined_rounded_loft(
    result: &DesignResult,
    impeller: &ImpellerGeometry,
    curve: &crate::meanline::PlanCurve2d,
    edges: BladeEdges,
    direction: ThicknessDirection,
    leading_edge_zr_mm: Option<[[f64; 2]; 2]>,
) -> Result<BladeLoftSpec, DesignError> {
    let planar_dir = match direction {
        ThicknessDirection::Tangential => ThicknessDirection::Tangential,
        ThicknessDirection::PerpendicularToMeanLine
        | ThicknessDirection::PerpendicularToSurface => ThicknessDirection::PerpendicularToMeanLine,
    };

    // Usamos el span medio para determinar un parámetro normalizado único u ∈ [0, 1]
    // con refinamiento en la nariz (entrada) y en la salida.
    let ref_idx = impeller.projected_2d_spans.len() / 2;
    let ref_params = adaptive_chord_parameters(&impeller.projected_2d_spans[ref_idx], edges);
    let n_st = ref_params.len();
    let r_global_min = impeller
        .projected_2d_spans
        .iter()
        .filter_map(|s| s.points.first().map(|p| p.r))
        .fold(f64::INFINITY, f64::min);
    let r_global_max = impeller
        .projected_2d_spans
        .iter()
        .filter_map(|s| s.points.last().map(|p| p.r))
        .fold(0.0_f64, f64::max);

    let mut loft_spans = Vec::with_capacity(impeller.projected_2d_spans.len());
    for sp in &impeller.projected_2d_spans {
        if sp.points.len() < 2 {
            continue;
        }
        let r0 = sp.points[0].r;
        let r1 = sp.points.last().unwrap().r;
        let z_at_r = |r_target: f64| -> f64 {
            let pts = &sp.points;
            if r_target <= pts[0].r {
                return pts[0].z * 1000.0;
            }
            for w in pts.windows(2) {
                let (ra, rb) = (w[0].r, w[1].r);
                if (rb - ra).abs() > 1e-12 && r_target <= rb + 1e-12 {
                    let t = ((r_target - ra) / (rb - ra)).clamp(0.0, 1.0);
                    return (w[0].z + t * (w[1].z - w[0].z)) * 1000.0;
                }
            }
            pts.last().unwrap().z * 1000.0
        };

        let mut pts: Vec<ConformalPoint> = Vec::with_capacity(n_st);
        let mut arc = 0.0_f64;
        let mut m = 0.0_f64;
        for (i, &u) in ref_params.iter().enumerate() {
            let r = r0 + u * (r1 - r0);
            let Some((theta, beta)) = curve.eval_at_radius(r) else {
                return Err(DesignError::Input(
                    "la curva plana 2D no cubre el radio de entrada del span".into(),
                ));
            };
            if i > 0 {
                let prev_r = pts[i - 1].r;
                let dr = (r - prev_r).abs();
                arc += dr;
                m += 0.5 * (1.0 / prev_r.max(1e-6) + 1.0 / r.max(1e-6)) * dr;
            }
            let global_frac = if r_global_max > r_global_min + 1e-9 {
                ((r - r_global_min) / (r_global_max - r_global_min)).clamp(0.0, 1.0)
            } else {
                u
            };
            let thickness = crate::geometry::body_thickness_at(
                &result.selection,
                result.inlet_shroud.thickness,
                result.outlet_shroud.thickness,
                global_frac,
            );
            pts.push(ConformalPoint {
                r,
                z: z_at_r(r) * 0.001,
                arc,
                m,
                beta,
                theta,
                thickness,
            });
        }

        let lengths = developed_chord(pts.iter().map(|p| [0.0, p.r, p.theta]));
        let chord_mm = lengths.last().copied().unwrap_or(0.0) * 1000.0;
        let outlet_thick_mm = pts.last().map_or(0.0, |p| p.thickness * 1000.0);
        let beta2 = pts
            .last()
            .map_or(result.selection.beta2_deg.to_radians(), |p| p.beta);

        let mut mean = Vec::with_capacity(n_st);
        let mut pressure = Vec::with_capacity(n_st);
        let mut suction = Vec::with_capacity(n_st);
        for (p, &len_m) in pts.iter().zip(&lengths) {
            let normal = analytic_thickness_normal(planar_dir, p.theta, p.beta, [0.0, 1.0], None);
            let [ps_off, ss_off] = edges.offsets_with_tip(
                len_m * 1000.0,
                chord_mm,
                sp.span_fraction,
                [p.thickness * 1000.0, outlet_thick_mm],
            );
            let r_mm = p.r * 1000.0;
            let z_mm = p.z * 1000.0;
            let cx = r_mm * p.theta.cos();
            let cy = r_mm * p.theta.sin();
            mean.push([cx, cy, z_mm]);
            pressure.push([cx + normal[0] * ps_off, cy + normal[1] * ps_off, z_mm]);
            suction.push([cx + normal[0] * ss_off, cy + normal[1] * ss_off, z_mm]);
        }

        loft_spans.push(BladeLoftSpan {
            span_fraction: sp.span_fraction,
            fiber: sp.fiber,
            mean,
            pressure,
            suction,
            beta2_rad: beta2,
            trailing_thickness_mm: outlet_thick_mm,
            exit_meridian_unit: [0.0, 1.0],
        });
    }

    Ok(BladeLoftSpec {
        spans: loft_spans,
        blade_count: result.selection.blade_count,
        outlet_radius_mm: result.d2.si * 500.0,
        ruled: false,
        rounded_le: edges.leading.shape.rounded(),
        rounded_te: edges.trailing.shape.rounded(),
        leading_edge_zr_mm,
    })
}

fn plan_points_from_blade(blade: &[crate::geometry::BladePoint]) -> Vec<ConformalPoint> {
    let mut arc = 0.0_f64;
    let mut m = 0.0_f64;
    let mut pts = Vec::with_capacity(blade.len());
    for (i, bp) in blade.iter().enumerate() {
        if i > 0 {
            let dr = (bp.r - blade[i - 1].r).abs();
            arc += dr;
            m += 0.5 * (1.0 / blade[i - 1].r.max(1.0e-6) + 1.0 / bp.r.max(1.0e-6)) * dr;
        }
        pts.push(ConformalPoint {
            r: bp.r,
            z: 0.0,
            arc,
            m,
            beta: bp.beta,
            theta: bp.theta,
            thickness: bp.thickness,
        });
    }
    pts
}

/// Recorta o prolonga en `f64` las caras `pressure` y `suction` de cada span hasta el
/// segmento meridional de salida (`[z_hub, r_hub] → [z_shroud, r_shroud]`).
fn apply_meridional_cutoff(spans: &mut [BladeLoftSpan]) {
    let n_spans = spans.len();
    if n_spans < 2 {
        return;
    }
    let zr_of = |p: [f64; 3]| [p[2], p[0].hypot(p[1])];
    let Some(&hub_end) = spans[0].mean.last() else {
        return;
    };
    let Some(&shroud_end) = spans[n_spans - 1].mean.last() else {
        return;
    };
    let origin = zr_of(hub_end);
    let tip = zr_of(shroud_end);
    let span_vec = [tip[0] - origin[0], tip[1] - origin[1]];
    let span_len = span_vec[0].hypot(span_vec[1]);
    if span_len <= 1.0e-9 {
        return;
    }
    let mid = n_spans / 2;
    let m_len = spans[mid].mean.len();
    if m_len < 2 {
        return;
    }
    let mid_end = zr_of(spans[mid].mean[m_len - 1]);
    let mid_prev = zr_of(spans[mid].mean[m_len - 2]);
    let forward = [mid_end[0] - mid_prev[0], mid_end[1] - mid_prev[1]];
    let mut normal = [-span_vec[1] / span_len, span_vec[0] / span_len];
    if normal[0] * forward[0] + normal[1] * forward[1] < 0.0 {
        normal = [-normal[0], -normal[1]];
    }
    let signed = |p: [f64; 3]| -> f64 {
        let zr = zr_of(p);
        (zr[0] - origin[0]) * normal[0] + (zr[1] - origin[1]) * normal[1]
    };

    for span in spans.iter_mut() {
        for face in [&mut span.pressure, &mut span.suction] {
            let count = face.len();
            if count < 2 {
                continue;
            }
            let outside = (0..count).find(|&i| signed(face[i]) > 1.0e-7);
            let last = face[count - 1];
            let prev = face[count - 2];
            let (crossing, a, b) = match outside {
                Some(0) => continue,
                Some(i) => (i, face[i - 1], face[i]),
                None if signed(last).abs() <= 1.0e-7 => continue,
                None => {
                    let dir = [last[0] - prev[0], last[1] - prev[1], last[2] - prev[2]];
                    let dlen = dir[0].hypot(dir[1].hypot(dir[2]));
                    if dlen <= 1.0e-12 {
                        continue;
                    }
                    let u = [dir[0] / dlen, dir[1] / dlen, dir[2] / dlen];
                    let step = span.trailing_thickness_mm.max(1.0);
                    let Some(ext) = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0]
                        .into_iter()
                        .map(|s| {
                            [
                                last[0] + u[0] * step * s,
                                last[1] + u[1] * step * s,
                                last[2] + u[2] * step * s,
                            ]
                        })
                        .find(|&p| signed(p) > 1.0e-7)
                    else {
                        continue;
                    };
                    (count, last, ext)
                }
            };
            let mut lo = 0.0_f64;
            let mut hi = 1.0_f64;
            for _ in 0..48 {
                let f = 0.5 * (lo + hi);
                let p = [
                    a[0] + f * (b[0] - a[0]),
                    a[1] + f * (b[1] - a[1]),
                    a[2] + f * (b[2] - a[2]),
                ];
                if signed(p) <= 0.0 {
                    lo = f;
                } else {
                    hi = f;
                }
            }
            let f = 0.5 * (lo + hi);
            let cut = [
                a[0] + f * (b[0] - a[0]),
                a[1] + f * (b[1] - a[1]),
                a[2] + f * (b[2] - a[2]),
            ];
            let start = (3 * count / 4)
                .min(crossing.saturating_sub(1))
                .min(count - 2);
            let mut tail: Vec<[f64; 3]> = face[start..crossing].to_vec();
            tail.push(b);
            let end_idx = (tail.len() - 2) as f64 + f;
            for (offset, point) in face[start + 1..count - 1].iter_mut().enumerate() {
                let pos = (offset + 1) as f64 * end_idx / (count - start - 1) as f64;
                let idx = (pos as usize).min(tail.len() - 2);
                let w = pos - idx as f64;
                let p0 = tail[idx];
                let p1 = tail[idx + 1];
                *point = [
                    p0[0] + w * (p1[0] - p0[0]),
                    p0[1] + w * (p1[1] - p0[1]),
                    p0[2] + w * (p1[2] - p0[2]),
                ];
            }
            face[count - 1] = cut;
        }
    }
}

#[derive(Clone, Copy)]
struct SampledPoint {
    r_mm: f64,
    z_mm: f64,
    theta: f64,
    beta: f64,
    thickness_mm: f64,
    chord_mm: f64,
}

impl SampledPoint {
    fn xyz_mm(self) -> [f64; 3] {
        [
            self.r_mm * self.theta.cos(),
            self.r_mm * self.theta.sin(),
            self.z_mm,
        ]
    }
}

/// Genera parámetros relativos de cuerda `s ∈ [0, 1]` con paso adaptativo `~0.10·e`
/// dentro de las transiciones de borde LE/TE (escalable a cualquier tamaño de bomba,
/// incluso `D2 = 30 mm` o transiciones del 2 %) y paso uniforme en el cuerpo.
fn adaptive_chord_parameters(span: &SpanCamber, edges: BladeEdges) -> Vec<f64> {
    let lengths = developed_chord(span.points.iter().map(|p| [p.z, p.r, p.theta]));
    let chord_mm = lengths.last().copied().unwrap_or(0.0) * 1000.0;
    let e_le = span
        .points
        .first()
        .map_or(2.0, |p| (p.thickness * 1000.0).max(0.2));
    let e_te = span
        .points
        .last()
        .map_or(2.0, |p| (p.thickness * 1000.0).max(0.2));

    let le_frac = if edges.leading.shape.rounded() && chord_mm > 1e-9 {
        (edges
            .leading
            .effective_length(chord_mm, span.span_fraction, e_le)
            / chord_mm)
            .clamp(0.02, 0.25)
    } else {
        0.0
    };
    let te_frac =
        if (edges.trailing.shape.rounded() || edges.trailing.shape.filed()) && chord_mm > 1e-9 {
            (edges
                .trailing
                .effective_length(chord_mm, span.span_fraction, e_te)
                / chord_mm)
                .clamp(0.02, 0.25)
        } else {
            0.0
        };

    let mut params = vec![0.0_f64];
    if le_frac > 0.0 {
        let edge_len_mm = le_frac * chord_mm;
        let step_mm = (0.10 * e_le).max(0.02);
        let n_le = ((edge_len_mm / step_mm).ceil() as usize).clamp(8, 24);
        // Distribución cosenoidal/cuadrática más densa junto a la nariz `s = 0`.
        for i in 1..=n_le {
            let t = i as f64 / n_le as f64;
            params.push(le_frac * (0.35 * t + 0.65 * t * t));
        }
    }

    let body_start = le_frac;
    let body_end = (1.0 - te_frac).max(body_start + 0.05);
    let n_body = 24_usize;
    for i in 1..n_body {
        let t = i as f64 / n_body as f64;
        params.push(body_start + t * (body_end - body_start));
    }

    if te_frac > 0.0 {
        params.push(body_end);
        let edge_len_mm = te_frac * chord_mm;
        let step_mm = (0.10 * e_te).max(0.02);
        let n_te = ((edge_len_mm / step_mm).ceil() as usize).clamp(8, 24);
        for i in 1..=n_te {
            let t = i as f64 / n_te as f64;
            let u = 1.0 - t;
            let s = 1.0 - te_frac * (0.35 * u + 0.65 * u * u);
            params.push(s);
        }
    } else {
        params.push(1.0);
    }

    // Limpiar posibles casi-duplicados manteniendo estricta monotonía.
    params.sort_by(f64::total_cmp);
    let mut clean = Vec::with_capacity(params.len());
    for s in params {
        if clean.last().is_none_or(|&prev| s - prev > 1.0e-7) {
            clean.push(s.clamp(0.0, 1.0));
        }
    }
    if let Some(last) = clean.last_mut() {
        *last = 1.0;
    }
    clean
}

fn resample_span_by_chord(span: &SpanCamber, sample_s: &[f64]) -> Vec<SampledPoint> {
    let pts = &span.points;
    let lengths = developed_chord(pts.iter().map(|p| [p.z, p.r, p.theta]));
    let total = lengths.last().copied().unwrap_or(0.0);
    sample_s
        .iter()
        .map(|&s| {
            let target = s * total;
            let upper = lengths
                .partition_point(|&l| l < target)
                .clamp(1, pts.len() - 1);
            let a = &pts[upper - 1];
            let b = &pts[upper];
            let seg = lengths[upper] - lengths[upper - 1];
            let t = if seg > 1.0e-12 {
                ((target - lengths[upper - 1]) / seg).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let lerp = |x: f64, y: f64| x + t * (y - x);
            SampledPoint {
                r_mm: lerp(a.r, b.r) * 1000.0,
                z_mm: lerp(a.z, b.z) * 1000.0,
                theta: lerp(a.theta, b.theta),
                beta: lerp(a.beta, b.beta),
                thickness_mm: lerp(a.thickness, b.thickness) * 1000.0,
                chord_mm: target * 1000.0,
            }
        })
        .collect()
}

/// Convierte parámetros normalizados de cuerda `sample_s` del span de referencia en
/// fracciones normalizadas de estación meridional `u ∈ [0, 1]`.
fn station_fractions_from_chord(ref_span: &SpanCamber, sample_s: &[f64]) -> Vec<f64> {
    let pts = &ref_span.points;
    let last_idx = pts.len().saturating_sub(1).max(1);
    let lengths = developed_chord(pts.iter().map(|p| [p.z, p.r, p.theta]));
    let total = lengths.last().copied().unwrap_or(0.0);
    sample_s
        .iter()
        .map(|&s| {
            let target = s * total;
            let upper = lengths
                .partition_point(|&l| l < target)
                .clamp(1, pts.len() - 1);
            let seg = lengths[upper] - lengths[upper - 1];
            let t = if seg > 1.0e-12 {
                ((target - lengths[upper - 1]) / seg).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (((upper - 1) as f64 + t) / last_idx as f64).clamp(0.0, 1.0)
        })
        .collect()
}

/// Remuestrea un span según fracciones normalizadas de estación `u ∈ [0, 1]`,
/// conservando su cuerda 3D física real en `chord_mm` para transiciones de borde.
fn resample_span_by_station_fraction(span: &SpanCamber, sample_u: &[f64]) -> Vec<SampledPoint> {
    let pts = &span.points;
    let last_idx = pts.len().saturating_sub(1).max(1);
    let lengths = developed_chord(pts.iter().map(|p| [p.z, p.r, p.theta]));
    sample_u
        .iter()
        .map(|&u| {
            let pos = (u.clamp(0.0, 1.0) * last_idx as f64).clamp(0.0, last_idx as f64);
            let lo = (pos.floor() as usize).min(pts.len().saturating_sub(2));
            let t = (pos - lo as f64).clamp(0.0, 1.0);
            let a = &pts[lo];
            let b = &pts[lo + 1];
            let lerp = |x: f64, y: f64| x + t * (y - x);
            SampledPoint {
                r_mm: lerp(a.r, b.r) * 1000.0,
                z_mm: lerp(a.z, b.z) * 1000.0,
                theta: lerp(a.theta, b.theta),
                beta: lerp(a.beta, b.beta),
                thickness_mm: lerp(a.thickness, b.thickness) * 1000.0,
                chord_mm: lerp(lengths[lo], lengths[lo + 1]) * 1000.0,
            }
        })
        .collect()
}

/// Prolongación conforme en la salida con `β = β2B` constante una distancia `delta_s_mm`.
///
/// Avanza la línea media en el meridiano según `exit_meridian_unit` (`dM = Δs·sin β2B`)
/// e integra exactamente `Δθ = Δm / tan β2B` con `Δm = ∫ dM / r`, preservando el
/// semiespesor normal en la descarga para un recorte limpio con `D2` o el cono oblicuo.
fn conformal_outlet_extension(
    span: &BladeLoftSpan,
    delta_s_mm: f64,
    exit_dir_override: Option<[f64; 2]>,
) -> ([f64; 3], [f64; 3]) {
    let last_m = *span.mean.last().unwrap();
    let last_p = *span.pressure.last().unwrap();
    let last_s = *span.suction.last().unwrap();
    let r0 = last_m[0].hypot(last_m[1]);
    let z0 = last_m[2];
    let theta0 = last_m[1].atan2(last_m[0]);
    let beta2 = span
        .beta2_rad
        .clamp(5.0_f64.to_radians(), FRAC_PI_2 - 1.0e-4);
    let exit_dir = exit_dir_override.unwrap_or(span.exit_meridian_unit);

    let dm_arc = delta_s_mm * beta2.sin();
    let r1 = (r0 + dm_arc * exit_dir[1]).max(MIN_EXTENDED_ROOT_RADIUS_MM);
    let z1 = z0 + dm_arc * exit_dir[0];
    let dm_conf = 0.5 * (1.0 / r0.max(MIN_EXTENDED_ROOT_RADIUS_MM) + 1.0 / r1) * dm_arc;
    let theta1 = theta0 + dm_conf / beta2.tan();
    let mean_ext = [r1 * theta1.cos(), r1 * theta1.sin(), z1];

    // Desplazar presión y succión respecto a la línea media prolongada manteniendo
    // la orientación rotada `Δθ` para conservar exactamente el espesor de salida.
    let dtheta = theta1 - theta0;
    let (sd, cd) = dtheta.sin_cos();
    let shift_face = |face: [f64; 3]| {
        let rel = [
            face[0] - last_m[0],
            face[1] - last_m[1],
            face[2] - last_m[2],
        ];
        let rx = cd * rel[0] - sd * rel[1];
        let ry = sd * rel[0] + cd * rel[1];
        [mean_ext[0] + rx, mean_ext[1] + ry, mean_ext[2] + rel[2]]
    };
    (shift_face(last_p), shift_face(last_s))
}

/// Amortigua y acota la dirección de extensión de raíz/punta respecto a la cuerda global
/// de span (`max_angle_rad`) para impedir oscilaciones de Runge en B-splines cúbicas (`n >= 3`).
fn stabilize_extension_dir(local: [f64; 3], chord: [f64; 3], max_angle_rad: f64) -> [f64; 3] {
    let blended = if dot3(local, chord) > 0.0 {
        normalize3([
            0.65 * local[0] + 0.35 * chord[0],
            0.65 * local[1] + 0.35 * chord[1],
            0.65 * local[2] + 0.35 * chord[2],
        ])
        .unwrap_or(chord)
    } else {
        chord
    };
    let cos_max = max_angle_rad.cos();
    let cos_a = dot3(blended, chord).clamp(-1.0, 1.0);
    if cos_a >= cos_max {
        return blended;
    }
    let perp = [
        blended[0] - cos_a * chord[0],
        blended[1] - cos_a * chord[1],
        blended[2] - cos_a * chord[2],
    ];
    match normalize3(perp) {
        Some(perp_u) => {
            let sin_max = max_angle_rad.sin();
            normalize3([
                cos_max * chord[0] + sin_max * perp_u[0],
                cos_max * chord[1] + sin_max * perp_u[1],
                cos_max * chord[2] + sin_max * perp_u[2],
            ])
            .unwrap_or(chord)
        }
        None => chord,
    }
}

/// Extiende raíz (`span = 0`) y punta (`span = N - 1`) siguiendo la tangente local de span
/// (acotada respecto a la cuerda global cuando `n >= 3`) con salvaguarda `r ≥ MIN_EXTENDED_ROOT_RADIUS_MM`.
fn extend_row_tangentially(row: &[[f64; 3]], overlap_mm: f64) -> ([f64; 3], [f64; 3]) {
    let n = row.len();
    let d_hub = sub3(row[0], row[1]);
    let d_shroud = sub3(row[n - 1], row[n - 2]);
    let local_hub = normalize3(d_hub).unwrap_or([0.0, 0.0, -1.0]);
    let local_shroud = normalize3(d_shroud).unwrap_or([0.0, 0.0, 1.0]);
    let (u_hub, u_shroud) = if n >= 3 {
        let g_hub = normalize3(sub3(row[0], row[n - 1])).unwrap_or([0.0, 0.0, -1.0]);
        let g_shroud = [-g_hub[0], -g_hub[1], -g_hub[2]];
        let max_angle = 15.0_f64.to_radians();
        (
            stabilize_extension_dir(local_hub, g_hub, max_angle),
            stabilize_extension_dir(local_shroud, g_shroud, max_angle),
        )
    } else {
        (local_hub, local_shroud)
    };

    let mut root = [
        row[0][0] + u_hub[0] * overlap_mm,
        row[0][1] + u_hub[1] * overlap_mm,
        row[0][2] + u_hub[2] * overlap_mm,
    ];
    let r_root = root[0].hypot(root[1]);
    let r_hub0 = row[0][0].hypot(row[0][1]);
    if r_root < MIN_EXTENDED_ROOT_RADIUS_MM {
        if r_hub0 > MIN_EXTENDED_ROOT_RADIUS_MM {
            if n == 2 {
                // En superficies regladas (n == 2), acotamos el paso escalar sobre la misma
                // generatriz recta para preservar colinealidad exacta Cubo ↔ Tapa.
                let x0 = row[0][0];
                let y0 = row[0][1];
                let ux = u_hub[0];
                let uy = u_hub[1];
                let a = ux * ux + uy * uy;
                let b = 2.0 * (x0 * ux + y0 * uy);
                let c =
                    x0 * x0 + y0 * y0 - MIN_EXTENDED_ROOT_RADIUS_MM * MIN_EXTENDED_ROOT_RADIUS_MM;
                let t_safe = if a <= 1.0e-12 {
                    overlap_mm
                } else {
                    let disc = (b * b - 4.0 * a * c).max(0.0);
                    ((-b - disc.sqrt()) / (2.0 * a)).clamp(0.0, overlap_mm)
                };
                root = [
                    x0 + ux * t_safe,
                    y0 + uy * t_safe,
                    row[0][2] + u_hub[2] * t_safe,
                ];
            } else {
                // Limitar la componente radial de extensión para mantener r ≥ 1 mm sin cruzar el eje.
                let radial_drop = r_hub0 - r_root;
                let allowed = (r_hub0 - MIN_EXTENDED_ROOT_RADIUS_MM).max(0.0);
                let scale = if radial_drop > 1.0e-9 {
                    (allowed / radial_drop).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                root = [
                    row[0][0] + u_hub[0] * overlap_mm * scale,
                    row[0][1] + u_hub[1] * overlap_mm * scale,
                    row[0][2] + u_hub[2] * overlap_mm,
                ];
            }
        } else {
            let theta = row[0][1].atan2(row[0][0]);
            root[0] = MIN_EXTENDED_ROOT_RADIUS_MM * theta.cos();
            root[1] = MIN_EXTENDED_ROOT_RADIUS_MM * theta.sin();
        }
    }

    let tip = [
        row[n - 1][0] + u_shroud[0] * overlap_mm,
        row[n - 1][1] + u_shroud[1] * overlap_mm,
        row[n - 1][2] + u_shroud[2] * overlap_mm,
    ];
    (root, tip)
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub3(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn normalize3(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (len.is_finite() && len > 1.0e-12).then_some([v[0] / len, v[1] / len, v[2] / len])
}

#[cfg(test)]
mod tests {
    use hm_geometry::blade_edges::{BladeEdges, EdgeProfile, EdgeShape};
    use hm_geometry::blade_setup::{BladeShape, MeanLineSetup};
    use hm_units::parse_quantity;

    use super::*;
    use crate::geometry::geometry;
    use crate::{DesignInput, DesignOptions, ImpellerKind, design_with_options};

    fn duty(q: &str, h: &str, n: &str) -> DesignInput {
        DesignInput {
            q: parse_quantity(q).unwrap(),
            h: parse_quantity(h).unwrap(),
            n: parse_quantity(n).unwrap(),
            rho: parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        }
    }

    #[test]
    fn blade_loft_spec_builds_in_f64_with_adaptive_sampling_and_safe_extensions() {
        // R1 (radial 3D), M1 (semiaxial 3D), y bomba pequeña tipo E1 (alta rpm, D2 reducido).
        let cases = [
            (
                "R1",
                duty("120 m3/h", "45 m", "2900 rpm"),
                None,
                BladeShape::Free3d,
            ),
            (
                "M1",
                duty("360 m3/h", "15 m", "2900 rpm"),
                Some(ImpellerKind::SemiAxial),
                BladeShape::Free3d,
            ),
            (
                "Ruled",
                duty("120 m3/h", "45 m", "2900 rpm"),
                None,
                BladeShape::Ruled3d,
            ),
            (
                "2D",
                duty("120 m3/h", "45 m", "2900 rpm"),
                None,
                BladeShape::Free2d,
            ),
        ];

        for (label, input, impeller, shape) in cases {
            let res = design_with_options(
                &input,
                &DesignOptions {
                    impeller,
                    blade_shape: shape,
                    mean_line: (shape == BladeShape::Free3d).then(MeanLineSetup::default),
                    blade_edges: BladeEdges {
                        leading: EdgeProfile {
                            shape: EdgeShape::Bezier,
                            hub_length: 0.02, // transición mínima 2 %
                            shroud_length: 0.02,
                            ..EdgeProfile::default()
                        },
                        ..BladeEdges::default()
                    },
                    ..Default::default()
                },
            )
            .unwrap();
            let geom = geometry(&input, &res).unwrap();
            let loft = build_blade_loft(&res, &geom.impeller, None).unwrap();
            assert!(loft.rounded_le, "{label}");
            let expected_spans = if shape == BladeShape::Ruled3d || loft.ruled {
                2
            } else {
                5
            };
            assert_eq!(loft.spans.len(), expected_spans, "{label}");
            for span in &loft.spans {
                // Punta redondeada: PS[0] == SS[0].
                assert!(dist3(span.pressure[0], span.suction[0]) < 1e-9, "{label}");
                // El contorno cerrado para croquis 3D empieza y acaba en el mismo punto.
                let profile = span.closed_profile_mm();
                assert!(profile.len() > 20, "{label}");
                assert!(
                    dist3(profile[0], *profile.last().unwrap()) < 1e-9,
                    "{label}"
                );
            }

            let grid = loft.to_cad_grid(4.0).unwrap();
            assert_eq!(grid.ruled, loft.ruled);
            // Todos los puntos extendidos tienen coordenadas finitas y raíz segura r ≥ 1 mm.
            for st in 0..grid.stations {
                let p_root = grid.pressure[st * grid.span];
                let s_root = grid.suction[st * grid.span];
                assert!(p_root[0].hypot(p_root[1]) >= MIN_EXTENDED_ROOT_RADIUS_MM - 1e-9);
                assert!(s_root[0].hypot(s_root[1]) >= MIN_EXTENDED_ROOT_RADIUS_MM - 1e-9);
            }
            // La prolongación conforme en salida supera D2/2 cuando el borde toca la descarga.
            let last_st = grid.stations - 1;
            let tip_col = if grid.ruled && expected_spans == 2 {
                1
            } else {
                grid.span - 2
            };
            let p_out = grid.pressure[last_st * grid.span + tip_col];
            assert!(
                p_out[0].hypot(p_out[1]) > loft.outlet_radius_mm,
                "{label}: salida prolongada no supera D2/2"
            );
        }
    }

    #[test]
    fn meridional_cutoff_trims_ps_and_ss_to_exact_meridional_exit_line() {
        use hm_geometry::blade_edges::{BladeEdges, EdgeProfile};
        let input = duty("360 m3/h", "15 m", "2900 rpm");
        let result = design_with_options(
            &input,
            &DesignOptions {
                impeller: Some(ImpellerKind::SemiAxial),
                blade_shape: BladeShape::Free3d,
                mean_line: Some(MeanLineSetup::default()),
                blade_edges: BladeEdges {
                    trailing: EdgeProfile {
                        meridional_cutoff: true,
                        ..EdgeProfile::default()
                    },
                    ..BladeEdges::default()
                },
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let meridian = crate::meridian::meridional_model(&result).unwrap();
        let geom = crate::geometry::geometry_with_meridian(&input, &result, &meridian).unwrap();
        let loft = build_blade_loft(&result, &geom.impeller, Some(&meridian)).unwrap();
        let zr_of = |p: [f64; 3]| [p[2], p[0].hypot(p[1])];
        let o = zr_of(*loft.spans[0].mean.last().unwrap());
        let t = zr_of(*loft.spans.last().unwrap().mean.last().unwrap());
        let sv = [t[0] - o[0], t[1] - o[1]];
        let sl = sv[0].hypot(sv[1]);
        let n = [-sv[1] / sl, sv[0] / sl];
        for span in &loft.spans {
            for &end in [span.pressure.last().unwrap(), span.suction.last().unwrap()] {
                let zr = zr_of(end);
                let dist = ((zr[0] - o[0]) * n[0] + (zr[1] - o[1]) * n[1]).abs();
                assert!(dist < 1.0e-3, "desviación meridional_cutoff = {dist:.6} mm");
            }
        }
    }

    #[test]
    fn f1_two_d_blades_are_exact_vertical_cylinders_for_all_2d_shapes_and_d2_411() {
        use crate::meridian::MeridianEdits;

        // Caso real reportado por el usuario (baja nq, D2 ≈ 411 mm, Z = 5, φ ≈ 189°) y R1 2900 rpm
        // con borde de ataque alcanzable para validar todas las leyes 2D (Free2d, LogSpiral2d y CircularArc2d).
        let reachable_edits = MeridianEdits {
            edge_shroud: Some(0.35),
            edge_hub: Some(0.55),
            ..Default::default()
        };
        let cases = [
            (
                duty("120 m3/h", "45 m", "1450 rpm"),
                BladeShape::Free2d,
                MeridianEdits::default(),
            ),
            (
                duty("120 m3/h", "45 m", "1450 rpm"),
                BladeShape::LogSpiral2d,
                MeridianEdits::default(),
            ),
            (
                duty("120 m3/h", "45 m", "2900 rpm"),
                BladeShape::CircularArc2d,
                reachable_edits,
            ),
        ];
        for (input, shape, medits) in cases {
            // Con entrada roma (`Blunt`), la 2D emite exactamente 2 spans idénticos en (x, y)
            // (cilindro vertical puro grado 1).
            let res = design_with_options(
                &input,
                &DesignOptions {
                    blade_shape: shape,
                    mean_line: Some(MeanLineSetup::default()),
                    blade_edges: BladeEdges {
                        leading: hm_geometry::blade_edges::EdgeProfile {
                            shape: hm_geometry::blade_edges::EdgeShape::Blunt,
                            ..Default::default()
                        },
                        ..BladeEdges::default()
                    },
                    ..DesignOptions::default()
                },
            )
            .unwrap();
            let meridian = crate::meridian::meridional_model_with(&res, &medits).unwrap();
            let geom = crate::geometry::geometry_with_meridian(&input, &res, &meridian).unwrap();
            let loft = build_blade_loft(&res, &geom.impeller, Some(&meridian)).unwrap();

            assert!(loft.ruled, "{shape:?} debe ser superficie reglada grado 1");
            assert_eq!(
                loft.spans.len(),
                2,
                "{shape:?} debe emitir exactamente 2 spans cilíndricos (Cubo y Tapa)"
            );
            assert!(
                loft.leading_edge_zr_mm.is_some(),
                "{shape:?} debe preservar el segmento meridional del borde de ataque"
            );

            // Identidad exacta (x, y) bit a bit en toda la cuerda: generatrices estrictamente paralelas a Z.
            let s0 = &loft.spans[0];
            let s1 = &loft.spans[1];
            assert!((s0.mean[0][2] - s1.mean[0][2]).abs() > 1.0);
            for j in 0..s0.pressure.len() {
                for (a, b) in [
                    (s0.mean[j], s1.mean[j]),
                    (s0.pressure[j], s1.pressure[j]),
                    (s0.suction[j], s1.suction[j]),
                ] {
                    assert!(
                        (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12,
                        "{shape:?} estación {j}: desvío horizontal ({:.6}, {:.6}) mm",
                        a[0] - b[0],
                        a[1] - b[1]
                    );
                }
            }

            // Rejilla CAD extendida también estrictamente grado 1 (span == 2) y vertical en salida D2.
            let grid = loft.to_cad_grid(5.0).unwrap();
            assert_eq!(
                grid.span, 2,
                "{shape:?} debe entregar 2 columnas a SolidCore"
            );
            assert!(grid.ruled);
            for st in 0..grid.stations {
                let p0 = grid.pressure[st * 2];
                let p1 = grid.pressure[st * 2 + 1];
                let q0 = grid.suction[st * 2];
                let q1 = grid.suction[st * 2 + 1];
                assert!(
                    (p0[0] - p1[0]).abs() < 1e-9 && (p0[1] - p1[1]).abs() < 1e-9,
                    "{shape:?} PS estación {st} no es vertical"
                );
                assert!(
                    (q0[0] - q1[0]).abs() < 1e-9 && (q0[1] - q1[1]).abs() < 1e-9,
                    "{shape:?} SS estación {st} no es vertical"
                );
            }
        }
    }

    #[test]
    fn f3_ruled_3d_is_strictly_degree_1_from_hub_to_shroud() {
        use hm_geometry::blade_edges::{BladeEdges, EdgeProfile, EdgeShape};

        let point_to_line_dist = |p: [f64; 3], a: [f64; 3], b: [f64; 3]| -> f64 {
            let ab = sub3(b, a);
            let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
            if len2 <= 1.0e-18 {
                return dist3(p, a);
            }
            let ap = sub3(p, a);
            let t = (ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len2;
            let proj = [a[0] + t * ab[0], a[1] + t * ab[1], a[2] + t * ab[2]];
            dist3(p, proj)
        };

        // 1. Prueba directa de extend_row_tangentially con salvaguarda r >= MIN_EXTENDED_ROOT_RADIUS_MM:
        //    root, row[0] y row[1] deben seguir siendo estrictamente colineales.
        let a = [1.5_f64, 0.0, 0.0];
        let b = [10.0_f64, 0.0, 10.0];
        let (root, tip) = extend_row_tangentially(&[a, b], 8.0);
        let r_root = root[0].hypot(root[1]);
        assert!(
            r_root >= MIN_EXTENDED_ROOT_RADIUS_MM - 1.0e-9,
            "r_root = {r_root:.9} < {MIN_EXTENDED_ROOT_RADIUS_MM}"
        );
        assert!(
            point_to_line_dist(root, a, b) < 1.0e-9,
            "root perdió colinealidad al activar r_min: dist = {:.3e}",
            point_to_line_dist(root, a, b)
        );
        assert!(
            point_to_line_dist(tip, a, b) < 1.0e-9,
            "tip perdió colinealidad: dist = {:.3e}",
            point_to_line_dist(tip, a, b)
        );

        // 2. Radial (120 m3/h, 45 m, 1450 rpm) y SemiAxial (400 m3/h, 18 m, 1450 rpm)
        //    con ataque asimétrico Bézier, espesores distintos cubo/tapa, recorte meridional
        //    y respaldo sin `spans` (solo `fibers`).
        let cases = [
            (
                "Radial-Cutoff",
                duty("120 m3/h", "45 m", "1450 rpm"),
                None,
                true,
                false,
            ),
            (
                "Radial-FibersFallback",
                duty("120 m3/h", "45 m", "1450 rpm"),
                None,
                false,
                true,
            ),
            (
                "SemiAxial-Cutoff",
                duty("400 m3/h", "18 m", "1450 rpm"),
                Some(ImpellerKind::SemiAxial),
                true,
                false,
            ),
        ];

        for (tag, input, kind, meridional_cutoff, clear_spans) in cases {
            let res = design_with_options(
                &input,
                &DesignOptions {
                    impeller: kind,
                    blade_shape: BladeShape::Ruled3d,
                    mean_line: Some(MeanLineSetup::default()),
                    blade_thickness_hub: Some(0.008),
                    blade_thickness_shroud: Some(0.005),
                    blade_edges: BladeEdges {
                        leading: EdgeProfile {
                            shape: EdgeShape::Bezier,
                            hub_length: 0.06,
                            shroud_length: 0.12,
                            ..EdgeProfile::default()
                        },
                        trailing: EdgeProfile {
                            meridional_cutoff,
                            ..EdgeProfile::default()
                        },
                    },
                    ..DesignOptions::default()
                },
            )
            .unwrap();
            let meridian = crate::meridian::meridional_model(&res).unwrap();
            let mut geom =
                crate::geometry::geometry_with_meridian(&input, &res, &meridian).unwrap();
            if clear_spans {
                geom.impeller.spans.clear();
            }
            let loft = build_blade_loft(&res, &geom.impeller, Some(&meridian)).unwrap();
            assert!(loft.ruled, "{tag}: loft.ruled debe ser true");
            assert_eq!(
                loft.spans.len(),
                2,
                "{tag}: Ruled3d debe emitir exactamente 2 spans"
            );

            let grid = loft.to_cad_grid(5.0).unwrap();
            assert!(grid.ruled, "{tag}: grid.ruled debe ser true");
            assert_eq!(
                grid.span, 2,
                "{tag}: grid.span debe ser exactamente 2 (grado 1)"
            );

            for st in 0..grid.stations {
                let p_hub = loft.spans[0]
                    .pressure
                    .get(st)
                    .copied()
                    .unwrap_or(grid.pressure[st * 2]);
                let p_shr = loft.spans[1]
                    .pressure
                    .get(st)
                    .copied()
                    .unwrap_or(grid.pressure[st * 2 + 1]);
                let p_root = grid.pressure[st * 2];
                let p_tip = grid.pressure[st * 2 + 1];
                assert!(p_root[0].hypot(p_root[1]) >= MIN_EXTENDED_ROOT_RADIUS_MM - 1.0e-9);
                if st < loft.spans[0].pressure.len() {
                    assert!(
                        point_to_line_dist(p_root, p_hub, p_shr) < 1.0e-9,
                        "{tag}: PS raíz fuera de generatriz en estación {st}"
                    );
                    assert!(
                        point_to_line_dist(p_tip, p_hub, p_shr) < 1.0e-9,
                        "{tag}: PS punta fuera de generatriz en estación {st}"
                    );
                }

                let s_hub = loft.spans[0]
                    .suction
                    .get(st)
                    .copied()
                    .unwrap_or(grid.suction[st * 2]);
                let s_shr = loft.spans[1]
                    .suction
                    .get(st)
                    .copied()
                    .unwrap_or(grid.suction[st * 2 + 1]);
                let s_root = grid.suction[st * 2];
                let s_tip = grid.suction[st * 2 + 1];
                assert!(s_root[0].hypot(s_root[1]) >= MIN_EXTENDED_ROOT_RADIUS_MM - 1.0e-9);
                if st < loft.spans[0].suction.len() {
                    assert!(
                        point_to_line_dist(s_root, s_hub, s_shr) < 1.0e-9,
                        "{tag}: SS raíz fuera de generatriz en estación {st}"
                    );
                    assert!(
                        point_to_line_dist(s_tip, s_hub, s_shr) < 1.0e-9,
                        "{tag}: SS punta fuera de generatriz en estación {st}"
                    );
                }
            }
        }
    }

    #[test]
    fn f4_free3d_and_semiaxial_extensions_stay_smooth_without_runge_bulge() {
        let angle_deg = |a: [f64; 3], b: [f64; 3]| -> f64 {
            let ua = normalize3(a).unwrap();
            let ub = normalize3(b).unwrap();
            dot3(ua, ub).clamp(-1.0, 1.0).acos().to_degrees()
        };

        // 1. Fila sintética de 5 puntos con quiebre de ~45° en ambos extremos: debe acotarse a <= 15°.
        let kinked = [
            [50.0, 10.0, 0.0],
            [50.0, 0.0, 10.0],
            [50.0, 0.0, 20.0],
            [50.0, 0.0, 30.0],
            [50.0, 10.0, 40.0],
        ];
        let (root_k, tip_k) = extend_row_tangentially(&kinked, 6.0);
        let g_hub = sub3(kinked[0], kinked[4]);
        let g_shroud = sub3(kinked[4], kinked[0]);
        let root_ang = angle_deg(sub3(root_k, kinked[0]), g_hub);
        let tip_ang = angle_deg(sub3(tip_k, kinked[4]), g_shroud);
        assert!(
            root_ang <= 15.0 + 1.0e-6 && tip_ang <= 15.0 + 1.0e-6,
            "acotamiento de quiebre extremo fuera de rango: root={root_ang:.3}°, tip={tip_ang:.3}°"
        );

        // 2. R1 Free3d radial (5 y 7 spans, 2900 y 1450 rpm): salida puramente radial sin pellizco axial.
        for (tag, rpm, spans_req) in [
            ("R1_Free3d_5sp_2900", "2900 rpm", 5_usize),
            ("R1_Free3d_7sp_1450", "1450 rpm", 7_usize),
        ] {
            let input = duty("120 m3/h", "45 m", rpm);
            let res = design_with_options(
                &input,
                &DesignOptions {
                    blade_shape: BladeShape::Free3d,
                    mean_line: Some(MeanLineSetup {
                        span_count: Some(spans_req),
                        ..MeanLineSetup::default()
                    }),
                    ..DesignOptions::default()
                },
            )
            .unwrap();
            let meridian = crate::meridian::meridional_model(&res).unwrap();
            let geom = crate::geometry::geometry_with_meridian(&input, &res, &meridian).unwrap();
            let loft = build_blade_loft(&res, &geom.impeller, Some(&meridian)).unwrap();
            assert_eq!(loft.spans.len(), spans_req, "{tag}");

            let grid = loft.to_cad_grid(5.0).unwrap();
            assert_eq!(grid.span, spans_req + 2, "{tag}");
            let base_last = loft.spans[0].pressure.len() - 1;
            let ext_st = grid.stations - 1;
            assert_eq!(ext_st, base_last + 1, "{tag}");

            // Mismo Z en la prolongación de salida para cada span (sin pinzamiento axial) y
            // progresión radial suave en la estación exterior.
            for (k, span) in loft.spans.iter().enumerate() {
                let col = k + 1;
                let p_te = span.pressure[base_last];
                let p_ext = grid.pressure[ext_st * grid.span + col];
                let s_te = span.suction[base_last];
                let s_ext = grid.suction[ext_st * grid.span + col];
                assert!(
                    (p_ext[2] - p_te[2]).abs() < 1.0e-9 && (s_ext[2] - s_te[2]).abs() < 1.0e-9,
                    "{tag} span {k}: z de prolongación cambió (Δz PS = {:.3e}, SS = {:.3e})",
                    p_ext[2] - p_te[2],
                    s_ext[2] - s_te[2]
                );
            }
            let r_hub_ext = {
                let p = grid.pressure[ext_st * grid.span + 1];
                p[0].hypot(p[1])
            };
            let r_mid_ext = {
                let p = grid.pressure[ext_st * grid.span + 1 + spans_req / 2];
                p[0].hypot(p[1])
            };
            let r_shr_ext = {
                let p = grid.pressure[ext_st * grid.span + spans_req];
                p[0].hypot(p[1])
            };
            assert!(
                (r_mid_ext - 0.5 * (r_hub_ext + r_shr_ext)).abs() < 0.8,
                "{tag}: abombamiento radial en salida r_hub={r_hub_ext:.3}, r_mid={r_mid_ext:.3}, r_shr={r_shr_ext:.3}"
            );

            for st in 0..grid.stations {
                let base = st * grid.span;
                for face in [&grid.pressure, &grid.suction] {
                    let g = sub3(face[base + 1], face[base + spans_req]);
                    let a_root = angle_deg(sub3(face[base], face[base + 1]), g);
                    let a_tip = angle_deg(
                        sub3(face[base + spans_req + 1], face[base + spans_req]),
                        [-g[0], -g[1], -g[2]],
                    );
                    assert!(
                        a_root <= 15.0 + 1.0e-6 && a_tip <= 15.0 + 1.0e-6,
                        "{tag} st {st}: extensión fuera de cono 15° (root={a_root:.3}°, tip={a_tip:.3}°)"
                    );
                }
            }
        }

        // 3. M1 SemiAxial: mantiene descarga oblicua y acota extensiones a <= 15°.
        let m1_input = duty("360 m3/h", "15 m", "2900 rpm");
        let m1_res = design_with_options(
            &m1_input,
            &DesignOptions {
                impeller: Some(ImpellerKind::SemiAxial),
                blade_shape: BladeShape::Free3d,
                mean_line: Some(MeanLineSetup::default()),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let m1_meridian = crate::meridian::meridional_model(&m1_res).unwrap();
        let m1_geom =
            crate::geometry::geometry_with_meridian(&m1_input, &m1_res, &m1_meridian).unwrap();
        let m1_loft = build_blade_loft(&m1_res, &m1_geom.impeller, Some(&m1_meridian)).unwrap();
        let r_hub_te = {
            let p = *m1_loft.spans[0].mean.last().unwrap();
            p[0].hypot(p[1])
        };
        let r_shr_te = {
            let p = *m1_loft.spans.last().unwrap().mean.last().unwrap();
            p[0].hypot(p[1])
        };
        assert!(
            (r_shr_te - r_hub_te).abs() >= 0.1,
            "M1 SemiAxial debe conservar descarga oblicua (r_hub={r_hub_te:.2}, r_shr={r_shr_te:.2})"
        );
        let m1_grid = m1_loft.to_cad_grid(5.0).unwrap();
        let n_sp = m1_loft.spans.len();
        for st in 0..m1_grid.stations {
            let base = st * m1_grid.span;
            for face in [&m1_grid.pressure, &m1_grid.suction] {
                let g = sub3(face[base + 1], face[base + n_sp]);
                let a_root = angle_deg(sub3(face[base], face[base + 1]), g);
                let a_tip = angle_deg(
                    sub3(face[base + n_sp + 1], face[base + n_sp]),
                    [-g[0], -g[1], -g[2]],
                );
                assert!(
                    a_root <= 15.0 + 1.0e-6 && a_tip <= 15.0 + 1.0e-6,
                    "M1_SemiAxial st {st}: extensión fuera de cono 15° (root={a_root:.3}°, tip={a_tip:.3}°)"
                );
            }
        }
    }
}
