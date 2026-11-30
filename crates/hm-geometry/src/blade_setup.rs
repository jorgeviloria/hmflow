//! Parámetros de construcción e hidráulica compartidos por el proyecto y el motor.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BladeShape {
    /// Compatibilidad para proyectos guardados con la selección anterior.
    #[default]
    #[serde(alias = "automatic")]
    LegacyByNq,
    #[serde(rename = "by_application")]
    Automatic,
    Free2d,
    CircularArc2d,
    LogSpiral2d,
    Free3d,
    Ruled3d,
}

impl BladeShape {
    /// Verdadero para formas cilíndricas 2D (una sola curva en planta proyectada al meridiano).
    #[must_use]
    pub const fn is_2d(self) -> bool {
        matches!(self, Self::Free2d | Self::CircularArc2d | Self::LogSpiral2d)
    }

    /// Verdadero para formas tridimensionales por fibras.
    #[must_use]
    pub const fn is_3d(self) -> bool {
        matches!(self, Self::Free3d | Self::Ruled3d)
    }

    /// Verdadero para formas cerradas de solo lectura (sin grados de libertad de línea media).
    #[must_use]
    pub const fn is_fixed(self) -> bool {
        matches!(self, Self::CircularArc2d | Self::LogSpiral2d)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotorFamily {
    Barske,
    Axial,
    Inducer,
}

impl RotorFamily {
    pub fn label(self) -> &'static str {
        match self {
            Self::Barske => "Barske",
            Self::Axial => "Axial",
            Self::Inducer => "Inductor",
        }
    }

    pub fn shape_label(self) -> &'static str {
        match self {
            Self::Barske => "Recta 2D (axial)",
            Self::Axial => "Libre 3D",
            Self::Inducer => "Helicoidal 3D",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "family", rename_all = "snake_case", deny_unknown_fields)]
pub enum RotorLaw {
    Barske,
    Axial {
        inlet_deg: f64,
        outlet_deg: f64,
        bow_deg: f64,
        sweep_deg: f64,
    },
    Inducer {
        pitch_mm: f64,
        /// Paso helicoidal a la salida para paso variable progresivo (`None` = paso constante).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outlet_pitch_mm: Option<f64>,
        /// Barrido circunferencial (*sweep*) del borde de ataque en la punta, grados (`None` = 0°).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tip_sweep_deg: Option<f64>,
    },
}

impl RotorLaw {
    pub fn family(self) -> RotorFamily {
        match self {
            Self::Barske => RotorFamily::Barske,
            Self::Axial { .. } => RotorFamily::Axial,
            Self::Inducer { .. } => RotorFamily::Inducer,
        }
    }
}

/// Cotas manuales del rodete. En Barske, el diámetro interior es el
/// diámetro de ataque y la longitud es la altura de la pala.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecialRotor {
    pub law: RotorLaw,
    pub diameter_mm: f64,
    pub inner_diameter_mm: f64,
    pub length_mm: f64,
    pub thickness_mm: f64,
    pub blade_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockageMode {
    #[default]
    Tangential,
    Orthogonal,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftAnchor {
    #[default]
    Hub,
    Shroud,
}

/// Modelo de deslizamiento del triángulo de salida.
///
/// El defecto es Gülich/Wiesner radial. Los demás son opciones del mismo γ
/// que multiplica u2 en `design.cu2`. Un γ escrito no consulta el pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SlipModel {
    /// Gülich 2020, tabla 3.2: Wiesner con f1 = 0,98. `design.slip_factor`.
    #[default]
    GulichWiesner,
    /// Aungier 1995: Wiesner con f1 = 1 y otra corrección de radios.
    AungierWiesner,
    /// von Backström 2006: un torbellino relativo, F0 = 5.
    Backstrom,
    /// Pfleiderer: p = ψ′ r2²/(Z S), con S de la línea radial.
    Pfleiderer,
    /// γ escrito en `slip_user`.
    User,
    /// Agua sucia: el centro del intervalo de Gülich para Z = 1, 2 o 3.
    /// Gülich publica la banda, no un solo número.
    Wastewater,
    /// Inductor: δ se convierte en el γ de `design.cu2`.
    Inducer,
}

/// Prerrotación (pre-giro) del flujo a la entrada del rodete.
///
/// Positiva en el sentido de giro del rodete (`c1u > 0` reduce `u1 - c1u`
/// y exige más giro a la salida para entregar la misma altura de Euler).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", content = "value", rename_all = "snake_case")]
pub enum PreSwirl {
    /// Ángulo absoluto de entrada α1 medido desde la dirección periférica, en grados.
    /// 90° es entrada axial pura (`c1u = 0`); < 90° es pre-giro positivo; > 90° contragiro.
    AngleDeg(f64),
    /// Componente tangencial absoluta `c1u` uniforme en la entrada, en m/s.
    TangentialSpeed(f64),
    /// Momento angular específico `r·c1u` (vórtice libre), en m²/s.
    SwirlMomentum(f64),
}

impl PreSwirl {
    /// Componente tangencial absoluta `c1u` (m/s) en un radio y velocidad meridional dados.
    #[must_use]
    pub fn c1u_at(self, radius_m: f64, cm_m_s: f64) -> f64 {
        match self {
            Self::AngleDeg(deg) => {
                if (deg - 90.0).abs() < 1.0e-12 {
                    0.0
                } else {
                    cm_m_s / deg.to_radians().tan()
                }
            }
            Self::TangentialSpeed(cu) => cu,
            Self::SwirlMomentum(rcu) => {
                if radius_m > 1.0e-6 {
                    rcu / radius_m
                } else {
                    0.0
                }
            }
        }
    }

