//! Diagnóstico 1D de carga del álabe `B'(M)` (`β_F(M)` vs `β_B(M)`) y modo de
//! diseño inverso `MeanLineMode::BladeLoading` (`(x, B')`).
//!
//! Referencias:
//! - CFturbo Manual, *Blade mean lines — (x, B') Blade loading*.
//! - Gülich (2020), *Centrifugal Pumps*, radio de Stanitz y carga 1D por paso.

use std::f64::consts::{FRAC_PI_2, TAU};

use hm_geometry::blade_setup::{BladeLoadingSpanParams, BlockageMode};

use crate::geometry::{ConformalPoint, ImpellerGeometry};
use crate::meanline::{SpanCamber, discrete_curvature_tm};
use crate::meridian::BladeMeridian;
use crate::meridional_flow::MeridionalFlow;
use crate::{DesignError, DesignInput, DesignResult, blade_blockage};

/// Punto 1D a lo largo de la cuerda meridional de un span.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BladeLoadingPoint {
    /// Abscisa meridional normalizada `ξ = M / M_max ∈ [0, 1]`.
    pub xi: f64,
    /// Radio meridional `r`, m.
    pub r_m: f64,
    /// Ángulo geométrico del álabe `β_B(ξ)`, rad.
    pub beta_blade_rad: f64,
    /// Ángulo relativo del flujo `β_F(ξ)`, rad (con amortiguamiento de incidencia y slip).
    pub beta_flow_rad: f64,
    /// Componente circunferencial absoluta `c_u(ξ)`, m/s.
    pub cu_m_s: f64,
    /// Momento angular específico `r·c_u(ξ)`, m²/s.
    pub rcu_m2_s: f64,
    /// Carga del álabe `B'(ξ) = d(r·c_u)/dξ`, m²/s.
    pub loading_b_prime: f64,
    /// Velocidad relativa media `w(ξ)`, m/s.
    pub w_mean_m_s: f64,
    /// Estimación 1D de velocidad relativa en cara de succión `w_SS(ξ)`, m/s.
    pub w_suction_m_s: f64,
    /// Estimación 1D de velocidad relativa en cara de presión `w_PS(ξ)`, m/s.
    pub w_pressure_m_s: f64,
}

/// Perfil completo de carga 1D `B'(M)` de un span.
#[derive(Debug, Clone, PartialEq)]
pub struct SpanLoadingProfile {
    pub span_fraction: f64,
    pub delta_rcu_m2_s: f64,
    pub stanitz_radius_m: f64,
    pub max_loading: f64,
    pub min_loading: f64,
    /// Relación de deceleración estimada en cara de succión `w_SS,max / w_2`.
    pub suction_deceleration_est: f64,
    /// `true` si la carga se vuelve apreciablemente negativa (`B'(ξ) < -0,15·B'_medio`).
    pub has_negative_loading: bool,
    pub points: Vec<BladeLoadingPoint>,
}

/// Curva analítica de 3 tramos (parábola LE + recta central *see-saw* + parábola TE)
/// con continuidad `C¹`, condición de Kutta exacta `B'(1) = 0` y normalización exacta
/// `∫₀¹ B'(ξ) dξ = delta_rcu`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoadingCurve {
    pub params: BladeLoadingSpanParams,
    pub delta_rcu: f64,
    /// Altura de la meseta central `B_c` en `ξ = (x1 + x2)/2`, m²/s.
    pub plateau: f64,
    l1: f64,
    l2: f64,
    slope_val: f64,
    a1: f64,
    a3: f64,
}

