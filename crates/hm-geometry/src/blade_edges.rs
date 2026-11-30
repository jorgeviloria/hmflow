//! Perfiles del borde en el plano desarrollado de una fibra del álabe.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeShape {
    #[default]
    Blunt,
    Ellipse,
    Bezier,
    Linear,
    FiledSuction,
    FiledPressure,
}

impl EdgeShape {
    pub fn filed(self) -> bool {
        matches!(self, Self::FiledSuction | Self::FiledPressure)
    }

    pub fn rounded(self) -> bool {
        matches!(self, Self::Ellipse | Self::Bezier | Self::Linear)
    }
}

/// Relación por defecto `longitud_nariz / espesor` en el borde de ataque.
///
/// En impulsores radiales de cuerda larga (250–400 mm), usar 10 % de la cuerda
/// produce narices de 25–40 mm; acotar a `3.5 × e` (Gülich §7.2.4, limitado a
/// `[2 %, hub_length]` de la cuerda) evita narices sobredimensionadas y mantiene
/// las caras libres de pliegues incluso en álabes 2D verticales.
pub const DEFAULT_LEADING_LENGTH_RATIO: f64 = 3.5;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EdgeProfile {
    pub shape: EdgeShape,
    pub uniform: bool,
    pub symmetric: bool,
    /// Longitud de transición como fracción del desarrollo local (techo cuando `thickness_ratio` está activo).
    pub hub_length: f64,
    pub shroud_length: f64,
    /// Relación opcional `longitud_nariz / espesor` (ej. `2.5`). Si es `Some(k)`,
    /// la longitud efectiva es `(k * e).clamp(0.02 * chord, length(chord, span))`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_ratio: Option<f64>,
    /// Desplazamiento normal de la punta, en fracciones del semiespesor.
    pub bias: f64,
    pub shroud_bias: f64,
    /// Redondeo para Lineal y altura de la manija junto a la punta para Bézier.
    pub roundness: f64,
    pub shroud_roundness: f64,
    /// Espesor final del limado, como fracción del espesor nominal en D₂.
    pub hub_end_fraction: f64,
    pub shroud_end_fraction: f64,
    /// En salida recta, recorta las caras en la superficie meridional.
    pub meridional_cutoff: bool,
}

impl Default for EdgeProfile {
    fn default() -> Self {
        Self {
            shape: EdgeShape::Blunt,
            uniform: true,
            symmetric: true,
            hub_length: 0.10,
            shroud_length: 0.10,
            thickness_ratio: None,
            bias: 0.0,
            shroud_bias: 0.0,
            roundness: 0.5,
            shroud_roundness: 0.5,
            hub_end_fraction: 0.5,
            shroud_end_fraction: 0.5,
            meridional_cutoff: false,
        }
    }
}

impl EdgeProfile {
    pub fn valid(self) -> bool {
        [self.hub_length, self.shroud_length]
            .into_iter()
            .all(|length| (0.02..=0.20).contains(&length))
            && self
                .thickness_ratio
                .is_none_or(|ratio| ratio.is_finite() && (0.5..=10.0).contains(&ratio))
            && [self.bias, self.shroud_bias]
                .into_iter()
                .all(|value| (-0.8..=0.8).contains(&value))
            && [self.roundness, self.shroud_roundness]
                .into_iter()
                .all(|value| (0.10..=0.85).contains(&value))
            && [self.hub_end_fraction, self.shroud_end_fraction]
                .into_iter()
                .all(|value| (0.10..=1.0).contains(&value))
    }

    pub fn length(self, chord: f64, span: f64) -> f64 {
        self.span_value(self.hub_length, self.shroud_length, span) * chord
    }

    /// Longitud efectiva de transición teniendo en cuenta `thickness_ratio` si está definido.
    pub fn effective_length(self, chord: f64, span: f64, ref_thickness: f64) -> f64 {
        let base = self.length(chord, span);
        if chord <= 0.0 || base <= 0.0 {
            return base;
        }
        match self.thickness_ratio {
            Some(ratio) if ratio.is_finite() && ratio > 0.0 && ref_thickness > 0.0 => {
                let min_len = (0.02 * chord).min(base);
                (ratio * ref_thickness).clamp(min_len, base)
            }
            _ => base,
        }
    }

