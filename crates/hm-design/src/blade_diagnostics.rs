//! Diagnósticos hidráulicos y geométricos 3D avanzados (Fase 5).
//!
//! - Carga del álabe `ξ_eff` (`HM-DES-036`) y pérdidas de impulsor sobre fibras 3D reales.
//! - Solape `overlap = Z·Δθ / (2π)` dependiente de `nq` (`HM-DES-055`).
//! - Bloqueo de álabe alto / saturado (`HM-DES-056`).
//! - Forma en S, no-monotonicidad de `β` y curvatura conforme excesiva en 3D (`HM-DES-057`).
//! - Ángulo de inclinación (*blade lean angle* `λ`) en el marco `(m, t, n)` (`HM-DES-058`).
//! - Garganta geométrica real de entrada `A1q` en 3D (`HM-DES-059`).
//! - Diagnóstico 1D de carga `B'(M)` / inversión de carga / deceleración en succión (`HM-DES-060`).
//! - Análisis de contrasalida y desmoldeo a lo largo del span (`HM-DES-061`).

use std::f64::consts::TAU;

use hm_core::{Diagnostic, Diagnostics};
use hm_geometry::blade_setup::BladeShape;

use crate::blade_loading::impeller_loading_1d;
use crate::blade_loft::build_blade_loft;
use crate::geometry::{ConformalPoint, Fiber, ImpellerGeometry};
use crate::meridian::MeridionalModel;
use crate::{
    BLADE_BLOCKAGE_LIMIT, DesignInput, DesignResult, blade_loading_allowable,
    blockage_metal_fraction,
};

/// Margen sobre la carga admisible de Gülich (idéntico al de `lib.rs`).
const BLADE_LOADING_MARGIN: f64 = 0.15;

/// Solape máximo recomendado antes de que la fricción en el canal penalice `η_h`.
pub const OVERLAP_MAX_RECOMMENDED: f64 = 2.0;

/// Umbral de advertencia para el ángulo de inclinación (*blade lean angle* `λ`), en grados.
pub const LEAN_ANGLE_WARNING_DEG: f64 = 45.0;

/// Umbral de advertencia para la curvatura conforme `|κ_tm|` en 3D.
pub const EXCESSIVE_CURVATURE_TM: f64 = 15.0;

/// Umbral de advertencia para la flecha transversal de concavidad en span (mm).
pub const DEMOLDING_SAGITTA_WARNING_MM: f64 = 1.5;

/// Umbral de advertencia para desviación angular no monótona en span (grados).
pub const DEMOLDING_ANGLE_WARNING_DEG: f64 = 2.5;

/// Análisis de fabricabilidad y desmoldeo del perfil de span (`Cubo → Tapa`).
#[derive(Debug, Clone, PartialEq)]
pub struct SpanDemoldingReport {
    /// Flecha normal máxima respecto a la superficie reglada `Cubo → Tapa`, en mm.
    pub max_sagitta_mm: f64,
    /// Ángulo equivalente de tiro negativo / contrasalida `atan(flecha / (0,5·alto_span))`, en grados.
    pub max_undercut_angle_deg: f64,
    /// Fracción de cuerda `j / (n_st - 1)` donde ocurre la peor concavidad.
    pub worst_station_fraction: f64,
    /// `true` cuando existe panza / desviación normal significativa en el span intermedio.
    pub has_non_monotone_span: bool,
    /// `true` cuando el álabe supera los umbrales de riesgo de contrasalida / atrapamiento (`HM-DES-061`).
    pub has_undercut_risk: bool,
    /// `true` cuando la geometría es intrínsecamente reglada/cilíndrica (`2D`, `Ruled3d` o `2` spans).
    pub guaranteed_ruled: bool,
}

/// Evalúa si el perfil de span entre Cubo y Tapa presenta concavidad / contrasalida
/// (*undercut*) proyectada sobre la normal real `n_blade` a la superficie media del álabe.
#[must_use]
pub fn analyze_span_demolding(
    result: &DesignResult,
    impeller: &ImpellerGeometry,
) -> SpanDemoldingReport {
    let guaranteed = !result.selection.uses_blade_fibers()
        || result.selection.blade_shape == BladeShape::Ruled3d;
    if guaranteed {
        return SpanDemoldingReport {
            max_sagitta_mm: 0.0,
            max_undercut_angle_deg: 0.0,
            worst_station_fraction: 0.0,
            has_non_monotone_span: false,
            has_undercut_risk: false,
            guaranteed_ruled: true,
        };
    }

    let spans: Vec<&[ConformalPoint]> = if !impeller.spans.is_empty() {
        impeller.spans.iter().map(|s| s.points.as_slice()).collect()
    } else if !impeller.fibers.is_empty() {
        impeller
            .fibers
            .iter()
            .map(|f| f.points.as_slice())
            .collect()
    } else {
        Vec::new()
    };

    if spans.len() < 3 {
        return SpanDemoldingReport {
            max_sagitta_mm: 0.0,
            max_undercut_angle_deg: 0.0,
            worst_station_fraction: 0.0,
            has_non_monotone_span: false,
            has_undercut_risk: false,
            guaranteed_ruled: true,
        };
    }

    let n_st = spans[0].len();
    if n_st < 2 || spans.iter().any(|pts| pts.len() != n_st) {
        return SpanDemoldingReport {
            max_sagitta_mm: 0.0,
            max_undercut_angle_deg: 0.0,
            worst_station_fraction: 0.0,
            has_non_monotone_span: false,
            has_undercut_risk: false,
            guaranteed_ruled: false,
        };
    }

    let mean_report =
        evaluate_cylindrical_demolding(&spans, result.selection.beta2_deg.to_radians());
    let Ok(loft) = build_blade_loft(result, impeller, None) else {
        return mean_report;
    };
    if loft.ruled || loft.spans.len() < 3 {
        return mean_report;
    }

    let unwrap_loft_face = |face_of: fn(&crate::blade_loft::BladeLoftSpan) -> &[[f64; 3]]| -> Vec<Vec<ConformalPoint>> {
        loft.spans
            .iter()
            .map(|span| {
                let pts = face_of(span);
                let mut out = Vec::with_capacity(pts.len());
                let mut prev_theta = 0.0_f64;
                for (j, &p) in pts.iter().enumerate() {
                    let r = (p[0].hypot(p[1])) * 0.001;
                    let z = p[2] * 0.001;
                    let mut theta = p[1].atan2(p[0]);
                    if j > 0 {
                        theta += ((prev_theta - theta) / TAU).round() * TAU;
                    }
                    prev_theta = theta;
                    out.push(ConformalPoint {
                        r,
                        z,
                        arc: 0.0,
                        m: 0.0,
                        beta: span.beta2_rad,
                        theta,
                        thickness: 0.0,
                    });
                }
                out
            })
            .collect()
    };

    let mut worst = mean_report;
    for getter in [
        (|s: &crate::blade_loft::BladeLoftSpan| s.pressure.as_slice())
            as fn(&crate::blade_loft::BladeLoftSpan) -> &[[f64; 3]],
        |s| s.suction.as_slice(),
    ] {
        let face_spans = unwrap_loft_face(getter);
        let refs: Vec<&[ConformalPoint]> = face_spans.iter().map(Vec::as_slice).collect();
        let rep = evaluate_cylindrical_demolding(&refs, result.selection.beta2_deg.to_radians());
        if rep.max_sagitta_mm > worst.max_sagitta_mm {
            worst.max_sagitta_mm = rep.max_sagitta_mm;
            worst.worst_station_fraction = rep.worst_station_fraction;
        }
        worst.max_undercut_angle_deg = worst.max_undercut_angle_deg.max(rep.max_undercut_angle_deg);
        worst.has_non_monotone_span |= rep.has_non_monotone_span;
        worst.has_undercut_risk |= rep.has_undercut_risk;
    }
    worst
}