    /// Comprueba que el valor está dentro de límites físicos razonables.
    #[must_use]
    pub fn valid(self) -> bool {
        match self {
            Self::AngleDeg(deg) => deg.is_finite() && (15.0..=165.0).contains(&deg),
            Self::TangentialSpeed(cu) => cu.is_finite(),
            Self::SwirlMomentum(rcu) => rcu.is_finite(),
        }
    }
}

/// Modo de diseño de la línea media del álabe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MeanLineMode {
    /// Bézier directa en el plano conforme `(t, m)` (modo por defecto, estilo CFturbo).
    #[default]
    ConformalTM,
    /// Bézier libre de distribución de ángulo `(x, β)` con apilamiento real (sin `wrap_bump`).
    BladeAngle,
    /// Diseño inverso por distribución de carga `B'(M)` (Fase 5).
    BladeLoading,
    /// Proyección periférica `(z, T)` para rodetes axiales e inductores (Fase 6).
    PeripheralZT,
    /// Forma analítica cerrada de solo lectura (`CircularArc2d`, `LogSpiral2d`, etc.).
    Fixed,
    /// Tabla de puntos importada para ingeniería inversa.
    Polyline,
}

/// Acoplamiento transversal de las manijas interiores entre cubo y tapa en 3D.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpanCoupling {
    /// Acoplamiento lineal (CFturbo *Coupled linear*): cubo y tapa fijan las
    /// rectas `L1` y `L2` y cada span intermedio intersecta su rayo de ángulo.
    #[default]
    Linear,
    /// Cada span controla sus propios parámetros independientemente.
    Independent,
}

/// Regla de apilamiento (*stacking*) circunferencial entre spans en 3D.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StackingMode {
    /// Alinea el borde de ataque con inclinación angular `rake_deg` (cubo → tapa).
    LeadingEdge {
        #[serde(default)]
        rake_deg: f64,
    },
    /// Alinea el borde de salida con inclinación angular `rake_deg` (cubo → tapa).
    TrailingEdge {
        #[serde(default)]
        rake_deg: f64,
    },
    /// Alinea una fracción `pos ∈ [0, 1]` de la abscisa meridional entre
    /// `theta_hub_deg` y `theta_shroud_deg`.
    Fraction {
        pos: f64,
        #[serde(default)]
        theta_hub_deg: f64,
        #[serde(default)]
        theta_shroud_deg: f64,
    },
}

impl Default for StackingMode {
    fn default() -> Self {
        Self::TrailingEdge { rake_deg: 0.0 }
    }
}