    pub fn rounding_length(self, chord: f64, span: f64) -> f64 {
        match self.shape {
            EdgeShape::Blunt | EdgeShape::FiledPressure | EdgeShape::FiledSuction => 0.0,
            EdgeShape::Linear => {
                self.length(chord, span)
                    * self.span_value(self.roundness, self.shroud_roundness, span)
            }
            EdgeShape::Ellipse | EdgeShape::Bezier => self.length(chord, span),
        }
    }

    fn span_value(self, hub: f64, shroud: f64, span: f64) -> f64 {
        if self.uniform {
            hub
        } else {
            hub + span * (shroud - hub)
        }
    }

    /// Desplazamientos firmados de presión y succión con espesor nominal constante.
    pub fn offsets(self, distance: f64, chord: f64, span: f64, thickness: f64) -> [f64; 2] {
        self.offsets_with_tip(distance, chord, span, [thickness; 2])
    }

    /// Desplazamientos con el espesor local y el nominal en la punta.
    ///
    /// En perfiles redondeados asimétricos (`symmetric = false`), presión y succión
    /// se parametrizan independientemente desde la punta desplazada `y_tip = bias · half`,
    /// garantizando monotonía hacia el cuerpo y ausencia de abultamiento (*overshoot*).
    /// En `EdgeShape::Linear`, la nariz es un arco circular verdadero en coordenadas
    /// físicas `(s, y)` seguido de una recta tangente y un filete circular `G1` en `x = 1`.
    pub fn offsets_with_tip(
        self,
        distance: f64,
        chord: f64,
        span: f64,
        [thickness, end]: [f64; 2],
    ) -> [f64; 2] {
        if self.shape == EdgeShape::Blunt || chord <= 0.0 {
            return [0.5 * thickness, -0.5 * thickness];
        }
        let edge_len = self.effective_length(chord, span, thickness);
        if edge_len <= 0.0 {
            return [0.5 * thickness, -0.5 * thickness];
        }
        let s = distance.clamp(0.0, edge_len);
        let x = (s / edge_len).clamp(0.0, 1.0);
        let half = 0.5 * thickness;
        if self.shape.filed() {
            let fraction = self.span_value(self.hub_end_fraction, self.shroud_end_fraction, span);
            let removed = (1.0 - fraction) * end * (1.0 - x);
            return match self.shape {
                EdgeShape::FiledSuction => [half, -half + removed],
                _ => [half - removed, -half],
            };
        }
        let rounding = self.span_value(self.roundness, self.shroud_roundness, span);
        let bias = if self.symmetric {
            0.0
        } else {
            self.span_value(self.bias, self.shroud_bias, span)
        };
        let y_tip = bias * half;
        let h_ps = (half - y_tip).max(0.0);
        let h_ss = (half + y_tip).max(0.0);

        let side_factor = |side_height: f64| -> f64 {
            match self.shape {
                EdgeShape::Blunt | EdgeShape::FiledSuction | EdgeShape::FiledPressure => 1.0,
                EdgeShape::Ellipse => (x * (2.0 - x)).sqrt(),
                EdgeShape::Bezier => bezier_thickness(x, rounding),
                EdgeShape::Linear => linear_g1_factor(s, edge_len, side_height, rounding),
            }
        };
        let ps = y_tip + h_ps * side_factor(h_ps);
        let ss = y_tip - h_ss * side_factor(h_ss);
        [ps, ss]
    }
}