fn evaluate_cylindrical_demolding(
    spans: &[&[ConformalPoint]],
    fallback_beta: f64,
) -> SpanDemoldingReport {
    let n_spans = spans.len();
    let n_st = spans.first().map_or(0, |s| s.len());
    if n_spans < 3 || n_st < 2 || spans.iter().any(|pts| pts.len() != n_st) {
        return SpanDemoldingReport {
            max_sagitta_mm: 0.0,
            max_undercut_angle_deg: 0.0,
            worst_station_fraction: 0.0,
            has_non_monotone_span: false,
            has_undercut_risk: false,
            guaranteed_ruled: false,
        };
    }
    let _ = fallback_beta;

    let mut r_lo = f64::NEG_INFINITY;
    let mut r_hi = f64::INFINITY;
    for pts in spans {
        let mut s_min = f64::INFINITY;
        let mut s_max = f64::NEG_INFINITY;
        for p in *pts {
            s_min = s_min.min(p.r);
            s_max = s_max.max(p.r);
        }
        r_lo = r_lo.max(s_min);
        r_hi = r_hi.min(s_max);
    }
    if !(r_lo.is_finite() && r_hi.is_finite() && r_hi > r_lo + 1.0e-5) {
        return SpanDemoldingReport {
            max_sagitta_mm: 0.0,
            max_undercut_angle_deg: 0.0,
            worst_station_fraction: 0.0,
            has_non_monotone_span: false,
            has_undercut_risk: false,
            guaranteed_ruled: false,
        };
    }

    let sample_at_radius = |pts: &[ConformalPoint], r_target: f64| -> Option<(f64, f64, f64)> {
        for w in pts.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            let da = a.r - r_target;
            let db = b.r - r_target;
            if (da <= 0.0 && db >= 0.0) || (da >= 0.0 && db <= 0.0) {
                let dr = b.r - a.r;
                let t = if dr.abs() > 1.0e-12 {
                    ((r_target - a.r) / dr).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                return Some((
                    a.z + t * (b.z - a.z),
                    a.theta + t * (b.theta - a.theta),
                    a.beta + t * (b.beta - a.beta),
                ));
            }
        }
        None
    };

    const RADIAL_SAMPLES: usize = 17;
    let mut max_sagitta_mm = 0.0_f64;
    let mut max_undercut_angle_deg = 0.0_f64;
    let mut worst_station_fraction = 0.0_f64;
    let mut has_non_monotone_span = false;
    let mut has_undercut_risk = false;

    for s in 0..RADIAL_SAMPLES {
        let frac_r = 0.60 + 0.40 * (s as f64 / (RADIAL_SAMPLES - 1) as f64);
        let r_s = r_lo + frac_r * (r_hi - r_lo);
        let mut crossings: Vec<(f64, f64, f64)> = Vec::with_capacity(n_spans);
        for (k, pts) in spans.iter().enumerate() {
            let Some((z, mut theta, beta)) = sample_at_radius(pts, r_s) else {
                crossings.clear();
                break;
            };
            if k > 0 {
                let prev = crossings[k - 1].1;
                theta += ((prev - theta) / TAU).round() * TAU;
            }
            crossings.push((z, theta, beta));
        }
        if crossings.len() != n_spans {
            continue;
        }

        let z0 = crossings[0].0;
        let th0 = crossings[0].1;
        let dz_span = crossings[n_spans - 1].0 - z0;
        if dz_span.abs() <= 1.0e-5 {
            continue;
        }
        let d_th = crossings[n_spans - 1].1 - th0;

        let mut st_sagitta_mm = 0.0_f64;
        for &(z_k, th_k, beta_k) in &crossings[1..(n_spans - 1)] {
            let t_z = ((z_k - z0) / dz_span).clamp(0.0, 1.0);
            let th_lin = th0 + t_z * d_th;
            let dtheta = (th_k - th_lin).abs();
            let h_mm = (r_s * 1000.0) * dtheta * beta_k.sin().abs().max(0.25);
            st_sagitta_mm = st_sagitta_mm.max(h_mm);
        }

        let span_axial_mm = (dz_span.abs() * 1000.0).max(1.0);
        let st_angle_deg = st_sagitta_mm.atan2(0.5 * span_axial_mm).to_degrees();

        let mut pos_deg = 0.0_f64;
        let mut neg_deg = 0.0_f64;
        for w in crossings.windows(2) {
            let diff_deg = (w[1].1 - w[0].1).to_degrees();
            if diff_deg >= 0.0 {
                pos_deg += diff_deg;
            } else {
                neg_deg += -diff_deg;
            }
        }
        let station_non_monotone = pos_deg.min(neg_deg) > 1.0;
        let station_risk = station_non_monotone
            && st_sagitta_mm > DEMOLDING_SAGITTA_WARNING_MM
            && st_angle_deg > DEMOLDING_ANGLE_WARNING_DEG;

        if st_sagitta_mm > max_sagitta_mm {
            max_sagitta_mm = st_sagitta_mm;
            worst_station_fraction = frac_r;
        }
        max_undercut_angle_deg = max_undercut_angle_deg.max(st_angle_deg);
        has_non_monotone_span |= station_non_monotone;
        has_undercut_risk |= station_risk;
    }

    SpanDemoldingReport {
        max_sagitta_mm,
        max_undercut_angle_deg,
        worst_station_fraction,
        has_non_monotone_span,
        has_undercut_risk,
        guaranteed_ruled: false,
    }
}

/// Solape mínimo recomendado `Z·Δθ/(2π)` en función de la velocidad específica `nq`.
///
/// En radiales de bajo `nq` (`≤ 30`) hace falta mayor solape (`~0,85`) para guiar
/// el flujo; en semiaxiales de mayor `nq` el paso se acorta hasta `~0,55`.
#[must_use]
pub fn min_recommended_overlap(nq: f64) -> f64 {
    if !nq.is_finite() || nq <= 30.0 {
        0.85
    } else if nq >= 80.0 {
        0.55
    } else {
        0.85 - (nq - 30.0) * (0.30 / 50.0)
    }
}