impl StackingMode {
    #[must_use]
    pub fn valid(self) -> bool {
        match self {
            Self::LeadingEdge { rake_deg } | Self::TrailingEdge { rake_deg } => {
                rake_deg.is_finite() && (-90.0..=90.0).contains(&rake_deg)
            }
            Self::Fraction {
                pos,
                theta_hub_deg,
                theta_shroud_deg,
            } => {
                pos.is_finite()
                    && (0.0..=1.0).contains(&pos)
                    && theta_hub_deg.is_finite()
                    && theta_shroud_deg.is_finite()
                    && (-180.0..=180.0).contains(&theta_hub_deg)
                    && (-180.0..=180.0).contains(&theta_shroud_deg)
            }
        }
    }
}

/// Rango válido de fracciones de control `p1_fraction` y `p2_fraction` en `(t, m)`.
pub const CONFORMAL_HANDLE_RANGE: (f64, f64) = (0.05, 0.95);
/// Fracción máxima de tramo recto `const_beta_le` / `const_beta_te` en cada borde.
pub const CONST_BETA_MAX: f64 = 0.4;
/// Rango permitido de spans activos en 3D.
pub const SPAN_COUNT_RANGE: (usize, usize) = (2, 9);

/// Parámetros de un span activo en modo [`MeanLineMode::ConformalTM`].
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConformalSpanParams {
    /// Posición angular inicial explícita en ataque, rad (`None` = gobernado por `stacking`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leading_theta_rad: Option<f64>,
    /// Envolvimiento objetivo Δφ, rad (`None` = correlación empírica inicial).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap_angle_rad: Option<f64>,
    /// Posición relativa de `P1` sobre el rayo de `β1B` hacia la intersección (0,05..0,95).
    pub p1_fraction: f64,
    /// Posición relativa de `P2` sobre el rayo de `β2B` hacia la intersección (0,05..0,95).
    pub p2_fraction: f64,
    /// 5.º punto libre opcional `[t_norm, m_norm]` en coordenadas normalizadas (0..1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub central_point: Option<[f64; 2]>,
    /// Fracción `0..0,4` de tramo recto `G1` con `β = β1B` en ataque.
    pub const_beta_le: f64,
    /// Fracción `0..0,4` de tramo recto `G1` con `β = β2B` en salida.
    pub const_beta_te: f64,
}

impl Default for ConformalSpanParams {
    fn default() -> Self {
        Self {
            leading_theta_rad: None,
            wrap_angle_rad: None,
            p1_fraction: 0.45,
            p2_fraction: 0.45,
            central_point: None,
            const_beta_le: 0.0,
            const_beta_te: 0.0,
        }
    }
}

impl ConformalSpanParams {
    #[must_use]
    pub fn valid(self) -> bool {
        let in_handles = |v: f64| {
            v.is_finite() && (CONFORMAL_HANDLE_RANGE.0..=CONFORMAL_HANDLE_RANGE.1).contains(&v)
        };
        let in_const = |v: f64| v.is_finite() && (0.0..=CONST_BETA_MAX).contains(&v);
        let lead_ok = self.leading_theta_rad.is_none_or(f64::is_finite);
        let wrap_ok = self
            .wrap_angle_rad
            .is_none_or(|w| w.is_finite() && w > 0.0 && w < std::f64::consts::TAU);
        let central_ok = self.central_point.is_none_or(|[t, m]| {
            t.is_finite()
                && m.is_finite()
                && (0.05..=0.95).contains(&t)
                && (0.05..=0.95).contains(&m)
        });
        lead_ok
            && wrap_ok
            && in_handles(self.p1_fraction)
            && in_handles(self.p2_fraction)
            && central_ok
            && in_const(self.const_beta_le)
            && in_const(self.const_beta_te)
            && (self.const_beta_le + self.const_beta_te) <= 0.8
    }
}

/// Parámetros de un span activo en modo [`MeanLineMode::BladeAngle`] (`(x, β)` libre).
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct BladeAngleSpanParams {
    /// Puntos interiores de control de la Bézier `(x_i, β_i)` con `x_i ∈ (0, 1)` y `β_i` en rad.
    /// Vacío usa interpolación lineal de `β1B` a `β2B`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub control_points: Vec<[f64; 2]>,
    /// Fracción `0..0,4` con `β = β1B` constante en ataque.
    pub const_beta_le: f64,
    /// Fracción `0..0,4` con `β = β2B` constante en salida.
    pub const_beta_te: f64,
}