impl LoadingCurve {
    /// Construye la curva normalizada al salto de momento angular `delta_rcu = r2·cu2 - r1·cu1`.
    pub fn new(params: BladeLoadingSpanParams, delta_rcu: f64) -> Result<Self, DesignError> {
        if !params.valid() || !delta_rcu.is_finite() || delta_rcu <= 0.0 {
            return Err(DesignError::Input(
                "parámetros inválidos para la curva de carga B'(M)".into(),
            ));
        }
        let x1 = params.x1;
        let x2 = params.x2;
        let xm = 0.5 * (x1 + x2);
        // Forma unitaria g(ξ) con B_c = 1:
        //   L(ξ) = 1 + slope * (ξ - xm)
        // Limitar slope para que L(x1) y L(x2) permanezcan estrictamente positivos.
        let half = 0.5 * (x2 - x1);
        let max_slope = (0.90 / half).min(2.5);
        let s = params.slope.clamp(-max_slope, max_slope);
        let u_l1 = 1.0 + s * (x1 - xm);
        let u_l2 = 1.0 + s * (x2 - xm);
        let u_a1 = (params.le_loading - u_l1 + s * x1) / (x1 * x1);
        let u_a3 = (-u_l2 - s * (1.0 - x2)) / ((1.0 - x2) * (1.0 - x2));

        let int1 = x1 * u_l1 - 0.5 * x1 * x1 * s + u_a1 * x1.powi(3) / 3.0;
        let int2 = x2 - x1;
        let d3 = 1.0 - x2;
        let int3 = d3 * u_l2 + 0.5 * d3 * d3 * s + u_a3 * d3.powi(3) / 3.0;
        let unit_area = int1 + int2 + int3;
        if !unit_area.is_finite() || unit_area <= 1.0e-6 {
            return Err(DesignError::Input(
                "el área de la curva de carga B'(M) es nula o negativa".into(),
            ));
        }
        let plateau = delta_rcu / unit_area;
        Ok(Self {
            params,
            delta_rcu,
            plateau,
            l1: plateau * u_l1,
            l2: plateau * u_l2,
            slope_val: plateau * s,
            a1: plateau * u_a1,
            a3: plateau * u_a3,
        })
    }

    /// Evalúa `B'(ξ)` en `ξ ∈ [0, 1]`. En `ξ = 1` devuelve exactamente `0.0` (Kutta).
    #[must_use]
    pub fn eval(&self, xi: f64) -> f64 {
        let x = xi.clamp(0.0, 1.0);
        let x1 = self.params.x1;
        let x2 = self.params.x2;
        if x <= x1 {
            let dx = x - x1;
            self.l1 + self.slope_val * dx + self.a1 * dx * dx
        } else if x <= x2 {
            let xm = 0.5 * (x1 + x2);
            self.plateau + self.slope_val * (x - xm)
        } else if (x - 1.0).abs() <= 1.0e-15 {
            0.0
        } else {
            let dx = x - x2;
            self.l2 + self.slope_val * dx + self.a3 * dx * dx
        }
    }

    /// Integral analítica exacta `∫₀^ξ B'(τ) dτ` (salto acumulado de `r·c_u`, m²/s).
    #[must_use]
    pub fn integral(&self, xi: f64) -> f64 {
        let x = xi.clamp(0.0, 1.0);
        let x1 = self.params.x1;
        let x2 = self.params.x2;
        let xm = 0.5 * (x1 + x2);
        let seg1 = |t: f64| {
            // ∫₀^t [l1 + slope*(τ - x1) + a1*(τ - x1)²] dτ
            let u0 = -x1;
            let u1 = t - x1;
            self.l1 * (u1 - u0)
                + 0.5 * self.slope_val * (u1 * u1 - u0 * u0)
                + self.a1 * (u1.powi(3) - u0.powi(3)) / 3.0
        };
        if x <= x1 {
            return seg1(x);
        }
        let i1 = seg1(x1);
        let seg2 = |t: f64| {
            let a = x1 - xm;
            let b = t - xm;
            self.plateau * (b - a) + 0.5 * self.slope_val * (b * b - a * a)
        };
        if x <= x2 {
            return i1 + seg2(x);
        }
        let i2 = seg2(x2);
        let u = x - x2;
        let i3 = self.l2 * u + 0.5 * self.slope_val * u * u + self.a3 * u.powi(3) / 3.0;
        i1 + i2 + i3
    }
}

/// Radio de Stanitz a partir del cual se desarrolla el deslizamiento hacia el TE:
/// `r_St = r2 · exp(-2π · sin(β2B) / (3·Z))`.
#[must_use]
pub fn stanitz_radius(r2_m: f64, beta2_rad: f64, blade_count: u32) -> f64 {
    let z = f64::from(blade_count.max(1));
    let exponent = -(TAU * beta2_rad.sin().abs()) / (3.0 * z);
    r2_m * exponent.exp()
}