/// Solape máximo recomendado `Z·Δθ/(2π)` en función de `nq`.
///
/// En rodetes radiales de bajo `nq` (`D2/D1 ≈ 2.3–3.0`, `Z = 5–7`) el envolvimiento
/// natural del cono hidráulico aporta solapes hasta `2.60` sin penalización anómala;
/// hacia `nq ≥ 40` converge al límite general [`OVERLAP_MAX_RECOMMENDED`] (`2.0`).
#[must_use]
pub fn max_recommended_overlap(nq: f64) -> f64 {
    if !nq.is_finite() || nq <= 20.0 {
        2.6
    } else if nq >= 40.0 {
        OVERLAP_MAX_RECOMMENDED
    } else {
        2.6 - (nq - 20.0) * ((2.6 - OVERLAP_MAX_RECOMMENDED) / 20.0)
    }
}

/// Métricas de carga del álabe `ξ_eff` (Gülich ec. 7.1.10–7.1.11) evaluadas en 3D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BladeLoading3d {
    /// Carga efectiva sobre la longitud de la fibra media.
    pub mean_xi: f64,
    /// Carga efectiva en la fibra más corta (peor caso).
    pub worst_xi: f64,
    /// Fibra estándar del peor caso, si coincide.
    pub worst_fiber: Option<Fiber>,
    /// Fracción de span del peor caso (`0 = cubo`, `1 = tapa`).
    pub worst_span_fraction: f64,
    /// Carga admisible `ξ_al(nq)`.
    pub allowable_xi: f64,
    /// Longitud de la fibra media, m.
    pub mean_length_m: f64,
    /// Longitud de la fibra más corta, m.
    pub min_length_m: f64,
}

/// Evalúa la carga del álabe `ξ_eff` sobre las fibras/spans 3D reales.
#[must_use]
pub fn effective_blade_loading_3d(
    result: &DesignResult,
    impeller: &ImpellerGeometry,
) -> Option<BladeLoading3d> {
    let spans: Vec<(f64, Option<Fiber>, f64)> = if !impeller.spans.is_empty() {
        impeller
            .spans
            .iter()
            .map(|s| (s.span_fraction, s.fiber, s.length))
            .collect()
    } else if !impeller.fibers.is_empty() {
        impeller
            .fibers
            .iter()
            .map(|f| {
                (
                    f.fiber.section_index() as f64 / 4.0,
                    Some(f.fiber),
                    f.length,
                )
            })
            .collect()
    } else {
        return None;
    };

    if spans.is_empty() {
        return None;
    }
    let denom_base = result.eta_h
        * f64::from(result.selection.blade_count)
        * ((result.w1.si + result.w2.si) / result.u2.si);
    if !denom_base.is_finite() || denom_base <= 0.0 || result.d2.si <= 0.0 {
        return None;
    }
    let xi_for_length = |len_m: f64| -> f64 {
        if len_m <= 1.0e-6 {
            return f64::INFINITY;
        }
        TAU * result.selection.psi / (denom_base * (len_m / result.d2.si))
    };

    let mean_span = spans
        .iter()
        .min_by(|a, b| (a.0 - 0.5).abs().total_cmp(&(b.0 - 0.5).abs()))?;
    let worst_span = spans.iter().min_by(|a, b| a.2.total_cmp(&b.2))?;

    Some(BladeLoading3d {
        mean_xi: xi_for_length(mean_span.2),
        worst_xi: xi_for_length(worst_span.2),
        worst_fiber: worst_span.1,
        worst_span_fraction: worst_span.0,
        allowable_xi: blade_loading_allowable(result.nq),
        mean_length_m: mean_span.2,
        min_length_m: worst_span.2,
    })
}

/// Evalúa las pérdidas hidráulicas del rodete (Gülich tabla 3.8) usando la longitud real
/// de la fibra media 3D y la garganta geométrica real `A1q` cuando están disponibles.
pub fn effective_impeller_losses_3d(
    input: &DesignInput,
    result: &DesignResult,
    impeller: &ImpellerGeometry,
    meridian: Option<&MeridionalModel>,
    roughness_m: f64,
) -> Result<Option<crate::ImpellerLosses>, crate::DesignError> {
    let Some(load3d) = effective_blade_loading_3d(result, impeller) else {
        return Ok(result.impeller_losses.clone());
    };
    let registry = hm_formula::Registry::all();
    let blades = f64::from(result.selection.blade_count);
    let inlet_throat = inlet_throat_3d(result, impeller, meridian)
        .map(|t| t.area_m2)
        .unwrap_or_else(|| {
            let a1 = std::f64::consts::PI * result.d1.si * result.b1.si;
            crate::inlet_throat_area(a1, result.beta1b, result.inlet_shroud.tau) / blades
        });
    let tau2 = 1.0
        / (1.0
            - blockage_metal_fraction(
                result.blockage_mode,
                result.selection.blade_count,
                result.outlet_mean.thickness,
                result.d2.si,
                result.selection.beta2_deg.to_radians(),
            )
            .min(BLADE_BLOCKAGE_LIMIT));
    let outlet_throat =
        std::f64::consts::PI * result.d2.si * result.selection.beta2_deg.to_radians().sin()
            / tau2
            / blades;
    let nu = input
        .nu
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(crate::REFERENCE_WATER_NU);
    let losses = crate::impeller_losses(
        &registry,
        &crate::ImpellerChannel {
            flow: result.qth.si,
            blades,
            d2: result.d2.si,
            b1: result.b1.si,
            b2: result.b2.si,
            inlet_throat,
            outlet_throat,
            blade_length: load3d.mean_length_m,
            c1m: result.selection.cm0,
            u1: result.u1.si,
            u2: result.u2.si,
            nu,
            roughness: roughness_m.max(0.0),
            psi: result.selection.psi,
            eta_h: result.eta_h,
        },
    )?;
    Ok(Some(losses))
}

/// Análisis del ángulo de inclinación (*blade lean angle* `λ`) de la superficie media 3D
/// en el marco local `(m, t, n)` de la superficie de corriente.
#[derive(Debug, Clone, PartialEq)]
pub struct BladeLeanReport {
    /// Máximo `|λ|` a lo largo de la cuerda, en grados.
    pub max_abs_lean_deg: f64,
    /// Fracción de cuerda donde ocurre `max_abs_lean_deg`.
    pub max_lean_station_fraction: f64,
    /// Espesor estructural efectivo mínimo `e · cos(λ)`, en mm.
    pub min_effective_thickness_mm: f64,
    /// Espesor nominal mínimo sin proyectar, en mm.
    pub min_nominal_thickness_mm: f64,
    /// Ángulo de inclinación `λ` (grados, con signo) en cada estación meridional.
    pub station_lean_deg: Vec<f64>,
}

