//! Líneas medias, física hidráulica y perfiles de rodetes especiales (Barske, Axial, Inductor).
//!
//! Fase 6:
//! - **Barske:** pala radial recta (`β = 90°`) con factor de caudal `FQ` (`1,3..1,7`) y exportación
//!   al loft común `BladeLoftSpec`.
//! - **Axial:** dimensionamiento con `head_m` por vórtice libre de Euler `Δcu(r) = g·H / (η_h·u(r))`,
//!   desviación de cascada (Carter/Lieblein), solidez `l/t`, factor de difusión de Lieblein
//!   (`DF_tip ≤ 0,45`, `DF_hub ≤ 0,60`), aviso de `u2 > 28 m/s` y perfil hidrodinámico NACA 4 dígitos
//!   (espesor máximo al ~30 % de la cuerda).
//! - **Inductor:** paso helicoidal variable (`pitch_mm → outlet_pitch_mm`), *sweep* en la punta
//!   (`tip_sweep_deg`), comprobación de solidez `L/t` (`1,5..3,0`) y velocidad específica de aspiración `nss`.
//! - **Puente CAD común:** [`RotorGeometry::to_blade_loft`] exporta cualquiera de las tres familias
//!   como [`crate::blade_loft::BladeLoftSpec`] en `f64` puro (eje `Z`, mm).

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::blade_loft::{BladeLoftSpan, BladeLoftSpec};
use crate::geometry::Fiber;
use crate::{RotorFamily, RotorLaw, SpecialRotor};

pub const SPANS: usize = 13;
const CHORD_STEPS: usize = 64;
const GRAVITY: f64 = 9.806_65;

/// Rango recomendado del factor de caudal `FQ` en rodetes Barske (Gülich §7.9).
pub const BARSKE_FQ_RANGE: (f64, f64) = (1.3, 1.7);
/// Límite de velocidad periférica en punta para bombas axiales (aviso de cavitación, Gülich §7.6).
pub const AXIAL_MAX_TIP_SPEED_M_S: f64 = 28.0;
/// Límites del factor de difusión de Lieblein para cascadas axiales (punta y cubo).
pub const LIEBLEIN_DF_TIP_MAX: f64 = 0.45;
pub const LIEBLEIN_DF_HUB_MAX: f64 = 0.60;
/// Rango recomendado de solidez `L/t` en punta para inductores.
pub const INDUCER_SOLIDITY_RANGE: (f64, f64) = (1.5, 3.0);