/// Perfil `Linear` en coordenadas físicas `(s, y)` con nariz circular verdadera de radio `R`,
/// tramo recto tangente y filete circular `G1` de radio `R` al empalmar con el cuerpo en `s = L`.
///
/// Devuelve `y(s) / h ∈ [0, 1]`, estrictamente creciente con derivada vertical en `s = 0`
/// y derivada nula (`dy/ds = 0`, continuidad `G1` exacta) en `s = L`.
fn linear_g1_factor(s: f64, length: f64, height: f64, roundness: f64) -> f64 {
    if s <= 0.0 || height <= 0.0 {
        return 0.0;
    }
    if s >= length {
        return 1.0;
    }
    // Radio físico verdadero R < height y R < 0.5·length: ambos círculos (nariz en (R, 0)
    // y filete en (L, h - R)) tienen tangente común externa exacta de ángulo α = atan2(h - R, L - R).
    let r = (roundness * height.min(0.5 * length))
        .min(0.95 * height)
        .min(0.48 * length);
    if r <= 1.0e-12 {
        // Caso límite degenerado: filete suave sin arco de nariz.
        return (s / length).clamp(0.0, 1.0);
    }
    let dx = length - r;
    let dy = height - r;
    let alpha = dy.atan2(dx);
    let (sin_a, cos_a) = alpha.sin_cos();
    let s_t1 = r * (1.0 - sin_a);
    let y_t1 = r * cos_a;
    let s_t2 = length - r * sin_a;
    let y = if s <= s_t1 {
        (r * r - (s - r).powi(2)).max(0.0).sqrt()
    } else if s < s_t2 {
        y_t1 + (dy / dx) * (s - s_t1)
    } else {
        height - r + (r * r - (length - s).powi(2)).max(0.0).sqrt()
    };
    (y / height).clamp(0.0, 1.0)
}