/// Calcula el ángulo de inclinación `λ = atan2(-n_MS · n_hat, |n_MS · t_hat|)` a lo largo
/// de la superficie media 3D. En un álabe perfectamente radial/perpendicular a las paredes,
/// `λ = 0°`; el alabeo diferencial entre cubo y tapa induce `|λ| > 0°` y reduce el espesor
/// estructural efectivo como `e · cos(λ)`.
#[must_use]
pub fn blade_lean_analysis(impeller: &ImpellerGeometry) -> Option<BladeLeanReport> {
    let grids: Vec<&[ConformalPoint]> = if impeller.spans.len() >= 2 {
        impeller.spans.iter().map(|s| s.points.as_slice()).collect()
    } else if impeller.fibers.len() >= 2 {
        impeller
            .fibers
            .iter()
            .map(|f| f.points.as_slice())
            .collect()
    } else {
        return None;
    };
    let n_spans = grids.len();
    let n_st = grids[0].len();
    if n_st < 2 || grids.iter().any(|g| g.len() != n_st) {
        return None;
    }

    let xyz = |k: usize, j: usize| -> [f64; 3] {
        let p = &grids[k][j];
        [p.r * p.theta.cos(), p.r * p.theta.sin(), p.z]
    };

    let mut station_lean_deg = Vec::with_capacity(n_st);
    let mut max_abs_lean_deg = 0.0_f64;
    let mut max_lean_station_fraction = 0.0_f64;
    let mut min_effective_thickness_mm = f64::INFINITY;
    let mut min_nominal_thickness_mm = f64::INFINITY;

    for j in 0..n_st {
        let j0 = j.saturating_sub(1);
        let j1 = (j + 1).min(n_st - 1);
        let mut worst_st_lean = 0.0_f64;

        for (k, grid) in grids.iter().enumerate().take(n_spans) {
            let k0 = k.saturating_sub(1);
            let k1 = (k + 1).min(n_spans - 1);
            let p = &grid[j];
            let p_j0 = &grid[j0];
            let p_j1 = &grid[j1];

            // Marco local (m_hat, t_hat, n_hat) sobre la superficie de corriente axisimétrica.
            let (st, ct) = p.theta.sin_cos();
            let dr = p_j1.r - p_j0.r;
            let dz = p_j1.z - p_j0.z;
            let dm = dr.hypot(dz);
            if dm <= 1.0e-12 {
                continue;
            }
            let m_hat = [dr / dm * ct, dr / dm * st, dz / dm];
            let t_hat = [-st, ct, 0.0];
            let n_hat = cross3(m_hat, t_hat);

            // Tangentes de la superficie media del álabe.
            let dm_vec = sub3(xyz(k, j1), xyz(k, j0));
            let ds_vec = sub3(xyz(k1, j), xyz(k0, j));
            let n_ms = normalize3(cross3(dm_vec, ds_vec));
            if norm3(n_ms) <= 1.0e-12 {
                continue;
            }

            let comp_m = dot3(n_ms, m_hat);
            let comp_t = dot3(n_ms, t_hat);
            let comp_n = dot3(n_ms, n_hat);
            // Ángulo exacto entre la superficie media del álabe y la normal `n_hat` a la
            // superficie de corriente: tan(λ) = (-n_MS·n_hat) / √((n_MS·m_hat)² + (n_MS·t_hat)²).
            // Con esta definición, el espesor estructural normal real es exactamente e·cos(λ).
            let stream_proj = comp_m.hypot(comp_t);
            let signed_n = if comp_t >= 0.0 { -comp_n } else { comp_n };
            let lambda_rad = signed_n.atan2(stream_proj.max(1.0e-12));
            let lambda_deg = lambda_rad.to_degrees();
            if lambda_deg.abs() > worst_st_lean.abs() {
                worst_st_lean = lambda_deg;
            }

            let e_mm = p.thickness * 1000.0;
            if e_mm > 0.0 {
                min_nominal_thickness_mm = min_nominal_thickness_mm.min(e_mm);
                min_effective_thickness_mm =
                    min_effective_thickness_mm.min(e_mm * lambda_rad.cos().abs());
            }
        }

        station_lean_deg.push(worst_st_lean);
        if worst_st_lean.abs() > max_abs_lean_deg {
            max_abs_lean_deg = worst_st_lean.abs();
            max_lean_station_fraction = j as f64 / (n_st - 1) as f64;
        }
    }

    if !min_nominal_thickness_mm.is_finite() {
        min_nominal_thickness_mm = 0.0;
        min_effective_thickness_mm = 0.0;
    }

    Some(BladeLeanReport {
        max_abs_lean_deg,
        max_lean_station_fraction,
        min_effective_thickness_mm,
        min_nominal_thickness_mm,
        station_lean_deg,
    })
}

/// Medición geométrica real de la garganta de entrada `A1q` entre álabes adyacentes en 3D.
#[derive(Debug, Clone, PartialEq)]
pub struct InletThroat3d {
    /// Área geométrica de garganta de entrada por canal `A1q`, en m².
    pub area_m2: f64,
    /// Apertura mínima media `a1q` ponderada en el ancho de entrada, en m.
    pub mean_opening_m: f64,
    /// Apertura `a1q` en cada span (cubo → tapa), en m.
    pub span_openings_m: Vec<f64>,
    /// Velocidad media en la garganta `w1q = Q_th / (Z · A1q)`, en m/s.
    pub w1q_m_s: f64,
    /// Relación de velocidades de entrada `w1q / w1m` (objetivo Gülich: `0,75..0,85`).
    pub w1q_over_w1m: f64,
}

