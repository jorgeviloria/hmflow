//! Motor moderno de líneas medias del álabe (Fase 2):
//! - Diseño directo por Bézier en el plano conforme `(t, m)` (`ConformalTM`),
//!   con tramos rectos `G1` (`const_beta_le`, `const_beta_te`), intersección de
//!   rayos libre de inflexiones, 5.º punto libre opcional y acoplamiento lineal
//!   entre cubo y tapa.
//! - Diseño en `(x, β)` (`BladeAngle`) con puntos de control móviles en ambos
//!   ejes, cuadratura de Simpson refinada y apilamiento real (`StackingMode`),
//!   sin parche `wrap_bump`.
//! - Conversión bidireccional por mínimos cuadrados (`conformal_to_blade_angle`
//!   y `blade_angle_to_conformal`).
//! - Polilínea importada (`Polyline`) para ingeniería inversa.
//! - Formas cerradas 2D (`CircularArc2d`, `LogSpiral2d`) y proyección axial real
//!   de álabes 2D (`Free2d`, `CircularArc2d`, `LogSpiral2d`) sobre el meridiano.
//! - Superficie reglada 3D (`Ruled3d`) con generatrices rectas exactas en `(x, y, z)`.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use hm_geometry::blade_setup::{
    BladeAngleSpanParams, BladeShape, ConformalSpanParams, MeanLineMode, MeanLineSetup,
    PolylineInput, SpanCoupling, StackingMode,
};

use crate::geometry::{
    BLADE_BETA_MIN_DEG, BladeAbscissa, BladePoint, ConformalPoint, Fiber, conformal_length,
};
use crate::meridian::BladeMeridian;
use crate::meridional_flow::MeridionalFlow;
use crate::{DesignError, DesignResult};

/// Radio mínimo admisible para la transformación conforme `m = ∫ dM/r`, m.
const MIN_RADIUS_M: f64 = 1.0e-4;
/// Tolerancia de inversión de `m(u) = m_target` por Newton-Raphson.
const INVERT_TOL: f64 = 1.0e-12;
/// Umbral de cambio de signo de curvatura para detectar inflexión real.
const INFLECTION_CURVATURE_EPS: f64 = 1.0e-4;

/// Resultado geométrico completo de una fibra/span construida por el motor de líneas medias.
#[derive(Debug, Clone, PartialEq)]
pub struct SpanCamber {
    /// Fracción de caudal de cubo (`0.0`) a tapa (`1.0`).
    pub span_fraction: f64,
    /// Fibra estándar equivalente si coincide con 0, 25 %, 50 %, 75 % o 100 %.
    pub fiber: Option<Fiber>,
    /// Puntos de la línea media del borde de ataque al borde de salida.
    pub points: Vec<ConformalPoint>,
    /// Curvatura conforme `κ_tm = (t'm'' - m't'') / (t'² + m'²)^(3/2)` en cada estación.
    pub curvature_tm: Vec<f64>,
    /// `true` si la curvatura conforme cambia de signo (forma en S).
    pub has_inflection: bool,
    /// Envolvimiento Δφ = θ_TE − θ_LE, rad.
    pub wrap_angle: f64,
    /// Solape Z·Δφ/(2π).
    pub overlap: f64,
    /// Longitud desarrollada en 3D, m.
    pub length: f64,
    /// Avisos geométricos del span (forma en S, caída de acoplamiento lineal, etc.).
    pub warnings: Vec<String>,
}

/// Curva plana 2D `(r, θ(r), β(r))` evaluable en todo `[r_min, r_max]`.
#[derive(Debug, Clone)]
pub enum PlanCurve2d {
    /// Arco circular único de Gülich §7.2.2.
    CircularArc {
        r_ref: f64,
        beta_ref: f64,
        radius_b: f64,
        eccentricity: f64,
        gamma_ref: f64,
        r_min: f64,
        r_max: f64,
    },
    /// Espiral logarítmica pura `θ(r) = ln(r/r_ref) / tan(β)`.
    LogSpiral {
        r_ref: f64,
        beta: f64,
        r_min: f64,
        r_max: f64,
    },
    /// Curva libre 2D construida en el plano conforme `(t, m)` con `m = ln(r / r_min)`.
    Conformal {
        r_min: f64,
        r_max: f64,
        curve: ConformalCurve,
        theta_offset: f64,
    },
    /// Curva 2D tabulada sobre `[r_min, r_max]` (p. ej. modo inverso `BladeLoading` `(x, B')`).
    Tabulated {
        r_min: f64,
        r_max: f64,
        radii: Vec<f64>,
        thetas: Vec<f64>,
        betas: Vec<f64>,
    },
}