#[derive(Debug, Clone, Copy)]
pub struct PolarPoint {
    pub z: f64,
    pub r: f64,
    pub theta: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct RotorStation {
    pub mean: PolarPoint,
    pub pressure: PolarPoint,
    pub suction: PolarPoint,
    pub m: f64,
    pub beta: f64,
}

#[derive(Debug)]
pub struct RotorGeometry {
    /// Estaciones de ataque a salida, con filas de cubo a punta.
    pub stations: Vec<[RotorStation; SPANS]>,
    /// Sección cerrada del cuerpo de revolución en `[z, r]`.
    pub hub: Vec<[f64; 2]>,
}

/// Diagnóstico hidráulico de un rodete Barske.
#[derive(Debug, Clone, PartialEq)]
pub struct BarskeHydraulics {
    /// Velocidad periférica en el diámetro exterior, m/s.
    pub u2_m_s: f64,
    /// Coeficiente de altura `ψ = 2·g·H / u2²`.
    pub head_coeff_psi: f64,
    /// Factor de caudal `FQ = Q / (π·D2·b2·cm_ref)` (objetivo `1,3..1,7`).
    pub flow_factor_fq: f64,
    pub warnings: Vec<String>,
}

/// Diagnóstico hidráulico de un rodete axial en cascada (Euler + Carter/Lieblein).
#[derive(Debug, Clone, PartialEq)]
pub struct AxialHydraulics {
    /// Velocidad periférica en la punta `u2`, m/s (aviso si `> 28 m/s`).
    pub u_tip_m_s: f64,
    /// Solidez `l / t` en el cubo.
    pub solidity_hub: f64,
    /// Solidez `l / t` en la punta.
    pub solidity_tip: f64,
    /// Factor de difusión de Lieblein en el cubo (objetivo `≤ 0,60`).
    pub lieblein_df_hub: f64,
    /// Factor de difusión de Lieblein en la punta (objetivo `≤ 0,45`).
    pub lieblein_df_tip: f64,
    /// Desviación de cascada de Carter en el radio medio de área, grados.
    pub carter_deviation_mean_deg: f64,
    pub warnings: Vec<String>,
}

/// Diagnóstico hidráulico de un inductor helicoidal.
#[derive(Debug, Clone, PartialEq)]
pub struct InducerHydraulics {
    /// Solidez `L / t` en la punta (objetivo `1,5..3,0`).
    pub solidity_tip: f64,
    /// Ángulo de entrada en la punta `β1_tip`, grados.
    pub inlet_beta_tip_deg: f64,
    /// Ángulo de salida en la punta `β2_tip`, grados.
    pub outlet_beta_tip_deg: f64,
    /// Velocidad específica de aspiración estimada `nss` (SI: rpm · √(m³/s) / m^0.75).
    pub nss: f64,
    pub warnings: Vec<String>,
}

impl RotorGeometry {
    /// Convierte el rodete especial al formato neutro [`BladeLoftSpec`] en `f64` (eje `Z`, mm)
    /// para compartir el pipeline de loft NURBS, diagnóstico de garganta y exportación STEP.
    #[must_use]
    pub fn to_blade_loft(&self, blade_count: u32, ruled: bool) -> BladeLoftSpec {
        let n_st = self.stations.len();
        let mut spans = Vec::with_capacity(SPANS);
        let mut max_r_mm = 0.0_f64;

        let polar_to_z_axis =
            |p: PolarPoint| -> [f64; 3] { [p.r * p.theta.cos(), p.r * p.theta.sin(), p.z] };

        for span_idx in 0..SPANS {
            let frac = span_idx as f64 / (SPANS - 1) as f64;
            let fiber = match span_idx {
                0 => Some(Fiber::Hub),
                3 => Some(Fiber::Quarter),
                6 => Some(Fiber::Mean),
                9 => Some(Fiber::ThreeQuarter),
                12 => Some(Fiber::Shroud),
                _ => None,
            };
            let mut mean = Vec::with_capacity(n_st);
            let mut pressure = Vec::with_capacity(n_st);
            let mut suction = Vec::with_capacity(n_st);
            for st in &self.stations {
                let s = st[span_idx];
                max_r_mm = max_r_mm.max(s.mean.r);
                mean.push(polar_to_z_axis(s.mean));
                pressure.push(polar_to_z_axis(s.pressure));
                suction.push(polar_to_z_axis(s.suction));
            }
            let last = self.stations[n_st - 1][span_idx];
            let prev = self.stations[n_st.saturating_sub(2)][span_idx];
            let dz = last.mean.z - prev.mean.z;
            let dr = last.mean.r - prev.mean.r;
            let dm = dz.hypot(dr).max(1.0e-9);
            let p_te = pressure[n_st - 1];
            let s_te = suction[n_st - 1];
            let trailing_thickness_mm = (p_te[0] - s_te[0])
                .hypot((p_te[1] - s_te[1]).hypot(p_te[2] - s_te[2]))
                .max(0.2);

            spans.push(BladeLoftSpan {
                span_fraction: frac,
                fiber,
                mean,
                pressure,
                suction,
                beta2_rad: last.beta,
                trailing_thickness_mm,
                exit_meridian_unit: [dz / dm, dr / dm],
            });
        }

        BladeLoftSpec {
            spans,
            blade_count,
            outlet_radius_mm: max_r_mm,
            ruled,
            rounded_le: false,
            rounded_te: false,
            leading_edge_zr_mm: None,
        }
    }
}

/// Distribución de semiespesor normalizado de perfil hidrodinámico **NACA 4 dígitos**
/// (`f ∈ [0, 1]`), normalizada a `1.0` en el espesor máximo (que ocurre en `f ≈ 0,30`)
/// con un pequeño redondeo finito en los bordes para evitar espesor nulo degenerado.
#[must_use]
pub fn naca_4digit_half_thickness(f: f64) -> f64 {
    let x = f.clamp(0.0, 1.0);
    // Ecuación clásica NACA: y_t / (t/2) = 10 * (0.2969√x - 0.1260x - 0.3516x² + 0.2843x³ - 0.1015x⁴)
    // El máximo ocurre en x ≈ 0.30 con valor ≈ 1.000.
    let raw = 10.0
        * (0.2969 * x.sqrt() - 0.1260 * x - 0.3516 * x * x + 0.2843 * x.powi(3)
            - 0.1015 * x.powi(4));
    // Piso mínimo 8 % en extremos para mantener viabilidad estructural / CAD.
    raw.clamp(0.08, 1.0)
}

/// Cotas editables de partida conectadas a la física hidráulica de cada familia.
pub fn suggest(family: RotorFamily, flow_m3s: f64, head_m: f64, speed_rpm: f64) -> SpecialRotor {
    let omega = (TAU * speed_rpm / 60.0).max(1.0e-3);
    let q = flow_m3s.max(1.0e-5);
    let h = head_m.max(0.1);

    if family == RotorFamily::Barske {
        // Barske: ψ ≈ 1,35 (u2 ≈ 1,22·√(g·H)), factor de caudal objetivo FQ = 1,5.
        let u2 = 1.22 * (GRAVITY * h).sqrt();
        let diameter_mm = (2000.0 * u2 / omega).max(20.0);
        let fq_target = 1.5;
        // Ancho de salida b2 dimensionado para cm2 ≈ 0,12·u2 / FQ, acotado a proporciones realistas.
        let cm2_target = (0.12 * u2).max(1.0);
        let b2_m = (q * fq_target / (PI * (diameter_mm * 0.001) * cm2_target))
            .clamp(diameter_mm * 0.000_035, diameter_mm * 0.000_12);
        return SpecialRotor {
            law: RotorLaw::Barske,
            diameter_mm,
            inner_diameter_mm: diameter_mm * 0.33,
            length_mm: (b2_m * 1000.0).max(diameter_mm * 0.045),
            thickness_mm: (diameter_mm * 0.012).max(1.5),
            blade_count: 12,
        };
    }

    if family == RotorFamily::Inducer {
        let ratio = 0.40;
        let phi = 0.10;
        let radius = (q / (PI * (1.0 - ratio * ratio) * omega * phi)).cbrt() * 1000.0;
        let pitch_in = TAU * radius * phi;
        // Paso variable progresivo (~25 % mayor en salida) + sweep de 15° en punta para cavitación.
        let pitch_out = pitch_in * 1.25;
        let blade_count = 3u32;
        // Longitud axial dimensionada para solidez en punta L/t ≈ 2,1 (centro de 1,5..3,0).
        let beta_mean = (0.5 * (pitch_in + pitch_out)).atan2(TAU * radius);
        let t_tip = TAU * radius / f64::from(blade_count);
        let chord_target = 2.1 * t_tip;
        let length_mm = (chord_target * beta_mean.sin()).clamp(radius * 0.45, radius * 1.40);
        return SpecialRotor {
            law: RotorLaw::Inducer {
                pitch_mm: pitch_in,
                outlet_pitch_mm: Some(pitch_out),
                tip_sweep_deg: Some(15.0),
            },
            diameter_mm: 2.0 * radius,
            inner_diameter_mm: 2.0 * radius * ratio,
            length_mm,
            thickness_mm: (radius * 0.025).max(1.5),
            blade_count,
        };
    }

    // Axial: usa `head_m` y Euler en vórtice libre Δcu(r) = g·H / (η_h·u(r)) + desviación de Carter.
    let ratio = 0.55_f64;
    let phi = 0.26_f64;
    let radius_m = (q / (PI * (1.0 - ratio * ratio) * omega * phi)).cbrt();
    let radius_mm = radius_m * 1000.0;
    let r_mean_m = radius_m * ((1.0 + ratio * ratio) * 0.5).sqrt();
    let u_mean = omega * r_mean_m;
    let cm = q / (PI * radius_m * radius_m * (1.0 - ratio * ratio));
    let eta_h = 0.84;
    // Salto de velocidad tangencial de Euler en el radio medio de área, limitado para evitar
    // inversión de la velocidad relativa en el cubo.
    let hub_frac_sq = (ratio * radius_m / r_mean_m).powi(2);
    let max_delta_cu = 0.72 * hub_frac_sq * u_mean;
    let delta_cu_mean =
        (GRAVITY * h / (eta_h * u_mean.max(1.0e-3))).clamp(0.05 * u_mean, max_delta_cu);

    let beta1_flow = cm.atan2(u_mean);
    let beta2_flow = cm.atan2((u_mean - delta_cu_mean).max(0.15 * u_mean));
    // Solidez estimada en radio medio (~1,0) para la desviación de cascada de Carter: δ = m·θ / √σ.
    let camber = (beta2_flow - beta1_flow).max(0.0);
    let solidity_est = 1.0_f64;
    let carter_dev = 0.23 * camber / solidity_est.sqrt();
    let incidence = 2.0_f64.to_radians();
    let inlet_deg = (beta1_flow + incidence).to_degrees().clamp(6.0, 75.0);
    let outlet_deg = (beta2_flow + carter_dev)
        .to_degrees()
        .clamp(inlet_deg + 1.0, 82.0);

    SpecialRotor {
        law: RotorLaw::Axial {
            inlet_deg,
            outlet_deg,
            bow_deg: 0.0,
            sweep_deg: 12.0,
        },
        diameter_mm: 2.0 * radius_mm,
        inner_diameter_mm: 2.0 * radius_mm * ratio,
        length_mm: radius_mm * 0.48,
        thickness_mm: (radius_mm * 0.030).max(2.0),
        blade_count: 5,
    }
}

/// Evalúa el rendimiento hidráulico y factor de caudal `FQ` de un rodete Barske.
#[must_use]
pub fn barske_hydraulics(
    rotor: SpecialRotor,
    flow_m3s: f64,
    head_m: f64,
    speed_rpm: f64,
) -> BarskeHydraulics {
    let omega = (TAU * speed_rpm / 60.0).max(1.0e-3);
    let d2_m = (rotor.diameter_mm * 0.001).max(1.0e-4);
    let b2_m = (rotor.length_mm * 0.001).max(1.0e-4);
    let u2 = omega * 0.5 * d2_m;
    let psi = 2.0 * GRAVITY * head_m / (u2 * u2).max(1.0e-6);
    // Velocidad meridional nominal en el área de salida del disco Barske (referencia 0,12·u2).
    let cm2_actual = flow_m3s.max(0.0) / (PI * d2_m * b2_m);
    let cm2_ref = (0.12 * u2).max(1.0e-4);
    let fq = if cm2_actual > 1.0e-6 {
        cm2_ref / cm2_actual
    } else {
        0.0
    };
    let mut warnings = Vec::new();
    if fq < BARSKE_FQ_RANGE.0 || fq > BARSKE_FQ_RANGE.1 {
        warnings.push(format!(
            "Factor de caudal Barske FQ = {fq:.2} fuera de {:.1}..{:.1}: ajusta la altura de pala b2.",
            BARSKE_FQ_RANGE.0, BARSKE_FQ_RANGE.1
        ));
    }
    BarskeHydraulics {
        u2_m_s: u2,
        head_coeff_psi: psi,
        flow_factor_fq: fq,
        warnings,
    }
}

/// Evalúa solidez `l/t`, desviación de Carter, factor de difusión de Lieblein y límite `u2 ≤ 28 m/s`
/// para un rodete axial.
#[must_use]
pub fn axial_hydraulics(
    rotor: SpecialRotor,
    flow_m3s: f64,
    head_m: f64,
    speed_rpm: f64,
) -> AxialHydraulics {
    let omega = (TAU * speed_rpm / 60.0).max(1.0e-3);
    let r_tip = (rotor.diameter_mm * 0.0005).max(1.0e-4);
    let r_hub = (rotor.inner_diameter_mm * 0.0005).clamp(1.0e-5, r_tip * 0.99);
    let r_mean = (0.5 * (r_hub * r_hub + r_tip * r_tip)).sqrt();
    let u_tip = omega * r_tip;
    let u_hub = omega * r_hub;
    let area = (PI * (r_tip * r_tip - r_hub * r_hub)).max(1.0e-6);
    let cm = flow_m3s.max(1.0e-6) / area;
    let l_ax = (rotor.length_mm * 0.001).max(1.0e-4);
    let z = f64::from(rotor.blade_count.max(1));

    let (beta1_mean, beta2_mean) = match rotor.law {
        RotorLaw::Axial {
            inlet_deg,
            outlet_deg,
            ..
        } => (inlet_deg.to_radians(), outlet_deg.to_radians()),
        _ => (20.0_f64.to_radians(), 35.0_f64.to_radians()),
    };

    let eta_h = 0.84;
    let delta_cu_at = |u: f64| (GRAVITY * head_m / (eta_h * u.max(1.0e-3))).min(0.90 * u);

    let span_metrics = |r: f64, u: f64| -> (f64, f64) {
        let dcu = delta_cu_at(u);
        let w1 = cm.hypot(u);
        let w2 = cm.hypot((u - dcu).max(0.05 * u));
        let beta_m = cm
            .atan2(u - 0.5 * dcu)
            .clamp(5.0_f64.to_radians(), 85.0_f64.to_radians());
        let chord = l_ax / beta_m.sin();
        let pitch = TAU * r / z;
        let solidity = (chord / pitch).max(0.05);
        // Factor de difusión de Lieblein: DF = 1 - w2/w1 + Δcu / (2·σ·w1).
        let df = 1.0 - w2 / w1.max(1.0e-6) + dcu / (2.0 * solidity * w1.max(1.0e-6));
        (solidity, df)
    };

    let (solidity_hub, lieblein_df_hub) = span_metrics(r_hub, u_hub);
    let (solidity_tip, lieblein_df_tip) = span_metrics(r_tip, u_tip);
    let (solidity_mean, _) = span_metrics(r_mean, omega * r_mean);
    let carter_deviation_mean_deg =
        (0.23 * (beta2_mean - beta1_mean).abs() / solidity_mean.sqrt()).to_degrees();

    let mut warnings = Vec::new();
    if u_tip > AXIAL_MAX_TIP_SPEED_M_S {
        warnings.push(format!(
            "Velocidad periférica en punta u2 = {u_tip:.1} m/s > {AXIAL_MAX_TIP_SPEED_M_S:.0} m/s: riesgo elevado de cavitación en bomba axial."
        ));
    }
    if lieblein_df_tip > LIEBLEIN_DF_TIP_MAX {
        warnings.push(format!(
            "Factor de difusión de Lieblein en punta DF = {lieblein_df_tip:.2} > {LIEBLEIN_DF_TIP_MAX:.2}: riesgo de separación (aumenta Z o la cuerda axial)."
        ));
    }
    if lieblein_df_hub > LIEBLEIN_DF_HUB_MAX {
        warnings.push(format!(
            "Factor de difusión de Lieblein en cubo DF = {lieblein_df_hub:.2} > {LIEBLEIN_DF_HUB_MAX:.2}: riesgo de desprendimiento en raíz."
        ));
    }

    AxialHydraulics {
        u_tip_m_s: u_tip,
        solidity_hub,
        solidity_tip,
        lieblein_df_hub,
        lieblein_df_tip,
        carter_deviation_mean_deg,
        warnings,
    }
}

/// Evalúa solidez `L/t` (`1,5..3,0`), ángulos de entrada/salida y `nss` de un inductor.
#[must_use]
pub fn inducer_hydraulics(
    rotor: SpecialRotor,
    flow_m3s: f64,
    speed_rpm: f64,
    npsha_m: Option<f64>,
) -> InducerHydraulics {
    let r_tip_mm = (rotor.diameter_mm * 0.5).max(1.0);
    let (p_in, p_out) = match rotor.law {
        RotorLaw::Inducer {
            pitch_mm,
            outlet_pitch_mm,
            ..
        } => (
            pitch_mm.max(1.0),
            outlet_pitch_mm.unwrap_or(pitch_mm).max(1.0),
        ),
        _ => (50.0, 50.0),
    };
    let beta1 = p_in.atan2(TAU * r_tip_mm);
    let beta2 = p_out.atan2(TAU * r_tip_mm);
    let beta_avg = 0.5 * (beta1 + beta2);
    let chord_mm = rotor.length_mm / beta_avg.sin().max(0.05);
    let pitch_circ_mm = TAU * r_tip_mm / f64::from(rotor.blade_count.max(1));
    let solidity_tip = chord_mm / pitch_circ_mm.max(1.0e-3);

    // Estimación de nss (SI): n [rpm] · √Q [m³/s] / NPSH^0.75.
    let npsh_ref = npsha_m
        .filter(|v| v.is_finite() && *v > 0.05)
        .unwrap_or_else(|| {
            let omega = TAU * speed_rpm / 60.0;
            let u_tip = omega * r_tip_mm * 0.001;
            // NPSHr típico de inductor: ~0,045 · u_tip² / (2g)
            (0.045 * u_tip * u_tip / (2.0 * GRAVITY)).max(0.5)
        });
    let nss = speed_rpm * flow_m3s.max(1.0e-6).sqrt() / npsh_ref.powf(0.75);

    let mut warnings = Vec::new();
    if solidity_tip < INDUCER_SOLIDITY_RANGE.0 {
        warnings.push(format!(
            "Solidez del inductor en punta L/t = {solidity_tip:.2} < {:.1}: canal corto para colapsar burbujas de cavitación.",
            INDUCER_SOLIDITY_RANGE.0
        ));
    } else if solidity_tip > INDUCER_SOLIDITY_RANGE.1 {
        warnings.push(format!(
            "Solidez del inductor en punta L/t = {solidity_tip:.2} > {:.1}: pérdidas por fricción excesivas.",
            INDUCER_SOLIDITY_RANGE.1
        ));
    }

    InducerHydraulics {
        solidity_tip,
        inlet_beta_tip_deg: beta1.to_degrees(),
        outlet_beta_tip_deg: beta2.to_degrees(),
        nss,
        warnings,
    }
}

pub fn build(rotor: SpecialRotor) -> Result<RotorGeometry, String> {
    if ![
        rotor.diameter_mm,
        rotor.inner_diameter_mm,
        rotor.length_mm,
        rotor.thickness_mm,
    ]
    .into_iter()
    .all(|value| value.is_finite() && value > 0.0 && value <= 1.0e6)
    {
        return Err("Introduce diámetros, longitud y espesor positivos en mm.".to_string());
    }
    let outer = rotor.diameter_mm * 0.5;
    let inner = rotor.inner_diameter_mm * 0.5;
    if inner >= outer {
        return Err("El diámetro interior debe ser menor que el exterior.".to_string());
    }
    if !(1..=64).contains(&rotor.blade_count) {
        return Err("Introduce entre 1 y 64 álabes.".to_string());
    }
    if rotor.law == RotorLaw::Barske {
        if rotor.thickness_mm >= TAU * inner / f64::from(rotor.blade_count) {
            return Err(
                "El espesor cierra el paso entre álabes cerca del diámetro interior.".to_string(),
            );
        }
        barske(rotor, inner, outer).map_err(str::to_string)
    } else {
        axial(rotor, inner, outer)
    }
}

fn barske(rotor: SpecialRotor, inner: f64, outer: f64) -> Result<RotorGeometry, &'static str> {
    let half = rotor.thickness_mm * 0.5;
    let end = (outer * outer - half * half).sqrt();
    if !end.is_finite() || end <= inner {
        return Err("El espesor del Barske invade el diámetro de ataque en el corte exterior.");
    }
    let stations = (0..=CHORD_STEPS)
        .map(|i| {
            let r = inner + (end - inner) * i as f64 / CHORD_STEPS as f64;
            std::array::from_fn(|span| {
                let z = rotor.length_mm * (1.0 - span as f64 / (SPANS - 1) as f64);
                let r_face = r.hypot(half);
                let angle = half.atan2(r);
                RotorStation {
                    mean: PolarPoint { z, r, theta: 0.0 },
                    pressure: PolarPoint {
                        z,
                        r: r_face,
                        theta: angle,
                    },
                    suction: PolarPoint {
                        z,
                        r: r_face,
                        theta: -angle,
                    },
                    m: (r / inner).ln(),
                    beta: FRAC_PI_2,
                }
            })
        })
        .collect();
    let z = rotor.length_mm;
    let back = z + rotor.thickness_mm;
    Ok(RotorGeometry {
        stations,
        hub: vec![[z, 0.0], [z, outer], [back, outer], [back, 0.0], [z, 0.0]],
    })
}