/// Mide la garganta geométrica real de entrada `A1q` sobre las caras `f64` de [`BladeLoftSpec`],
/// calculando en cada span la mínima distancia 3D desde el borde de ataque del álabe `0`
/// hasta la superficie opuesta del álabe vecino rotado `±2π/Z`.
#[must_use]
pub fn inlet_throat_3d(
    result: &DesignResult,
    impeller: &ImpellerGeometry,
    meridian: Option<&MeridionalModel>,
) -> Option<InletThroat3d> {
    let loft = build_blade_loft(result, impeller, meridian).ok()?;
    if loft.spans.len() < 2 || loft.blade_count == 0 {
        return None;
    }
    let pitch = TAU / f64::from(loft.blade_count);
    let rot_z = |p: [f64; 3], angle: f64| -> [f64; 3] {
        let (s, c) = angle.sin_cos();
        [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
    };

    let mut span_openings_m = Vec::with_capacity(loft.spans.len());
    let mut le_zr_m = Vec::with_capacity(loft.spans.len());

    for span in &loft.spans {
        if span.pressure.len() < 2 || span.suction.len() < 2 {
            return None;
        }
        // Punto de ataque en la cara de presión y en la cara de succión (mm).
        let le_ps = span.pressure[0];
        let le_ss = span.suction[0];
        let le_mid = [
            0.5 * (le_ps[0] + le_ss[0]),
            0.5 * (le_ps[1] + le_ss[1]),
            0.5 * (le_ps[2] + le_ss[2]),
        ];
        le_zr_m.push([le_mid[2] * 0.001, le_mid[0].hypot(le_mid[1]) * 0.001]);

        // Comprobar ambos sentidos de paso (+pitch y -pitch) tomando el canal libre entre
        // el borde de ataque del álabe 0 y la cara enfrentada del vecino (succión del vecino +pitch
        // o presión del vecino -pitch), eligiendo la garganta menor entre caras opuestas.
        let dist_le_to_poly = |pt: [f64; 3], poly: &[[f64; 3]], angle: f64| -> f64 {
            let mut best = f64::INFINITY;
            // La garganta de entrada cae en el primer 65% de la cuerda del vecino.
            let limit = ((poly.len() * 2) / 3).max(2).min(poly.len());
            for w in poly[..limit].windows(2) {
                let a = rot_z(w[0], angle);
                let b = rot_z(w[1], angle);
                best = best.min(point_segment_dist3(pt, a, b));
            }
            best
        };

        let d_plus = dist_le_to_poly(le_ss, &span.pressure, pitch).min(dist_le_to_poly(
            le_ps,
            &span.suction,
            pitch,
        ));
        let d_minus = dist_le_to_poly(le_ps, &span.suction, -pitch).min(dist_le_to_poly(
            le_ss,
            &span.pressure,
            -pitch,
        ));
        let opening_mm = d_plus.min(d_minus);
        if !opening_mm.is_finite() || opening_mm <= 1.0e-5 {
            return None;
        }
        span_openings_m.push(opening_mm * 0.001);
    }

    // Integrar A1q = ∫ a1q(s) db1 sobre la curva del borde de ataque.
    // En álabes 2D cilíndricos, `leading_edge_zr_mm` guarda el segmento meridional
    // exacto del borde de ataque (mientras el loft CAD cubre toda la altura axial del canal).
    let mut area_m2 = 0.0;
    let mut b1_total = 0.0;
    if let Some([le_hub, le_shroud]) = loft.leading_edge_zr_mm
        && span_openings_m.len() == 2
    {
        let db = ((le_shroud[0] - le_hub[0]).hypot(le_shroud[1] - le_hub[1])) * 0.001;
        area_m2 = 0.5 * (span_openings_m[0] + span_openings_m[1]) * db;
        b1_total = db;
    } else {
        for i in 0..(span_openings_m.len() - 1) {
            let db = (le_zr_m[i + 1][0] - le_zr_m[i][0]).hypot(le_zr_m[i + 1][1] - le_zr_m[i][1]);
            area_m2 += 0.5 * (span_openings_m[i] + span_openings_m[i + 1]) * db;
            b1_total += db;
        }
    }
    if area_m2 <= 1.0e-9 || b1_total <= 1.0e-6 {
        return None;
    }
    let mean_opening_m = area_m2 / b1_total;
    let w1q_m_s = result.qth.si / (f64::from(loft.blade_count) * area_m2);
    let w1m = result.w1.si.max(1.0e-4);
    let w1q_over_w1m = w1q_m_s / w1m;

    Some(InletThroat3d {
        area_m2,
        mean_opening_m,
        span_openings_m,
        w1q_m_s,
        w1q_over_w1m,
    })
}

/// Diagnósticos geométricos e hidráulicos 3D completos (`HM-DES-036` en 3D y `HM-DES-055..060`).
#[must_use]
pub fn geometry_diagnostics(
    input: &DesignInput,
    result: &DesignResult,
    impeller: &ImpellerGeometry,
    meridian: Option<&MeridionalModel>,
) -> Diagnostics {
    let mut diagnostics = Diagnostics::new();
    let uses_fibers = result.selection.uses_blade_fibers();

    // 1) HM-DES-036 en 3D: evaluar ξ_eff con la longitud real de las fibras (media y peor).
    if uses_fibers && let Some(load3d) = effective_blade_loading_3d(result, impeller) {
        let limit = (1.0 + BLADE_LOADING_MARGIN) * load3d.allowable_xi;
        if load3d.mean_xi > limit || load3d.worst_xi > limit {
            diagnostics.push(
                Diagnostic::warning(
                    "HM-DES-036",
                    format!(
                        "carga del álabe 3D ξeff = {:.2} (peor fibra {:.0}%: {:.2}) por encima del \
                         límite {:.2} (ξal = {:.2} + {:.0} %, Gülich 2020 ec. 7.1.10–7.1.11)",
                        load3d.mean_xi,
                        load3d.worst_span_fraction * 100.0,
                        load3d.worst_xi,
                        limit,
                        load3d.allowable_xi,
                        100.0 * BLADE_LOADING_MARGIN
                    ),
                )
                .with_hint(
                    "Aumenta Z o el ángulo de envolvimiento Δφ para alargar la fibra más cargada.",
                ),
            );
        }
    }

    // 2) HM-DES-055: solape (overlap = Z·Δθ / 2π) dependiente de nq.
    let min_ov = min_recommended_overlap(result.nq);
    let max_ov = max_recommended_overlap(result.nq);
    let (ov_mean, ov_min, ov_max) = if !impeller.spans.is_empty() {
        let mid = &impeller.spans[impeller.spans.len() / 2];
        let lo = impeller
            .spans
            .iter()
            .map(|s| s.overlap)
            .fold(f64::INFINITY, f64::min);
        let hi = impeller
            .spans
            .iter()
            .map(|s| s.overlap)
            .fold(f64::NEG_INFINITY, f64::max);
        (mid.overlap, lo, hi)
    } else if !impeller.fibers.is_empty() {
        let mid = impeller
            .fibers
            .iter()
            .find(|f| f.fiber == Fiber::Mean)
            .unwrap_or(&impeller.fibers[0]);
        let lo = impeller
            .fibers
            .iter()
            .map(|f| f.overlap)
            .fold(f64::INFINITY, f64::min);
        let hi = impeller
            .fibers
            .iter()
            .map(|f| f.overlap)
            .fold(f64::NEG_INFINITY, f64::max);
        (mid.overlap, lo, hi)
    } else {
        let ov = f64::from(result.selection.blade_count) * impeller.wrap_angle / TAU;
        (ov, ov, ov)
    };
    if ov_min.is_finite() && ov_min < min_ov {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-055",
                format!(
                    "solape insuficiente Z·Δθ/(2π) = {ov_min:.2} (medio {ov_mean:.2}) por debajo \
                     del mínimo recomendado {min_ov:.2} para nq = {:.1}: guía deficiente del flujo",
                    result.nq
                ),
            )
            .with_hint("Aumenta el ángulo de envolvimiento Δφ o el número de álabes Z."),
        );
    } else if ov_max.is_finite() && ov_max > max_ov {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-055",
                format!(
                    "solape excesivo Z·Δθ/(2π) = {ov_max:.2} (medio {ov_mean:.2}) por encima de \
                     {max_ov:.2} para nq = {:.1}: pérdidas elevadas por fricción en el canal",
                    result.nq
                ),
            )
            .with_hint("Reduce el envolvimiento Δφ o el número de álabes Z."),
        );
    }

    // 3) HM-DES-056: bloqueo alto / saturado en spans 3D (complementa el aviso base de lib.rs).
    let already_has_056 = result.diagnostics.iter().any(|d| d.code == "HM-DES-056");
    if !already_has_056 && !impeller.spans.is_empty() {
        let mut worst_metal = 0.0_f64;
        for span in &impeller.spans {
            for p in &span.points {
                let metal = blockage_metal_fraction(
                    result.blockage_mode,
                    result.selection.blade_count,
                    p.thickness,
                    2.0 * p.r,
                    p.beta,
                );
                worst_metal = worst_metal.max(metal);
            }
        }
        if worst_metal >= BLADE_BLOCKAGE_LIMIT {
            diagnostics.push(
                Diagnostic::warning(
                    "HM-DES-056",
                    format!(
                        "bloqueo de álabe saturado en 3D ({:.1} % ≥ tope {:.0} %): el espesor \
                         estrangula el paso local",
                        worst_metal * 100.0,
                        BLADE_BLOCKAGE_LIMIT * 100.0
                    ),
                )
                .with_hint("Reduce el espesor de ataque, Z o incrementa el ángulo β1B."),
            );
        } else if worst_metal > 0.25 {
            diagnostics.push(
                Diagnostic::warning(
                    "HM-DES-056",
                    format!(
                        "bloqueo de álabe elevado en 3D ({:.1} % > 25 %): pérdidas de entrada \
                         y sensibilidad a cavitación",
                        worst_metal * 100.0
                    ),
                )
                .with_hint("Revisa el espesor del álabe, el diámetro de entrada o el número Z."),
            );
        }
    }

    // 4) HM-DES-057: forma en S, no-monotonicidad de β y curvatura excesiva en 3D.
    if uses_fibers && !impeller.spans.is_empty() {
        let mut inflection_spans = Vec::new();
        let mut non_mono_spans = Vec::new();
        let mut max_curv = 0.0_f64;
        // Umbral físico de curvatura conforme significativa para forma en S real
        // (evita falsos positivos por ruido numérico cuando β1 ≈ β2 y κ_tm ≈ 0).
        const SIGNIFICANT_S_CURVATURE: f64 = 0.35;
        const NON_MONO_TOL_DEG: f64 = 4.0;

        for span in &impeller.spans {
            let pct = (span.span_fraction * 100.0).round() as i32;
            let mut k_pos = 0.0_f64;
            let mut k_neg = 0.0_f64;
            for &k in &span.curvature_tm {
                if k.is_finite() {
                    max_curv = max_curv.max(k.abs());
                    k_pos = k_pos.max(k);
                    k_neg = k_neg.min(k);
                }
            }
            if span.has_inflection
                && k_pos > SIGNIFICANT_S_CURVATURE
                && k_neg < -SIGNIFICANT_S_CURVATURE
            {
                inflection_spans.push(format!("{pct}%"));
            }
            if let (Some(first), Some(last)) = (span.points.first(), span.points.last()) {
                let lo = first.beta.min(last.beta) - NON_MONO_TOL_DEG.to_radians();
                let hi = first.beta.max(last.beta) + NON_MONO_TOL_DEG.to_radians();
                if span.points.iter().any(|p| p.beta < lo || p.beta > hi) {
                    non_mono_spans.push(format!("{pct}%"));
                }
            }
        }

        if !inflection_spans.is_empty() || max_curv > EXCESSIVE_CURVATURE_TM {
            diagnostics.push(
                Diagnostic::warning(
                    "HM-DES-057",
                    format!(
                        "geometría 3D con forma en S o curvatura excesiva (inflexiones: [{}], \
                         |κ_tm|_máx = {max_curv:.1})",
                        if inflection_spans.is_empty() {
                            "ninguna".to_string()
                        } else {
                            inflection_spans.join(", ")
                        }
                    ),
                )
                .with_hint(
                    "Ajusta el envolvimiento Δφ o las manijas de la Bézier en (t, m) para \
                     mantener una curvatura suave y sin cambio de signo.",
                ),
            );
        } else if !non_mono_spans.is_empty() {
            diagnostics.push(
                Diagnostic::warning(
                    "HM-DES-057",
                    format!(
                        "ángulo β no monótono en los spans 3D [{}]: β sube y baja entre ataque \
                         y salida",
                        non_mono_spans.join(", ")
                    ),
                )
                .with_hint("Revisa las manijas de curvatura o el ángulo de envolvimiento Δφ."),
            );
        }
    }

    // 5) HM-DES-058: ángulo de inclinación (blade lean angle λ) y espesor estructural efectivo.
    if uses_fibers && let Some(lean) = blade_lean_analysis(impeller) {
        let min_casting_mm = if lean.min_nominal_thickness_mm >= 2.0 {
            1.5
        } else {
            0.5 * lean.min_nominal_thickness_mm
        };
        let thin_wall =
            lean.min_nominal_thickness_mm > 0.0 && lean.min_effective_thickness_mm < min_casting_mm;
        if lean.max_abs_lean_deg > LEAN_ANGLE_WARNING_DEG || thin_wall {
            diagnostics.push(
                Diagnostic::warning(
                    "HM-DES-058",
                    format!(
                        "inclinación del álabe (lean) λ_máx = {:.1}° al {:.0} % de la cuerda \
                         (espesor estructural efectivo e·cos λ = {:.2} mm frente a {:.2} mm nominal)",
                        lean.max_abs_lean_deg,
                        lean.max_lean_station_fraction * 100.0,
                        lean.min_effective_thickness_mm,
                        lean.min_nominal_thickness_mm
                    ),
                )
                .with_hint(
                    "Ajusta el apilamiento (Stacking/Rake) o el acoplamiento entre cubo y tapa \
                     para reducir el alabeo y facilitar la fundición/mecanizado.",
                ),
            );
        }
    }

    // 6) HM-DES-059: garganta geométrica real de entrada A1q en 3D (w1q / w1m).
    if uses_fibers && let Some(throat) = inlet_throat_3d(result, impeller, meridian) {
        let r = throat.w1q_over_w1m;
        if !(0.75..=0.85).contains(&r) {
            diagnostics.push(
                Diagnostic::info(
                    "HM-DES-059",
                    format!(
                        "garganta geométrica de entrada 3D A1q = {:.1} cm² (a1q = {:.1} mm): \
                         w1q/w1m = {r:.2} fuera de la banda óptima 0,75..0,85 (Gülich)",
                        throat.area_m2 * 1.0e4,
                        throat.mean_opening_m * 1000.0
                    ),
                )
                .with_hint("Revisa β1B, la incidencia, Z o la inclinación del borde de ataque."),
            );
        }
    }

    // 7) HM-DES-060: diagnóstico 1D de carga B'(M) (carga negativa o deceleración severa en succión).
    let loadings = impeller_loading_1d(input, result, impeller);
    if !loadings.is_empty() {
        let neg = loadings.iter().any(|l| l.has_negative_loading);
        let max_decel = loadings
            .iter()
            .map(|l| l.suction_deceleration_est)
            .fold(0.0_f64, f64::max);
        if neg || max_decel > 1.65 {
            diagnostics.push(
                Diagnostic::warning(
                    "HM-DES-060",
                    format!(
                        "distribución de carga B'(M) desfavorable ({}deceleración estimada en \
                         succión w_SS,máx/w2 = {max_decel:.2}, objetivo ≤ 1,60)",
                        if neg {
                            "zona de carga negativa/inversión y "
                        } else {
                            ""
                        }
                    ),
                )
                .with_hint(
                    "Suaviza la distribución de β(M) o usa el modo inverso (x, B') para equilibrar \
                     la carga del álabe.",
                ),
            );
        }
    }

    // 8) HM-DES-061: detección de contrasalida / undercut en el perfil de span para desmoldeo.
    let demold = analyze_span_demolding(result, impeller);
    if demold.has_undercut_risk {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-061",
                format!(
                    "contrasalida geométrica en el perfil de span del álabe en {:.0} % de cuerda \
                     (flecha normal {:.2} mm, tiro {:.1}°{}; riesgo de atrapamiento al desmoldear en arena / undercut CNC)",
                    demold.worst_station_fraction * 100.0,
                    demold.max_sagitta_mm,
                    demold.max_undercut_angle_deg,
                    if demold.has_non_monotone_span {
                        ", perfil no monótono"
                    } else {
                        ""
                    }
                ),
            )
            .with_hint(
                "Usa acoplamiento lineal entre spans, cambia a forma «Reglada 3D» (o «Cilíndrica 2D») \
                 o alinea la torsión del span intermedio para garantizar salida limpia de molde.",
            ),
        );
    }

    diagnostics
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(a: [f64; 3]) -> f64 {
    dot3(a, a).sqrt()
}