/// Factor de bloqueo `τ(r, e, β)` respetando el modo configurado.
fn local_blockage(
    mode: BlockageMode,
    blade_count: u32,
    thickness_m: f64,
    radius_m: f64,
    beta_rad: f64,
) -> f64 {
    match mode {
        BlockageMode::None => 1.0,
        BlockageMode::Orthogonal => {
            if blade_count == 0 || thickness_m <= 0.0 || radius_m <= 0.0 {
                1.0
            } else {
                let metal = f64::from(blade_count) * thickness_m / (TAU * radius_m);
                1.0 / (1.0 - metal.min(0.6))
            }
        }
        BlockageMode::Tangential => blade_blockage(blade_count, thickness_m, 2.0 * radius_m, beta_rad),
    }
}

/// Diagnóstico 1D de carga `B'(M)` y comparación `β_F(M)` vs `β_B(M)` para un span
/// en cualquier modo de diseño (`ConformalTM`, `BladeAngle`, `BladeLoading`, `Fixed`, `Polyline`, 2D).
#[must_use]
pub fn span_loading_1d(
    input: &DesignInput,
    result: &DesignResult,
    points: &[ConformalPoint],
    span_fraction: f64,
    cm_stations: Option<&[f64]>,
) -> Option<SpanLoadingProfile> {
    if points.len() < 2 {
        return None;
    }
    let omega = TAU * input.n.si;
    let z_blades = result.selection.blade_count;
    let mode = result.blockage_mode;
    let arc_max = points.last()?.arc.max(1.0e-6);
    let r1 = points[0].r.max(1.0e-4);
    let r2 = points.last()?.r.max(1.0e-4);
    let beta1b = points[0].beta;
    let beta2b = points.last()?.beta;

    // Velocidades meridionales locales (del flujo meridional o interpoladas linealmente).
    let cm_at = |idx: usize, xi: f64| -> f64 {
        if let Some(cms) = cm_stations
            && idx < cms.len()
            && cms[idx].is_finite()
            && cms[idx] > 1.0e-4
        {
            return cms[idx];
        }
        let cm1 = result.selection.cm0.max(0.05);
        let cm2 = result.cm2.si.max(0.05);
        cm1 + xi * (cm2 - cm1)
    };

    // Ángulo de flujo a la entrada (con pre-giro si existe) y a la salida (con slip).
    let cm1_local = cm_at(0, 0.0);
    let tau1_local = local_blockage(mode, z_blades, points[0].thickness, r1, beta1b);
    let c1u = result
        .pre_swirl
        .map_or(0.0, |ps| ps.c1u_at(r1, cm1_local));
    let u1_local = omega * r1;
    let beta1_flow = (tau1_local * cm1_local)
        .atan2((u1_local - c1u).max(0.05 * u1_local))
        .clamp(2.0_f64.to_radians(), FRAC_PI_2 - 0.01);
    let incidence_rad = beta1b - beta1_flow;

    let cm2_local = cm_at(points.len() - 1, 1.0);
    let tau2_local = local_blockage(
        mode,
        z_blades,
        points.last()?.thickness,
        r2,
        beta2b,
    );
    let u2_local = omega * r2;
    let slip_delta_cu = (1.0 - result.slip) * u2_local;
    let cu2_inf = u2_local - tau2_local * cm2_local / beta2b.tan().max(0.05);
    let cu2_flow = (cu2_inf - slip_delta_cu).clamp(0.0, 0.96 * u2_local);
    let beta2_flow = (tau2_local * cm2_local)
        .atan2((u2_local - cu2_flow).max(0.05 * u2_local))
        .clamp(2.0_f64.to_radians(), FRAC_PI_2 - 0.01);
    let slip_angle_drop = beta2b - beta2_flow;

    let (r_lo, r_hi) = (r1.min(r2), r1.max(r2));
    let r_st = stanitz_radius(r2, beta2b, z_blades).clamp(r_lo, r_hi);
    // Encontrar ξ_St correspondiente al radio de Stanitz.
    let xi_st = points
        .iter()
        .position(|p| p.r >= r_st)
        .map_or(0.65, |i| (points[i].arc / arc_max).clamp(0.35, 0.90));

    let n = points.len();
    let mut xis = Vec::with_capacity(n);
    let mut beta_flows = Vec::with_capacity(n);
    let mut cus = Vec::with_capacity(n);
    let mut rcus = Vec::with_capacity(n);
    let mut w_means = Vec::with_capacity(n);

    for (j, p) in points.iter().enumerate() {
        let xi = (p.arc / arc_max).clamp(0.0, 1.0);
        let cm = cm_at(j, xi);
        let u = omega * p.r;
        let tau = local_blockage(mode, z_blades, p.thickness, p.r, p.beta);

        // Amortiguamiento cuadrático de la incidencia desde el LE (se extingue al 35% de la cuerda)
        // y desarrollo progresivo del deslizamiento desde el radio de Stanitz hasta el TE.
        let inc_decay = if xi < 0.35 {
            let s = 1.0 - xi / 0.35;
            s * s
        } else {
            0.0
        };
        let slip_ramp = if xi > xi_st && (1.0 - xi_st) > 1.0e-6 {
            let s = ((xi - xi_st) / (1.0 - xi_st)).clamp(0.0, 1.0);
            s * s
        } else {
            0.0
        };
        let beta_f = (p.beta - incidence_rad * inc_decay - slip_angle_drop * slip_ramp)
            .clamp(2.0_f64.to_radians(), FRAC_PI_2 - 0.01);
        let wu = tau * cm / beta_f.tan();
        let cu = u - wu;
        let rcu = p.r * cu;
        let w_mean = (tau * cm).hypot(wu);

        xis.push(xi);
        beta_flows.push(beta_f);
        cus.push(cu);
        rcus.push(rcu);
        w_means.push(w_mean);
    }

    // Carga B'(ξ) = d(r·cu)/dξ mediante diferencias finitas centradas.
    let mut loading = vec![0.0; n];
    for j in 0..n {
        loading[j] = if j == 0 {
            let dx = (xis[1] - xis[0]).max(1.0e-6);
            (rcus[1] - rcus[0]) / dx
        } else if j + 1 == n {
            let dx = (xis[j] - xis[j - 1]).max(1.0e-6);
            (rcus[j] - rcus[j - 1]) / dx
        } else {
            let dx = (xis[j + 1] - xis[j - 1]).max(1.0e-6);
            (rcus[j + 1] - rcus[j - 1]) / dx
        };
    }

    let z_f = f64::from(z_blades.max(1));
    let mut out_pts = Vec::with_capacity(n);
    let mut max_loading = f64::NEG_INFINITY;
    let mut min_loading = f64::INFINITY;
    let mut w_ss_max = 0.0_f64;

    for j in 0..n {
        let b_prime = loading[j];
        max_loading = max_loading.max(b_prime);
        min_loading = min_loading.min(b_prime);
        // Estimación 1D de velocidad en succión y presión: Δw = (2π/Z) · d(r·cu)/dM = (2π/Z) · B'(ξ) / M_max
        let delta_w = (TAU / z_f) * (b_prime / arc_max);
        let w_ss = w_means[j] + 0.5 * delta_w;
        let w_ps = w_means[j] - 0.5 * delta_w;
        w_ss_max = w_ss_max.max(w_ss);
        out_pts.push(BladeLoadingPoint {
            xi: xis[j],
            r_m: points[j].r,
            beta_blade_rad: points[j].beta,
            beta_flow_rad: beta_flows[j],
            cu_m_s: cus[j],
            rcu_m2_s: rcus[j],
            loading_b_prime: b_prime,
            w_mean_m_s: w_means[j],
            w_suction_m_s: w_ss,
            w_pressure_m_s: w_ps,
        });
    }

    let delta_rcu = rcus[n - 1] - rcus[0];
    let w2 = w_means[n - 1].max(1.0e-4);
    let suction_deceleration_est = w_ss_max / w2;
    // Ignorar el primer 5% y último 5% (transitorios de bordes) al detectar inversión de carga.
    let interior_min = out_pts
        .iter()
        .filter(|p| p.xi >= 0.08 && p.xi <= 0.92)
        .map(|p| p.loading_b_prime)
        .fold(f64::INFINITY, f64::min);
    let has_negative_loading = delta_rcu > 0.0 && interior_min < -0.15 * delta_rcu;

    Some(SpanLoadingProfile {
        span_fraction,
        delta_rcu_m2_s: delta_rcu,
        stanitz_radius_m: r_st,
        max_loading,
        min_loading,
        suction_deceleration_est,
        has_negative_loading,
        points: out_pts,
    })
}