fn bezier_thickness(x: f64, handle: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let evaluate = |t: f64| {
        let u = 1.0 - t;
        let p = 4.0 * t * u.powi(3);
        let q = 6.0 * t.powi(2) * u.powi(2);
        let r = 4.0 * t.powi(3) * u;
        let s = t.powi(4);
        [0.38 * q + 0.76 * r + s, handle * p + q + r + s]
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..48 {
        let t = 0.5 * (lo + hi);
        if evaluate(t)[0] < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    evaluate(0.5 * (lo + hi))[1]
}

fn bezier_leading() -> EdgeProfile {
    EdgeProfile {
        shape: EdgeShape::Bezier,
        thickness_ratio: Some(DEFAULT_LEADING_LENGTH_RATIO),
        ..EdgeProfile::default()
    }
}

fn cutoff_trailing() -> EdgeProfile {
    EdgeProfile {
        meridional_cutoff: true,
        ..EdgeProfile::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BladeEdges {
    #[serde(default = "bezier_leading")]
    pub leading: EdgeProfile,
    #[serde(default = "cutoff_trailing")]
    pub trailing: EdgeProfile,
}

impl Default for BladeEdges {
    fn default() -> Self {
        Self {
            leading: bezier_leading(),
            trailing: cutoff_trailing(),
        }
    }
}

impl BladeEdges {
    pub fn shaped(self) -> bool {
        self.leading.shape != EdgeShape::Blunt
            || self.trailing.shape != EdgeShape::Blunt
            || self.cutoff()
    }

    pub fn cutoff(self) -> bool {
        self.trailing.shape == EdgeShape::Blunt && self.trailing.meridional_cutoff
    }

    pub fn offsets(self, distance: f64, chord: f64, span: f64, thickness: f64) -> [f64; 2] {
        self.offsets_with_tip(distance, chord, span, [thickness; 2])
    }

    pub fn offsets_with_tip(
        self,
        distance: f64,
        chord: f64,
        span: f64,
        thickness: [f64; 2],
    ) -> [f64; 2] {
        if distance <= 0.5 * chord {
            self.leading
                .offsets_with_tip(distance, chord, span, thickness)
        } else {
            self.trailing
                .offsets_with_tip(chord - distance, chord, span, thickness)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_leading_edge_defaults_to_bezier_and_the_outlet_stays_blunt() {
        let edges = BladeEdges::default();
        assert_eq!(edges.leading.shape, EdgeShape::Bezier);
        assert_eq!(
            edges.leading.thickness_ratio,
            Some(DEFAULT_LEADING_LENGTH_RATIO)
        );
        assert_eq!(edges.trailing.shape, EdgeShape::Blunt);
        assert!(edges.trailing.meridional_cutoff);
        assert!(edges.cutoff());
        assert!(edges.shaped());
        let restored: BladeEdges = serde_json::from_str("{}").unwrap();
        assert_eq!(restored, edges);
        // Compatibilidad .hmf heredado: un trailing explícito sin meridional_cutoff mantiene false.
        let blunt: BladeEdges =
            serde_json::from_str(r#"{"leading":{"shape":"blunt"},"trailing":{"shape":"blunt"}}"#)
                .unwrap();
        assert_eq!(blunt.leading.shape, EdgeShape::Blunt);
        assert!(!blunt.trailing.meridional_cutoff);
        assert_eq!(blunt.leading.thickness_ratio, None);
    }

    #[test]
    fn leading_edge_nose_scales_proportionally_to_thickness_and_clamps_in_chord() {
        let leading = BladeEdges::default().leading;
        // Impulsor radial de cuerda larga (300 mm) con espesor 5 mm -> 3.5 * 5 = 17.5 mm (no 30 mm).
        assert!((leading.effective_length(300.0, 0.5, 5.0) - 17.5).abs() < 1e-12);
        // Alabe muy delgado (1.5 mm en cuerda 300 mm) -> 3.5 * 1.5 = 5.25 mm acotado al mínimo 2 % cuerda = 6.0 mm.
        assert!((leading.effective_length(300.0, 0.5, 1.5) - 6.0).abs() < 1e-12);
        // Impulsor pequeño (60 mm cuerda, 4 mm espesor) -> 3.5 * 4 = 14 mm acotado al techo 10 % = 6.0 mm.
        assert!((leading.effective_length(60.0, 0.5, 4.0) - 6.0).abs() < 1e-12);
        // En s = 17.5 mm ya recuperó el espesor nominal completo (5.0 mm -> ±2.5 mm).
        assert_eq!(leading.offsets(17.5, 300.0, 0.5, 5.0), [2.5, -2.5]);
        assert!(leading.valid());
    }

    #[test]
    fn shaped_profiles_join_at_the_tip_and_recover_the_base_thickness() {
        for shape in [EdgeShape::Ellipse, EdgeShape::Bezier, EdgeShape::Linear] {
            let profile = EdgeProfile {
                shape,
                ..EdgeProfile::default()
            };
            assert_eq!(profile.offsets(0.0, 100.0, 0.5, 4.0), [0.0, 0.0]);
            assert_eq!(profile.offsets(10.0, 100.0, 0.5, 4.0), [2.0, -2.0]);
            let widths: Vec<_> = (0..=10)
                .map(|index| {
                    let [ps, ss] = profile.offsets(f64::from(index), 100.0, 0.5, 4.0);
                    assert_eq!(ps, -ss);
                    ps - ss
                })
                .collect();
            assert!(widths.windows(2).all(|pair| pair[0] < pair[1]));
        }
    }

    #[test]
    fn independent_lengths_interpolate_and_asymmetry_moves_the_tip() {
        let profile = EdgeProfile {
            shape: EdgeShape::Bezier,
            uniform: false,
            symmetric: false,
            hub_length: 0.06,
            shroud_length: 0.14,
            bias: 0.25,
            shroud_bias: 0.75,
            ..EdgeProfile::default()
        };
        assert!((profile.length(100.0, 0.5) - 10.0).abs() < 1e-12);
        assert_eq!(profile.offsets(0.0, 100.0, 0.5, 4.0), [1.0, 1.0]);
        assert_eq!(profile.offsets(10.0, 100.0, 0.5, 4.0), [2.0, -2.0]);
    }

    #[test]
    fn filing_removes_only_one_face_and_matches_the_body_at_the_join() {
        let mut profile = EdgeProfile {
            shape: EdgeShape::FiledSuction,
            ..EdgeProfile::default()
        };
        assert_eq!(profile.offsets(0.0, 100.0, 0.5, 4.0), [2.0, 0.0]);
        assert_eq!(
            profile.offsets_with_tip(5.0, 100.0, 0.5, [6.0, 4.0]),
            [3.0, -2.0]
        );
        assert_eq!(
            profile.offsets_with_tip(10.0, 100.0, 0.5, [6.0, 4.0]),
            [3.0, -3.0]
        );
        profile.shape = EdgeShape::FiledPressure;
        assert_eq!(profile.offsets(0.0, 100.0, 0.5, 4.0), [0.0, -2.0]);
    }

    #[test]
    fn rounded_profiles_are_monotone_and_never_overshoot_across_all_biases_and_roundness() {
        let chord = 120.0;
        let thickness = 5.0;
        let half = 0.5 * thickness;
        for shape in [EdgeShape::Ellipse, EdgeShape::Bezier, EdgeShape::Linear] {
            for &bias in &[-0.8, -0.4, 0.0, 0.4, 0.8] {
                for &roundness in &[0.10, 0.30, 0.50, 0.70, 0.85] {
                    let profile = EdgeProfile {
                        shape,
                        symmetric: bias == 0.0,
                        bias,
                        shroud_bias: bias,
                        roundness,
                        shroud_roundness: roundness,
                        hub_length: 0.12,
                        shroud_length: 0.12,
                        ..EdgeProfile::default()
                    };
                    let len = profile.length(chord, 0.5);
                    let y_tip = bias * half;
                    let mut prev_ps = y_tip - 1e-12;
                    let mut prev_ss = y_tip + 1e-12;
                    for step in 0..=40 {
                        let s = len * step as f64 / 40.0;
                        let [ps, ss] = profile.offsets(s, chord, 0.5, thickness);
                        assert!(
                            ps >= prev_ps - 1e-12 && ps <= half + 1e-12,
                            "{shape:?} bias={bias} r={roundness} step={step}: ps={ps} prev={prev_ps} half={half}"
                        );
                        assert!(
                            ss <= prev_ss + 1e-12 && ss >= -half - 1e-12,
                            "{shape:?} bias={bias} r={roundness} step={step}: ss={ss} prev={prev_ss} half={half}"
                        );
                        prev_ps = ps;
                        prev_ss = ss;
                    }
                    let [end_ps, end_ss] = profile.offsets(len, chord, 0.5, thickness);
                    assert!((end_ps - half).abs() < 1e-12);
                    assert!((end_ss + half).abs() < 1e-12);
                }
            }
        }
    }

    #[test]
    fn join_at_body_is_g1_continuous_within_half_degree_and_linear_nose_is_true_circle() {
        let chord = 100.0;
        let len = 10.0; // hub_length = 0.10
        let ds = 1e-4;
        // Probar con cuerpo de espesor variable lineal: e(s) = 4.0 - 0.01 * s (dhalf/ds = -0.005).
        let body_thickness = |s: f64| 4.0 - 0.01 * s;
        let body_slope_ps: f64 = -0.005;
        let body_slope_ss: f64 = 0.005;

        for shape in [EdgeShape::Ellipse, EdgeShape::Bezier, EdgeShape::Linear] {
            for &bias in &[0.0, 0.45] {
                let profile = EdgeProfile {
                    shape,
                    symmetric: bias == 0.0,
                    bias,
                    shroud_bias: bias,
                    roundness: 0.5,
                    shroud_roundness: 0.5,
                    ..EdgeProfile::default()
                };
                let [ps1, ss1] = profile.offsets(len, chord, 0.5, body_thickness(len));
                let [ps0, ss0] = profile.offsets(len - ds, chord, 0.5, body_thickness(len - ds));
                let slope_ps = (ps1 - ps0) / ds;
                let slope_ss = (ss1 - ss0) / ds;
                let d_alpha_ps = (slope_ps.atan() - body_slope_ps.atan()).abs().to_degrees();
                let d_alpha_ss = (slope_ss.atan() - body_slope_ss.atan()).abs().to_degrees();
                assert!(
                    d_alpha_ps < 0.5 && d_alpha_ss < 0.5,
                    "{shape:?} bias={bias}: salto de tangente PS={d_alpha_ps:.3}°, SS={d_alpha_ss:.3}°"
                );
            }
        }

        // En EdgeShape::Linear la nariz es un arco circular físico verdadero de radio R.
        let linear = EdgeProfile {
            shape: EdgeShape::Linear,
            roundness: 0.6,
            ..EdgeProfile::default()
        };
        let half: f64 = 2.0;
        let r = 0.6 * half.min(0.5 * len);
        for &s in &[0.1 * r, 0.3 * r, 0.5 * r] {
            let [ps, ss] = linear.offsets(s, chord, 0.5, 4.0);
            assert!((ps + ss).abs() < 1e-12);
            let dist = (s - r).hypot(ps);
            assert!(
                (dist - r).abs() < 1e-12,
                "nariz Linear no es circular: {dist} != {r}"
            );
        }
    }
}