impl BladeAngleSpanParams {
    #[must_use]
    pub fn valid(&self) -> bool {
        let in_const = |v: f64| v.is_finite() && (0.0..=CONST_BETA_MAX).contains(&v);
        if !in_const(self.const_beta_le)
            || !in_const(self.const_beta_te)
            || (self.const_beta_le + self.const_beta_te) > 0.8
        {
            return false;
        }
        let min_beta = 5.0_f64.to_radians();
        let max_beta = std::f64::consts::FRAC_PI_2;
        let mut prev_x = 0.0;
        for &[x, beta] in &self.control_points {
            if !x.is_finite()
                || !beta.is_finite()
                || x <= prev_x
                || x >= 1.0
                || beta < min_beta
                || beta >= max_beta
            {
                return false;
            }
            prev_x = x;
        }
        true
    }
}

/// Parámetros de un span activo en modo [`MeanLineMode::BladeLoading`] (`(x, B')`, Fase 5).
///
/// Curva de carga de 3 tramos (parábola inicial + recta central *see-saw* + parábola final)
/// con continuidad `C¹`, condición de Kutta fija `B'(1) = 0` y normalización exacta de área
/// `∫₀¹ B'(ξ) dξ = Δ(r·cu) = Y_th / ω`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct BladeLoadingSpanParams {
    /// Carga relativa en el borde de ataque respecto a la meseta central (`0.0..=1.5`).
    /// `0.0` equivale a entrada sin choque (*shockless*); valores positivos cargan más el LE.
    pub le_loading: f64,
    /// Abscisa meridional normalizada donde termina la parábola de entrada (`0.10..=0.60`).
    pub x1: f64,
    /// Abscisa meridional normalizada donde empieza la parábola de salida (`0.40..=0.90`).
    pub x2: f64,
    /// Pendiente adimensional *see-saw* del tramo recto central (`-2.5..=2.5`).
    /// `< 0` carga delantera (*fore-loaded*), `0` uniforme, `> 0` carga trasera (*aft-loaded*).
    pub slope: f64,
}

impl Default for BladeLoadingSpanParams {
    fn default() -> Self {
        Self {
            le_loading: 0.0,
            x1: 0.25,
            x2: 0.75,
            slope: 0.0,
        }
    }
}

impl BladeLoadingSpanParams {
    #[must_use]
    pub fn valid(self) -> bool {
        self.le_loading.is_finite()
            && (0.0..=1.5).contains(&self.le_loading)
            && self.x1.is_finite()
            && self.x2.is_finite()
            && (0.10..=0.60).contains(&self.x1)
            && (0.40..=0.90).contains(&self.x2)
            && (self.x2 - self.x1) >= 0.05
            && self.slope.is_finite()
            && (-2.5..=2.5).contains(&self.slope)
    }
}

/// Tabla de puntos importada para [`MeanLineMode::Polyline`].
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "space", content = "points", rename_all = "snake_case")]
pub enum PolylineInput {
    /// Pares `[m_norm, t_rad]` ordenados de `m_norm = 0` a `1` (`t_rad` en radianes).
    ConformalMT(Vec<[f64; 2]>),
    /// Pares `[x_norm, beta_deg]` ordenados de `x_norm = 0` a `1` (`beta_deg` en grados).
    AngleXB(Vec<[f64; 2]>),
}

impl PolylineInput {
    #[must_use]
    pub fn valid(&self) -> bool {
        match self {
            Self::ConformalMT(pts) => {
                pts.len() >= 2
                    && pts.iter().all(|&[m, t]| m.is_finite() && t.is_finite())
                    && (pts[0][0]).abs() <= 1e-9
                    && (pts[pts.len() - 1][0] - 1.0).abs() <= 1e-9
                    && pts.windows(2).all(|w| w[1][0] > w[0][0])
            }
            Self::AngleXB(pts) => {
                pts.len() >= 2
                    && pts
                        .iter()
                        .all(|&[x, b]| x.is_finite() && b.is_finite() && b > 5.0 && b < 90.0)
                    && (pts[0][0]).abs() <= 1e-9
                    && (pts[pts.len() - 1][0] - 1.0).abs() <= 1e-9
                    && pts.windows(2).all(|w| w[1][0] > w[0][0])
            }
        }
    }
}