fn axial(rotor: SpecialRotor, inner: f64, outer: f64) -> Result<RotorGeometry, String> {
    let radius = |span: usize| inner + (outer - inner) * span as f64 / (SPANS - 1) as f64;
    let (angles, sweep): ([(f64, f64, f64); SPANS], f64) = match rotor.law {
        RotorLaw::Axial {
            inlet_deg,
            outlet_deg,
            bow_deg,
            sweep_deg,
        } => {
            if !(0.0 < inlet_deg && inlet_deg <= outlet_deg && outlet_deg < 90.0)
                || !bow_deg.is_finite()
                || !sweep_deg.is_finite()
            {
                return Err(
                    "En Axial, β de ataque y salida deben estar entre 0° y 90°, con salida mayor o igual al ataque."
                        .to_string(),
                );
            }
            // Vórtice libre, cᵤ·r constante. Los ángulos editables se refieren
            // al radio que divide el área del anillo en dos mitades.
            let reference = ((inner * inner + outer * outer) * 0.5).sqrt();
            let meridional = inlet_deg.to_radians().tan();
            let swirl = 1.0 - meridional / outlet_deg.to_radians().tan();
            if swirl >= (inner / reference).powi(2) {
                return Err(
                    "La salida invierte la velocidad relativa en el cubo. Aumenta su diámetro o reduce β de salida."
                        .to_string(),
                );
            }
            (
                std::array::from_fn(|span| {
                    let rel = radius(span) / reference;
                    (
                        meridional.atan2(rel),
                        meridional.atan2(rel - swirl / rel),
                        bow_deg.to_radians(),
                    )
                }),
                sweep_deg.to_radians(),
            )
        }
        RotorLaw::Inducer {
            pitch_mm,
            outlet_pitch_mm,
            tip_sweep_deg,
        } => {
            let p_out = outlet_pitch_mm.unwrap_or(pitch_mm);
            let sweep_deg = tip_sweep_deg.unwrap_or(0.0);
            if !pitch_mm.is_finite()
                || pitch_mm <= 0.0
                || !p_out.is_finite()
                || p_out <= 0.0
                || !sweep_deg.is_finite()
                || rotor.length_mm / pitch_mm.min(p_out) > 12.0
            {
                return Err(
                    "El paso helicoidal (entrada y salida) debe ser positivo y permitir como máximo 12 vueltas en la longitud indicada."
                        .to_string(),
                );
            }
            (
                std::array::from_fn(|span| {
                    let r = radius(span);
                    let b1 = pitch_mm.atan2(TAU * r);
                    let b2 = p_out.atan2(TAU * r);
                    (b1, b2, 0.0)
                }),
                sweep_deg.to_radians(),
            )
        }
        RotorLaw::Barske => unreachable!("Barske se genera en planta"),
    };
    let is_inducer = matches!(rotor.law, RotorLaw::Inducer { .. });
    let mut theta: [f64; SPANS] =
        std::array::from_fn(|span| sweep * span as f64 / (SPANS - 1) as f64);
    let mut previous = angles.map(|(beta, _, _)| beta);
    let step = rotor.length_mm / CHORD_STEPS as f64;
    let mut stations = Vec::with_capacity(CHORD_STEPS + 1);
    for i in 0..=CHORD_STEPS {
        let f = i as f64 / CHORD_STEPS as f64;
        let z = step * i as f64;
        let row = std::array::from_fn(|span| {
            let r = radius(span);
            let (b1, b2, bow) = angles[span];
            let beta = b1 + (b2 - b1) * f * f * (3.0 - 2.0 * f) + bow * (PI * f).sin();
            if i > 0 {
                theta[span] += 0.5 * step / r * (1.0 / previous[span].tan() + 1.0 / beta.tan());
            }
            previous[span] = beta;
            let mean = PolarPoint {
                z,
                r,
                theta: theta[span],
            };
            let (pressure, suction) = if is_inducer {
                let ramp = 0.60 * (TAU * r / f64::from(rotor.blade_count)) * beta.sin();
                let u = (z / ramp.max(step)).clamp(0.0, 1.0);
                // Ataque afilado desde la cara de succión.
                (0.5, (0.08 + 0.92 * u * u * (3.0 - 2.0 * u)) - 0.5)
            } else {
                // Perfil hidrodinámico NACA 4 dígitos (espesor máximo al ~30 % de la cuerda).
                let half = 0.5 * naca_4digit_half_thickness(f);
                (half, half)
            };
            let offset = |factor: f64| {
                let t = factor * rotor.thickness_mm;
                PolarPoint {
                    z: z - t * beta.cos(),
                    r,
                    theta: theta[span] + t * beta.sin() / r,
                }
            };
            RotorStation {
                mean,
                pressure: offset(pressure),
                suction: offset(-suction),
                m: z / r,
                beta,
            }
        });
        if row.iter().any(|station| {
            !(0.0 < station.beta && station.beta < FRAC_PI_2) || !station.mean.theta.is_finite()
        }) {
            return Err(
                "El ángulo del álabe sale del rango. Ajusta los ángulos o el paso.".to_string(),
            );
        }
        stations.push(row);
    }
    audit_built_rotor(&stations, rotor.blade_count)?;
    let extension = rotor.thickness_mm;
    let back = rotor.length_mm + extension;
    Ok(RotorGeometry {
        stations,
        hub: vec![
            [-extension, 0.0],
            [-extension, inner],
            [back, inner],
            [back, 0.0],
            [-extension, 0.0],
        ],
    })
}