/// Calcula los perfiles de carga 1D `B'(M)` de todos los spans activos de [`ImpellerGeometry`].
#[must_use]
pub fn impeller_loading_1d(
    input: &DesignInput,
    result: &DesignResult,
    impeller: &ImpellerGeometry,
) -> Vec<SpanLoadingProfile> {
    if !impeller.spans.is_empty() {
        let flow = impeller.blade_meridional_flow();
        impeller
            .spans
            .iter()
            .filter_map(|span| {
                let cms = flow.map(|f| {
                    f.stations
                        .iter()
                        .map(|s| s.meridional_velocity_at(span.span_fraction))
                        .collect::<Vec<_>>()
                });
                span_loading_1d(
                    input,
                    result,
                    &span.points,
                    span.span_fraction,
                    cms.as_deref(),
                )
            })
            .collect()
    } else if !impeller.fibers.is_empty() {
        let flow = impeller.blade_meridional_flow();
        impeller
            .fibers
            .iter()
            .filter_map(|fiber| {
                let frac = fiber.fiber.section_index() as f64 / 4.0;
                let cms = flow.map(|f| {
                    f.stations
                        .iter()
                        .map(|s| s.meridional_velocity_at(frac))
                        .collect::<Vec<_>>()
                });
                span_loading_1d(input, result, &fiber.points, frac, cms.as_deref())
            })
            .collect()
    } else {
        // 2D: convertir BladePoint a ConformalPoint equivalentes.
        let mut arc = 0.0;
        let mut m = 0.0;
        let pts: Vec<ConformalPoint> = impeller
            .blade
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if i > 0 {
                    let prev = &impeller.blade[i - 1];
                    let dr = (p.r - prev.r).abs();
                    arc += dr;
                    if p.r > 1.0e-4 && prev.r > 1.0e-4 {
                        m += 0.5 * (1.0 / prev.r + 1.0 / p.r) * dr;
                    }
                }
                ConformalPoint {
                    r: p.r,
                    z: 0.0,
                    arc,
                    m,
                    beta: p.beta,
                    theta: p.theta,
                    thickness: p.thickness,
                }
            })
            .collect();
        span_loading_1d(input, result, &pts, 0.5, None)
            .into_iter()
            .collect()
    }
}