/// Configuración del motor moderno de líneas medias (Fase 2).
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct MeanLineSetup {
    pub mode: MeanLineMode,
    pub coupling: SpanCoupling,
    pub stacking: StackingMode,
    /// Número de spans activos (`None` = defecto: 5 en `Free3d`, 2 en `Ruled3d`, 1 en 2D;
    /// editable `2..=9`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_count: Option<usize>,
    /// Parámetros por span en modo `ConformalTM`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conformal_spans: Vec<ConformalSpanParams>,
    /// Parámetros por span en modo `BladeAngle`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub angle_spans: Vec<BladeAngleSpanParams>,
    /// Parámetros por span en modo `BladeLoading` (`(x, B')`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub loading_spans: Vec<BladeLoadingSpanParams>,
    /// Polilínea importada para modo `Polyline`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub polyline: Option<PolylineInput>,
}

impl MeanLineSetup {
    /// Número efectivo de spans activos según la forma del álabe.
    #[must_use]
    pub fn effective_span_count(&self, shape: BladeShape) -> usize {
        if shape.is_2d() {
            1
        } else if shape == BladeShape::Ruled3d {
            2
        } else {
            self.span_count
                .unwrap_or(5)
                .clamp(SPAN_COUNT_RANGE.0, SPAN_COUNT_RANGE.1)
        }
    }

    /// Valida todos los parámetros de configuración de línea media.
    #[must_use]
    pub fn valid(&self) -> bool {
        let count_ok = self
            .span_count
            .is_none_or(|n| (SPAN_COUNT_RANGE.0..=SPAN_COUNT_RANGE.1).contains(&n));
        let stacking_ok = self.stacking.valid();
        let conformal_ok = self.conformal_spans.iter().all(|s| s.valid());
        let angle_ok = self.angle_spans.iter().all(BladeAngleSpanParams::valid);
        let loading_ok = self.loading_spans.iter().all(|s| s.valid());
        let poly_ok = self.polyline.as_ref().is_none_or(PolylineInput::valid);
        let mode_poly_ok = self.mode != MeanLineMode::Polyline || self.polyline.is_some();
        count_ok && stacking_ok && conformal_ok && angle_ok && loading_ok && poly_ok && mode_poly_ok
    }
}

/// Ley de distribución de espesor del cuerpo del álabe a lo largo de la cuerda relativa `s ∈ [0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ThicknessLaw {
    /// Espesor constante `e(s) = e_body` en todo el cuerpo (defecto recomendado
    /// cuando el borde de salida lleva perfilado `FiledSuction`/`Ellipse`/`Bezier`).
    Constant,
    /// Interpolación lineal `e_LE + s·(e_TE - e_LE)` con derivada finita y constante.
    Linear,
    /// Bézier cúbica suave sobre cuerda relativa `s ∈ [0, 1]` con controles
    /// `p1 = [s1, f1]` y `p2 = [s2, f2]` donde `f = 0` corresponde a `e_LE` y `f = 1` a `e_TE`
    /// (valores `f < 0` permiten engrosar el cuerpo central como perfil hidrodinámico).
    Bezier {
        #[serde(default = "default_thickness_p1")]
        p1: [f64; 2],
        #[serde(default = "default_thickness_p2")]
        p2: [f64; 2],
    },
}

const fn default_thickness_p1() -> [f64; 2] {
    [0.35, 0.0]
}

const fn default_thickness_p2() -> [f64; 2] {
    [0.75, 0.35]
}

impl Default for ThicknessLaw {
    fn default() -> Self {
        Self::Linear
    }
}