fn normalize3(a: [f64; 3]) -> [f64; 3] {
    let n = norm3(a);
    if n > 1.0e-12 {
        [a[0] / n, a[1] / n, a[2] / n]
    } else {
        [0.0; 3]
    }
}

fn point_segment_dist3(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let ab = sub3(b, a);
    let len2 = dot3(ab, ab);
    if len2 <= 1.0e-15 {
        return norm3(sub3(p, a));
    }
    let t = (dot3(sub3(p, a), ab) / len2).clamp(0.0, 1.0);
    let proj = [a[0] + t * ab[0], a[1] + t * ab[1], a[2] + t * ab[2]];
    norm3(sub3(p, proj))
}

#[cfg(test)]
mod tests {
    use hm_geometry::blade_setup::{
        BladeLoadingSpanParams, ConformalSpanParams, MeanLineMode, MeanLineSetup, StackingMode,
    };
    use hm_units::parse_quantity;

    use super::*;
    use crate::geometry::geometry_with_meridian;
    use crate::meridian::meridional_model;
    use crate::{DesignOptions, ImpellerKind, design_with_options};

    fn sample_input(q: &str, h: &str, n: &str) -> DesignInput {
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
    fn diagnostics_055_to_060_fire_and_stay_silent_appropriately() {
        let input = sample_input("120 m3/h", "45 m", "2900 rpm");

        // 1) Caso saludable 3D (espesor afinado 2.5 mm): sin bloqueo excesivo ni lean extremo.
        let clean = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                blade_thickness_hub: Some(0.0025),
                blade_thickness_shroud: Some(0.0025),
                mean_line: Some(MeanLineSetup::default()),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let mer = meridional_model(&clean).unwrap();
        let geom = geometry_with_meridian(&input, &clean, &mer).unwrap();
        let diags = geometry_diagnostics(&input, &clean, &geom.impeller, Some(&mer));
        assert!(
            !clean.diagnostics.iter().any(|d| d.code == "HM-DES-056"),
            "caso con espesor 2.5 mm no debe disparar HM-DES-056: {:?}",
            clean.diagnostics
        );
        assert!(
            !diags.iter().any(|d| d.code == "HM-DES-058"),
            "caso normal no debe disparar HM-DES-058 (lean)"
        );
        assert!(
            !diags.iter().any(|d| d.code == "HM-DES-057"),
            "caso normal en ConformalTM no debe disparar HM-DES-057"
        );
        let throat = inlet_throat_3d(&clean, &geom.impeller, Some(&mer)).expect("A1q 3D");
        assert!(throat.area_m2 > 0.0 && throat.w1q_over_w1m.is_finite());

        // 2) HM-DES-055 (solape demasiado corto y demasiado largo).
        let short_wrap = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                mean_line: Some(MeanLineSetup {
                    conformal_spans: vec![ConformalSpanParams {
                        wrap_angle_rad: Some(30.0_f64.to_radians()),
                        ..ConformalSpanParams::default()
                    }],
                    ..MeanLineSetup::default()
                }),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let mer_s = meridional_model(&short_wrap).unwrap();
        let geom_s = geometry_with_meridian(&input, &short_wrap, &mer_s).unwrap();
        let diags_s = geometry_diagnostics(&input, &short_wrap, &geom_s.impeller, Some(&mer_s));
        assert!(
            diags_s.iter().any(|d| d.code == "HM-DES-055"),
            "Δφ = 30° debe disparar HM-DES-055 por solape insuficiente"
        );
        assert!(
            diags_s.iter().any(|d| d.code == "HM-DES-036"),
            "álabe muy corto en 3D debe disparar HM-DES-036"
        );

        let long_wrap = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                mean_line: Some(MeanLineSetup {
                    conformal_spans: vec![ConformalSpanParams {
                        wrap_angle_rad: Some(180.0_f64.to_radians()),
                        ..ConformalSpanParams::default()
                    }],
                    ..MeanLineSetup::default()
                }),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let mer_l = meridional_model(&long_wrap).unwrap();
        let geom_l = geometry_with_meridian(&input, &long_wrap, &mer_l).unwrap();
        let diags_l = geometry_diagnostics(&input, &long_wrap, &geom_l.impeller, Some(&mer_l));
        assert!(
            diags_l.iter().any(|d| d.code == "HM-DES-055"),
            "Δφ = 180° con Z≥5 debe disparar HM-DES-055 por solape excesivo"
        );

        // 3) HM-DES-056 (bloqueo alto > 25 %).
        let thick = design_with_options(
            &input,
            &DesignOptions {
                blade_thickness_hub: Some(0.014),
                blade_thickness_shroud: Some(0.014),
                blade_count: Some(9),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        assert!(
            thick.diagnostics.iter().any(|d| d.code == "HM-DES-056"),
            "espesor 14 mm con Z=9 debe disparar HM-DES-056"
        );

        // 4) HM-DES-058 (lean extremo por rake grande entre cubo y tapa).
        let leaned = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                mean_line: Some(MeanLineSetup {
                    stacking: StackingMode::TrailingEdge { rake_deg: 55.0 },
                    ..MeanLineSetup::default()
                }),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let mer_lean = meridional_model(&leaned).unwrap();
        let geom_lean = geometry_with_meridian(&input, &leaned, &mer_lean).unwrap();
        let lean_rep = blade_lean_analysis(&geom_lean.impeller).expect("lean");
        assert!(lean_rep.max_abs_lean_deg > LEAN_ANGLE_WARNING_DEG);
        let diags_lean =
            geometry_diagnostics(&input, &leaned, &geom_lean.impeller, Some(&mer_lean));
        assert!(
            diags_lean.iter().any(|d| d.code == "HM-DES-058"),
            "rake 55° debe disparar HM-DES-058 (λ_máx = {:.1}°)",
            lean_rep.max_abs_lean_deg
        );

        // 5) HM-DES-057 (forma en S en 3D con 5.º punto desplazado).
        let s_shaped = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                mean_line: Some(MeanLineSetup {
                    conformal_spans: vec![ConformalSpanParams {
                        p1_fraction: 0.20,
                        p2_fraction: 0.85,
                        central_point: Some([0.82, 0.25]),
                        ..ConformalSpanParams::default()
                    }],
                    ..MeanLineSetup::default()
                }),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let mer_ss = meridional_model(&s_shaped).unwrap();
        let geom_ss = geometry_with_meridian(&input, &s_shaped, &mer_ss).unwrap();
        let diags_ss = geometry_diagnostics(&input, &s_shaped, &geom_ss.impeller, Some(&mer_ss));
        assert!(
            diags_ss.iter().any(|d| d.code == "HM-DES-057"),
            "punto central extremo debe disparar HM-DES-057"
        );

        // 6) Modo inverso BladeLoading (x, B') en SemiAxial genera geometría válida.
        let semi = sample_input("360 m3/h", "15 m", "2900 rpm");
        let loaded = design_with_options(
            &semi,
            &DesignOptions {
                impeller: Some(ImpellerKind::SemiAxial),
                blade_shape: BladeShape::Free3d,
                mean_line: Some(MeanLineSetup {
                    mode: MeanLineMode::BladeLoading,
                    loading_spans: vec![BladeLoadingSpanParams {
                        le_loading: 0.15,
                        x1: 0.25,
                        x2: 0.75,
                        slope: -0.4,
                    }],
                    ..MeanLineSetup::default()
                }),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let mer_bl = meridional_model(&loaded).unwrap();
        let geom_bl = geometry_with_meridian(&semi, &loaded, &mer_bl).unwrap();
        assert!(geom_bl.impeller.spans.len() >= 3);
        let profs = impeller_loading_1d(&semi, &loaded, &geom_bl.impeller);
        assert_eq!(profs.len(), geom_bl.impeller.spans.len());

        // 7) Pérdidas de rodete en 3D usando longitud real de fibra media y A1q 3D.
        let losses_3d =
            effective_impeller_losses_3d(&semi, &loaded, &geom_bl.impeller, Some(&mer_bl), 0.0)
                .expect("pérdidas 3D")
                .expect("debe devolver pérdidas 3D");
        assert!(losses_3d.blade_length > 0.0 && losses_3d.reynolds > 0.0);
        assert!(losses_3d.friction_smooth > 0.0 && losses_3d.throat_ratio > 0.0);
    }

    #[test]
    fn f5_demolding_diagnostic_061_detects_concave_span_and_stays_silent_on_valid_designs() {
        // 1) Diseños válidos por defecto (Free2d, Ruled3d, Free3d radial y SemiAxial): sin HM-DES-061.
        let valid_cases = [
            (
                "Free2d",
                sample_input("120 m3/h", "45 m", "1450 rpm"),
                None,
                BladeShape::Free2d,
            ),
            (
                "Ruled3d",
                sample_input("120 m3/h", "45 m", "1450 rpm"),
                None,
                BladeShape::Ruled3d,
            ),
            (
                "Free3d_R1",
                sample_input("120 m3/h", "45 m", "2900 rpm"),
                None,
                BladeShape::Free3d,
            ),
            (
                "SemiAxial_M1",
                sample_input("360 m3/h", "15 m", "2900 rpm"),
                Some(ImpellerKind::SemiAxial),
                BladeShape::Free3d,
            ),
        ];

        for (tag, input, kind, shape) in valid_cases {
            let res = design_with_options(
                &input,
                &DesignOptions {
                    impeller: kind,
                    blade_shape: shape,
                    mean_line: Some(MeanLineSetup::default()),
                    ..DesignOptions::default()
                },
            )
            .unwrap();
            let mer = meridional_model(&res).unwrap();
            let geom = geometry_with_meridian(&input, &res, &mer).unwrap();
            let rep = analyze_span_demolding(&res, &geom.impeller);
            assert!(
                !rep.has_undercut_risk,
                "{tag}: diseño válido reportó riesgo de contrasalida: {rep:?}"
            );
            let diags = geometry_diagnostics(&input, &res, &geom.impeller, Some(&mer));
            assert!(
                !diags.iter().any(|d| d.code == "HM-DES-061"),
                "{tag}: diseño válido disparó HM-DES-061: {diags:?}"
            );
        }

        // 2) Concavidad forzada en el span intermedio (+5° parabólico) sobre R1 Free3d -> dispara HM-DES-061.
        let input = sample_input("120 m3/h", "45 m", "2900 rpm");
        let res = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                mean_line: Some(MeanLineSetup::default()),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let mer = meridional_model(&res).unwrap();
        let mut geom = geometry_with_meridian(&input, &res, &mer).unwrap();
        for span in &mut geom.impeller.spans {
            let bow_rad = 5.0_f64.to_radians() * (std::f64::consts::PI * span.span_fraction).sin();
            for p in &mut span.points {
                p.theta += bow_rad;
            }
        }
        let rep = analyze_span_demolding(&res, &geom.impeller);
        assert!(
            rep.has_non_monotone_span,
            "debe detectar no monotonicidad en span: {rep:?}"
        );
        assert!(
            rep.has_undercut_risk,
            "debe marcar riesgo de contrasalida: {rep:?}"
        );
        assert!(
            rep.max_sagitta_mm > DEMOLDING_SAGITTA_WARNING_MM
                && rep.max_undercut_angle_deg > DEMOLDING_ANGLE_WARNING_DEG,
            "flecha y ángulo de contrasalida insuficientes: {rep:?}"
        );

        let diags = geometry_diagnostics(&input, &res, &geom.impeller, Some(&mer));
        let d61 = diags
            .iter()
            .find(|d| d.code == "HM-DES-061")
            .expect("debe emitir HM-DES-061 ante panza cóncava en span");
        assert_eq!(d61.severity, hm_core::Severity::Warning);
    }
}