/// Construye un span 3D mediante el modo inverso `MeanLineMode::BladeLoading` (`(x, B')`):
/// integra `B'(ξ)` → `r·c_u(ξ)` → `c_u(ξ)` → `β_F(ξ)` → `β_B(ξ)` → `θ(ξ)`.
pub(crate) fn build_blade_loading_span(
    result: &DesignResult,
    meridian: &BladeMeridian<'_>,
    flow: &MeridionalFlow,
    span_fraction: f64,
    beta1b_target: f64,
    beta2b_target: f64,
    thickness_le: f64,
    thickness_te: f64,
    params: BladeLoadingSpanParams,
) -> Result<(SpanCamber, LoadingCurve), DesignError> {
    let n = meridian.stations.len();
    if n < 2 || flow.stations.len() != n {
        return Err(DesignError::Input(
            "meridiano insuficiente para diseño inverso B'(M)".into(),
        ));
    }

    let mut rz: Vec<(f64, f64)> = Vec::with_capacity(n);
    let mut arcs: Vec<f64> = Vec::with_capacity(n);
    let mut ms: Vec<f64> = Vec::with_capacity(n);
    let mut cms: Vec<f64> = Vec::with_capacity(n);
    for j in 0..n {
        let [z_mm, r_mm] = flow.point(meridian, j, span_fraction);
        let r = (r_mm * 0.001).max(1.0e-4);
        let z = z_mm * 0.001;
        let cm = flow.stations[j].meridional_velocity_at(span_fraction).max(0.05);
        if j == 0 {
            arcs.push(0.0);
            ms.push(0.0);
        } else {
            let (r_prev, z_prev) = rz[j - 1];
            let ds = (r - r_prev).hypot(z - z_prev);
            arcs.push(arcs[j - 1] + ds);
            ms.push(ms[j - 1] + 0.5 * (1.0 / r_prev + 1.0 / r) * ds);
        }
        rz.push((r, z));
        cms.push(cm);
    }

    let arc_max = arcs[n - 1].max(1.0e-6);
    // Velocidad angular ω a partir de u2 / (D2/2).
    let omega = result.u2.si / (0.5 * result.d2.si).max(1.0e-5);
    let r1 = rz[0].0;
    let r2 = rz[n - 1].0;
    let u1 = omega * r1;
    let u2 = omega * r2;
    let z_blades = result.selection.blade_count;
    let mode = result.blockage_mode;

    // Salto de momento angular de Euler: Δ(r·cu) = Y_th / ω = r2·cu2 - r1·c1u.
    let c1u = result.pre_swirl.map_or(0.0, |ps| ps.c1u_at(r1, cms[0]));
    let rcu1 = r1 * c1u;
    let delta_rcu = result.euler_momentum_net.max(1.0e-4);
    let curve = LoadingCurve::new(params, delta_rcu)?;

    // Diferencia entre β_B y β_F en entrada (incidencia) y salida (slip) para reconstruir β_B(ξ)
    // de modo que el ángulo metálico respete β1B y β2B en los bordes.
    let tau1 = local_blockage(mode, z_blades, thickness_le, r1, beta1b_target);
    let beta1_flow = (tau1 * cms[0])
        .atan2((u1 - c1u).max(0.05 * u1))
        .clamp(3.0_f64.to_radians(), FRAC_PI_2 - 0.02);
    let inc_offset = beta1b_target - beta1_flow;

    let cu2_target = (rcu1 + delta_rcu) / r2;
    let tau2 = local_blockage(mode, z_blades, thickness_te, r2, beta2b_target);
    let beta2_flow = (tau2 * cms[n - 1])
        .atan2((u2 - cu2_target).max(0.05 * u2))
        .clamp(3.0_f64.to_radians(), FRAC_PI_2 - 0.02);
    let slip_offset = beta2b_target - beta2_flow;

    let r_st = stanitz_radius(r2, beta2b_target, z_blades).clamp(r1, r2);
    let xi_st = rz
        .iter()
        .position(|&(r, _)| r >= r_st)
        .map_or(0.65, |i| (arcs[i] / arc_max).clamp(0.35, 0.90));

    let beta_min = 6.0_f64.to_radians();
    let beta_max = 82.0_f64.to_radians();
    let mut betas = Vec::with_capacity(n);
    let mut thicknesses = Vec::with_capacity(n);

    for j in 0..n {
        let xi = (arcs[j] / arc_max).clamp(0.0, 1.0);
        let (r, _) = rz[j];
        let u = omega * r;
        let cm = cms[j];
        let rcu = rcu1 + curve.integral(xi);
        let cu = rcu / r;
        let e = crate::geometry::body_thickness_at(
            &result.selection,
            thickness_le,
            thickness_te,
            xi,
        );
        thicknesses.push(e);

        let inc_decay = if xi < 0.35 {
            let s = 1.0 - xi / 0.35;
            s * s
        } else {
            0.0
        };
        let slip_ramp = if xi > xi_st && (1.0 - xi_st) > 1.0e-6 {
            let s = ((xi - xi_st) / (1.0 - xi_st)).clamp(0.0, 1.0);
            s * s
        } else {
            0.0
        };

        // Iteración de punto fijo corta (3 pasos) para acoplar τ(β_B) con β_F y β_B.
        let mut beta_b = (beta1b_target + xi * (beta2b_target - beta1b_target)).clamp(beta_min, beta_max);
        for _ in 0..4 {
            let tau = local_blockage(mode, z_blades, e, r, beta_b);
            let beta_f = (tau * cm)
                .atan2((u - cu).max(0.08 * u))
                .clamp(beta_min, beta_max);
            beta_b = (beta_f + inc_offset * inc_decay + slip_offset * slip_ramp)
                .clamp(beta_min, beta_max);
        }
        betas.push(beta_b);
    }

    // Integrar θ(m) = ∫ dm / tan(β_B).
    let mut thetas = vec![0.0; n];
    for j in 1..n {
        let dm = ms[j] - ms[j - 1];
        let f0 = 1.0 / betas[j - 1].tan();
        let f1 = 1.0 / betas[j].tan();
        thetas[j] = thetas[j - 1] + 0.5 * (f0 + f1) * dm;
    }

    let mut points = Vec::with_capacity(n);
    let mut length = 0.0;
    for j in 0..n {
        let (r, z) = rz[j];
        if j > 0 {
            let (rp, zp) = rz[j - 1];
            let ds = (r - rp).hypot(z - zp);
            let rm = 0.5 * (r + rp);
            let dtheta = thetas[j] - thetas[j - 1];
            length += ds.hypot(rm * dtheta);
        }
        points.push(ConformalPoint {
            r,
            z,
            arc: arcs[j],
            m: ms[j],
            beta: betas[j],
            theta: thetas[j],
            thickness: thicknesses[j],
        });
    }

    let wrap_angle = thetas[n - 1] - thetas[0];
    let overlap = f64::from(z_blades) * wrap_angle / TAU;
    let (curvature_tm, has_inflection) = discrete_curvature_tm(&points);

    let fiber = match () {
        _ if (span_fraction - 0.0).abs() < 1.0e-9 => Some(crate::geometry::Fiber::Hub),
        _ if (span_fraction - 0.25).abs() < 1.0e-9 => Some(crate::geometry::Fiber::Quarter),
        _ if (span_fraction - 0.50).abs() < 1.0e-9 => Some(crate::geometry::Fiber::Mean),
        _ if (span_fraction - 0.75).abs() < 1.0e-9 => Some(crate::geometry::Fiber::ThreeQuarter),
        _ if (span_fraction - 1.0).abs() < 1.0e-9 => Some(crate::geometry::Fiber::Shroud),
        _ => None,
    };

    Ok((
        SpanCamber {
            span_fraction,
            fiber,
            points,
            curvature_tm,
            has_inflection,
            wrap_angle,
            overlap,
            length,
            warnings: Vec::new(),
        },
        curve,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_curve_conserves_euler_angular_momentum_and_kutta_condition() {
        for (name, params) in [
            ("uniforme", BladeLoadingSpanParams::default()),
            (
                "carga_delantera",
                BladeLoadingSpanParams {
                    le_loading: 0.45,
                    x1: 0.20,
                    x2: 0.70,
                    slope: -1.4,
                },
            ),
            (
                "carga_trasera",
                BladeLoadingSpanParams {
                    le_loading: 0.0,
                    x1: 0.30,
                    x2: 0.80,
                    slope: 1.5,
                },
            ),
        ] {
            let delta_rcu = 1.8425;
            let curve = LoadingCurve::new(params, delta_rcu).expect(name);
            // Condición de Kutta exacta en el TE: B'(1) = 0.
            assert!(
                curve.eval(1.0).abs() < 1.0e-12,
                "{name}: B'(1) = {}",
                curve.eval(1.0)
            );
            // Integral analítica exacta.
            assert!(
                (curve.integral(1.0) - delta_rcu).abs() < 1.0e-12,
                "{name}: integral analítica {}",
                curve.integral(1.0)
            );
            // Cuadratura de Simpson compuesta (2000 intervalos) confirma ∫₀¹ B'(ξ) dξ = Δ(r·cu) < 1e-6.
            let n = 2000usize;
            let h = 1.0 / n as f64;
            let mut sum = curve.eval(0.0) + curve.eval(1.0);
            for i in 1..n {
                let w = if i % 2 == 0 { 2.0 } else { 4.0 };
                sum += w * curve.eval(i as f64 * h);
            }
            let num_int = sum * h / 3.0;
            assert!(
                (num_int - delta_rcu).abs() < 1.0e-6,
                "{name}: ∫ B'(ξ) dξ = {num_int} vs {delta_rcu}"
            );
            // Continuidad C1 en x1 y x2.
            let eps = 1.0e-7;
            for x in [params.x1, params.x2] {
                let d_left = (curve.eval(x) - curve.eval(x - eps)) / eps;
                let d_right = (curve.eval(x + eps) - curve.eval(x)) / eps;
                assert!(
                    (d_left - d_right).abs() < 1.0e-3 * delta_rcu,
                    "{name}: salto C1 en x={x}: {d_left} vs {d_right}"
                );
            }
        }
    }

    #[test]
    fn stanitz_radius_scales_with_blade_count_and_beta2() {
        let r_st_6 = stanitz_radius(0.10, 25.0_f64.to_radians(), 6);
        let r_st_12 = stanitz_radius(0.10, 25.0_f64.to_radians(), 12);
        assert!(r_st_6 > 0.05 && r_st_6 < 0.10);
        assert!(r_st_12 > r_st_6, "más álabes retrasan el radio de Stanitz");
    }
}