impl ThicknessLaw {
    /// Comprueba que los controles de la ley de espesor sean finitos y monótonos en `s`.
    #[must_use]
    pub fn valid(self) -> bool {
        match self {
            Self::Constant | Self::Linear => true,
            Self::Bezier { p1, p2 } => {
                p1[0].is_finite()
                    && p1[1].is_finite()
                    && p2[0].is_finite()
                    && p2[1].is_finite()
                    && p1[0] > 0.0
                    && p1[0] < p2[0]
                    && p2[0] < 1.0
                    && (-1.0..=1.5).contains(&p1[1])
                    && (-1.0..=1.5).contains(&p2[1])
            }
        }
    }

    /// Evalúa `(e(s), de/ds)` en la cuerda relativa `s ∈ [0, 1]`, en metros y metros/unidad.
    ///
    /// La derivada `de/ds` es finita y continua en todo `[0, 1]`.
    #[must_use]
    pub fn eval_with_deriv(self, leading: f64, trailing: f64, fraction: f64) -> (f64, f64) {
        let s = fraction.clamp(0.0, 1.0);
        match self {
            Self::Constant => (leading, 0.0),
            Self::Linear => (leading + s * (trailing - leading), trailing - leading),
            Self::Bezier { p1, p2 } => {
                let x = [0.0, p1[0], p2[0], 1.0];
                let y = [
                    leading,
                    leading + p1[1] * (trailing - leading),
                    leading + p2[1] * (trailing - leading),
                    trailing,
                ];
                let eval_1d = |c: [f64; 4], u: f64| {
                    let om = 1.0 - u;
                    om.powi(3) * c[0]
                        + 3.0 * om * om * u * c[1]
                        + 3.0 * om * u * u * c[2]
                        + u.powi(3) * c[3]
                };
                let deriv_1d = |c: [f64; 4], u: f64| {
                    let om = 1.0 - u;
                    3.0 * (om * om * (c[1] - c[0])
                        + 2.0 * om * u * (c[2] - c[1])
                        + u * u * (c[3] - c[2]))
                };
                // Invertir x(u) = s por Newton-Raphson con salvaguarda de bisección.
                let mut lo = 0.0_f64;
                let mut hi = 1.0_f64;
                let mut u = s;
                for _ in 0..48 {
                    let err = eval_1d(x, u) - s;
                    if err.abs() <= 1.0e-12 || (hi - lo) <= 1.0e-13 {
                        break;
                    }
                    if err < 0.0 {
                        lo = u;
                    } else {
                        hi = u;
                    }
                    let dx = deriv_1d(x, u);
                    let next = if dx.abs() > 1.0e-14 {
                        u - err / dx
                    } else {
                        0.5 * (lo + hi)
                    };
                    u = if next > lo && next < hi {
                        next
                    } else {
                        0.5 * (lo + hi)
                    };
                }
                let e = eval_1d(y, u);
                let dx = deriv_1d(x, u);
                let dy = deriv_1d(y, u);
                let dedx = if dx.abs() > 1.0e-14 { dy / dx } else { 0.0 };
                (e, dedx)
            }
        }
    }

    /// Espesor en `s ∈ [0, 1]`, en metros.
    #[must_use]
    pub fn eval(self, leading: f64, trailing: f64, fraction: f64) -> f64 {
        self.eval_with_deriv(leading, trailing, fraction).0
    }
}

/// Dirección en la que se aplica el espesor sobre la superficie media del álabe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThicknessDirection {
    /// En el plano tangente de la superficie de corriente S1, perpendicular a la línea media.
    #[default]
    PerpendicularToMeanLine,
    /// Normal 3D real a la superficie media (`∂P/∂m × ∂P/∂s`), como CFturbo para álabes con *lean*.
    PerpendicularToSurface,
    /// En dirección circunferencial (`θ`).
    Tangential,
}