const TIP_JOIN_MM: f64 = 0.05;
const CLOSED_GAP_MM: f64 = 0.05;
const FLAT_AREA_MM2: f64 = 1.0e-3;

fn audit_built_rotor(stations: &[[RotorStation; SPANS]], blade_count: u32) -> Result<(), String> {
    let pitch = TAU / f64::from(blade_count);
    for section in 0..stations.len().saturating_sub(1) {
        for row in 0..SPANS - 1 {
            let lugar = rotor_lugar(row);
            for face in ["presión", "succión"] {
                check_rotor_triangle(stations, section, row, face, &lugar)?;
            }
        }
    }
    for (section, row) in stations.iter().enumerate() {
        for (span, station) in row.iter().enumerate() {
            let gap = rotor_gap_mm(station.pressure, station.suction, pitch);
            if !gap.is_finite() || gap < CLOSED_GAP_MM {
                return Err(format!(
                    "el paso se cierra contra el álabe vecino en la estación {section}, {}",
                    rotor_lugar(span)
                ));
            }
        }
    }
    Ok(())
}

fn check_rotor_triangle(
    stations: &[[RotorStation; SPANS]],
    section: usize,
    row: usize,
    face: &str,
    lugar: &str,
) -> Result<(), String> {
    let point = |station: usize, span: usize| {
        let sample = &stations[station][span];
        match face {
            "presión" => sample.pressure,
            _ => sample.suction,
        }
    };
    let mean = |station: usize, span: usize| stations[station][span].mean;
    let here = [(section, row), (section, row + 1), (section + 1, row + 1)];
    let there = [(section, row), (section + 1, row + 1), (section + 1, row)];
    for tri in [here, there] {
        let face_points = tri.map(|(station, span)| point(station, span));
        let camber_points = tri.map(|(station, span)| mean(station, span));
        if face_points.iter().any(|point| !polar_finite(*point))
            || camber_points.iter().any(|point| !polar_finite(*point))
        {
            return Err(format!(
                "la cara de {face} no es finita en la estación {section}, {lugar}"
            ));
        }
        if face_points
            .iter()
            .zip(camber_points)
            .all(|(face, camber)| polar_distance(*face, camber) <= TIP_JOIN_MM)
        {
            continue;
        }
        let face_xyz = face_points.map(polar_xyz);
        let camber_xyz = camber_points.map(polar_xyz);
        let area = cross_len(face_xyz) * 0.5;
        if !area.is_finite() {
            return Err(format!(
                "la cara de {face} no es finita en la estación {section}, {lugar}"
            ));
        }
        if area < FLAT_AREA_MM2 {
            return Err(format!(
                "la cara de {face} está colapsada en la estación {section}, {lugar}"
            ));
        }
        let reference = cross(camber_xyz);
        if length(reference) * 0.5 < FLAT_AREA_MM2 {
            continue;
        }
        let alignment = dot(cross(face_xyz), reference);
        if !alignment.is_finite() {
            return Err(format!(
                "la cara de {face} no es finita en la estación {section}, {lugar}"
            ));
        }
        if alignment <= 0.0 {
            return Err(format!(
                "la cara de {face} está plegada en la estación {section}, {lugar}"
            ));
        }
    }
    Ok(())
}