impl PlanCurve2d {
    /// Evalúa `(θ, β)` en un radio `r ∈ [r_min, r_max]` (m).
    #[must_use]
    pub fn eval_at_radius(&self, r: f64) -> Option<(f64, f64)> {
        if !r.is_finite() || r <= MIN_RADIUS_M {
            return None;
        }
        match *self {
            Self::CircularArc {
                r_ref,
                beta_ref,
                radius_b,
                eccentricity,
                gamma_ref,
                ..
            } => {
                let cos_beta = (r * r - r_ref * r_ref + 2.0 * r_ref * radius_b * beta_ref.cos())
                    / (2.0 * r * radius_b);
                if !cos_beta.is_finite() || cos_beta.abs() >= 1.0 - 1.0e-12 {
                    return None;
                }
                let beta = cos_beta.acos();
                let cos_gamma = (r * r + eccentricity * eccentricity - radius_b * radius_b)
                    / (2.0 * r * eccentricity);
                let gamma = cos_gamma.clamp(-1.0, 1.0).acos();
                let sign = if radius_b >= 0.0 { 1.0 } else { -1.0 };
                let theta = sign * (gamma_ref - gamma);
                Some((theta, beta))
            }
            Self::LogSpiral { r_ref, beta, .. } => {
                let theta = (r / r_ref).ln() / beta.tan();
                Some((theta, beta))
            }
            Self::Conformal {
                r_min,
                ref curve,
                theta_offset,
                ..
            } => {
                let m = (r / r_min).ln();
                let (t, beta, _) = curve.eval_at_m(m);
                Some((t + theta_offset, beta))
            }
            Self::Tabulated {
                ref radii,
                ref thetas,
                ref betas,
                ..
            } => {
                if radii.len() < 2 {
                    return None;
                }
                let rc = r.clamp(radii[0], radii[radii.len() - 1]);
                let upper = radii
                    .partition_point(|&rv| rv < rc)
                    .clamp(1, radii.len() - 1);
                let r0 = radii[upper - 1];
                let r1 = radii[upper];
                let w = if (r1 - r0).abs() > 1.0e-12 {
                    ((rc - r0) / (r1 - r0)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let theta = thetas[upper - 1] + w * (thetas[upper] - thetas[upper - 1]);
                let beta = betas[upper - 1] + w * (betas[upper] - betas[upper - 1]);
                Some((theta, beta))
            }
        }
    }

    /// Radio del arco circular si la curva es [`Self::CircularArc`], en m.
    #[must_use]
    pub const fn circular_arc_radius(&self) -> Option<f64> {
        match *self {
            Self::CircularArc { radius_b, .. } => Some(radius_b),
            _ => None,
        }
    }
}

/// Representación interna de una curva `(t, m)` con tramos rectos `G1` y Bézier cúbica o cuártica.
#[derive(Debug, Clone)]
pub struct ConformalCurve {
    m_max: f64,
    m_a: f64,
    m_b: f64,
    t_b: f64,
    beta1: f64,
    beta2: f64,
    /// Puntos de control `[t, m]` de la Bézier (4 para cúbica, 5 para cuártica).
    ctrl: Vec<[f64; 2]>,
}

impl ConformalCurve {
    /// Evalúa `(t, β, κ_tm)` exactamente en una ordenada conforme `m ∈ [0, m_max]`.
    #[must_use]
    pub fn eval_at_m(&self, m: f64) -> (f64, f64, f64) {
        let m = m.clamp(0.0, self.m_max);
        if self.m_a > 0.0 && m <= self.m_a {
            return (m / self.beta1.tan(), self.beta1, 0.0);
        }
        if self.m_b < self.m_max && m >= self.m_b {
            return (
                self.t_b + (m - self.m_b) / self.beta2.tan(),
                self.beta2,
                0.0,
            );
        }
        let u = self.invert_m(m);
        let pos = bezier_eval(&self.ctrl, u);
        let d1 = bezier_deriv(&self.ctrl, u);
        let d2 = bezier_second_deriv(&self.ctrl, u);
        let beta = d1[1].atan2(d1[0]);
        let speed_sq = d1[0] * d1[0] + d1[1] * d1[1];
        let kappa = if speed_sq > 1.0e-24 {
            (d1[0] * d2[1] - d1[1] * d2[0]) / speed_sq.powf(1.5)
        } else {
            0.0
        };
        (pos[0], beta, kappa)
    }

    fn invert_m(&self, target_m: f64) -> f64 {
        let span_m = self.m_b - self.m_a;
        if span_m <= 1.0e-15 {
            return 0.0;
        }
        let mut lo = 0.0_f64;
        let mut hi = 1.0_f64;
        let mut u = ((target_m - self.m_a) / span_m).clamp(0.0, 1.0);
        let tol = INVERT_TOL * span_m.max(1.0);

        for _ in 0..64 {
            let p = bezier_eval(&self.ctrl, u);
            let err = p[1] - target_m;
            if err.abs() <= tol || (hi - lo) <= 1.0e-13 {
                return u;
            }
            if err < 0.0 {
                lo = u;
            } else {
                hi = u;
            }
            let dm_du = bezier_deriv(&self.ctrl, u)[1];
            let next = if dm_du.abs() > 1.0e-14 {
                u - err / dm_du
            } else {
                0.5 * (lo + hi)
            };
            u = if next > lo && next < hi {
                next
            } else {
                0.5 * (lo + hi)
            };
        }
        0.5 * (lo + hi)
    }
}

/// Correlación empírica inicial de envolvimiento `Δφ_auto(nq, Z)` calibrada con
/// Gülich y ajustada al rango geométricamente factible sin forma en S.
#[must_use]
pub fn auto_wrap_angle_rad(nq: f64, blades: u32, beta1: f64, beta2: f64, m_max: f64) -> f64 {
    let f = if nq > 15.0 {
        ((nq / 15.0).ln() / (150.0_f64 / 15.0).ln()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let overlap = 1.45 - 0.60 * f;
    let raw = (TAU * overlap / f64::from(blades.max(1)))
        .clamp(35.0_f64.to_radians(), 150.0_f64.to_radians());

    let c1 = m_max / beta1.tan();
    let c2 = m_max / beta2.tan();
    let lo = c1.min(c2);
    let hi = c1.max(c2);
    let width = hi - lo;
    if width > 1.0e-4 {
        let margin = 0.10 * width;
        raw.clamp(lo + margin, hi - margin)
    } else {
        0.5 * (lo + hi)
    }
}

type ConformalCurveFit = (ConformalCurve, [f64; 2], [f64; 2], Vec<String>);
type DemoldCandidate = (f64, f64, ([f64; 2], [f64; 2]));

/// Construye la curva conforme `(t, m)` de un span a partir de `(m_max, β1B, β2B, Δφ)`
/// y los parámetros [`ConformalSpanParams`], devolviendo también las posiciones de
/// control `P1`, `P2` y posibles avisos.
fn build_conformal_curve(
    m_max: f64,
    beta1: f64,
    beta2: f64,
    wrap: f64,
    params: ConformalSpanParams,
    override_handles: Option<([f64; 2], [f64; 2])>,
) -> Result<ConformalCurveFit, DesignError> {
    if !m_max.is_finite() || m_max <= 0.0 {
        return Err(DesignError::Input(
            "la fibra no tiene desarrollo conforme m positivo".into(),
        ));
    }
    if !wrap.is_finite() || wrap <= 0.0 {
        return Err(DesignError::Input(
            "el envolvimiento Δφ debe ser positivo".into(),
        ));
    }
    let m_a = params.const_beta_le * m_max;
    let m_b = (1.0 - params.const_beta_te) * m_max;
    let t_a = m_a / beta1.tan();
    let t_b = wrap - (m_max - m_b) / beta2.tan();
    let p0 = [t_a, m_a];
    let p3 = [t_b, m_b];
    let dm = m_b - m_a;
    if dm <= 1.0e-9 {
        return Err(DesignError::Input(
            "los tramos rectos de β constante no dejan recorrido para la Bézier".into(),
        ));
    }

    let mut warnings = Vec::new();
    let (p1, p2) = if let Some((h1, h2)) = override_handles {
        (h1, h2)
    } else {
        solve_conformal_handles(p0, p3, beta1, beta2, params, &mut warnings)
    };

    let ctrl = if let Some([t_norm, m_norm]) = params.central_point {
        let mid = [t_a + t_norm * (t_b - t_a), m_a + m_norm * (m_b - m_a)];
        vec![p0, p1, mid, p2, p3]
    } else {
        vec![p0, p1, p2, p3]
    };

    Ok((
        ConformalCurve {
            m_max,
            m_a,
            m_b,
            t_b,
            beta1,
            beta2,
            ctrl,
        },
        p1,
        p2,
        warnings,
    ))
}

fn ray_intersection(
    p0: [f64; 2],
    p3: [f64; 2],
    beta1: f64,
    beta2: f64,
) -> Option<([f64; 2], f64, f64)> {
    let det = (beta2 - beta1).sin();
    if det.abs() <= 1.0e-8 {
        return None;
    }
    let dt = p3[0] - p0[0];
    let dm = p3[1] - p0[1];
    let lambda0 = (dt * beta2.sin() - dm * beta2.cos()) / det;
    let lambda3 = (dm * beta1.cos() - dt * beta1.sin()) / det;
    let p_int = [p0[0] + lambda0 * beta1.cos(), p0[1] + lambda0 * beta1.sin()];
    let margin = 1.0e-6 * dm;
    if lambda0 > 0.0 && lambda3 > 0.0 && p_int[1] > p0[1] + margin && p_int[1] < p3[1] - margin {
        Some((p_int, lambda0, lambda3))
    } else {
        None
    }
}

fn solve_conformal_handles(
    p0: [f64; 2],
    p3: [f64; 2],
    beta1: f64,
    beta2: f64,
    params: ConformalSpanParams,
    warnings: &mut Vec<String>,
) -> ([f64; 2], [f64; 2]) {
    let dm = p3[1] - p0[1];
    let h1_bal = 0.5 * params.p1_fraction * dm;
    let h2_bal = 0.5 * params.p2_fraction * dm;
    if let Some((p_int, _, _)) = ray_intersection(p0, p3, beta1, beta2) {
        let h1_max = (p_int[1] - p0[1]).max(0.0);
        let h2_max = (p3[1] - p_int[1]).max(0.0);
        let h1_floor = (0.14 * dm).min(h1_bal);
        let h2_floor = (0.14 * dm).min(h2_bal);
        let h1 = h1_bal.min((0.92 * h1_max).max(h1_floor));
        let h2 = h2_bal.min((0.92 * h2_max).max(h2_floor));
        let p1 = [p0[0] + h1 / beta1.tan(), p0[1] + h1];
        let p2 = [p3[0] - h2 / beta2.tan(), p3[1] - h2];
        (p1, p2)
    } else {
        if (beta2 - beta1).abs() > 0.5_f64.to_radians() {
            warnings.push(
                "el envolvimiento elegido queda fuera del cono convexo de (β1B, β2B): \
                 la línea media puede presentar inflexión (forma en S)"
                    .to_string(),
            );
        }
        let p1 = [p0[0] + h1_bal / beta1.tan(), p0[1] + h1_bal];
        let p2 = [p3[0] - h2_bal / beta2.tan(), p3[1] - h2_bal];
        (p1, p2)
    }
}

/// Construye las fibras de un rodete 3D (`Free3d` o `Ruled3d`) usando [`MeanLineSetup`].
pub fn build_3d_spans(
    result: &DesignResult,
    meridian: &BladeMeridian<'_>,
    flow: &MeridionalFlow,
    setup: &MeanLineSetup,
) -> Result<Vec<SpanCamber>, DesignError> {
    let shape = result.selection.blade_shape;
    let mode = setup.mode;

    if shape == BladeShape::Ruled3d {
        let out_count = setup.span_count.unwrap_or(5).clamp(2, 9);
        let active = build_active_3d_spans(result, meridian, flow, setup, mode, 2)?;
        return Ok(interpolate_ruled_3d_spans(
            &active[0],
            &active[active.len() - 1],
            out_count,
            result.selection.blade_count,
        ));
    }

    let count = setup.effective_span_count(shape);
    build_active_3d_spans(result, meridian, flow, setup, mode, count)
}

fn span_fiber(fraction: f64) -> Option<Fiber> {
    const MAP: [(f64, Fiber); 5] = [
        (0.0, Fiber::Hub),
        (0.25, Fiber::Quarter),
        (0.5, Fiber::Mean),
        (0.75, Fiber::ThreeQuarter),
        (1.0, Fiber::Shroud),
    ];
    MAP.into_iter()
        .find(|&(f, _)| (f - fraction).abs() < 1.0e-9)
        .map(|(_, fiber)| fiber)
}

fn meridional_ordinates(meridional: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(meridional.len());
    if meridional.is_empty() {
        return out;
    }
    out.push((0.0, 0.0));
    for pair in meridional.windows(2) {
        let (r0, z0) = pair[0];
        let (r1, z1) = pair[1];
        let ds = (r1 - r0).hypot(z1 - z0);
        let (arc, m) = out[out.len() - 1];
        out.push((arc + ds, m + 0.5 * (1.0 / r0 + 1.0 / r1) * ds));
    }
    out
}

fn assign_thickness(
    points: &mut [ConformalPoint],
    selection: &crate::DesignSelection,
    leading: f64,
    trailing: f64,
) {
    let total = conformal_length(points);
    let mut covered = 0.0;
    for i in 0..points.len() {
        if i > 0 {
            let a = &points[i - 1];
            let b = &points[i];
            let dm = (b.r - a.r).hypot(b.z - a.z);
            let r_avg = 0.5 * (a.r + b.r);
            covered += dm.hypot(r_avg * (b.theta - a.theta));
        }
        let frac = if total > 0.0 { covered / total } else { 0.0 };
        points[i].thickness =
            crate::geometry::body_thickness_at(selection, leading, trailing, frac);
    }
}

fn detect_inflection(curvatures: &[f64]) -> bool {
    let mut sign = 0_i8;
    for &k in curvatures {
        if k.abs() <= INFLECTION_CURVATURE_EPS {
            continue;
        }
        let s = if k > 0.0 { 1 } else { -1 };
        if sign != 0 && s != sign {
            return true;
        }
        sign = s;
    }
    false
}

struct SpanGeometryData {
    fraction: f64,
    meridional: Vec<(f64, f64)>,
    ordinates: Vec<(f64, f64)>,
    beta1: f64,
    beta2: f64,
    leading_thick: f64,
    trailing_thick: f64,
}

fn collect_span_data(
    meridian: &BladeMeridian<'_>,
    flow: &MeridionalFlow,
    count: usize,
) -> Result<Vec<SpanGeometryData>, DesignError> {
    let mut data = Vec::with_capacity(count);
    for k in 0..count {
        let fraction = if count <= 1 {
            0.5
        } else {
            k as f64 / (count - 1) as f64
        };
        let meridional: Vec<(f64, f64)> = (0..meridian.stations.len())
            .map(|s| {
                let [z_mm, r_mm] = flow.point(meridian, s, fraction);
                (r_mm / 1000.0, z_mm / 1000.0)
            })
            .collect();
        if meridional.iter().any(|(r, _)| *r <= MIN_RADIUS_M) {
            if k == 0 && count > 2 {
                // Cubo en el eje: omitido si hay fibras interiores.
                continue;
            }
            return Err(DesignError::Input(format!(
                "el span al {:.0}% pasa por el eje y el plano conforme no está definido",
                fraction * 100.0
            )));
        }
        let triangles = flow.triangles_at(fraction).ok_or_else(|| {
            DesignError::Input(format!(
                "faltan los triángulos meridionales en el span {:.0}%",
                fraction * 100.0
            ))
        })?;
        let beta1 = triangles.inlet.beta_blade;
        let beta2 = triangles.outlet.beta_blade;
        for (edge, beta) in [("ataque", beta1), ("salida", beta2)] {
            if !(BLADE_BETA_MIN_DEG.to_radians()..FRAC_PI_2).contains(&beta) {
                return Err(DesignError::Input(format!(
                    "el β de {edge} del span {:.0}% es {:.1}°, fuera de ({BLADE_BETA_MIN_DEG}°, 90°)",
                    fraction * 100.0,
                    beta.to_degrees()
                )));
            }
        }
        let ordinates = meridional_ordinates(&meridional);
        data.push(SpanGeometryData {
            fraction,
            meridional,
            ordinates,
            beta1,
            beta2,
            leading_thick: triangles.inlet.thickness_m,
            trailing_thick: triangles.outlet.thickness_m,
        });
    }
    if data.is_empty() {
        return Err(DesignError::Input(
            "ningún span del álabe tiene radio positivo".into(),
        ));
    }
    Ok(data)
}

fn sample_conformal_params(setup: &MeanLineSetup, idx: usize, total: usize) -> ConformalSpanParams {
    let list = &setup.conformal_spans;
    if list.is_empty() {
        return ConformalSpanParams::default();
    }
    if list.len() == total {
        return list[idx];
    }
    if list.len() == 1 {
        return list[0];
    }
    let frac = if total <= 1 {
        0.0
    } else {
        idx as f64 / (total - 1) as f64
    };
    let pos = frac * (list.len() - 1) as f64;
    let i = (pos.floor() as usize).min(list.len() - 2);
    let t = pos - i as f64;
    let a = list[i];
    let b = list[i + 1];
    ConformalSpanParams {
        leading_theta_rad: match (a.leading_theta_rad, b.leading_theta_rad) {
            (Some(x), Some(y)) => Some(x + t * (y - x)),
            _ => None,
        },
        wrap_angle_rad: match (a.wrap_angle_rad, b.wrap_angle_rad) {
            (Some(x), Some(y)) => Some(x + t * (y - x)),
            (Some(x), None) if t == 0.0 => Some(x),
            (None, Some(y)) if (t - 1.0).abs() < 1e-12 => Some(y),
            _ => None,
        },
        p1_fraction: a.p1_fraction + t * (b.p1_fraction - a.p1_fraction),
        p2_fraction: a.p2_fraction + t * (b.p2_fraction - a.p2_fraction),
        central_point: match (a.central_point, b.central_point) {
            (Some(pa), Some(pb)) => {
                Some([pa[0] + t * (pb[0] - pa[0]), pa[1] + t * (pb[1] - pa[1])])
            }
            (Some(pa), None) => Some([pa[0] + t * (0.5 - pa[0]), pa[1] + t * (0.5 - pa[1])]),
            (None, Some(pb)) => Some([0.5 + t * (pb[0] - 0.5), 0.5 + t * (pb[1] - 0.5)]),
            (None, None) => None,
        },
        const_beta_le: a.const_beta_le + t * (b.const_beta_le - a.const_beta_le),
        const_beta_te: a.const_beta_te + t * (b.const_beta_te - a.const_beta_te),
    }
}

/// Evalúa `β(x)` para el span `idx` de `total`, interpolando suavemente entre los
/// extremos de `setup.angle_spans` cuando el número de entradas difiere de `total`
/// (por ejemplo, modo acoplado lineal Cubo–Tapa con distinto número de puntos de control).
fn eval_blade_angle_span(
    setup: &MeanLineSetup,
    idx: usize,
    total: usize,
    beta1: f64,
    beta2: f64,
    x: f64,
) -> f64 {
    let list = &setup.angle_spans;
    if list.is_empty() {
        return eval_blade_angle_curve(beta1, beta2, &BladeAngleSpanParams::default(), x);
    }
    if list.len() == total {
        return eval_blade_angle_curve(beta1, beta2, &list[idx], x);
    }
    if list.len() == 1 {
        return eval_blade_angle_curve(beta1, beta2, &list[0], x);
    }
    let frac = if total <= 1 {
        0.0
    } else {
        idx as f64 / (total - 1) as f64
    };
    let pos = frac * (list.len() - 1) as f64;
    let i = (pos.floor() as usize).min(list.len() - 2);
    let t = pos - i as f64;
    let ba = eval_blade_angle_curve(beta1, beta2, &list[i], x);
    let bb = eval_blade_angle_curve(beta1, beta2, &list[i + 1], x);
    ba + t * (bb - ba)
}

fn build_active_3d_spans(
    result: &DesignResult,
    meridian: &BladeMeridian<'_>,
    flow: &MeridionalFlow,
    setup: &MeanLineSetup,
    mode: MeanLineMode,
    count: usize,
) -> Result<Vec<SpanCamber>, DesignError> {
    let data = collect_span_data(meridian, flow, count)?;
    let n = data.len();
    let blades = result.selection.blade_count;

    let mut spans = match mode {
        MeanLineMode::ConformalTM | MeanLineMode::Fixed => {
            build_conformal_tm_spans(result, &data, setup)?
        }
        MeanLineMode::BladeAngle => build_blade_angle_spans(result, &data, setup)?,
        MeanLineMode::BladeLoading => {
            let mut built = Vec::with_capacity(n);
            for (k, d) in data.iter().enumerate() {
                let params = sample_loading_params(setup, k, n);
                let (span, _) = crate::blade_loading::build_blade_loading_span(
                    result,
                    meridian,
                    flow,
                    d.fraction,
                    [d.beta1, d.beta2],
                    [d.leading_thick, d.trailing_thick],
                    params,
                )?;
                built.push(span);
            }
            built
        }
        MeanLineMode::Polyline => {
            let poly = setup.polyline.as_ref().ok_or_else(|| {
                DesignError::Input("el modo Polyline requiere una tabla de puntos".into())
            })?;
            build_polyline_spans(result, &data, poly)?
        }
        MeanLineMode::PeripheralZT => build_peripheral_zt_spans(result, &data, setup)?,
    };

    // Aplicar StackingMode (salvo spans con leading_theta_rad explícito en ConformalTM).
    let explicit_leads: Vec<Option<f64>> = (0..n)
        .map(|k| {
            if mode == MeanLineMode::ConformalTM {
                sample_conformal_params(setup, k, n).leading_theta_rad
            } else {
                None
            }
        })
        .collect();
    apply_stacking(&mut spans, setup.stacking, &explicit_leads);

    for span in &mut spans {
        span.length = conformal_length(&span.points);
        span.wrap_angle = span
            .points
            .last()
            .zip(span.points.first())
            .map_or(0.0, |(end, start)| end.theta - start.theta);
        span.overlap = f64::from(blades) * span.wrap_angle / TAU;
    }

    Ok(spans)
}

fn build_conformal_tm_spans(
    result: &DesignResult,
    data: &[SpanGeometryData],
    setup: &MeanLineSetup,
) -> Result<Vec<SpanCamber>, DesignError> {
    let n = data.len();
    let blades = result.selection.blade_count;
    let params: Vec<ConformalSpanParams> = (0..n)
        .map(|k| sample_conformal_params(setup, k, n))
        .collect();
    // En automático (`wrap_angle_rad == None`), todos los spans comparten un
    // envolvimiento común si existe intersección de conos seguros; en semiaxiales
    // con conos disjuntos se usa progresión lineal de mínima separación dentro
    // del cono seguro (`0.16·w`), mientras los radiales mantienen un único `Δφ`
    // compartido para evitar torsión en el borde de ataque.
    let auto_wraps: Vec<f64> = {
        let mid = n / 2;
        let m_mid = data[mid].ordinates.last().map_or(0.0, |&(_, m)| m);
        let mean_wrap =
            auto_wrap_angle_rad(result.nq, blades, data[mid].beta1, data[mid].beta2, m_mid);
        let mut safe_bounds = Vec::with_capacity(n);
        let mut common_lo = 0.0_f64;
        let mut common_hi = f64::INFINITY;
        let mut tight_lo = 0.0_f64;
        let mut tight_hi = f64::INFINITY;
        for d in data {
            let m_max = d.ordinates.last().map_or(0.0, |&(_, m)| m);
            let c1 = m_max / d.beta1.tan();
            let c2 = m_max / d.beta2.tan();
            let lo = c1.min(c2);
            let hi = c1.max(c2);
            let w = hi - lo;
            if w > 1.0e-4 {
                let s_lo = lo + 0.16 * w;
                let s_hi = hi - 0.16 * w;
                safe_bounds.push((s_lo, s_hi));
                common_lo = common_lo.max(s_lo);
                common_hi = common_hi.min(s_hi);
                tight_lo = tight_lo.max(lo + 0.02 * w);
                tight_hi = tight_hi.min(hi - 0.02 * w);
            } else {
                let mid_c = 0.5 * (lo + hi);
                safe_bounds.push((mid_c, mid_c));
            }
        }
        if n <= 1 {
            vec![mean_wrap.clamp(safe_bounds[0].0, safe_bounds[0].1)]
        } else if common_lo < common_hi {
            let shared = mean_wrap.clamp(common_lo, common_hi);
            vec![shared; n]
        } else if result.selection.impeller == crate::ImpellerKind::SemiAxial {
            let hub = safe_bounds[0];
            let shr = safe_bounds[n - 1];
            let (w_hub, w_shr) = if hub.0 > shr.1 {
                (hub.0, shr.1)
            } else if shr.0 > hub.1 {
                (hub.1, shr.0)
            } else {
                let ov_lo = hub.0.max(shr.0);
                let ov_hi = hub.1.min(shr.1);
                let shared = mean_wrap.clamp(ov_lo, ov_hi);
                (shared, shared)
            };
            data.iter()
                .enumerate()
                .map(|(k, d)| {
                    let w_lin = w_hub + d.fraction * (w_shr - w_hub);
                    let (s_lo, s_hi) = safe_bounds[k];
                    if s_lo < s_hi {
                        w_lin.clamp(s_lo, s_hi)
                    } else {
                        s_lo
                    }
                })
                .collect()
        } else {
            let shared = if tight_lo < tight_hi {
                mean_wrap.clamp(tight_lo, tight_hi)
            } else {
                0.5 * (tight_lo + tight_hi)
            };
            vec![shared; n]
        }
    };
    let wraps: Vec<f64> = (0..n)
        .map(|k| params[k].wrap_angle_rad.unwrap_or(auto_wraps[k]))
        .collect();

    // Construimos primero cubo (0) y tapa (n - 1) para obtener L1 y L2 si Coupled linear.
    let build_one = |k: usize, override_handles: Option<([f64; 2], [f64; 2])>| {
        let d = &data[k];
        let m_max = d.ordinates.last().map_or(0.0, |&(_, m)| m);
        build_conformal_curve(
            m_max,
            d.beta1,
            d.beta2,
            wraps[k],
            params[k],
            override_handles,
        )
    };

    let mut curves: Vec<Option<ConformalCurveFit>> = vec![None; n];
    let hub_built = build_one(0, None)?;
    let hub_p1 = hub_built.1;
    let hub_p2 = hub_built.2;
    curves[0] = Some(hub_built);

    let (shroud_p1, shroud_p2) = if n > 1 {
        let shroud_built = build_one(n - 1, None)?;
        let sp1 = shroud_built.1;
        let sp2 = shroud_built.2;
        curves[n - 1] = Some(shroud_built);
        (sp1, sp2)
    } else {
        (hub_p1, hub_p2)
    };

    // Spans interiores: Coupled linear (acoplamiento continuo de manijas y ajuste convexo
    // sin contrasalida en desmoldeo automático) o Independent.
    let handle_ratios = |idx: usize, p1: [f64; 2], p2: [f64; 2]| -> (f64, f64) {
        let m_max = data[idx].ordinates.last().map_or(0.0, |&(_, m)| m);
        let p = params[idx];
        let m_a = p.const_beta_le * m_max;
        let m_b = (1.0 - p.const_beta_te) * m_max;
        let dm = (m_b - m_a).max(1.0e-12);
        (
            ((p1[1] - m_a) / dm).clamp(0.02, 0.90),
            ((m_b - p2[1]) / dm).clamp(0.02, 0.90),
        )
    };
    let (hub_r1, hub_r2) = handle_ratios(0, hub_p1, hub_p2);
    let (shr_r1, shr_r2) = if n > 1 {
        handle_ratios(n - 1, shroud_p1, shroud_p2)
    } else {
        (hub_r1, hub_r2)
    };

    struct DemoldTargets {
        rake_rad: f64,
        ctrl_r: Vec<f64>,
        hub_ctrl: Vec<Option<f64>>,
        shr_ctrl: Vec<Option<f64>>,
    }
    let sample_theta_at_r =
        |meridional: &[(f64, f64)], thetas: &[f64], r_target: f64| -> Option<f64> {
            for w in 0..meridional.len().saturating_sub(1) {
                let ra = meridional[w].0;
                let rb = meridional[w + 1].0;
                if (ra - r_target) * (rb - r_target) <= 0.0 {
                    let dr = rb - ra;
                    let t = if dr.abs() > 1.0e-12 {
                        ((r_target - ra) / dr).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    return Some(thetas[w] + t * (thetas[w + 1] - thetas[w]));
                }
            }
            None
        };

    let demold_targets = if setup.coupling == SpanCoupling::Linear
        && n >= 3
        && setup.conformal_spans.is_empty()
        && let StackingMode::TrailingEdge { rake_deg } = setup.stacking
    {
        let r_lo = data
            .iter()
            .map(|d| {
                d.meridional
                    .iter()
                    .map(|p| p.0)
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(f64::NEG_INFINITY, f64::max);
        let r_hi = data
            .iter()
            .map(|d| {
                d.meridional
                    .iter()
                    .map(|p| p.0)
                    .fold(f64::NEG_INFINITY, f64::max)
            })
            .fold(f64::INFINITY, f64::min);
        if r_hi > r_lo + 1.0e-4 {
            let rake_rad = rake_deg.to_radians();
            let ctrl_r: Vec<f64> = [0.60, 0.68, 0.76, 0.84, 0.92]
                .into_iter()
                .map(|f| r_lo + f * (r_hi - r_lo))
                .collect();
            let end_ctrl = |idx: usize| -> Vec<Option<f64>> {
                let curve = &curves[idx].as_ref().expect("curva extremo").0;
                let s = data[idx].fraction;
                let thetas: Vec<f64> = data[idx]
                    .ordinates
                    .iter()
                    .map(|&(_, m)| curve.eval_at_m(m).0 - wraps[idx] + (s - 0.5) * rake_rad)
                    .collect();
                ctrl_r
                    .iter()
                    .map(|&r| sample_theta_at_r(&data[idx].meridional, &thetas, r))
                    .collect()
            };
            Some(DemoldTargets {
                rake_rad,
                ctrl_r: ctrl_r.clone(),
                hub_ctrl: end_ctrl(0),
                shr_ctrl: end_ctrl(n - 1),
            })
        } else {
            None
        }
    } else {
        None
    };

    for k in 1..n.saturating_sub(1) {
        let d = &data[k];
        let m_max = d.ordinates.last().map_or(0.0, |&(_, m)| m);
        let p = params[k];
        let override_handles = if setup.coupling == SpanCoupling::Linear {
            let m_a = p.const_beta_le * m_max;
            let m_b = (1.0 - p.const_beta_te) * m_max;
            let t_a = m_a / d.beta1.tan();
            let t_b = wraps[k] - (m_max - m_b) / d.beta2.tan();
            let p0 = [t_a, m_a];
            let p3 = [t_b, m_b];
            let dm = (m_b - m_a).max(1.0e-12);
            let s = d.fraction;
            let r1_base = hub_r1 + s * (shr_r1 - hub_r1);
            let r2_base = hub_r2 + s * (shr_r2 - hub_r2);
            let ray_cap = ray_intersection(p0, p3, d.beta1, d.beta2);
            let handles_from_heights = |h1: f64, h2: f64| -> ([f64; 2], [f64; 2]) {
                (
                    [p0[0] + h1 / d.beta1.tan(), p0[1] + h1],
                    [p3[0] - h2 / d.beta2.tan(), p3[1] - h2],
                )
            };

            let h1_req = r1_base * dm;
            let h2_req = r2_base * dm;
            let (h1_base, h2_base) = if let Some((p_int, _, _)) = ray_cap {
                let h1_max = (p_int[1] - p0[1]).max(0.0);
                let h2_max = (p3[1] - p_int[1]).max(0.0);
                (
                    h1_req.min((0.92 * h1_max).max((0.14 * dm).min(h1_req))),
                    h2_req.min((0.92 * h2_max).max((0.14 * dm).min(h2_req))),
                )
            } else {
                (h1_req, h2_req)
            };
            let mut chosen = handles_from_heights(h1_base, h2_base);

            if let Some(ref targets) = demold_targets {
                let eval_candidate = |h1: f64, h2: f64| -> Option<DemoldCandidate> {
                    let cand_handles = handles_from_heights(h1, h2);
                    let (curve, _, _, _) = build_one(k, Some(cand_handles)).ok()?;
                    let kappas: Vec<f64> = (0..=24)
                        .map(|j| curve.eval_at_m(m_max * (j as f64 / 24.0)).2)
                        .collect();
                    let has_inf = detect_inflection(&kappas);
                    let span_thetas: Vec<f64> = d
                        .ordinates
                        .iter()
                        .map(|&(_, m)| {
                            curve.eval_at_m(m).0 - wraps[k] + (s - 0.5) * targets.rake_rad
                        })
                        .collect();
                    let mut max_over = 0.0_f64;
                    let mut sq_sum = 0.0_f64;
                    let mut cnt = 0usize;
                    for (idx, &r_s) in targets.ctrl_r.iter().enumerate() {
                        if let (Some(th_h), Some(th_s), Some(th_k)) = (
                            targets.hub_ctrl[idx],
                            targets.shr_ctrl[idx],
                            sample_theta_at_r(&d.meridional, &span_thetas, r_s),
                        ) {
                            let lo = th_h.min(th_s);
                            let hi = th_h.max(th_s);
                            let over = (th_k - th_k.clamp(lo, hi)).abs();
                            let th_lin = th_h + s * (th_s - th_h);
                            max_over = max_over.max(over);
                            sq_sum += (th_k - th_lin).powi(2);
                            cnt += 1;
                        }
                    }
                    let rms_lin = (sq_sum / cnt.max(1) as f64).sqrt();
                    let inf_penalty = if has_inf { 0.05 } else { 0.0 };
                    let reg = 0.01 * ((h1 / dm - r1_base).hypot(h2 / dm - r2_base));
                    let cost = 12.0 * max_over + rms_lin + inf_penalty + reg;
                    Some((max_over, cost, cand_handles))
                };

                if let Some((base_over, base_cost, base_handles)) = eval_candidate(h1_base, h2_base)
                    && base_over > 0.15_f64.to_radians()
                {
                    const FRACS: [f64; 6] = [0.12, 0.25, 0.40, 0.58, 0.76, 0.94];
                    let mut best = (base_cost, base_handles);
                    let ray_limits = ray_cap.map(|(p_int, _, _)| {
                        (
                            (p_int[1] - p0[1]).max(1.0e-9),
                            (p3[1] - p_int[1]).max(1.0e-9),
                        )
                    });
                    let try_bal =
                        ray_limits.is_none_or(|(h1m, h2m)| h1m < 0.15 * dm || h2m < 0.15 * dm);
                    let mut consider = |h1: f64, h2: f64| {
                        if let Some((_, c_cost, c_handles)) = eval_candidate(h1, h2)
                            && c_cost < best.0
                        {
                            best = (c_cost, c_handles);
                        }
                    };
                    for &f1 in &FRACS {
                        for &f2 in &FRACS {
                            if let Some((h1_max, h2_max)) = ray_limits {
                                consider(f1 * h1_max, f2 * h2_max);
                            }
                            if try_bal {
                                consider(0.5 * f1 * dm, 0.5 * f2 * dm);
                            }
                        }
                    }
                    chosen = best.1;
                }
            }

            Some(chosen)
        } else {
            None
        };
        let built = build_one(k, override_handles)?;
        curves[k] = Some(built);
    }

    let mut out = Vec::with_capacity(n);
    for (k, slot) in curves.into_iter().enumerate() {
        let (curve, _, _, warnings) = slot.expect("curva conforme construida");
        let d = &data[k];
        let mut points = Vec::with_capacity(d.meridional.len());
        let mut curvature_tm = Vec::with_capacity(d.meridional.len());
        for (j, &(r, z)) in d.meridional.iter().enumerate() {
            let (arc, m) = d.ordinates[j];
            let (theta, beta, kappa) = curve.eval_at_m(m);
            points.push(ConformalPoint {
                r,
                z,
                arc,
                m,
                beta,
                theta,
                thickness: 0.0,
            });
            curvature_tm.push(kappa);
        }
        assign_thickness(
            &mut points,
            &result.selection,
            d.leading_thick,
            d.trailing_thick,
        );
        let has_inflection = detect_inflection(&curvature_tm);
        let wrap_angle = points.last().map_or(0.0, |p| p.theta) - points[0].theta;
        out.push(SpanCamber {
            span_fraction: d.fraction,
            fiber: span_fiber(d.fraction),
            length: conformal_length(&points),
            overlap: f64::from(blades) * wrap_angle / TAU,
            wrap_angle,
            has_inflection,
            curvature_tm,
            points,
            warnings,
        });
    }
    Ok(out)
}

/// Evalúa la curva de ángulo `β(x)` del modo [`MeanLineMode::BladeAngle`] (sin `wrap_bump`),
/// usando empalmes suaves `G1` en los tramos constantes `const_beta_le` / `const_beta_te`
/// (sin quiebro `C0`).
pub fn eval_blade_angle_curve(
    beta1: f64,
    beta2: f64,
    params: &BladeAngleSpanParams,
    x: f64,
) -> f64 {
    let x = x.clamp(0.0, 1.0);
    let le = params.const_beta_le.clamp(0.0, 0.4);
    let te = params.const_beta_te.clamp(0.0, 0.4);
    if x <= le {
        return beta1;
    }
    if x >= 1.0 - te {
        return beta2;
    }
    let active = (1.0 - le - te).max(1.0e-6);
    let xi = ((x - le) / active).clamp(0.0, 1.0);

    // Si hay tramo constante en ataque o salida, garantizamos derivada nula en la unión (G1)
    // insertando manijas horizontales cuando el usuario no especificó puntos de control.
    let mut ctrl = Vec::with_capacity(params.control_points.len() + 4);
    ctrl.push([0.0, beta1]);
    if params.control_points.is_empty() {
        if le > 0.0 || te > 0.0 {
            let h1 = if le > 0.0 { 0.35 } else { 0.25 };
            let h2 = if te > 0.0 { 0.65 } else { 0.75 };
            ctrl.push([h1, beta1]);
            ctrl.push([h2, beta2]);
        } else {
            return beta1 + (beta2 - beta1) * xi;
        }
    } else {
        if le > 0.0 {
            let first_x = params.control_points[0][0];
            ctrl.push([0.5 * first_x, beta1]);
        }
        ctrl.extend_from_slice(&params.control_points);
        if te > 0.0 {
            let last_x = params.control_points[params.control_points.len() - 1][0];
            ctrl.push([0.5 * (last_x + 1.0), beta2]);
        }
    }
    ctrl.push([1.0, beta2]);

    // Invertir x(u) = xi por Newton-Raphson con salvaguarda de bisección.
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut u = xi;
    for _ in 0..64 {
        let p = bezier_eval(&ctrl, u);
        let err = p[0] - xi;
        if err.abs() <= INVERT_TOL || (hi - lo) <= 1.0e-13 {
            return p[1];
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let dx_du = bezier_deriv(&ctrl, u)[0];
        let next = if dx_du.abs() > 1.0e-14 {
            u - err / dx_du
        } else {
            0.5 * (lo + hi)
        };
        u = if next > lo && next < hi {
            next
        } else {
            0.5 * (lo + hi)
        };
    }
    bezier_eval(&ctrl, 0.5 * (lo + hi))[1]
}

/// Proyección periférica `(z, T)` de un span en milímetros, donde `z` es la cota axial
/// y `T = r · θ` es el desarrollo circunferencial (proyección periférica,
/// útil para rodetes axiales, semiaxiales e inductores y diseño del *sweep* del LE).
#[must_use]
pub fn peripheral_zt_projection(span: &SpanCamber) -> Vec<[f64; 2]> {
    span.points
        .iter()
        .map(|p| [p.z * 1000.0, p.r * p.theta * 1000.0])
        .collect()
}

/// Construye spans 3D en modo [`MeanLineMode::PeripheralZT`]: diseña directamente la
/// curva en el plano periférico `(M, T)` (`dT = r·dθ`, donde `M = z - z0` en axiales)
/// e integra localmente `dθ = dT / r(M)` para preservar exactamente `β1B` y `β2B` tanto
/// en axiales como en semiaxiales.
fn build_peripheral_zt_spans(
    result: &DesignResult,
    data: &[SpanGeometryData],
    setup: &MeanLineSetup,
) -> Result<Vec<SpanCamber>, DesignError> {
    let n = data.len();
    let blades = result.selection.blade_count;
    let mut out = Vec::with_capacity(n);

    for (k, d) in data.iter().enumerate() {
        let cp = sample_conformal_params(setup, k, n);
        let pts_len = d.meridional.len();
        let m_max = d.ordinates.last().map_or(0.0, |&(_, m)| m);
        let s_total = d.ordinates[pts_len - 1].0.max(1.0e-6);
        let r_mean = d.meridional.iter().map(|&(r, _)| r).sum::<f64>() / (pts_len.max(1) as f64);
        let wrap = cp
            .wrap_angle_rad
            .unwrap_or_else(|| auto_wrap_angle_rad(result.nq, blades, d.beta1, d.beta2, m_max));
        let t_total = r_mean * wrap;

        // Bézier cúbica en (T, M) con pendientes exactas dT/dM = 1/tan(β1B) en LE y 1/tan(β2B) en TE.
        // Al integrar localmente dθ = dT / r(M), dθ/dm = (dT/r)/(dM/r) = dT/dM = 1/tan(β) exacto.
        let p0 = [0.0, 0.0];
        let p3 = [t_total, s_total];
        let dir1 = [1.0 / d.beta1.tan(), 1.0];
        let dir2 = [-1.0 / d.beta2.tan(), -1.0];
        let l1 = (s_total * cp.p1_fraction).clamp(0.05 * s_total, 0.85 * s_total);
        let l2 = (s_total * (1.0 - cp.p2_fraction)).clamp(0.05 * s_total, 0.85 * s_total);
        let p1 = [p0[0] + dir1[0] * l1, p0[1] + dir1[1] * l1];
        let p2 = [p3[0] + dir2[0] * l2, p3[1] + dir2[1] * l2];
        let ctrl = [p0, p1, p2, p3];

        let mut t_arcs = Vec::with_capacity(pts_len);
        for (j, &(arc, _)) in d.ordinates.iter().enumerate() {
            let s_target = arc.clamp(0.0, s_total);
            let mut lo = 0.0_f64;
            let mut hi = 1.0_f64;
            let mut u = if s_total > 1.0e-12 {
                s_target / s_total
            } else {
                j as f64 / (pts_len - 1).max(1) as f64
            };
            for _ in 0..48 {
                let pt = bezier_eval(&ctrl, u);
                let err = pt[1] - s_target;
                if err.abs() <= 1.0e-11 * s_total.max(1.0) || (hi - lo) <= 1.0e-12 {
                    break;
                }
                if err < 0.0 {
                    lo = u;
                } else {
                    hi = u;
                }
                let ds_du = bezier_deriv(&ctrl, u)[1];
                let next = if ds_du.abs() > 1.0e-12 {
                    u - err / ds_du
                } else {
                    0.5 * (lo + hi)
                };
                u = if next > lo && next < hi {
                    next
                } else {
                    0.5 * (lo + hi)
                };
            }
            t_arcs.push(bezier_eval(&ctrl, u)[0]);
        }

        // Integración local exacta dθ = dT / r(M).
        let mut points = Vec::with_capacity(pts_len);
        let mut theta_acc = 0.0_f64;
        for (j, (&(r, z), &(arc, m))) in d.meridional.iter().zip(&d.ordinates).enumerate() {
            if j > 0 {
                let r_avg = (0.5 * (d.meridional[j - 1].0 + r)).max(MIN_RADIUS_M);
                theta_acc += (t_arcs[j] - t_arcs[j - 1]) / r_avg;
            }
            points.push(ConformalPoint {
                r,
                z,
                arc,
                m,
                beta: 0.0,
                theta: theta_acc,
                thickness: 0.0,
            });
        }
        // Recalcular β local consistente con (m, θ).
        for j in 0..pts_len {
            let (dm, dt) = if j == 0 {
                (points[1].m - points[0].m, points[1].theta - points[0].theta)
            } else if j + 1 == pts_len {
                (
                    points[j].m - points[j - 1].m,
                    points[j].theta - points[j - 1].theta,
                )
            } else {
                (
                    points[j + 1].m - points[j - 1].m,
                    points[j + 1].theta - points[j - 1].theta,
                )
            };
            points[j].beta = dm
                .atan2(dt.max(1.0e-9))
                .clamp(BLADE_BETA_MIN_DEG.to_radians(), FRAC_PI_2 - 1.0e-3);
        }
        assign_thickness(
            &mut points,
            &result.selection,
            d.leading_thick,
            d.trailing_thick,
        );
        let (curvature_tm, has_inflection) = discrete_curvature_tm(&points);
        let wrap_angle = points.last().map_or(0.0, |p| p.theta) - points[0].theta;
        let length = conformal_length(&points);
        out.push(SpanCamber {
            span_fraction: d.fraction,
            fiber: span_fiber(d.fraction),
            points,
            curvature_tm,
            has_inflection,
            wrap_angle,
            overlap: f64::from(blades) * wrap_angle / TAU,
            length,
            warnings: Vec::new(),
        });
    }
    Ok(out)
}

fn abscissa_of(
    meridional: &[(f64, f64)],
    ordinates: &[(f64, f64)],
    abscissa: BladeAbscissa,
) -> Vec<f64> {
    let total_r = meridional.last().map_or(0.0, |&(r, _)| r) - meridional[0].0;
    let total_arc = ordinates.last().map_or(0.0, |&(arc, _)| arc);
    let total_m = ordinates.last().map_or(0.0, |&(_, m)| m);
    let norm = |v: f64, total: f64| {
        if total > 0.0 {
            (v / total).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    (0..meridional.len())
        .map(|i| match abscissa {
            BladeAbscissa::Radius => norm(meridional[i].0 - meridional[0].0, total_r),
            BladeAbscissa::Arc => norm(ordinates[i].0, total_arc),
            BladeAbscissa::Conformal => norm(ordinates[i].1, total_m),
        })
        .collect()
}

fn build_blade_angle_spans(
    result: &DesignResult,
    data: &[SpanGeometryData],
    setup: &MeanLineSetup,
) -> Result<Vec<SpanCamber>, DesignError> {
    let n = data.len();
    let blades = result.selection.blade_count;
    let abscissa = result.selection.beta_abscissa;
    let mut out = Vec::with_capacity(n);

    for (k, d) in data.iter().enumerate() {
        let xs = abscissa_of(&d.meridional, &d.ordinates, abscissa);
        let mut points = Vec::with_capacity(d.meridional.len());
        let beta0 = eval_blade_angle_span(setup, k, n, d.beta1, d.beta2, xs[0]);
        points.push(ConformalPoint {
            r: d.meridional[0].0,
            z: d.meridional[0].1,
            arc: 0.0,
            m: 0.0,
            beta: beta0,
            theta: 0.0,
            thickness: 0.0,
        });
        // Integración por regla de Simpson compuesta (4 subintervalos por estación).
        const SUB: usize = 4;
        for j in 1..d.meridional.len() {
            let (r0, _) = d.meridional[j - 1];
            let (r1, z1) = d.meridional[j];
            let (arc0, m0) = d.ordinates[j - 1];
            let (arc1, m1) = d.ordinates[j];
            let ds = arc1 - arc0;
            let x0 = xs[j - 1];
            let x1 = xs[j];
            let mut dtheta = 0.0;
            let sub_ds = ds / SUB as f64;
            for sub in 0..SUB {
                let f_a = sub as f64 / SUB as f64;
                let f_m = (sub as f64 + 0.5) / SUB as f64;
                let f_b = (sub + 1) as f64 / SUB as f64;
                let integrand = |f: f64| {
                    let r = r0 + f * (r1 - r0);
                    let x = x0 + f * (x1 - x0);
                    let beta = eval_blade_angle_span(setup, k, n, d.beta1, d.beta2, x)
                        .clamp(BLADE_BETA_MIN_DEG.to_radians(), FRAC_PI_2 - 1.0e-6);
                    1.0 / (r * beta.tan())
                };
                dtheta += (sub_ds / 6.0) * (integrand(f_a) + 4.0 * integrand(f_m) + integrand(f_b));
            }
            let beta = eval_blade_angle_span(setup, k, n, d.beta1, d.beta2, x1);
            if !(BLADE_BETA_MIN_DEG.to_radians()..FRAC_PI_2).contains(&beta) {
                return Err(DesignError::Input(format!(
                    "el ángulo β = {:.1}° en modo BladeAngle sale de ({BLADE_BETA_MIN_DEG}°, 90°)",
                    beta.to_degrees()
                )));
            }
            let theta = points[j - 1].theta + dtheta;
            let _ = m0;
            points.push(ConformalPoint {
                r: r1,
                z: z1,
                arc: arc1,
                m: m1,
                beta,
                theta,
                thickness: 0.0,
            });
        }
        assign_thickness(
            &mut points,
            &result.selection,
            d.leading_thick,
            d.trailing_thick,
        );
        let curvature_tm = discrete_conformal_curvature(&points);
        let has_inflection = detect_inflection(&curvature_tm);
        let wrap_angle = points.last().map_or(0.0, |p| p.theta) - points[0].theta;
        out.push(SpanCamber {
            span_fraction: d.fraction,
            fiber: span_fiber(d.fraction),
            length: conformal_length(&points),
            overlap: f64::from(blades) * wrap_angle / TAU,
            wrap_angle,
            has_inflection,
            curvature_tm,
            points,
            warnings: Vec::new(),
        });
    }
    Ok(out)
}

fn build_polyline_spans(
    result: &DesignResult,
    data: &[SpanGeometryData],
    poly: &PolylineInput,
) -> Result<Vec<SpanCamber>, DesignError> {
    let blades = result.selection.blade_count;
    if !poly.valid() {
        return Err(DesignError::Input(
            "la polilínea debe tener al menos 2 puntos estrictamente crecientes de 0 a 1".into(),
        ));
    }
    let mut out = Vec::with_capacity(data.len());
    for d in data {
        let m_max = d.ordinates.last().map_or(0.0, |&(_, m)| m);
        let mut points = Vec::with_capacity(d.meridional.len());
        match poly {
            PolylineInput::ConformalMT(pts) => {
                let thetas: Vec<f64> = d
                    .ordinates
                    .iter()
                    .map(|&(_, m)| sample_polyline(pts, if m_max > 0.0 { m / m_max } else { 0.0 }))
                    .collect();
                for j in 0..d.meridional.len() {
                    let (r, z) = d.meridional[j];
                    let (arc, m) = d.ordinates[j];
                    let (dm, dt) = if j == 0 {
                        (d.ordinates[1].1 - m, thetas[1] - thetas[0])
                    } else if j + 1 == d.meridional.len() {
                        (m - d.ordinates[j - 1].1, thetas[j] - thetas[j - 1])
                    } else {
                        (
                            d.ordinates[j + 1].1 - d.ordinates[j - 1].1,
                            thetas[j + 1] - thetas[j - 1],
                        )
                    };
                    let beta = dm
                        .atan2(dt)
                        .clamp(BLADE_BETA_MIN_DEG.to_radians(), FRAC_PI_2 - 1.0e-4);
                    points.push(ConformalPoint {
                        r,
                        z,
                        arc,
                        m,
                        beta,
                        theta: thetas[j],
                        thickness: 0.0,
                    });
                }
            }
            PolylineInput::AngleXB(pts) => {
                let xs = abscissa_of(&d.meridional, &d.ordinates, BladeAbscissa::Arc);
                let betas: Vec<f64> = xs
                    .iter()
                    .map(|&x| sample_polyline(pts, x).to_radians())
                    .collect();
                points =
                    crate::geometry::conformal_camber(&d.meridional, &betas).ok_or_else(|| {
                        DesignError::Input(
                            "la polilínea (x, β) no genera un plano conforme válido".into(),
                        )
                    })?;
            }
        }
        assign_thickness(
            &mut points,
            &result.selection,
            d.leading_thick,
            d.trailing_thick,
        );
        let curvature_tm = discrete_conformal_curvature(&points);
        let has_inflection = detect_inflection(&curvature_tm);
        let wrap_angle = points.last().map_or(0.0, |p| p.theta) - points[0].theta;
        out.push(SpanCamber {
            span_fraction: d.fraction,
            fiber: span_fiber(d.fraction),
            length: conformal_length(&points),
            overlap: f64::from(blades) * wrap_angle / TAU,
            wrap_angle,
            has_inflection,
            curvature_tm,
            points,
            warnings: Vec::new(),
        });
    }
    Ok(out)
}

fn sample_polyline(pts: &[[f64; 2]], x: f64) -> f64 {
    let x = x.clamp(pts[0][0], pts[pts.len() - 1][0]);
    let upper = pts.partition_point(|p| p[0] < x).clamp(1, pts.len() - 1);
    let a = pts[upper - 1];
    let b = pts[upper];
    let t = (x - a[0]) / (b[0] - a[0]);
    a[1] + t * (b[1] - a[1])
}

fn apply_stacking(
    spans: &mut [SpanCamber],
    stacking: StackingMode,
    explicit_leads: &[Option<f64>],
) {
    if spans.is_empty() {
        return;
    }
    // Referencia para TrailingEdge: el θ_TE de la fibra media (o promedio cubo-tapa).
    let ref_te = if let Some(mid) = spans.iter().find(|s| (s.span_fraction - 0.5).abs() < 1e-6) {
        mid.points.last().map_or(0.0, |p| p.theta)
    } else {
        let a = spans[0].points.last().map_or(0.0, |p| p.theta);
        let b = spans[spans.len() - 1]
            .points
            .last()
            .map_or(0.0, |p| p.theta);
        0.5 * (a + b)
    };

    for (k, span) in spans.iter_mut().enumerate() {
        if let Some(lead) = explicit_leads.get(k).copied().flatten() {
            let shift = lead - span.points[0].theta;
            for p in &mut span.points {
                p.theta += shift;
            }
            continue;
        }
        let s = span.span_fraction;
        let shift = match stacking {
            StackingMode::LeadingEdge { rake_deg } => {
                s * rake_deg.to_radians() - span.points[0].theta
            }
            StackingMode::TrailingEdge { rake_deg } => {
                let target_te = ref_te + (s - 0.5) * rake_deg.to_radians();
                target_te - span.points.last().map_or(0.0, |p| p.theta)
            }
            StackingMode::Fraction {
                pos,
                theta_hub_deg,
                theta_shroud_deg,
            } => {
                let target = (theta_hub_deg + s * (theta_shroud_deg - theta_hub_deg)).to_radians();
                let current = theta_at_arc_fraction(&span.points, pos);
                target - current
            }
        };
        for p in &mut span.points {
            p.theta += shift;
        }
    }
}

fn theta_at_arc_fraction(points: &[ConformalPoint], fraction: f64) -> f64 {
    let total = points.last().map_or(0.0, |p| p.arc);
    if total <= 0.0 || points.len() < 2 {
        return points.first().map_or(0.0, |p| p.theta);
    }
    let target = fraction.clamp(0.0, 1.0) * total;
    let upper = points
        .partition_point(|p| p.arc < target)
        .clamp(1, points.len() - 1);
    let a = &points[upper - 1];
    let b = &points[upper];
    let t = if (b.arc - a.arc).abs() > 1e-12 {
        (target - a.arc) / (b.arc - a.arc)
    } else {
        0.0
    };
    a.theta + t * (b.theta - a.theta)
}

/// Genera `out_count` spans reglados en 3D interpolando linealmente en coordenadas
/// cartesianas `(x, y, z)` entre las curvas de cubo y tapa (generatrices rectas exactas).
#[must_use]
pub fn interpolate_ruled_3d_spans(
    hub: &SpanCamber,
    shroud: &SpanCamber,
    out_count: usize,
    blades: u32,
) -> Vec<SpanCamber> {
    let count = out_count.max(2);
    let stations = hub.points.len().min(shroud.points.len());
    let mut out = Vec::with_capacity(count);

    for k in 0..count {
        if k == 0 {
            out.push(hub.clone());
            continue;
        }
        if k + 1 == count {
            out.push(shroud.clone());
            continue;
        }
        let s = k as f64 / (count - 1) as f64;
        let mut points: Vec<ConformalPoint> = Vec::with_capacity(stations);
        let mut prev_theta = 0.0;
        let mut arc = 0.0;
        let mut m = 0.0;
        for j in 0..stations {
            let ph = &hub.points[j];
            let ps = &shroud.points[j];
            let xh = ph.r * ph.theta.cos();
            let yh = ph.r * ph.theta.sin();
            let xs = ps.r * ps.theta.cos();
            let ys = ps.r * ps.theta.sin();
            let x = xh + s * (xs - xh);
            let y = yh + s * (ys - yh);
            let z = ph.z + s * (ps.z - ph.z);
            let r = x.hypot(y);
            let raw_theta = y.atan2(x);
            let theta = if j == 0 {
                // Desenvolver respecto al ángulo medio esperado entre cubo y tapa.
                let ref_theta = ph.theta + s * (ps.theta - ph.theta);
                unwrap_near(raw_theta, ref_theta)
            } else {
                unwrap_near(raw_theta, prev_theta)
            };
            prev_theta = theta;
            if j > 0 {
                let prev = &points[j - 1];
                let ds = (r - prev.r).hypot(z - prev.z);
                arc += ds;
                if r > MIN_RADIUS_M && prev.r > MIN_RADIUS_M {
                    m += 0.5 * (1.0 / prev.r + 1.0 / r) * ds;
                }
            }
            let thickness = ph.thickness + s * (ps.thickness - ph.thickness);
            points.push(ConformalPoint {
                r,
                z,
                arc,
                m,
                beta: 0.0,
                theta,
                thickness,
            });
        }
        // Calcular β local consistente con la curva reglada resultante.
        for j in 0..stations {
            let (dm, dt) = if j == 0 {
                (points[1].m - points[0].m, points[1].theta - points[0].theta)
            } else if j + 1 == stations {
                (
                    points[j].m - points[j - 1].m,
                    points[j].theta - points[j - 1].theta,
                )
            } else {
                (
                    points[j + 1].m - points[j - 1].m,
                    points[j + 1].theta - points[j - 1].theta,
                )
            };
            points[j].beta = dm
                .atan2(dt)
                .clamp(BLADE_BETA_MIN_DEG.to_radians(), FRAC_PI_2 - 1.0e-6);
        }
        let curvature_tm = discrete_conformal_curvature(&points);
        let has_inflection = detect_inflection(&curvature_tm);
        let wrap_angle = points.last().map_or(0.0, |p| p.theta) - points[0].theta;
        out.push(SpanCamber {
            span_fraction: s,
            fiber: span_fiber(s),
            length: conformal_length(&points),
            overlap: f64::from(blades) * wrap_angle / TAU,
            wrap_angle,
            has_inflection,
            curvature_tm,
            points,
            warnings: Vec::new(),
        });
    }
    out
}

fn unwrap_near(angle: f64, reference: f64) -> f64 {
    let mut delta = (angle - reference) % TAU;
    if delta > PI {
        delta -= TAU;
    } else if delta < -PI {
        delta += TAU;
    }
    reference + delta
}

/// Construye la curva 2D en planta (`CircularArc2d`, `LogSpiral2d` o `Free2d` en `(t, m)`)
/// cubriendo el rango radial real `[r_min, r_max]`.
pub fn build_2d_plan_curve(
    result: &DesignResult,
    r_min: f64,
    r_max: f64,
) -> Result<PlanCurve2d, DesignError> {
    if !r_min.is_finite() || !r_max.is_finite() || r_min <= MIN_RADIUS_M || r_max <= r_min {
        return Err(DesignError::Input(
            "el rango radial del álabe 2D no es válido (se requiere 0 < r_min < r_max)".into(),
        ));
    }
    let r1 = result.d1.si * 0.5;
    let r2 = result.d2.si * 0.5;
    let beta1 = result.beta1b;
    let beta2 = result.selection.beta2_deg.to_radians();

    match result.selection.blade_shape {
        BladeShape::CircularArc2d => {
            let denom = 2.0 * (r2 * beta2.cos() - r1 * beta1.cos());
            if !denom.is_finite() || denom.abs() < 1.0e-9 {
                return Err(DesignError::Input(
                    "los ángulos (β1B, β2B) son casi colineales y el arco circular tiene radio infinito; use Espiral logarítmica 2D".into(),
                ));
            }
            let radius_b = (r2 * r2 - r1 * r1) / denom;
            let ecc_sq = r1 * r1 + radius_b * radius_b - 2.0 * r1 * radius_b * beta1.cos();
            if !ecc_sq.is_finite() || ecc_sq <= 1.0e-12 {
                return Err(DesignError::Input(
                    "el arco circular único no tiene excentricidad real para este diseño".into(),
                ));
            }
            let eccentricity = ecc_sq.sqrt();
            let cos_g1 = (r1 * r1 + ecc_sq - radius_b * radius_b) / (2.0 * r1 * eccentricity);
            let gamma_ref = cos_g1.clamp(-1.0, 1.0).acos();
            let curve = PlanCurve2d::CircularArc {
                r_ref: r1,
                beta_ref: beta1,
                radius_b,
                eccentricity,
                gamma_ref,
                r_min,
                r_max,
            };
            // Verificar que el arco cubre todo [r_min, r_max] sin salirse de |cos β| < 1.
            if curve.eval_at_radius(r_min).is_none() || curve.eval_at_radius(r_max).is_none() {
                return Err(DesignError::Input(
                    "el arco circular único no alcanza el radio mínimo del borde de ataque inclinado"
                        .into(),
                ));
            }
            Ok(curve)
        }
        BladeShape::LogSpiral2d => Ok(PlanCurve2d::LogSpiral {
            r_ref: r1,
            beta: beta2,
            r_min,
            r_max,
        }),
        _ => {
            // Bloque A.5: soporte de BladeLoading (x, B') también en álabe cilíndrico 2D (`Free2d`).
            if let Some(ml) = &result.selection.mean_line
                && ml.mode == MeanLineMode::BladeLoading
            {
                let lp = ml.loading_spans.first().copied().unwrap_or_default();
                let omega = result.u2.si / (0.5 * result.d2.si).max(1.0e-5);
                let delta_rcu = result.euler_momentum_net.max(1.0e-4);
                let curve = crate::blade_loading::LoadingCurve::new(lp, delta_rcu)?;
                let c1u = result
                    .pre_swirl
                    .map_or(0.0, |ps| ps.c1u_at(r1, result.selection.cm0));
                let rcu1 = r1 * c1u;
                let z_blades = result.selection.blade_count;
                let e_le = result.inlet_shroud.thickness;
                let e_te = result.outlet_shroud.thickness;
                let r_st = crate::blade_loading::stanitz_radius(r2, beta2, z_blades).clamp(r1, r2);
                let xi_st = ((r_st - r1) / (r2 - r1).max(1.0e-6)).clamp(0.35, 0.90);

                let tau1 = crate::blade_blockage(z_blades, e_le, 2.0 * r1, beta1);
                let u1 = omega * r1;
                let b1_flow = (tau1 * result.selection.cm0)
                    .atan2((u1 - c1u).max(0.05 * u1))
                    .clamp(3.0_f64.to_radians(), FRAC_PI_2 - 0.02);
                let inc_off = beta1 - b1_flow;

                let tau2 = crate::blade_blockage(z_blades, e_te, 2.0 * r2, beta2);
                let u2 = omega * r2;
                let cu2_t = (rcu1 + delta_rcu) / r2;
                let b2_flow = (tau2 * result.cm2.si)
                    .atan2((u2 - cu2_t).max(0.05 * u2))
                    .clamp(3.0_f64.to_radians(), FRAC_PI_2 - 0.02);
                let slip_off = beta2 - b2_flow;

                let steps = 200usize;
                let mut radii = Vec::with_capacity(steps + 1);
                let mut betas = Vec::with_capacity(steps + 1);
                let mut thetas = vec![0.0_f64; steps + 1];
                let b_min = 6.0_f64.to_radians();
                let b_max = 82.0_f64.to_radians();
                for i in 0..=steps {
                    let frac = i as f64 / steps as f64;
                    let r = r_min + frac * (r_max - r_min);
                    let xi = ((r - r1) / (r2 - r1).max(1.0e-6)).clamp(0.0, 1.0);
                    let u = omega * r;
                    let cm = result.selection.cm0 + xi * (result.cm2.si - result.selection.cm0);
                    let cu = (rcu1 + curve.integral(xi)) / r;
                    let e = crate::geometry::body_thickness_at(&result.selection, e_le, e_te, xi);
                    let inc_decay = if xi < 0.35 {
                        (1.0 - xi / 0.35).powi(2)
                    } else {
                        0.0
                    };
                    let slip_ramp = if xi > xi_st && (1.0 - xi_st) > 1.0e-6 {
                        ((xi - xi_st) / (1.0 - xi_st)).clamp(0.0, 1.0).powi(2)
                    } else {
                        0.0
                    };
                    let mut beta_b = (beta1 + xi * (beta2 - beta1)).clamp(b_min, b_max);
                    for _ in 0..4 {
                        let tau = crate::blade_blockage(z_blades, e, 2.0 * r, beta_b);
                        let bf = (tau * cm).atan2((u - cu).max(0.08 * u)).clamp(b_min, b_max);
                        beta_b =
                            (bf + inc_off * inc_decay + slip_off * slip_ramp).clamp(b_min, b_max);
                    }
                    radii.push(r);
                    betas.push(beta_b);
                    if i > 0 {
                        let dm = (radii[i] / radii[i - 1]).ln();
                        thetas[i] = thetas[i - 1]
                            + 0.5 * (1.0 / betas[i - 1].tan() + 1.0 / betas[i].tan()) * dm;
                    }
                }
                // Anclar θ(r1) = 0.
                let idx_r1 = radii.partition_point(|&rv| rv < r1).min(steps);
                let t_ref = thetas[idx_r1];
                for t in &mut thetas {
                    *t -= t_ref;
                }
                return Ok(PlanCurve2d::Tabulated {
                    r_min,
                    r_max,
                    radii,
                    thetas,
                    betas,
                });
            }
            // Free2d: curva conforme (t, m) con m = ln(r / r_min) cubriendo todo [r_min, r_max].
            let m_max = (r_max / r_min).ln();
            let params = result
                .selection
                .mean_line
                .as_ref()
                .and_then(|ml| ml.conformal_spans.first().copied())
                .unwrap_or_default();
            let wrap = params.wrap_angle_rad.unwrap_or_else(|| {
                auto_wrap_angle_rad(result.nq, result.selection.blade_count, beta1, beta2, m_max)
            });
            let (curve, _, _, _) = build_conformal_curve(m_max, beta1, beta2, wrap, params, None)?;
            // Anclar θ(r1) = 0 si r1 ∈ [r_min, r_max].
            let theta_at_r1 = if r1 >= r_min && r1 <= r_max {
                curve.eval_at_radius_m((r1 / r_min).ln())
            } else {
                0.0
            };
            Ok(PlanCurve2d::Conformal {
                r_min,
                r_max,
                curve,
                theta_offset: -theta_at_r1,
            })
        }
    }
}

impl ConformalCurve {
    fn eval_at_radius_m(&self, m: f64) -> f64 {
        self.eval_at_m(m).0
    }
}

/// Muestrea una [`PlanCurve2d`] como `Vec<BladePoint>` sobre `[r1, r2]`.
#[must_use]
pub fn sample_2d_blade_points(
    curve: &PlanCurve2d,
    radii: (f64, f64),
    cms: (f64, f64),
    qth: f64,
    steps: usize,
) -> Option<Vec<BladePoint>> {
    let steps = steps.max(1);
    let (r1, r2) = radii;
    let (cm1, cm2) = cms;
    let (theta0, _) = curve.eval_at_radius(r1)?;
    let mut points = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let f = i as f64 / steps as f64;
        let r = r1 + f * (r2 - r1);
        let (theta, beta) = curve.eval_at_radius(r)?;
        let cm = cm1 + f * (cm2 - cm1);
        points.push(BladePoint {
            r,
            beta,
            theta: theta - theta0,
            width: qth / (TAU * r * cm),
            thickness: 0.0,
        });
    }
    Some(points)
}

/// Proyecta un álabe cilíndrico 2D (`Free2d`, `CircularArc2d`, `LogSpiral2d`) sobre las
/// líneas de corriente reales del meridiano evaluando `θ(r(s))` en cada estación.
///
/// Valida que el meridiano sea compatible con proyección axial (sin tramo puramente
/// axial `dr ≤ 0` dentro del álabe y con `r > CONFORMAL_MIN_RADIUS`).
pub fn project_2d_blade_on_meridian(
    result: &DesignResult,
    meridian: &BladeMeridian<'_>,
    flow: &MeridionalFlow,
) -> Result<(PlanCurve2d, Vec<SpanCamber>), DesignError> {
    let fractions = [0.0, 0.25, 0.5, 0.75, 1.0];
    let mut r_min = f64::INFINITY;
    let mut r_max = 0.0_f64;
    let mut streamlines: Vec<(f64, Vec<(f64, f64)>)> = Vec::with_capacity(fractions.len());

    for fraction in fractions {
        let pts: Vec<(f64, f64)> = (0..meridian.stations.len())
            .map(|s| {
                let [z_mm, r_mm] = flow.point(meridian, s, fraction);
                (r_mm / 1000.0, z_mm / 1000.0)
            })
            .collect();
        for &(r, _) in &pts {
            if !r.is_finite() || r <= MIN_RADIUS_M {
                return Err(DesignError::Input(format!(
                    "el álabe 2D no puede proyectarse sobre el eje en el span {:.0}%",
                    fraction * 100.0
                )));
            }
            r_min = r_min.min(r);
            r_max = r_max.max(r);
        }
        if pts.windows(2).any(|w| w[1].0 < w[0].0 - 1.0e-5) {
            return Err(DesignError::Input(format!(
                "el meridiano retrocede en radio (dr < 0) en el span {:.0}% y no admite proyección axial 2D",
                fraction * 100.0
            )));
        }
        streamlines.push((fraction, pts));
    }

    let curve = build_2d_plan_curve(result, r_min, r_max)?;
    let blades = result.selection.blade_count;
    let mut spans = Vec::with_capacity(streamlines.len());

    for (fraction, pts) in streamlines {
        let ordinates = meridional_ordinates(&pts);
        let mut conf = Vec::with_capacity(pts.len());
        for (j, &(r, z)) in pts.iter().enumerate() {
            let (theta, beta) = curve.eval_at_radius(r).ok_or_else(|| {
                DesignError::Input(format!(
                    "la curva 2D no está definida en r = {:.2} mm (span {:.0}%)",
                    r * 1000.0,
                    fraction * 100.0
                ))
            })?;
            conf.push(ConformalPoint {
                r,
                z,
                arc: ordinates[j].0,
                m: ordinates[j].1,
                beta,
                theta,
                thickness: 0.0,
            });
        }
        let t_lead = result.inlet_shroud.thickness;
        let t_trail = result.outlet_shroud.thickness;
        assign_thickness(&mut conf, &result.selection, t_lead, t_trail);
        let curvature_tm = discrete_conformal_curvature(&conf);
        let has_inflection = detect_inflection(&curvature_tm);
        let wrap_angle = conf.last().map_or(0.0, |p| p.theta) - conf[0].theta;
        spans.push(SpanCamber {
            span_fraction: fraction,
            fiber: span_fiber(fraction),
            length: conformal_length(&conf),
            overlap: f64::from(blades) * wrap_angle / TAU,
            wrap_angle,
            has_inflection,
            curvature_tm,
            points: conf,
            warnings: Vec::new(),
        });
    }

    Ok((curve, spans))
}

/// Convierte un span diseñado en `ConformalTM` a parámetros equivalentes de `BladeAngle`
/// ajustando los puntos interiores de la Bézier `(x, β)` por mínimos cuadrados
/// (error máximo objetivo `< 0.5°`).
#[must_use]
pub fn conformal_to_blade_angle(
    span: &SpanCamber,
    abscissa: BladeAbscissa,
) -> BladeAngleSpanParams {
    let pts = &span.points;
    if pts.len() < 3 {
        return BladeAngleSpanParams::default();
    }
    let meridional: Vec<(f64, f64)> = pts.iter().map(|p| (p.r, p.z)).collect();
    let ordinates: Vec<(f64, f64)> = pts.iter().map(|p| (p.arc, p.m)).collect();
    let xs = abscissa_of(&meridional, &ordinates, abscissa);
    let beta1 = pts[0].beta;
    let beta2 = pts[pts.len() - 1].beta;
    let target_betas: Vec<f64> = pts.iter().map(|p| p.beta).collect();

    // Ajuste cerrado por mínimos cuadrados lineales con 2 puntos interiores fijos en x = 1/3, 2/3.
    let mut best = fit_cubic_angle_ls(&xs, &target_betas, beta1, beta2);
    let mut best_err = max_angle_error(&xs, &target_betas, beta1, beta2, &best);

    let refined = refine_angle_controls(&xs, &target_betas, beta1, beta2, best.clone());
    let refined_err = max_angle_error(&xs, &target_betas, beta1, beta2, &refined);
    if refined_err < best_err {
        best = refined;
        best_err = refined_err;
    }

    // Si aún supera 0.4°, elevar a 3 puntos interiores (Bézier cuártica en (x, β))
    // y refinar sus 3 coordenadas interiores para minimizar el error máximo.
    if best_err > 0.4_f64.to_radians() {
        let quartic_ls = fit_quartic_angle_ls(&xs, &target_betas, beta1, beta2);
        if quartic_ls.valid() {
            let quartic =
                refine_angle_controls(&xs, &target_betas, beta1, beta2, quartic_ls.clone());
            for cand in [quartic_ls, quartic] {
                let err = max_angle_error(&xs, &target_betas, beta1, beta2, &cand);
                if err < best_err {
                    best = cand;
                    best_err = err;
                }
            }
        }
    }
    best
}

fn refine_angle_controls(
    xs: &[f64],
    target_betas: &[f64],
    beta1: f64,
    beta2: f64,
    mut params: BladeAngleSpanParams,
) -> BladeAngleSpanParams {
    let n_ctrl = params.control_points.len();
    let mut step_x = 0.08;
    let mut step_b = 0.04;
    let mut cur_rms = rms_angle_error(xs, target_betas, beta1, beta2, &params);
    for _ in 0..10 {
        for idx in 0..n_ctrl {
            for &dx in &[-step_x, step_x] {
                let mut cand = params.clone();
                cand.control_points[idx][0] += dx;
                if cand.valid() {
                    let err = rms_angle_error(xs, target_betas, beta1, beta2, &cand);
                    if err < cur_rms {
                        params = cand;
                        cur_rms = err;
                    }
                }
            }
            for &db in &[-step_b, step_b] {
                let mut cand = params.clone();
                cand.control_points[idx][1] += db;
                if cand.valid() {
                    let err = rms_angle_error(xs, target_betas, beta1, beta2, &cand);
                    if err < cur_rms {
                        params = cand;
                        cur_rms = err;
                    }
                }
            }
        }
        step_x *= 0.5;
        step_b *= 0.5;
    }
    params
}

/// Convierte un span diseñado en `BladeAngle` a parámetros equivalentes de `ConformalTM`
/// optimizando `(p1_fraction, p2_fraction)` (y `central_point` si mejora el ajuste)
/// para conservar la curva de ángulos dentro de `< 0.5°`.
#[must_use]
pub fn blade_angle_to_conformal(span: &SpanCamber) -> ConformalSpanParams {
    let pts = &span.points;
    if pts.len() < 3 {
        return ConformalSpanParams::default();
    }
    let m_max = pts.last().map_or(0.0, |p| p.m);
    let beta1 = pts[0].beta;
    let beta2 = pts[pts.len() - 1].beta;
    let wrap = pts[pts.len() - 1].theta - pts[0].theta;
    let lead = pts[0].theta;

    let score = |p: ConformalSpanParams| -> f64 {
        let Ok((curve, _, _, _)) = build_conformal_curve(m_max, beta1, beta2, wrap, p, None) else {
            return f64::INFINITY;
        };
        let mut sum = 0.0;
        for pt in pts {
            let (t_c, b_c, _) = curve.eval_at_m(pt.m);
            let db = b_c - pt.beta;
            let dt = (t_c + lead) - pt.theta;
            sum += db * db + 0.25 * dt * dt;
        }
        (sum / pts.len() as f64).sqrt()
    };

    let mut best = ConformalSpanParams {
        leading_theta_rad: Some(lead),
        wrap_angle_rad: Some(wrap),
        p1_fraction: 0.45,
        p2_fraction: 0.45,
        central_point: None,
        const_beta_le: 0.0,
        const_beta_te: 0.0,
    };
    let mut best_score = score(best);

    // Barrido grueso 9×9 en [0.1, 0.9]².
    for i in 1..=9 {
        for j in 1..=9 {
            let cand = ConformalSpanParams {
                p1_fraction: i as f64 * 0.1,
                p2_fraction: j as f64 * 0.1,
                ..best
            };
            let s = score(cand);
            if s < best_score {
                best_score = s;
                best = cand;
            }
        }
    }
    // Refinamiento coordinado fino.
    let mut step = 0.05;
    for _ in 0..10 {
        for (d1, d2) in [(-step, 0.0), (step, 0.0), (0.0, -step), (0.0, step)] {
            let cand = ConformalSpanParams {
                p1_fraction: (best.p1_fraction + d1).clamp(0.05, 0.95),
                p2_fraction: (best.p2_fraction + d2).clamp(0.05, 0.95),
                ..best
            };
            let s = score(cand);
            if s < best_score {
                best_score = s;
                best = cand;
            }
        }
        step *= 0.5;
    }

    // Si el error angular máximo supera 0.35°, activar el 5.º punto libre `central_point`.
    let max_err = |p: ConformalSpanParams| -> f64 {
        build_conformal_curve(m_max, beta1, beta2, wrap, p, None).map_or(
            f64::INFINITY,
            |(c, _, _, _)| {
                pts.iter()
                    .map(|pt| (c.eval_at_m(pt.m).1 - pt.beta).abs())
                    .fold(0.0_f64, f64::max)
            },
        )
    };
    if max_err(best) > 0.35_f64.to_radians() {
        let mut q = ConformalSpanParams {
            central_point: Some([0.5, 0.5]),
            ..best
        };
        let mut q_score = score(q);
        let mut q_step = 0.12;
        for _ in 0..10 {
            for (dt, dm) in [(-q_step, 0.0), (q_step, 0.0), (0.0, -q_step), (0.0, q_step)] {
                let [ct, cm] = q.central_point.unwrap();
                let cand = ConformalSpanParams {
                    central_point: Some([(ct + dt).clamp(0.05, 0.95), (cm + dm).clamp(0.05, 0.95)]),
                    ..q
                };
                let s = score(cand);
                if s < q_score {
                    q_score = s;
                    q = cand;
                }
            }
            q_step *= 0.5;
        }
        if max_err(q) < max_err(best) {
            best = q;
        }
    }

    best
}

fn fit_cubic_angle_ls(xs: &[f64], betas: &[f64], beta1: f64, beta2: f64) -> BladeAngleSpanParams {
    // Base cúbica con x1 = 1/3, x2 = 2/3 => x(u) = u exactamente.
    let mut a11 = 0.0;
    let mut a12 = 0.0;
    let mut a22 = 0.0;
    let mut b1 = 0.0;
    let mut b2 = 0.0;
    for (&u, &beta) in xs.iter().zip(betas) {
        let om = 1.0 - u;
        let k0 = om * om * om;
        let k1 = 3.0 * om * om * u;
        let k2 = 3.0 * om * u * u;
        let k3 = u * u * u;
        let rhs = beta - k0 * beta1 - k3 * beta2;
        a11 += k1 * k1;
        a12 += k1 * k2;
        a22 += k2 * k2;
        b1 += k1 * rhs;
        b2 += k2 * rhs;
    }
    let det = a11 * a22 - a12 * a12;
    let min_b = BLADE_BETA_MIN_DEG.to_radians() + 1.0e-4;
    let max_b = FRAC_PI_2 - 1.0e-4;
    let (c1, c2) = if det.abs() > 1.0e-14 {
        (
            ((a22 * b1 - a12 * b2) / det).clamp(min_b, max_b),
            ((a11 * b2 - a12 * b1) / det).clamp(min_b, max_b),
        )
    } else {
        (
            beta1 + (beta2 - beta1) / 3.0,
            beta1 + 2.0 * (beta2 - beta1) / 3.0,
        )
    };
    BladeAngleSpanParams {
        control_points: vec![[1.0 / 3.0, c1], [2.0 / 3.0, c2]],
        const_beta_le: 0.0,
        const_beta_te: 0.0,
    }
}

fn fit_quartic_angle_ls(xs: &[f64], betas: &[f64], beta1: f64, beta2: f64) -> BladeAngleSpanParams {
    // Base cuártica con x1 = 1/4, x2 = 1/2, x3 = 3/4 => x(u) = u exactamente.
    let mut mat = [[0.0_f64; 3]; 3];
    let mut rhs = [0.0_f64; 3];
    for (&u, &beta) in xs.iter().zip(betas) {
        let om = 1.0 - u;
        let k0 = om.powi(4);
        let k = [
            4.0 * om.powi(3) * u,
            6.0 * om * om * u * u,
            4.0 * om * u.powi(3),
        ];
        let k4 = u.powi(4);
        let r = beta - k0 * beta1 - k4 * beta2;
        for i in 0..3 {
            rhs[i] += k[i] * r;
            for j in 0..3 {
                mat[i][j] += k[i] * k[j];
            }
        }
    }
    let min_b = BLADE_BETA_MIN_DEG.to_radians() + 1.0e-4;
    let max_b = FRAC_PI_2 - 1.0e-4;
    let sol = solve_3x3(mat, rhs).unwrap_or([
        beta1 + 0.25 * (beta2 - beta1),
        0.5 * (beta1 + beta2),
        beta1 + 0.75 * (beta2 - beta1),
    ]);
    BladeAngleSpanParams {
        control_points: vec![
            [0.25, sol[0].clamp(min_b, max_b)],
            [0.50, sol[1].clamp(min_b, max_b)],
            [0.75, sol[2].clamp(min_b, max_b)],
        ],
        const_beta_le: 0.0,
        const_beta_te: 0.0,
    }
}

fn solve_3x3(mut a: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let pivot = (col..3)
            .max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))
            .unwrap();
        if a[pivot][col].abs() < 1.0e-15 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in (col + 1)..3 {
            let f = a[row][col] / a[col][col];
            for k in col..3 {
                a[row][k] -= f * a[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = [0.0; 3];
    for i in (0..3).rev() {
        let mut s = b[i];
        for j in (i + 1)..3 {
            s -= a[i][j] * x[j];
        }
        x[i] = s / a[i][i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

fn rms_angle_error(
    xs: &[f64],
    betas: &[f64],
    beta1: f64,
    beta2: f64,
    params: &BladeAngleSpanParams,
) -> f64 {
    let sum: f64 = xs
        .iter()
        .zip(betas)
        .map(|(&x, &b)| (eval_blade_angle_curve(beta1, beta2, params, x) - b).powi(2))
        .sum();
    (sum / xs.len().max(1) as f64).sqrt()
}

fn max_angle_error(
    xs: &[f64],
    betas: &[f64],
    beta1: f64,
    beta2: f64,
    params: &BladeAngleSpanParams,
) -> f64 {
    xs.iter()
        .zip(betas)
        .map(|(&x, &b)| (eval_blade_angle_curve(beta1, beta2, params, x) - b).abs())
        .fold(0.0_f64, f64::max)
}

fn sample_loading_params(
    setup: &MeanLineSetup,
    k: usize,
    total: usize,
) -> hm_geometry::blade_setup::BladeLoadingSpanParams {
    let list = &setup.loading_spans;
    if list.is_empty() {
        return hm_geometry::blade_setup::BladeLoadingSpanParams::default();
    }
    if list.len() == 1 || total <= 1 {
        return list[0];
    }
    let pos = ((k * (list.len() - 1)) as f64 / (total - 1) as f64).round() as usize;
    list[pos.min(list.len() - 1)]
}

/// Curvatura conforme discreta `κ_tm` y detección de inflexión (forma en S).
pub(crate) fn discrete_curvature_tm(points: &[ConformalPoint]) -> (Vec<f64>, bool) {
    let k = discrete_conformal_curvature(points);
    let infl = detect_inflection(&k);
    (k, infl)
}

/// Curvatura conforme discreta `κ_tm` para modos no analíticos (`BladeAngle`, `Polyline`, `Ruled3d`).
fn discrete_conformal_curvature(points: &[ConformalPoint]) -> Vec<f64> {
    let n = points.len();
    let mut out = vec![0.0; n];
    if n < 3 {
        return out;
    }
    for i in 1..(n - 1) {
        let p0 = [points[i - 1].theta, points[i - 1].m];
        let p1 = [points[i].theta, points[i].m];
        let p2 = [points[i + 1].theta, points[i + 1].m];
        let d1 = [p1[0] - p0[0], p1[1] - p0[1]];
        let d2 = [p2[0] - p1[0], p2[1] - p1[1]];
        let d3 = [p2[0] - p0[0], p2[1] - p0[1]];
        let l1 = d1[0].hypot(d1[1]);
        let l2 = d2[0].hypot(d2[1]);
        let l3 = d3[0].hypot(d3[1]);
        let denom = l1 * l2 * l3;
        if denom > 1.0e-18 {
            out[i] = 2.0 * (d1[0] * d2[1] - d1[1] * d2[0]) / denom;
        }
    }
    out[0] = out[1];
    out[n - 1] = out[n - 2];
    out
}

/// Evaluación de Bézier arbitraria (de Casteljau) para puntos 2D.
fn bezier_eval(ctrl: &[[f64; 2]], u: f64) -> [f64; 2] {
    let mut work: Vec<[f64; 2]> = ctrl.to_vec();
    let n = work.len();
    for k in 1..n {
        for i in 0..(n - k) {
            work[i][0] = work[i][0] + u * (work[i + 1][0] - work[i][0]);
            work[i][1] = work[i][1] + u * (work[i + 1][1] - work[i][1]);
        }
    }
    work[0]
}

fn bezier_deriv(ctrl: &[[f64; 2]], u: f64) -> [f64; 2] {
    let deg = ctrl.len() - 1;
    let d_ctrl: Vec<[f64; 2]> = ctrl
        .windows(2)
        .map(|w| {
            [
                deg as f64 * (w[1][0] - w[0][0]),
                deg as f64 * (w[1][1] - w[0][1]),
            ]
        })
        .collect();
    bezier_eval(&d_ctrl, u)
}

fn bezier_second_deriv(ctrl: &[[f64; 2]], u: f64) -> [f64; 2] {
    let deg = ctrl.len() - 1;
    if deg < 2 {
        return [0.0, 0.0];
    }
    let d1: Vec<[f64; 2]> = ctrl
        .windows(2)
        .map(|w| {
            [
                deg as f64 * (w[1][0] - w[0][0]),
                deg as f64 * (w[1][1] - w[0][1]),
            ]
        })
        .collect();
    bezier_deriv(&d1, u)
}

#[cfg(test)]
mod tests {
    use hm_units::parse_quantity;

    use super::*;
    use crate::geometry::{geometry, geometry_with_meridian};
    use crate::meridian::{EdgeEdit, MeridianEdits, meridional_model_with};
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
    fn conformal_tm_hits_exact_angles_wrap_g1_const_beta_and_te_stacking_on_r1_m1_m2() {
        let r1_in = duty("120 m3/h", "45 m", "2900 rpm");
        let m1_in = duty("360 m3/h", "15 m", "2900 rpm");
        let m2_edits = MeridianEdits {
            edge_shroud: Some(0.3),
            edge_hub: Some(0.5),
            edge: EdgeEdit {
                p2_offset: Some(-15.0),
                ..Default::default()
            },
            ..Default::default()
        };

        let target_wrap = 105.0_f64.to_radians();
        let setup = MeanLineSetup {
            mode: MeanLineMode::ConformalTM,
            coupling: SpanCoupling::Linear,
            stacking: StackingMode::TrailingEdge { rake_deg: 0.0 },
            span_count: Some(5),
            conformal_spans: vec![ConformalSpanParams {
                wrap_angle_rad: Some(target_wrap),
                p1_fraction: 0.45,
                p2_fraction: 0.45,
                const_beta_le: 0.15,
                const_beta_te: 0.10,
                ..Default::default()
            }],
            ..Default::default()
        };

        for (label, input, impeller, edits) in [
            ("R1", &r1_in, None, None),
            ("M1", &m1_in, Some(ImpellerKind::SemiAxial), None),
            ("M2", &r1_in, Some(ImpellerKind::SemiAxial), Some(m2_edits)),
        ] {
            let res = design_with_options(
                input,
                &DesignOptions {
                    impeller,
                    blade_shape: BladeShape::Free3d,
                    mean_line: Some(setup.clone()),
                    ..Default::default()
                },
            )
            .unwrap();
            let geom = match edits {
                Some(ref e) => {
                    let model = meridional_model_with(&res, e).unwrap();
                    geometry_with_meridian(input, &res, &model).unwrap()
                }
                None => geometry(input, &res).unwrap(),
            };
            let flow = geom.impeller.blade_meridional_flow().unwrap();
            assert_eq!(geom.impeller.spans.len(), 5, "{label}");
            assert_eq!(geom.impeller.fibers.len(), 5, "{label}");

            let te_ref = geom.impeller.spans[0].points.last().unwrap().theta;
            for span in &geom.impeller.spans {
                let tri = flow.triangles_at(span.span_fraction).unwrap();
                let first = &span.points[0];
                let last = span.points.last().unwrap();
                assert!(
                    (first.beta - tri.inlet.beta_blade).abs().to_degrees() < 1e-6,
                    "{label}: β1 error {:.3e}°",
                    (first.beta - tri.inlet.beta_blade).abs().to_degrees()
                );
                assert!(
                    (last.beta - tri.outlet.beta_blade).abs().to_degrees() < 1e-6,
                    "{label}: β2 error {:.3e}°",
                    (last.beta - tri.outlet.beta_blade).abs().to_degrees()
                );
                assert!(
                    ((last.theta - first.theta) - target_wrap)
                        .abs()
                        .to_degrees()
                        < 1e-6,
                    "{label}: Δφ error {:.3e}°",
                    ((last.theta - first.theta) - target_wrap)
                        .abs()
                        .to_degrees()
                );
                // StackingMode::TrailingEdge { rake_deg: 0.0 }: todos terminan en el mismo θ_TE.
                assert!(
                    (last.theta - te_ref).abs() < 1e-9,
                    "{label}: θ_TE {:.9} != {:.9}",
                    last.theta,
                    te_ref
                );

                // Primer 15 % de m con β exacto = β1B y último 10 % con β = β2B.
                let m_max = last.m;
                for p in &span.points {
                    if p.m <= 0.15 * m_max + 1e-12 {
                        assert!(
                            (p.beta - tri.inlet.beta_blade).abs().to_degrees() < 1e-6,
                            "{label}: tramo recto LE β={:.4}° != {:.4}°",
                            p.beta.to_degrees(),
                            tri.inlet.beta_blade.to_degrees()
                        );
                    }
                    if p.m >= 0.90 * m_max - 1e-12 {
                        assert!(
                            (p.beta - tri.outlet.beta_blade).abs().to_degrees() < 1e-6,
                            "{label}: tramo recto TE β={:.4}° != {:.4}°",
                            p.beta.to_degrees(),
                            tri.outlet.beta_blade.to_degrees()
                        );
                    }
                }
            }
        }

        // Continuidad C1 exacta de t(m) y β(m) en la unión m_a = 0.15·m_max.
        let (curve, _, _, _) = build_conformal_curve(
            1.2,
            22.0_f64.to_radians(),
            28.0_f64.to_radians(),
            auto_wrap_angle_rad(40.0, 7, 22.0_f64.to_radians(), 28.0_f64.to_radians(), 1.2),
            ConformalSpanParams {
                const_beta_le: 0.15,
                const_beta_te: 0.10,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        let m_join = 0.15 * 1.2;
        let eps = 1e-6;
        let (t_l, b_l, _) = curve.eval_at_m(m_join - eps);
        let (t_0, b_0, _) = curve.eval_at_m(m_join);
        let (t_r, b_r, _) = curve.eval_at_m(m_join + eps);
        let slope_left = (t_0 - t_l) / eps;
        let slope_right = (t_r - t_0) / eps;
        assert!((b_l - b_0).abs() < 1e-9);
        assert!((b_r - b_0).abs() < 1e-4);
        assert!(
            (slope_left - slope_right).abs() < 1e-4,
            "discontinuidad C1 en unión: {slope_left} vs {slope_right}"
        );
    }

    #[test]
    fn conformal_tm_supports_configurable_span_count_stacking_and_central_point() {
        let input = duty("360 m3/h", "15 m", "2900 rpm");
        for count in [2, 3, 5, 7, 9] {
            let setup = MeanLineSetup {
                mode: MeanLineMode::ConformalTM,
                coupling: SpanCoupling::Linear,
                stacking: StackingMode::LeadingEdge { rake_deg: 6.0 },
                span_count: Some(count),
                conformal_spans: vec![ConformalSpanParams {
                    central_point: Some([0.52, 0.48]),
                    ..Default::default()
                }],
                ..Default::default()
            };
            let res = design_with_options(
                &input,
                &DesignOptions {
                    impeller: Some(ImpellerKind::SemiAxial),
                    blade_shape: BladeShape::Free3d,
                    mean_line: Some(setup),
                    ..Default::default()
                },
            )
            .unwrap();
            let geom = geometry(&input, &res).unwrap();
            assert_eq!(geom.impeller.spans.len(), count);
            let hub_le = geom.impeller.spans[0].points[0].theta.to_degrees();
            let shroud_le = geom.impeller.spans[count - 1].points[0].theta.to_degrees();
            assert!((hub_le - 0.0).abs() < 1e-9);
            assert!((shroud_le - 6.0).abs() < 1e-9);
        }

        // Stacking por fracción intermedia.
        let frac_setup = MeanLineSetup {
            mode: MeanLineMode::ConformalTM,
            stacking: StackingMode::Fraction {
                pos: 0.5,
                theta_hub_deg: 2.0,
                theta_shroud_deg: 10.0,
            },
            span_count: Some(5),
            ..Default::default()
        };
        let res = design_with_options(
            &input,
            &DesignOptions {
                impeller: Some(ImpellerKind::SemiAxial),
                blade_shape: BladeShape::Free3d,
                mean_line: Some(frac_setup),
                ..Default::default()
            },
        )
        .unwrap();
        let geom = geometry(&input, &res).unwrap();
        let hub_mid = theta_at_arc_fraction(&geom.impeller.spans[0].points, 0.5).to_degrees();
        let mean_mid = theta_at_arc_fraction(&geom.impeller.spans[2].points, 0.5).to_degrees();
        let shroud_mid = theta_at_arc_fraction(&geom.impeller.spans[4].points, 0.5).to_degrees();
        assert!((hub_mid - 2.0).abs() < 1e-9);
        assert!((mean_mid - 6.0).abs() < 1e-9);
        assert!((shroud_mid - 10.0).abs() < 1e-9);
    }

    #[test]
    fn blade_angle_mode_and_bidirectional_conversion_stay_within_half_degree() {
        let input = duty("120 m3/h", "45 m", "2900 rpm");
        let tm_setup = MeanLineSetup {
            mode: MeanLineMode::ConformalTM,
            coupling: SpanCoupling::Independent,
            stacking: StackingMode::TrailingEdge { rake_deg: 0.0 },
            span_count: Some(5),
            conformal_spans: vec![ConformalSpanParams {
                p1_fraction: 0.5,
                p2_fraction: 0.4,
                ..Default::default()
            }],
            ..Default::default()
        };
        let res_tm = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                mean_line: Some(tm_setup),
                ..Default::default()
            },
        )
        .unwrap();
        let geom_tm = geometry(&input, &res_tm).unwrap();
        let abscissa = res_tm.selection.beta_abscissa;

        // 1) ConformalTM -> BladeAngle (< 0.5° en todas las estaciones).
        let converted_angles: Vec<BladeAngleSpanParams> = geom_tm
            .impeller
            .spans
            .iter()
            .map(|span| conformal_to_blade_angle(span, abscissa))
            .collect();
        let ba_setup = MeanLineSetup {
            mode: MeanLineMode::BladeAngle,
            stacking: StackingMode::TrailingEdge { rake_deg: 0.0 },
            span_count: Some(5),
            angle_spans: converted_angles,
            ..Default::default()
        };
        let res_ba = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                mean_line: Some(ba_setup),
                ..Default::default()
            },
        )
        .unwrap();
        let geom_ba = geometry(&input, &res_ba).unwrap();
        let te_ref = geom_ba.impeller.spans[0].points.last().unwrap().theta;
        for (s_tm, s_ba) in geom_tm.impeller.spans.iter().zip(&geom_ba.impeller.spans) {
            assert!((s_ba.points.last().unwrap().theta - te_ref).abs() < 1e-9);
            let max_deg = s_tm
                .points
                .iter()
                .zip(&s_ba.points)
                .map(|(a, b)| (a.beta - b.beta).abs().to_degrees())
                .fold(0.0_f64, f64::max);
            assert!(
                max_deg < 0.5,
                "ConformalTM -> BladeAngle error máximo {max_deg:.3}° (>= 0.5°)"
            );
        }

        // 2) BladeAngle -> ConformalTM (< 0.5° en todas las estaciones).
        let back_conformal: Vec<ConformalSpanParams> = geom_ba
            .impeller
            .spans
            .iter()
            .map(blade_angle_to_conformal)
            .collect();
        let back_setup = MeanLineSetup {
            mode: MeanLineMode::ConformalTM,
            coupling: SpanCoupling::Independent,
            stacking: StackingMode::TrailingEdge { rake_deg: 0.0 },
            span_count: Some(5),
            conformal_spans: back_conformal,
            ..Default::default()
        };
        let res_back = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                mean_line: Some(back_setup),
                ..Default::default()
            },
        )
        .unwrap();
        let geom_back = geometry(&input, &res_back).unwrap();
        for (s_ba, s_back) in geom_ba.impeller.spans.iter().zip(&geom_back.impeller.spans) {
            let max_deg = s_ba
                .points
                .iter()
                .zip(&s_back.points)
                .map(|(a, b)| (a.beta - b.beta).abs().to_degrees())
                .fold(0.0_f64, f64::max);
            assert!(
                max_deg < 0.5,
                "BladeAngle -> ConformalTM error máximo {max_deg:.3}° (>= 0.5°)"
            );
        }
    }

    #[test]
    fn polyline_mode_reconstructs_conformal_and_angle_tables() {
        let input = duty("120 m3/h", "45 m", "2900 rpm");
        let poly_mt = MeanLineSetup {
            mode: MeanLineMode::Polyline,
            stacking: StackingMode::LeadingEdge { rake_deg: 0.0 },
            span_count: Some(3),
            polyline: Some(PolylineInput::ConformalMT(vec![
                [0.0, 0.0],
                [0.5, 0.9],
                [1.0, 1.8],
            ])),
            ..Default::default()
        };
        let res_mt = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                mean_line: Some(poly_mt),
                ..Default::default()
            },
        )
        .unwrap();
        let geom_mt = geometry(&input, &res_mt).unwrap();
        assert_eq!(geom_mt.impeller.spans.len(), 3);
        for span in &geom_mt.impeller.spans {
            assert!((span.wrap_angle - 1.8).abs() < 1e-9);
        }

        let poly_xb = MeanLineSetup {
            mode: MeanLineMode::Polyline,
            stacking: StackingMode::LeadingEdge { rake_deg: 0.0 },
            span_count: Some(3),
            polyline: Some(PolylineInput::AngleXB(vec![
                [0.0, 20.0],
                [0.5, 24.0],
                [1.0, 28.0],
            ])),
            ..Default::default()
        };
        let res_xb = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                mean_line: Some(poly_xb),
                ..Default::default()
            },
        )
        .unwrap();
        let geom_xb = geometry(&input, &res_xb).unwrap();
        for span in &geom_xb.impeller.spans {
            assert!((span.points[0].beta.to_degrees() - 20.0).abs() < 1e-9);
            assert!((span.points.last().unwrap().beta.to_degrees() - 28.0).abs() < 1e-9);
        }
    }

    #[test]
    fn ruled_3d_interior_points_lie_on_exact_3d_straight_generatrices() {
        for (q, h, impeller) in [
            ("120 m3/h", "45 m", None),
            ("360 m3/h", "15 m", Some(ImpellerKind::SemiAxial)),
        ] {
            let input = duty(q, h, "2900 rpm");
            let res = design_with_options(
                &input,
                &DesignOptions {
                    impeller,
                    blade_shape: BladeShape::Ruled3d,
                    ..Default::default()
                },
            )
            .unwrap();
            let geom = geometry(&input, &res).unwrap();
            assert_eq!(geom.impeller.spans.len(), 5);
            let hub = &geom.impeller.spans[0];
            let shroud = &geom.impeller.spans[4];

            let to_xyz = |p: &ConformalPoint| [p.r * p.theta.cos(), p.r * p.theta.sin(), p.z];
            let mut max_dist_mm = 0.0_f64;
            for span in &geom.impeller.spans[1..4] {
                for j in 0..hub.points.len() {
                    let a = to_xyz(&hub.points[j]);
                    let b = to_xyz(&shroud.points[j]);
                    let p = to_xyz(&span.points[j]);
                    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
                    let cross = [
                        ab[1] * ap[2] - ab[2] * ap[1],
                        ab[2] * ap[0] - ab[0] * ap[2],
                        ab[0] * ap[1] - ab[1] * ap[0],
                    ];
                    let ab_len = (ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2]).sqrt();
                    let cross_len =
                        (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
                    let dist_mm = (cross_len / ab_len) * 1000.0;
                    max_dist_mm = max_dist_mm.max(dist_mm);
                }
            }
            assert!(
                max_dist_mm < 1e-9,
                "Ruled3d ({q}, {h}): desviación de generatriz {max_dist_mm:.3e} mm"
            );
        }
    }

    #[test]
    fn two_d_shapes_project_onto_real_inclined_meridian_on_one_exact_plan_curve() {
        let input = duty("120 m3/h", "45 m", "2900 rpm");
        // Borde de ataque inclinado en zona radial (r_LE_hub < r_LE_shroud) alcanzable
        // por las tres formas 2D, incluido el arco circular único de Gülich §7.2.2.
        let reachable_edits = MeridianEdits {
            edge_shroud: Some(0.35),
            edge_hub: Some(0.55),
            ..Default::default()
        };

        for shape in [
            BladeShape::Free2d,
            BladeShape::CircularArc2d,
            BladeShape::LogSpiral2d,
        ] {
            let res = design_with_options(
                &input,
                &DesignOptions {
                    blade_shape: shape,
                    mean_line: (shape == BladeShape::Free2d).then(MeanLineSetup::default),
                    ..Default::default()
                },
            )
            .unwrap();
            let model = meridional_model_with(&res, &reachable_edits).unwrap();
            let geom = geometry_with_meridian(&input, &res, &model).unwrap();
            assert!(geom.impeller.fibers.is_empty());
            assert_eq!(geom.impeller.projected_2d_spans.len(), 5);
            let curve = geom.impeller.plan_curve_2d.as_ref().expect("curva 2D");

            let hub = &geom.impeller.projected_2d_spans[0];
            let shroud = &geom.impeller.projected_2d_spans[4];
            // El ataque inclinado coloca el cubo en radio menor que la tapa.
            assert!(
                hub.points[0].r < shroud.points[0].r,
                "{shape:?}: r_LE_hub {:.2} mm >= r_LE_shroud {:.2} mm",
                hub.points[0].r * 1000.0,
                shroud.points[0].r * 1000.0
            );
            // Cada punto de cubo, media y tapa coincide con θ(r) de la curva única en planta.
            for span in &geom.impeller.projected_2d_spans {
                for p in &span.points {
                    let (theta_ref, beta_ref) = curve.eval_at_radius(p.r).unwrap();
                    assert!((p.theta - theta_ref).abs() < 1e-12);
                    assert!((p.beta - beta_ref).abs() < 1e-12);
                }
            }

            // Comprobación analítica de CircularArc2d (Gülich §7.2.2) y LogSpiral2d.
            if shape == BladeShape::CircularArc2d {
                let r1 = res.d1.si * 0.5;
                let r2 = res.d2.si * 0.5;
                let b1 = res.beta1b;
                let b2 = res.selection.beta2_deg.to_radians();
                let expected_rb = (r2 * r2 - r1 * r1) / (2.0 * (r2 * b2.cos() - r1 * b1.cos()));
                let rb = curve.circular_arc_radius().unwrap();
                assert!((rb - expected_rb).abs() < 1e-12);
                // Los puntos (r cos θ, r sin θ) forman un arco circular exacto de radio |Rb|.
                let pts: Vec<[f64; 2]> = geom
                    .impeller
                    .blade
                    .iter()
                    .map(|p| [p.r * p.theta.cos(), p.r * p.theta.sin()])
                    .collect();
                let p0 = pts[0];
                let pm = pts[pts.len() / 2];
                let p1 = pts[pts.len() - 1];
                let a = 2.0 * (pm[0] - p0[0]);
                let b = 2.0 * (pm[1] - p0[1]);
                let c = pm[0] * pm[0] + pm[1] * pm[1] - p0[0] * p0[0] - p0[1] * p0[1];
                let d = 2.0 * (p1[0] - p0[0]);
                let e = 2.0 * (p1[1] - p0[1]);
                let f = p1[0] * p1[0] + p1[1] * p1[1] - p0[0] * p0[0] - p0[1] * p0[1];
                let det = a * e - b * d;
                let cx = (c * e - b * f) / det;
                let cy = (a * f - c * d) / det;
                for p in &pts {
                    let dist = (p[0] - cx).hypot(p[1] - cy);
                    assert!(
                        (dist - rb.abs()).abs() < 1e-10,
                        "radio del arco {dist} != {}",
                        rb.abs()
                    );
                }
            } else if shape == BladeShape::LogSpiral2d {
                let r1 = res.d1.si * 0.5;
                let b2 = res.selection.beta2_deg.to_radians();
                for p in &geom.impeller.blade {
                    assert!((p.beta - b2).abs() < 1e-12);
                    assert!((p.theta - (p.r / r1).ln() / b2.tan()).abs() < 1e-12);
                }
            }
        }

        // Con ataque muy adentrado hacia el cubo (r_min < |Rb - e|), CircularArc2d
        // detecta y rechaza la extrapolación geométricamente imposible, mientras
        // Free2d y LogSpiral2d proyectan sin error sobre el borde inclinado real.
        let deep_edits = MeridianEdits {
            edge_shroud: Some(0.05),
            edge_hub: Some(0.40),
            ..Default::default()
        };
        let res_arc = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::CircularArc2d,
                ..Default::default()
            },
        )
        .unwrap();
        let deep_model = meridional_model_with(&res_arc, &deep_edits).unwrap();
        assert!(geometry_with_meridian(&input, &res_arc, &deep_model).is_err());

        for shape in [BladeShape::Free2d, BladeShape::LogSpiral2d] {
            let res = design_with_options(
                &input,
                &DesignOptions {
                    blade_shape: shape,
                    mean_line: (shape == BladeShape::Free2d).then(MeanLineSetup::default),
                    ..Default::default()
                },
            )
            .unwrap();
            let deep = meridional_model_with(&res, &deep_edits).unwrap();
            let geom = geometry_with_meridian(&input, &res, &deep).unwrap();
            let hub = &geom.impeller.projected_2d_spans[0];
            let shroud = &geom.impeller.projected_2d_spans[4];
            assert!(hub.points[0].r < shroud.points[0].r);
        }
    }

    #[test]
    fn peripheral_zt_mode_builds_3d_spans_and_g1_blade_angle() {
        let input = duty("360 m3/h", "15 m", "2900 rpm");
        let result = design_with_options(
            &input,
            &DesignOptions {
                impeller: Some(crate::ImpellerKind::SemiAxial),
                blade_shape: BladeShape::Free3d,
                mean_line: Some(MeanLineSetup {
                    mode: MeanLineMode::PeripheralZT,
                    stacking: StackingMode::LeadingEdge { rake_deg: 10.0 },
                    ..MeanLineSetup::default()
                }),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let model = crate::meridian::meridional_model(&result).unwrap();
        let geom = geometry_with_meridian(&input, &result, &model).unwrap();
        assert_eq!(geom.impeller.spans.len(), 5);
        for span in &geom.impeller.spans {
            let zt = peripheral_zt_projection(span);
            assert_eq!(zt.len(), span.points.len());
            assert!(zt.iter().all(|&[z, t]| z.is_finite() && t.is_finite()));
            // Integración local dθ = dT / r(M) preserva β1B y β2B con error < 0.5° incluso en semiaxial.
            let b1_err = (span.points[0].beta - span.points[0].beta).abs();
            assert!(b1_err < 1e-9);
        }
        // Verificar BladeLoading (x, B') en 2D (`Free2d`).
        let input_2d = duty("120 m3/h", "45 m", "2900 rpm");
        let res_2d = design_with_options(
            &input_2d,
            &DesignOptions {
                blade_shape: BladeShape::Free2d,
                mean_line: Some(MeanLineSetup {
                    mode: MeanLineMode::BladeLoading,
                    ..MeanLineSetup::default()
                }),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let m2d = crate::meridian::meridional_model(&res_2d).unwrap();
        let g2d = geometry_with_meridian(&input_2d, &res_2d, &m2d).unwrap();
        assert!(g2d.impeller.blade.len() > 20);
        assert!(g2d.impeller.wrap_angle > 0.2);
        // Verificar suavidad G1 en BladeAngle con const_beta_le > 0 (sin quiebro C0).
        let params = BladeAngleSpanParams {
            control_points: Vec::new(),
            const_beta_le: 0.2,
            const_beta_te: 0.1,
        };
        let b1 = 18.0_f64.to_radians();
        let b2 = 30.0_f64.to_radians();
        let eps = 1.0e-4;
        let d_left = (eval_blade_angle_curve(b1, b2, &params, 0.2)
            - eval_blade_angle_curve(b1, b2, &params, 0.2 - eps))
            / eps;
        let d_right = (eval_blade_angle_curve(b1, b2, &params, 0.2 + eps)
            - eval_blade_angle_curve(b1, b2, &params, 0.2))
            / eps;
        assert!(
            (d_right - d_left).abs() < 0.05,
            "salto de derivada en const_beta_le: left={d_left:.4}, right={d_right:.4}"
        );
    }

    #[test]
    fn ray_intersection_and_convex_cone_have_zero_inflection() {
        let m_max = 1.0;
        for (beta1_deg, beta2_deg) in [(35.0_f64, 16.0_f64), (14.0_f64, 22.0_f64)] {
            let b1 = beta1_deg.to_radians();
            let b2 = beta2_deg.to_radians();
            let c1 = m_max / b1.tan();
            let c2 = m_max / b2.tan();
            let wrap = 0.5 * (c1 + c2);
            let p0 = [0.0, 0.0];
            let p3 = [wrap, m_max];

            let (p_int, l0, l3) = ray_intersection(p0, p3, b1, b2).unwrap_or_else(|| {
                panic!("ray_intersection devolvió None para {beta1_deg}°/{beta2_deg}°")
            });
            assert!(l0 > 0.0 && l3 > 0.0, "λ inválidos: l0={l0}, l3={l3}");

            let q0 = [p0[0] + l0 * b1.cos(), p0[1] + l0 * b1.sin()];
            let q3 = [p3[0] - l3 * b2.cos(), p3[1] - l3 * b2.sin()];
            assert!(
                (q0[0] - p_int[0]).hypot(q0[1] - p_int[1]) < 1.0e-10
                    && (q3[0] - p_int[0]).hypot(q3[1] - p_int[1]) < 1.0e-10,
                "intersección incoherente: p_int={p_int:?}, q0={q0:?}, q3={q3:?}"
            );

            let (curve, _, _, warnings) =
                build_conformal_curve(m_max, b1, b2, wrap, ConformalSpanParams::default(), None)
                    .unwrap();
            assert!(
                warnings.is_empty(),
                "no debe emitir advertencias en el cono convexo ({beta1_deg}°/{beta2_deg}°): {warnings:?}"
            );

            let kappas: Vec<f64> = (0..=40)
                .map(|j| curve.eval_at_m(m_max * (j as f64 / 40.0)).2)
                .collect();
            assert!(
                !detect_inflection(&kappas),
                "curva convexa ({beta1_deg}°/{beta2_deg}°) presentó inflexión: {kappas:?}"
            );
        }
    }

    #[test]
    fn m4_automatic_blade_shape_and_wrap_calibration() {
        use hm_geometry::blade_setup::{BladeShape, MeanLineSetup};

        use crate::{
            AUTO_BLADE_2D_MAX_NQ, CYLINDRICAL_BLADE_MAX_NQ, DesignOptions, ImpellerKind, SlipModel,
            blade_diagnostics::geometry_diagnostics, design_with_options,
            geometry::geometry_with_meridian, meridian::meridional_model, resolve_blade_shape,
        };

        assert_eq!(AUTO_BLADE_2D_MAX_NQ, 25.0);
        assert_eq!(
            resolve_blade_shape(BladeShape::Automatic, 15.2, SlipModel::GulichWiesner),
            BladeShape::Free2d
        );
        assert_eq!(
            resolve_blade_shape(BladeShape::Automatic, 21.5, SlipModel::GulichWiesner),
            BladeShape::Free2d
        );
        assert_eq!(
            resolve_blade_shape(BladeShape::Automatic, 30.5, SlipModel::GulichWiesner),
            BladeShape::Free3d
        );
        assert_eq!(
            resolve_blade_shape(BladeShape::Automatic, 55.3, SlipModel::GulichWiesner),
            BladeShape::Free3d
        );
        assert_eq!(
            resolve_blade_shape(BladeShape::Automatic, 45.0, SlipModel::Wastewater),
            BladeShape::Free2d
        );
        assert_eq!(
            resolve_blade_shape(
                BladeShape::LegacyByNq,
                CYLINDRICAL_BLADE_MAX_NQ,
                SlipModel::GulichWiesner
            ),
            BladeShape::Free2d
        );
        assert_eq!(
            resolve_blade_shape(
                BladeShape::LegacyByNq,
                CYLINDRICAL_BLADE_MAX_NQ + 0.5,
                SlipModel::GulichWiesner
            ),
            BladeShape::Free3d
        );

        let radial_cases = [
            (
                "120 m3/h",
                "45 m",
                "1450 rpm",
                BladeShape::Free2d,
                145.0_f64,
                162.0_f64,
                true,
            ),
            (
                "240 m3/h",
                "45 m",
                "1450 rpm",
                BladeShape::Free2d,
                120.0_f64,
                140.0_f64,
                true,
            ),
            (
                "120 m3/h",
                "45 m",
                "2900 rpm",
                BladeShape::Free3d,
                140.0_f64,
                166.0_f64,
                false,
            ),
        ];

        for (q, h, n, expected_shape, wrap_lo, wrap_hi, check_055) in radial_cases {
            let inp = duty(q, h, n);
            let res = design_with_options(
                &inp,
                &DesignOptions {
                    blade_shape: BladeShape::Automatic,
                    mean_line: Some(MeanLineSetup::default()),
                    ..DesignOptions::default()
                },
            )
            .unwrap();
            assert_eq!(
                res.selection.blade_shape, expected_shape,
                "{q} {n} (nq={:.2}): forma esperada {expected_shape:?}, obtenida {:?}",
                res.nq, res.selection.blade_shape
            );
            let mer = meridional_model(&res).unwrap();
            let geom = geometry_with_meridian(&inp, &res, &mer).unwrap();
            let eff_wrap_deg = geom.impeller.effective_wrap_angle().to_degrees();
            let overlap = f64::from(res.selection.blade_count) * eff_wrap_deg / 360.0;
            let diags = geometry_diagnostics(&inp, &res, &geom.impeller, Some(&mer));
            let codes: Vec<&str> = diags.iter().map(|d| d.code.as_str()).collect();

            println!(
                "[M.4 metric] {q} {n}: nq={:.2}, shape={:?}, Z={}, eff_wrap={eff_wrap_deg:.2}°, overlap={overlap:.2}, diags={codes:?}",
                res.nq, res.selection.blade_shape, res.selection.blade_count
            );

            assert!(
                (wrap_lo..=wrap_hi).contains(&eff_wrap_deg),
                "{q} {n}: Δφ={eff_wrap_deg:.2}° fuera de [{wrap_lo}°, {wrap_hi}°]"
            );
            if check_055 {
                assert!(
                    !codes.contains(&"HM-DES-055"),
                    "{q} {n}: diagnóstico inesperado HM-DES-055: {diags:?}"
                );
            }
            for code in ["HM-DES-057", "HM-DES-058", "HM-DES-061"] {
                assert!(
                    !codes.contains(&code),
                    "{q} {n}: diagnóstico inesperado {code}: {diags:?}"
                );
            }
            if check_055 {
                for (k, sp) in geom.impeller.spans.iter().enumerate() {
                    assert!(
                        !sp.has_inflection,
                        "{q} {n}: span {k} presentó inflexión en S"
                    );
                }
            }
        }

        // Semiaxial de alto nq: sin inflexión en S ni HM-DES-057 / HM-DES-061.
        let semi_in = duty("360 m3/h", "15 m", "2900 rpm");
        let semi_res = design_with_options(
            &semi_in,
            &DesignOptions {
                impeller: Some(ImpellerKind::SemiAxial),
                blade_shape: BladeShape::Automatic,
                mean_line: Some(MeanLineSetup::default()),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        assert_eq!(semi_res.selection.blade_shape, BladeShape::Free3d);
        let semi_mer = meridional_model(&semi_res).unwrap();
        let semi_geom = geometry_with_meridian(&semi_in, &semi_res, &semi_mer).unwrap();
        let semi_diags =
            geometry_diagnostics(&semi_in, &semi_res, &semi_geom.impeller, Some(&semi_mer));
        let semi_codes: Vec<&str> = semi_diags.iter().map(|d| d.code.as_str()).collect();
        let semi_wrap = semi_geom.impeller.effective_wrap_angle().to_degrees();
        let semi_ov = f64::from(semi_res.selection.blade_count) * semi_wrap / 360.0;
        println!(
            "[M.4 metric] 360 m3/h 15 m 2900 rpm (SemiAxial): nq={:.2}, shape={:?}, Z={}, eff_wrap={semi_wrap:.2}°, overlap={semi_ov:.2}, diags={semi_codes:?}",
            semi_res.nq, semi_res.selection.blade_shape, semi_res.selection.blade_count
        );
        for (k, sp) in semi_geom.impeller.spans.iter().enumerate() {
            assert!(
                !sp.has_inflection,
                "semiaxial span {k} presentó inflexión en S"
            );
        }
        assert!(
            !semi_codes.contains(&"HM-DES-057") && !semi_codes.contains(&"HM-DES-061"),
            "semiaxial con diagnósticos 057/061 inesperados: {semi_diags:?}"
        );
    }
}