fn is_default_thickness_direction(dir: &ThicknessDirection) -> bool {
    *dir == ThicknessDirection::default()
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct BladeSetup {
    pub shape: BladeShape,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special: Option<SpecialRotor>,
    pub blockage: BlockageMode,
    /// Relación Q sin choque / Q del punto de diseño.
    pub shockless_ratio: Option<f64>,
    /// Prerrotación del flujo a la entrada. `None` es entrada axial (`c1u = 0`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pre_swirl: Option<PreSwirl>,
    /// Configuración moderna de la línea media (`(t, m)`, `(x, β)`, apilamiento, spans).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mean_line: Option<MeanLineSetup>,
    /// Ley de distribución de espesor de cuerpo (`None` conserva compatibilidad legacy).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thickness_law: Option<ThicknessLaw>,
    /// Dirección de aplicación del espesor sobre la superficie media.
    #[serde(default, skip_serializing_if = "is_default_thickness_direction")]
    pub thickness_direction: ThicknessDirection,
    pub draft_anchor: DraftAnchor,
    /// Espesores normales de salida, en metros.
    pub trailing_hub: Option<f64>,
    pub trailing_shroud: Option<f64>,
    pub slip_model: SlipModel,
    pub slip_user: Option<f64>,
    pub pfleiderer_a: Option<f64>,
}

impl BladeSetup {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mean_line_setup_round_trips_and_preserves_legacy_defaults() {
        let legacy: BladeSetup = serde_json::from_str("{}").unwrap();
        assert!(legacy.is_default());
        assert_eq!(legacy.shape, BladeShape::LegacyByNq);
        assert!(legacy.mean_line.is_none());

        let alias: BladeSetup = serde_json::from_str(r#"{"shape":"automatic"}"#).unwrap();
        assert_eq!(alias.shape, BladeShape::LegacyByNq);

        let modern = BladeSetup {
            shape: BladeShape::Ruled3d,
            mean_line: Some(MeanLineSetup {
                mode: MeanLineMode::ConformalTM,
                coupling: SpanCoupling::Linear,
                stacking: StackingMode::TrailingEdge { rake_deg: 5.0 },
                span_count: Some(5),
                conformal_spans: vec![ConformalSpanParams {
                    const_beta_le: 0.15,
                    p1_fraction: 0.5,
                    p2_fraction: 0.4,
                    ..Default::default()
                }],
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(modern.mean_line.as_ref().unwrap().valid());
        assert_eq!(
            modern
                .mean_line
                .as_ref()
                .unwrap()
                .effective_span_count(BladeShape::Ruled3d),
            2
        );
        assert_eq!(
            modern
                .mean_line
                .as_ref()
                .unwrap()
                .effective_span_count(BladeShape::Free3d),
            5
        );
        assert_eq!(
            modern
                .mean_line
                .as_ref()
                .unwrap()
                .effective_span_count(BladeShape::CircularArc2d),
            1
        );
        let serialized = serde_json::to_string(&modern).unwrap();
        let restored: BladeSetup = serde_json::from_str(&serialized).unwrap();
        assert_eq!(restored, modern);
    }

    #[test]
    fn thickness_law_has_finite_continuous_derivative_everywhere() {
        let laws = [
            ThicknessLaw::Constant,
            ThicknessLaw::Linear,
            ThicknessLaw::Bezier {
                p1: [0.35, -0.15],
                p2: [0.75, 0.40],
            },
        ];
        let eps = 1.0e-6;
        for law in laws {
            assert!(law.valid());
            let (e0, d0) = law.eval_with_deriv(0.005, 0.0025, 0.0);
            let (e1, d1) = law.eval_with_deriv(0.005, 0.0025, 1.0);
            assert!(d0.is_finite() && d1.is_finite());
            assert!((e0 - 0.005).abs() < 1e-12);
            if matches!(law, ThicknessLaw::Constant) {
                assert!((e1 - 0.005).abs() < 1e-12);
                assert!(d1.abs() < 1e-12);
            } else {
                assert!((e1 - 0.0025).abs() < 1e-12);
            }
            for step in 1..20 {
                let s = step as f64 / 20.0;
                let (_, d) = law.eval_with_deriv(0.005, 0.0025, s);
                let num = (law.eval(0.005, 0.0025, s + eps) - law.eval(0.005, 0.0025, s - eps))
                    / (2.0 * eps);
                assert!(d.is_finite() && (d - num).abs() < 1e-5, "{law:?} s={s}: {d} vs {num}");
            }
        }
    }
}