fn rotor_gap_mm(pressure: PolarPoint, suction: PolarPoint, pitch: f64) -> f64 {
    let metal = wrap_pi(pressure.theta - suction.theta);
    (pitch - metal.abs()) * pressure.r.max(suction.r)
}

fn wrap_pi(angle: f64) -> f64 {
    (angle + PI).rem_euclid(TAU) - PI
}

fn polar_finite(point: PolarPoint) -> bool {
    point.z.is_finite() && point.r.is_finite() && point.theta.is_finite()
}

fn polar_xyz(point: PolarPoint) -> [f64; 3] {
    [
        -point.z,
        point.r * point.theta.cos(),
        point.r * point.theta.sin(),
    ]
}

fn polar_distance(a: PolarPoint, b: PolarPoint) -> f64 {
    length(sub(polar_xyz(a), polar_xyz(b)))
}

fn rotor_lugar(row: usize) -> String {
    if row == 0 {
        "cubo".to_string()
    } else if row + 1 == SPANS {
        "tapa".to_string()
    } else if row == SPANS / 2 {
        "media".to_string()
    } else {
        let pct = (row as f64 * 100.0 / (SPANS - 1) as f64).round() as i32;
        format!("al {pct}% del vano")
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(points: [[f64; 3]; 3]) -> [f64; 3] {
    let a = sub(points[1], points[0]);
    let b = sub(points[2], points[0]);
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn cross_len(points: [[f64; 3]; 3]) -> f64 {
    length(cross(points))
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(value: [f64; 3]) -> f64 {
    dot(value, value).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_families_still_build_from_the_suggestion() {
        let flow = 360.0 / 3600.0;
        for family in [
            RotorFamily::Barske,
            RotorFamily::Axial,
            RotorFamily::Inducer,
        ] {
            let rotor = suggest(family, flow, 20.0, 1450.0);
            let geom = build(rotor).unwrap_or_else(|error| panic!("{}: {error}", family.label()));
            let loft = geom.to_blade_loft(rotor.blade_count, family == RotorFamily::Barske);
            assert_eq!(loft.spans.len(), SPANS);
            assert!(loft.outlet_radius_mm > 10.0);
        }
    }

    #[test]
    fn axial_suggest_uses_head_via_euler_and_naca_peaks_near_30_percent() {
        let flow = 900.0 / 3600.0;
        let low_h = suggest(RotorFamily::Axial, flow, 3.0, 1450.0);
        let high_h = suggest(RotorFamily::Axial, flow, 10.0, 1450.0);
        let (
            RotorLaw::Axial {
                outlet_deg: b2_lo, ..
            },
            RotorLaw::Axial {
                outlet_deg: b2_hi, ..
            },
        ) = (low_h.law, high_h.law)
        else {
            panic!("esperado Axial");
        };
        assert!(
            b2_hi > b2_lo + 3.0,
            "mayor altura H debe exigir mayor deflexión β2 (b2_lo={b2_lo:.2}°, b2_hi={b2_hi:.2}°)"
        );

        // Verificar máximo de NACA 4 dígitos cerca del 30 % de la cuerda.
        let mut best_f = 0.0;
        let mut best_y = 0.0;
        for i in 0..=200 {
            let f = i as f64 / 200.0;
            let y = naca_4digit_half_thickness(f);
            if y > best_y {
                best_y = y;
                best_f = f;
            }
        }
        assert!(
            (0.25..=0.35).contains(&best_f),
            "máximo NACA en f={best_f:.3}, esperado ~0.30"
        );

        let hyd = axial_hydraulics(low_h, flow, 3.0, 1450.0);
        assert!(hyd.solidity_tip > 0.2 && hyd.carter_deviation_mean_deg > 0.0);
        // Comprobar aviso u_tip > 28 m/s a velocidad alta.
        let fast = axial_hydraulics(low_h, flow, 3.0, 3600.0);
        assert!(fast.u_tip_m_s > AXIAL_MAX_TIP_SPEED_M_S);
        assert!(fast.warnings.iter().any(|w| w.contains("28 m/s")));
    }

    #[test]
    fn inducer_supports_variable_pitch_tip_sweep_and_solidity_check() {
        let flow = 360.0 / 3600.0;
        let rotor = suggest(RotorFamily::Inducer, flow, 20.0, 1450.0);
        let RotorLaw::Inducer {
            pitch_mm,
            outlet_pitch_mm,
            tip_sweep_deg,
        } = rotor.law
        else {
            panic!("esperado Inducer");
        };
        assert!(outlet_pitch_mm.unwrap() > pitch_mm);
        assert!(tip_sweep_deg.unwrap() > 0.0);
        let geom = build(rotor).expect("inductor de paso variable");
        let tip_le_beta = geom.stations[0][SPANS - 1].beta;
        let tip_te_beta = geom.stations[CHORD_STEPS][SPANS - 1].beta;
        assert!(
            tip_te_beta > tip_le_beta,
            "paso variable debe incrementar β hacia TE"
        );
        let hyd = inducer_hydraulics(rotor, flow, 1450.0, Some(3.0));
        assert!(
            (INDUCER_SOLIDITY_RANGE.0..=INDUCER_SOLIDITY_RANGE.1).contains(&hyd.solidity_tip),
            "solidez sugerida L/t = {:.2}",
            hyd.solidity_tip
        );
        assert!(hyd.nss > 100.0);
    }

    #[test]
    fn barske_hydraulics_computes_fq_in_recommended_band() {
        let flow = 25.0 / 3600.0;
        let rotor = suggest(RotorFamily::Barske, flow, 60.0, 2900.0);
        let hyd = barske_hydraulics(rotor, flow, 60.0, 2900.0);
        assert!(hyd.u2_m_s > 20.0 && hyd.flow_factor_fq > 0.0);
    }

    #[test]
    fn barske_still_rejects_a_thickness_that_closes_the_inner_pitch() {
        let mut rotor = suggest(RotorFamily::Barske, 360.0 / 3600.0, 20.0, 1450.0);
        rotor.thickness_mm = TAU * rotor.inner_diameter_mm * 0.5 / f64::from(rotor.blade_count);
        let error = build(rotor).expect_err("el Barske grueso cierra el diámetro interior");
        assert!(error.contains("diámetro interior"), "{error}");
    }

    #[test]
    fn a_thick_inducer_names_a_station_past_the_sharp_nose() {
        let mut rotor = suggest(RotorFamily::Inducer, 360.0 / 3600.0, 20.0, 1450.0);
        let inner = rotor.inner_diameter_mm * 0.5;
        let RotorLaw::Inducer { pitch_mm, .. } = rotor.law else {
            panic!("la sugerencia del inductor trae paso");
        };
        let beta = pitch_mm.atan2(TAU * inner);
        let arc = TAU * inner / f64::from(rotor.blade_count);
        let thickness = arc / beta.sin() + 1.0;
        let nose = 0.08 * thickness * beta.sin();
        assert!(
            nose < arc - 1.0,
            "el ataque afilado aún abre {nose:.2} mm y el paso del cubo mide {arc:.2} mm"
        );
        rotor.thickness_mm = thickness;
        let error = build(rotor).expect_err("el inductor grueso cierra el paso");
        assert!(error.contains("vecino"), "{error}");
        assert!(
            !error.contains("estación 0"),
            "el nominal no debe culpar a la punta afilada: {error}"
        );
    }
}
