//! Diseño preliminar de bombas centrífugas end-suction OH1/OH2.
//!
//! Con las selecciones publicadas, el motor reproduce el ejemplo D1.A1 de
//! Srinivasan 2017. ψ y φ salen de Gülich. β2 cierra Euler con el bloqueo del
//! álabe. El número de álabes se mueve desde 7 hasta que β2 queda entre 15°
//! y 45°. El ojo, cuando no se fija a mano, minimiza el NPSH3 descontando el
//! cubo.

#![deny(clippy::print_stdout, clippy::print_stderr, clippy::exit)]

use std::collections::BTreeMap;

pub mod blade_diagnostics;
pub mod blade_flow;
pub mod blade_loading;
pub mod blade_loft;
pub use hm_geometry::blade_edges;
pub mod fluid;
pub mod geometry;
pub mod material;
pub mod meanline;
pub mod mechanics;
pub mod meridian;
pub mod meridional_flow;
pub mod plan;
mod report;
pub mod special_rotor;
mod viscous;

pub use fluid::{WATER_DENSITY_RANGE_C, water_density};
pub use report::{
    DesignReport, Measure, REPORT_FORMAT, REPORT_VERSION, ReportBladeLoading3d, ReportBladePoint,
    ReportConformalPoint, ReportFiber, ReportFiberWrap, ReportGeometry, ReportHydraulics,
    ReportImpeller, ReportImpellerLosses, ReportMechanics, ReportPoint, ReportSection,
    ReportViscous, ReportVoluteOutlet,
};
pub use viscous::{
    REFERENCE_WATER_NU, VISCOUS_EFFICIENCY_LOSS, VISCOUS_HEAD_LOSS, ViscousCorrection,
    viscous_correction, viscous_diagnostics,
};

use hm_core::{Diagnostic, Diagnostics};
use hm_formula::{FormulaError, Registry};
use hm_units::{Dimension, Quantity, Unit, UnitError, parse_unit};
use thiserror::Error;

#[derive(Debug, Clone, Error)]
pub enum DesignError {
    #[error(transparent)]
    Formula(#[from] FormulaError),

    #[error(transparent)]
    Unit(#[from] UnitError),

    #[error("entrada inválida: {0}")]
    Input(String),
}

/// Error de una entrada concreta, con el nombre del parámetro del proyecto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub name: &'static str,
    pub message: String,
}

/// Datos de entrada del diseño preliminar.
#[derive(Debug, Clone)]
pub struct DesignInput {
    pub q: Quantity,
    pub h: Quantity,
    pub n: Quantity,
    pub rho: Quantity,
    /// Rendimiento mecánico de cojinetes y cierre, sin el rozamiento de discos
    /// (desde `end_suction_v0.4` los discos van aparte). Sin dato, usa
    /// [`default_mechanical_efficiency`].
    pub eta_m: f64,
    pub npsha: Option<Quantity>,
    /// Viscosidad cinemática del fluido, m²/s. `None`, no positiva o no
    /// finita: agua a 20 °C ([`REFERENCE_WATER_NU`]). Entra en el rozamiento
    /// de discos y en la fuga del anillo. La corrección viscosa de la curva
    /// (tabla 13.1) sigue siendo un contraste y no redimensiona el rodete.
    pub nu: Option<f64>,
}

impl DesignInput {
    /// Valida las entradas del diseño y devuelve el primer campo inválido.
    pub fn validate(&self) -> Result<(), FieldError> {
        validate_input(self)
    }
}

/// Selecciones empíricas aplicadas por el motor.
#[derive(Debug, Clone)]
pub struct DesignSelection {
    pub psi: f64,
    pub phi: f64,
    pub beta2_deg: f64,
    pub blade_count: u32,
    pub c0: f64,
    pub cm0: f64,
    pub a: f64,
    pub j: f64,
    pub margin: f64,
    /// Desviación cúbica de β(r) respecto de la recta, en grados: las dos
    /// manijas de [`geometry::beta_profile`]. (0, 0) es la recta de siempre.
    /// Con fibras, es la de la fibra media y el defecto de las otras dos.
    pub blade_bow_deg: (f64, f64),
    /// Desviación de β en el cubo. Sin desviación propia, la media.
    pub blade_bow_hub_deg: (f64, f64),
    /// Desviación de β en la tapa. Sin desviación propia, la media.
    pub blade_bow_shroud_deg: (f64, f64),
    /// Ajustes angulares para cinco secciones. Ausente: las tres fibras base.
    pub blade_sections: Option<[geometry::BladeSectionAngles; 5]>,
    pub blade_edges: blade_edges::BladeEdges,
    /// Fracción de la abscisa con β fijo en cada borde: (ataque, salida).
    /// (0, 0) es la curva de siempre. La misma fracción vale en el álabe
    /// cilíndrico y en las tres fibras. No es una página de Gülich.
    pub blade_hold: (f64, f64),
    pub blade_shape: BladeShape,
    /// Configuración moderna de línea media (`(t, m)`, `(x, β)`, apilamiento, spans).
    pub mean_line: Option<MeanLineSetup>,
    /// Ley de distribución de espesor de cuerpo (`None` conserva compatibilidad legacy).
    pub thickness_law: Option<ThicknessLaw>,
    /// Dirección en la que se aplica el espesor sobre la superficie media.
    pub thickness_direction: ThicknessDirection,
    /// Abscisa sobre la que se reparte β: radio, arco meridional o m
    /// conforme ([`geometry::BladeAbscissa`]). Sin dato, el radio en el
    /// álabe cilíndrico y el arco en las fibras de la forma 3D.
    pub beta_abscissa: geometry::BladeAbscissa,
    /// Tipo de rodete aplicado: radial o semiaxial.
    pub impeller: ImpellerKind,
}

impl DesignSelection {
    pub fn uses_blade_fibers(&self) -> bool {
        self.blade_shape.is_3d()
    }
}

/// Límite de velocidad específica `nq` hasta el cual la selección automática
/// (`BladeShape::Automatic`) usa álabe cilíndrico 2D (`Free2d`), siguiendo
/// Gülich §7.2.2 / CFturbo para rodetes radiales de bajo `nq` y canal estrecho.
/// Por encima se utiliza geometría tridimensional (`Free3d`).
pub const AUTO_BLADE_2D_MAX_NQ: f64 = 25.0;

/// Resuelve la forma elegida antes de calcular ángulos o construir superficies.
/// El modelo de aguas residuales identifica la variante de rodete radial de 1–3 álabes.
pub fn resolve_blade_shape(shape: BladeShape, nq: f64, slip: SlipModel) -> BladeShape {
    match shape {
        BladeShape::LegacyByNq if nq <= CYLINDRICAL_BLADE_MAX_NQ => BladeShape::Free2d,
        BladeShape::Automatic if slip == SlipModel::Wastewater => BladeShape::Free2d,
        BladeShape::Automatic if nq.is_finite() && nq <= AUTO_BLADE_2D_MAX_NQ => BladeShape::Free2d,
        BladeShape::Automatic | BladeShape::LegacyByNq => BladeShape::Free3d,
        BladeShape::Free2d
        | BladeShape::CircularArc2d
        | BladeShape::LogSpiral2d
        | BladeShape::Free3d
        | BladeShape::Ruled3d => shape,
    }
}

/// Pérdidas del rodete de Gülich 2020, tabla 3.8 (1), referidas a u2²/2g.
///
/// Solo contraste. El libro (sec. 3.10.2) admite las diferencias, no el valor
/// absoluto, porque las pérdidas de mezcla no se evalúan bien: comparan
/// candidatos o rugosidades, y ηh sigue siendo el estadístico.
#[derive(Debug, Clone, PartialEq)]
pub struct ImpellerLosses {
    /// Longitud de la línea media del álabe, m.
    pub blade_length: f64,
    /// Re = w_av·L/ν.
    pub reynolds: f64,
    pub cf_smooth: f64,
    pub cf_rough: f64,
    /// ζLa,R liso.
    pub friction_smooth: f64,
    /// ζLa,R con la rugosidad del proyecto.
    pub friction_rough: f64,
    /// w1q/w1m en el punto de diseño.
    pub throat_ratio: f64,
    /// ζLa,C. `None` si w1q/w1m no pasa de 0,65, donde la ecuación no vale.
    pub shock: Option<f64>,
    /// Lo que la rugosidad cambia ηh, por T3.8.1. `None` con rodete liso.
    pub roughness_eta_h: Option<f64>,
}

/// Triángulo de salida de una fibra.
///
/// La tapa sale en D2/2. La descarga oblicua usa un radio de cubo menor,
/// calculado en el semiaxial o fijado por `outlet_hub_radius`.
/// `beta_b` es el ángulo del metal. En forma 3D, con β2 automático, se busca
/// el ángulo que conserva cu·r respecto del triángulo de dimensionamiento.
/// Ángulos en radianes, desde la tangente. `cu` en m/s, `radius` en m,
/// `angular_momentum` en m²/s.
#[derive(Debug, Clone, Copy)]
pub struct OutletSpan {
    pub beta_b: f64,
    pub beta_f: f64,
    pub deviation: f64,
    /// γ de esta fibra, sin promediar con la otra.
    pub slip: f64,
    pub cu: f64,
    pub radius: f64,
    pub angular_momentum: f64,
    /// r1/r2 de la fibra.
    pub radius_ratio: f64,
    /// El ángulo iguala el cu·r del diseño medio.
    pub matched: bool,
    /// Velocidad relativa, m/s: √(cm2² + (u − cu)²). cm2 es el de la salida.
    pub w: f64,
    /// Espesor del borde de salida que entró en τ, m: la mitad del metal de
    /// la fibra (Gülich 2020, tabla 14.3, ec. T14.3.2).
    pub thickness: f64,
}

/// Triángulo de entrada de una fibra.
///
/// `beta_b` = atan(τ·cm/(u − cu)) + i1.
/// cm es la meridional media del ojo. u = ω·r. La fibra media es la que
/// parte en dos el área libre. Ángulos en radianes, desde la tangente.
/// `u`, `cu` y `cm` en m/s, `radius` en m.
#[derive(Debug, Clone, Copy)]
pub struct InletSpan {
    pub beta_b: f64,
    /// Ángulo del flujo, atan(τ·cm/(u − cu)).
    pub beta_f: f64,
    pub incidence: f64,
    pub tau: f64,
    /// Espesor normal a la línea media que entró en τ, m. Sin dato escrito
    /// es el nominal de Gülich, el mismo en las tres fibras. Un cubo
    /// degenerado guarda 0: τ se fuerza a 1 y el espesor no entra.
    pub thickness: f64,
    pub u: f64,
    /// Componente tangencial absoluta de entrada c1u (prerrotación), m/s.
    pub cu: f64,
    pub cm: f64,
    pub radius: f64,
    /// Velocidad relativa, m/s: √(cm² + (u − cu)²).
    pub w: f64,
}

/// w2/w1 de cada fibra (criterio de de Haller). `None` si esa entrada no
/// tiene radio: un cubo degenerado no es una fibra.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeHaller {
    pub hub: Option<f64>,
    pub mean: Option<f64>,
    pub shroud: Option<f64>,
}

/// Resultado del diseño preliminar.
#[derive(Debug, Clone)]
pub struct DesignResult {
    blockage_mode: BlockageMode,
    slip_context: SlipContext,
    shockless_ratio: Option<f64>,
    pre_swirl: Option<PreSwirl>,
    outlet_beta_auto: bool,
    /// Momento angular neto de Euler Δ(r·cu) = r2·cu2 − r1·c1u, m²/s.
    euler_momentum_net: f64,
    pub nq: f64,
    pub specific_diameter_mm: f64,
    pub sigma: f64,
    pub selection: DesignSelection,
    pub d0: Quantity,
    pub d1: Quantity,
    pub b1: Quantity,
    pub u2: Quantity,
    pub d2: Quantity,
    /// Diámetro medio energético de salida d2m = √((d2a² + d2i²)/2) (Gülich §7.5).
    /// En descarga cilíndrica coincide con `d2`.
    pub d2m: Quantity,
    /// Velocidad periférica en el diámetro medio energético d2m.
    pub u2m: Quantity,
    pub qth: Quantity,
    pub cm2: Quantity,
    pub b2: Quantity,
    pub eta_h: f64,
    pub eta_v: f64,
    pub eta: f64,
    pub p_hyd: Quantity,
    pub p_shaft: Quantity,
    pub p_max: Quantity,
    pub p_hyd_loss: Quantity,
    pub p_vol_loss: Quantity,
    pub p_mech_loss: Quantity,
    /// Pérdida por rozamiento de discos (Gülich ec. 3.10.13), W.
    pub p_disk_loss: Quantity,
    pub torque: Quantity,
    pub torque_max: Quantity,
    pub npshr_design: Quantity,
    /// λc del NPSH3. 1,1 con entrada axial; 1,25 si la aspiración es radial.
    pub lambda_c: f64,
    /// cm2/cm0 alcanzado. Con `meridional_ratio` y sin φ, es el pedido.
    pub cm_ratio: f64,
    pub shutoff_head: Quantity,
    /// dz/d2 mínimo de la lengua según Gülich 2020, tabla 10.2.
    pub cutwater_min_ratio: f64,
    /// Velocidad periférica en el diámetro de entrada D1.
    pub u1: Quantity,
    /// Velocidad relativa a la entrada, en D1: `w1 = √(cm0² + u1²)`.
    pub w1: Quantity,
    /// Velocidad relativa del triángulo que dimensiona:
    /// `w2 = √(cm2² + (u2 − cu2)²)`, con el γ promediado de cubo y tapa.
    /// El criterio de de Haller usa el w de cada fibra, no este.
    pub w2: Quantity,
    /// Ángulo del álabe a la entrada en la tapa, rad (`design.blade_inlet_angle`).
    /// Es [`Self::inlet_shroud`]. La línea media 2D usa este ángulo.
    pub beta1b: f64,
    /// Entrada del cubo.
    pub inlet_hub: InletSpan,
    /// Entrada de la fibra que parte el área del ojo.
    pub inlet_mean: InletSpan,
    /// Entrada de la tapa. `beta_b` coincide con [`Self::beta1b`].
    pub inlet_shroud: InletSpan,
    /// Caudal de entrada sin choque QSF (Gülich ec. 6.17).
    pub shockless_flow: Quantity,
    /// Caudal con w1 = w1q, QW (Gülich ec. 6.18).
    pub throat_flow: Quantity,
    /// w1q/w1m en el punto de diseño (Gülich §7.2.1, paso 15): velocidad en la
    /// garganta del rodete frente a la relativa de entrada.
    pub inlet_deceleration: f64,
    /// Carga efectiva del álabe ξeff = 2π·ψ/(ηh·zLa·L*·(w1* + w2*)), con
    /// L* = L/d2 y w* = w/u2 (Gülich 2020, ec. 7.1.10). Se compara con
    /// [`blade_loading_allowable`]. Con nq > 40 la línea media 2D es mucho más
    /// corta que el álabe 3D y ξeff sale 2..3 veces el admisible: solo se avisa
    /// (HM-DES-036) con nq ≤ [`CYLINDRICAL_BLADE_MAX_NQ`].
    pub blade_loading: f64,
    /// Caudal de la bomba en que c3q = c2 en la garganta de la voluta, Qc
    /// (Gülich ec. 6.22a, con la meridional). Sin cruce vale
    /// [`NO_MATCHING_FLOW_RATIO`]·Qd.
    pub volute_matching_flow: Quantity,
    /// Qsa = min(Qc, (QSF + QW)/2), comienzo de la subida brusca del NPSH3
    /// (Gülich p. 342), como fracción del caudal de diseño.
    pub transition_ratio: f64,
    /// Inicio estimado de la recirculación a la entrada, fracción de Qd.
    pub recirculation_onset: f64,
    /// ηv del método: Gülich 3.5.10, el manual o, con datos de fuga, el de los
    /// anillos. Igual a `eta_v`. Se conserva como campo del informe.
    pub leakage_eta_v: f64,
    /// ηv estadístico de Gülich (ec. 3.5.10), para contraste con el de los anillos.
    /// Cuenta los agujeros de equilibrio, si los hay.
    pub statistical_eta_v: f64,
    /// Pérdidas del rodete por geometría, con carcasa. Contraste: no entran en ηh.
    pub impeller_losses: Option<ImpellerLosses>,
    /// ηm estimado de Gülich (ec. 3.10.14), para contraste.
    pub mechanical_eta_estimate: f64,
    /// Pérdida por rozamiento de discos frente a la potencia útil, PRR/Pu
    /// (Gülich ec. 3.10.13), para contraste.
    pub disk_friction_ratio: f64,
    /// ηh estadístico de Gülich (ec. 3.9.6), para contraste.
    pub statistical_eta_h: f64,
    /// η por análisis de pérdidas (Gülich ec. 3.10.15) con `statistical_eta_h`,
    /// `leakage_eta_v`, el `eta_m` de la entrada y `disk_friction_ratio`.
    /// Desde `end_suction_v0.4` es igual a `eta`.
    pub loss_eta: f64,
    /// Fuga por el anillo delantero frente al caudal, Qsp/Q, calculada con la
    /// geometría del anillo (Gülich tabla 3.7). Contraste.
    pub seal_leakage_ratio: f64,
    /// ηv con esa fuga (Gülich ec. 3.10.4, sin agujeros de equilibrio).
    /// Contraste, salvo con datos de fuga y sin ηv escrito: entonces es el del
    /// método, y coincide con `leakage_eta_v`.
    pub seal_eta_v: f64,
    /// Fuga por el anillo trasero frente al caudal, QE/Q. Cero sin datos de fuga.
    pub rear_seal_leakage_ratio: f64,
    pub slip: f64,
    pub cu2: Quantity,
    /// Salida del cubo. Comparte cu·r con [`Self::outlet_shroud`] cuando
    /// `matched` es verdadero en las dos.
    pub outlet_hub: OutletSpan,
    /// Salida de la fibra media del canal: el punto medio del borde de salida.
    /// Sin radio de cubo escrito coincide con las otras. Su γ es el de su ε,
    /// no el promedio que dimensiona.
    pub outlet_mean: OutletSpan,
    /// Salida de la tapa.
    pub outlet_shroud: OutletSpan,
    /// Caudal en que la altura teórica se anula, en fracción de Qd
    /// (Gülich ec. 3.2.7).
    pub zero_head_flow_ratio: f64,
    /// Pendiente de H/Hd frente a Q/Qd en el punto de diseño: la tangente a la
    /// recta que pasa por Q(Hth = 0) (Gülich §4.3.5).
    pub head_slope: f64,
    pub volute: VoluteResult,
    /// `None` con carcasa.
    pub model_volute: Option<ModelVolute>,
    /// El ojo automático descuenta el cubo: `d0` es el diámetro equivalente
    /// del área libre. Con `c0`, `cm0` o `J` manuales, `d0` es el de
    /// Srinivasan y el cubo no entra en el área, salvo que el cubo de la carcasa
    /// deje libre al menos esa área.
    pub eye_excludes_hub: bool,
    /// Ojo óptimo, m, si el cuello de la carcasa no lo dejó usar.
    pub eye_limited_from: Option<f64>,
    /// Carcasa con que se diseñó.
    pub casing: Option<CasingFit>,
    /// Ángulo de desmoldeo solicitado, en grados (usado para calcular caída real con b_LE y b_TE).
    draft_angle_deg: Option<f64>,
    /// Pared de anclaje del desmoldeo.
    draft_anchor: DraftAnchor,
    pub diagnostics: Diagnostics,
}

impl DesignResult {
    /// Qc/Qd, si la voluta limita de verdad. Sin garganta o con a ≤ 1 no hay Qc:
    /// `volute_matching_flow` guarda entonces [`NO_MATCHING_FLOW_RATIO`].
    pub fn volute_matching_ratio(&self, design_flow: f64) -> Option<f64> {
        Some(self.volute_matching_flow.si / design_flow)
            .filter(|ratio| *ratio < NO_MATCHING_FLOW_RATIO * (1.0 - 1.0e-9))
    }

    /// Anillos y agujeros reales, si la carcasa los declara.
    pub fn leakage_data(&self) -> Option<&CasingLeakage> {
        self.casing.as_ref()?.leakage.as_ref()
    }

    /// w2/w1 de cubo, fibra media y tapa. Cada salida usa su propio γ.
    pub fn de_haller(&self) -> DeHaller {
        DeHaller {
            hub: span_de_haller(self.outlet_hub.w, &self.inlet_hub),
            mean: span_de_haller(self.outlet_mean.w, &self.inlet_mean),
            shroud: span_de_haller(self.outlet_shroud.w, &self.inlet_shroud),
        }
    }
}

/// Sección circular de la voluta en un ángulo dado.
#[derive(Debug, Clone)]
pub struct VoluteSection {
    pub angle_deg: f64,
    pub area: Quantity,
    pub diameter: Quantity,
    pub outer_radius: Quantity,
}

/// Geometría preliminar de la voluta.
#[derive(Debug, Clone)]
pub struct VoluteResult {
    pub base_radius: Quantity,
    pub width: Quantity,
    pub inlet_velocity: Quantity,
    /// Ángulo de envolvente de la voluta doble, grados; `None` si es simple.
    pub wrap_deg: Option<f64>,
}

/// Voluta que dimensiona el modelo. Con carcasa no existe: la real es otra.
#[derive(Debug, Clone)]
pub struct ModelVolute {
    pub throat_area: Quantity,
    pub throat_diameter: Quantity,
    pub outer_radius: Quantity,
    /// Diámetro de la garganta circular por conservación del momento cinético
    /// (Gülich T7.7.7), de contraste: el motor dimensiona con la razón c3q/c2.
    pub momentum_throat_diameter: Quantity,
    pub sections: Vec<VoluteSection>,
}

/// Punto de una curva preliminar de prestaciones.
#[derive(Debug, Clone)]
pub struct CurvePoint {
    pub q: Quantity,
    pub h: Quantity,
    pub eta: f64,
    pub p_shaft: Quantity,
    pub npshr: Quantity,
}

/// Especificación de un parámetro del diseño end-suction.
#[derive(Debug, Clone, Copy)]
pub struct ParamSpec {
    pub name: &'static str,
    pub unit: &'static str,
    pub formula: Option<&'static str>,
}

/// Método de diseño que implementa este motor, tal como se guarda en el
/// `.hmf`. Cambia cada vez que el mismo proyecto daría otros resultados.
///
/// - v0.1: selecciones por tablas, c2u con el deslizamiento sobre todo el
///   término, NPSHr con k = 1,5 y margen fijo de 0,5 m.
/// - v0.2: ψ y φ de Gülich, β2 por Euler, c2u de Gülich (tabla 3.2), NPSHr y
///   margen de Gülich (§6.3.3 y tabla 6.2), H0 de Gülich (3.28).
/// - v0.3: la transición del NPSHr a la subida brusca sale de la geometría
///   (Gülich ec. 6.17–6.20) en vez de suponerla en el caudal de diseño.
/// - v0.8: el espesor del álabe y d1/d2 entran en Euler; Z de 5 a 9 según β2; el
///   ojo minimiza el NPSH3 con el cubo restado.
/// - v0.9: el motor sigue a Gülich donde la auditoría lo vio apartarse
///   (`docs/validation/formula-audit.md`): un solo ηv, garganta y Qc, anillo
///   laminar, rugosidad, Z entre 5 y 7, avisos de entrada y carga del álabe.
/// - v0.10: η(Q) y P(Q) salen del balance de pérdidas anclado al punto de
///   diseño (Gülich ec. 4.14, fuga fija, disco fijo, recirculación ec. 4.11
///   y la diferencia de deceleración de la voluta). H(Q) no cambia. Sube
///   `p_max`.
pub const METHOD: &str = "end_suction_v0.10";

/// Métodos anteriores que `recalc` sabe migrar a [`METHOD`].
pub const LEGACY_METHODS: &[&str] = &[
    "end_suction_v0.1",
    "end_suction_v0.2",
    "end_suction_v0.3",
    "end_suction_v0.4",
    "end_suction_v0.5",
    "end_suction_v0.6",
    "end_suction_v0.7",
    "end_suction_v0.8",
    "end_suction_v0.9",
];

/// Parámetros que genera o consume el método [`METHOD`].
pub const PARAM_SPECS: &[ParamSpec] = &[
    ParamSpec {
        name: "rho",
        unit: "kg/m3",
        formula: None,
    },
    ParamSpec {
        name: "eta_m",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "mm",
        unit: "m",
        formula: None,
    },
    ParamSpec {
        name: "psi",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "phi",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "beta2",
        unit: "deg",
        formula: None,
    },
    ParamSpec {
        name: "blade_count",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "c0",
        unit: "m/s",
        formula: None,
    },
    ParamSpec {
        name: "cm0",
        unit: "m/s",
        formula: None,
    },
    ParamSpec {
        name: "A",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "J",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "margin",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "k3",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "volute_c",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "k_eff",
        unit: "1",
        formula: None,
    },
    // Opciones del método v0.9. Se guardan con su valor efectivo; en
    // `eta_v_fixed`, `impeller_roughness` y `volute_wrap_deg`, 0 significa
    // «sin dato» (ηv estimado, rodete liso, voluta simple).
    ParamSpec {
        name: "eta_v_fixed",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "balance_holes",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "volute_ratio",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "impeller_roughness",
        unit: "m",
        formula: None,
    },
    ParamSpec {
        name: "volute_channels",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "volute_wrap_deg",
        unit: "deg",
        formula: None,
    },
    ParamSpec {
        name: "incidence_deg",
        unit: "deg",
        formula: None,
    },
    ParamSpec {
        name: "beta_bow1_deg",
        unit: "deg",
        formula: None,
    },
    ParamSpec {
        name: "beta_bow2_deg",
        unit: "deg",
        formula: None,
    },
    ParamSpec {
        name: "beta_bow1_hub_deg",
        unit: "deg",
        formula: None,
    },
    ParamSpec {
        name: "beta_bow2_hub_deg",
        unit: "deg",
        formula: None,
    },
    ParamSpec {
        name: "beta_bow1_shroud_deg",
        unit: "deg",
        formula: None,
    },
    ParamSpec {
        name: "beta_bow2_shroud_deg",
        unit: "deg",
        formula: None,
    },
    ParamSpec {
        name: "beta_hold1",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "beta_hold2",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "blade_thickness_hub",
        unit: "m",
        formula: None,
    },
    ParamSpec {
        name: "blade_thickness_shroud",
        unit: "m",
        formula: None,
    },
    ParamSpec {
        name: "draft_angle_deg",
        unit: "deg",
        formula: None,
    },
    ParamSpec {
        name: "outlet_width",
        unit: "m",
        formula: None,
    },
    ParamSpec {
        name: "outlet_hub_radius",
        unit: "m",
        formula: None,
    },
    ParamSpec {
        name: "eye_diameter",
        unit: "m",
        formula: None,
    },
    ParamSpec {
        name: "radial_inlet",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "nss",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "cm_ratio",
        unit: "1",
        formula: None,
    },
    ParamSpec {
        name: "slip",
        unit: "1",
        formula: Some("design.slip_factor"),
    },
    ParamSpec {
        name: "cu2",
        unit: "m/s",
        formula: Some("design.cu2"),
    },
    ParamSpec {
        name: "nq",
        unit: "1",
        formula: Some("similarity.nq"),
    },
    ParamSpec {
        name: "dn",
        unit: "1",
        formula: Some("design.specific_diameter"),
    },
    ParamSpec {
        name: "sigma",
        unit: "1",
        formula: Some("design.thoma_sigma"),
    },
    ParamSpec {
        name: "d0",
        unit: "m",
        formula: Some("design.d0"),
    },
    ParamSpec {
        name: "d1",
        unit: "m",
        formula: Some("design.d1"),
    },
    ParamSpec {
        name: "b1",
        unit: "m",
        formula: Some("design.b1"),
    },
    ParamSpec {
        name: "u2",
        unit: "m/s",
        formula: Some("design.u2"),
    },
    ParamSpec {
        name: "d2",
        unit: "m",
        formula: Some("design.d2"),
    },
    ParamSpec {
        name: "qth",
        unit: "m3/s",
        formula: Some("design.qth"),
    },
    ParamSpec {
        name: "cm2",
        unit: "m/s",
        formula: Some("design.cm2"),
    },
    ParamSpec {
        name: "b2",
        unit: "m",
        formula: Some("design.b2"),
    },
    ParamSpec {
        name: "eta_h",
        unit: "1",
        formula: Some("design.statistical_hydraulic_efficiency"),
    },
    ParamSpec {
        name: "eta_v",
        unit: "1",
        formula: Some("design.volumetric_efficiency_gulich"),
    },
    ParamSpec {
        name: "eta",
        unit: "1",
        formula: Some("design.loss_efficiency"),
    },
    ParamSpec {
        name: "p_hyd",
        unit: "W",
        formula: Some("perf.hydraulic_power"),
    },
    ParamSpec {
        name: "p_shaft",
        unit: "W",
        formula: Some("design.shaft_power"),
    },
    ParamSpec {
        name: "torque",
        unit: "N*m",
        formula: Some("mech.shaft_torque"),
    },
    ParamSpec {
        name: "p_max",
        unit: "W",
        formula: Some("design.max_power"),
    },
    ParamSpec {
        name: "p_hyd_loss",
        unit: "W",
        formula: Some("design.hydraulic_loss"),
    },
    ParamSpec {
        name: "p_vol_loss",
        unit: "W",
        formula: Some("design.volumetric_loss"),
    },
    ParamSpec {
        name: "p_mech_loss",
        unit: "W",
        formula: Some("design.bearing_seal_loss"),
    },
    ParamSpec {
        name: "p_disk_loss",
        unit: "W",
        formula: Some("design.disk_friction_loss"),
    },
    ParamSpec {
        name: "npshr_d",
        unit: "m",
        formula: Some("design.npsh3_inlet"),
    },
    ParamSpec {
        name: "h0",
        unit: "m",
        formula: Some("design.shutoff_head"),
    },
    ParamSpec {
        name: "r3",
        unit: "m",
        formula: Some("design.volute_base_radius"),
    },
    ParamSpec {
        name: "b3",
        unit: "m",
        formula: Some("design.volute_width"),
    },
    ParamSpec {
        name: "c3",
        unit: "m/s",
        formula: Some("design.volute_inlet_velocity"),
    },
    ParamSpec {
        name: "a360",
        unit: "m2",
        formula: Some("design.volute_throat_area_ratio"),
    },
    ParamSpec {
        name: "d360",
        unit: "m",
        formula: Some("design.volute_throat_diameter"),
    },
    ParamSpec {
        name: "r4",
        unit: "m",
        formula: Some("design.volute_outer_radius"),
    },
];

/// Busca la especificación de un parámetro del diseño.
pub fn param_spec(name: &str) -> Option<&'static ParamSpec> {
    PARAM_SPECS.iter().find(|spec| spec.name == name)
}

/// Factor de anchura de la voluta por defecto, `B3 = B2 + c·D2` (Srinivasan 2017, ec. 5.8).
pub const DEFAULT_VOLUTE_C: f64 = 0.05;

/// Factor de diámetro efectivo de la garganta por defecto (Srinivasan 2017, D2.2).
pub const DEFAULT_K_EFF: f64 = 1.1;

/// Razón de deceleración c3q/c2 de la garganta de la voluta por defecto:
/// Gülich 2020, tabla 10.2 (fila 9, «no mucho menor que 0,8») y p. 180. Con
/// 1,0 sale la garganta de Srinivasan (D2.2).
pub const DEFAULT_VOLUTE_RATIO: f64 = 0.8;

/// Intervalo admitido para la razón c3q/c2 de la garganta.
pub const VOLUTE_RATIO_RANGE: (f64, f64) = (0.5, 1.0);

/// Intervalo del ángulo de envolvente de una voluta doble en que vale la
/// tabla 9.7 (1), en grados.
pub const VOLUTE_WRAP_RANGE_DEG: (f64, f64) = (90.0, 180.0);

/// Espesor del borde de ataque de la lengua frente a d2 (Gülich 2020, p. 493).
const CUTWATER_THICKNESS_RATIO: f64 = 0.02;

/// Anillos y agujeros de equilibrio reales, en SI.
#[derive(Debug, Clone, PartialEq)]
pub struct CasingLeakage {
    /// Holgura diametral de los dos anillos.
    pub seal_clearance: f64,
    pub seal_length: f64,
    pub rear_seal_diameter: f64,
    pub rear_seal_length: f64,
    pub balance_hole_count: u32,
    pub balance_hole_diameter: f64,
    /// Diámetro del círculo de los agujeros.
    pub balance_hole_circle: f64,
    /// Diámetro del cierre del eje. `None`: el empuje usa el cubo.
    pub shaft_seal_diameter: Option<f64>,
}

/// Lo que una carcasa existente le impone al rodete, en SI.
#[derive(Debug, Clone, PartialEq)]
pub struct CasingFit {
    pub d2: f64,
    pub neck_diameter: f64,
    pub eye_diameter_max: f64,
    pub bore_diameter: f64,
    pub hub_diameter: f64,
    pub b3: f64,
    pub cutwater_radius: f64,
    pub channels: u32,
    /// Separación entre lenguas, grados. Solo con 2 canales.
    pub wrap_deg: Option<f64>,
    /// Área de garganta de cada canal. `None`: sin dato.
    pub throat_area: Option<f64>,
    /// `None`: sin datos de fuga.
    pub leakage: Option<CasingLeakage>,
}

impl CasingLeakage {
    /// Que quepan: solo geometría, sin rangos inventados. La holgura rara la
    /// señala `HM-DES-045`, con la ec. (3.12) de Gülich.
    fn validate_fit(&self, hub: f64, neck: f64) -> Result<(), FieldError> {
        let wrong = |name: &'static str, value: f64, wanted: &str| FieldError {
            name,
            message: format!("`casing.{name}` = {value} no es válido; {wanted}"),
        };
        let shortest = self.seal_length.min(self.rear_seal_length);
        if self.seal_clearance >= shortest {
            return Err(wrong(
                "seal_clearance",
                self.seal_clearance,
                "debe ser menor que el largo de los anillos",
            ));
        }
        if self.seal_length >= neck {
            return Err(wrong(
                "seal_length",
                self.seal_length,
                "debe ser menor que el cuello",
            ));
        }
        if self.rear_seal_length >= self.rear_seal_diameter {
            return Err(wrong(
                "rear_seal_length",
                self.rear_seal_length,
                "debe ser menor que su diámetro",
            ));
        }
        let (circle, hole) = (self.balance_hole_circle, self.balance_hole_diameter);
        if hole >= (self.rear_seal_diameter - hub) / 2.0 {
            return Err(wrong(
                "balance_hole_diameter",
                hole,
                "no cabe entre el cubo y el anillo trasero",
            ));
        }
        if circle - hole <= hub || circle + hole >= self.rear_seal_diameter {
            return Err(wrong(
                "balance_hole_circle",
                circle,
                "los agujeros deben quedar entre el cubo y el anillo trasero",
            ));
        }
        let spacing = circle * (std::f64::consts::PI / f64::from(self.balance_hole_count)).sin();
        if self.balance_hole_count > 1 && spacing <= hole {
            return Err(wrong(
                "balance_hole_count",
                f64::from(self.balance_hole_count),
                "los agujeros se solapan en su círculo",
            ));
        }
        Ok(())
    }
}

impl CasingFit {
    /// Una cota fuera de dominio no debe dar un diseño: D2 negativo daría ψ
    /// positivo, porque la fórmula lo eleva al cuadrado.
    pub fn validate(&self) -> Result<(), FieldError> {
        let problem = |name: &'static str, shown: &str, wanted: &str| FieldError {
            name,
            message: format!("`casing.{name}` = {shown} no es válido; {wanted}"),
        };
        let sizes = [
            ("d2", self.d2),
            ("neck_diameter", self.neck_diameter),
            ("eye_diameter_max", self.eye_diameter_max),
            ("bore_diameter", self.bore_diameter),
            ("hub_diameter", self.hub_diameter),
            ("b3", self.b3),
            ("cutwater_radius", self.cutwater_radius),
            ("throat_area", self.throat_area.unwrap_or(1.0)),
        ];
        for (name, value) in sizes {
            if !value.is_finite() || value <= 0.0 {
                return Err(problem(
                    name,
                    &value.to_string(),
                    "debe ser positivo y finito",
                ));
            }
        }
        let nested = [
            (
                "bore_diameter",
                self.bore_diameter,
                "hub_diameter",
                self.hub_diameter,
            ),
            (
                "hub_diameter",
                self.hub_diameter,
                "eye_diameter_max",
                self.eye_diameter_max,
            ),
            (
                "eye_diameter_max",
                self.eye_diameter_max,
                "neck_diameter",
                self.neck_diameter,
            ),
            ("neck_diameter", self.neck_diameter, "d2", self.d2),
        ];
        for (name, small, larger, large) in nested {
            if small >= large {
                return Err(problem(
                    name,
                    &small.to_string(),
                    &format!("debe ser menor que `{larger}`"),
                ));
            }
        }
        if 2.0 * self.cutwater_radius <= self.d2 {
            return Err(problem(
                "cutwater_radius",
                &self.cutwater_radius.to_string(),
                "deja la lengua dentro del rodete: debe ser mayor que d2/2",
            ));
        }
        if !matches!(self.channels, 1 | 2) {
            return Err(problem(
                "channels",
                &self.channels.to_string(),
                "debe ser 1 o 2",
            ));
        }
        if let Some(leakage) = &self.leakage {
            let sizes = [
                ("seal_clearance", leakage.seal_clearance),
                ("seal_length", leakage.seal_length),
                ("rear_seal_diameter", leakage.rear_seal_diameter),
                ("rear_seal_length", leakage.rear_seal_length),
                ("balance_hole_diameter", leakage.balance_hole_diameter),
                ("balance_hole_circle", leakage.balance_hole_circle),
                (
                    "shaft_seal_diameter",
                    leakage.shaft_seal_diameter.unwrap_or(1.0),
                ),
            ];
            for (name, value) in sizes {
                if !value.is_finite() || value <= 0.0 {
                    return Err(problem(
                        name,
                        &value.to_string(),
                        "debe ser positivo y finito",
                    ));
                }
            }
            if leakage.balance_hole_count == 0 {
                return Err(problem("balance_hole_count", "0", "debe ser al menos 1"));
            }
            let rear = leakage.rear_seal_diameter;
            if rear <= self.hub_diameter || rear >= self.d2 {
                return Err(problem(
                    "rear_seal_diameter",
                    &rear.to_string(),
                    "debe quedar entre `hub_diameter` y `d2`",
                ));
            }
            // Después del encaje: el borde de los agujeros solo significa algo si
            // estos caben entre el cubo y el anillo trasero.
            leakage.validate_fit(self.hub_diameter, self.neck_diameter)?;
            if let Some(seal) = leakage.shaft_seal_diameter {
                let limits = [
                    (self.neck_diameter, "debe ser menor que `neck_diameter`"),
                    (rear, "debe ser menor que `rear_seal_diameter`"),
                    (
                        leakage.balance_hole_circle - leakage.balance_hole_diameter,
                        "debe quedar por dentro de los agujeros de equilibrio",
                    ),
                ];
                if let Some((_, wanted)) = limits.iter().find(|(limit, _)| seal >= *limit) {
                    return Err(problem("shaft_seal_diameter", &seal.to_string(), wanted));
                }
            }
        }
        let (low, high) = VOLUTE_WRAP_RANGE_DEG;
        match (self.channels, self.wrap_deg) {
            (1, None) => {}
            (1, Some(wrap)) => {
                return Err(problem("wrap", &wrap.to_string(), "solo va con 2 canales"));
            }
            (_, None) => return Err(problem("wrap", "nada", "hace falta con 2 canales")),
            (_, Some(wrap)) => {
                if !wrap.is_finite() || !(low..=high).contains(&wrap) {
                    return Err(problem(
                        "wrap",
                        &wrap.to_string(),
                        &format!("debe estar entre {low} y {high} grados"),
                    ));
                }
            }
        }
        Ok(())
    }
}

pub use hm_geometry::blade_setup::{
    BladeAngleSpanParams, BladeLoadingSpanParams, BladeSetup, BladeShape, BlockageMode,
    CONFORMAL_HANDLE_RANGE, CONST_BETA_MAX, ConformalSpanParams, DraftAnchor, MeanLineMode,
    MeanLineSetup, PolylineInput, PreSwirl, RotorFamily, RotorLaw, SPAN_COUNT_RANGE, SlipModel,
    SpanCoupling, SpecialRotor, StackingMode, ThicknessDirection, ThicknessLaw,
};

/// Tipo de rodete radial o semiaxial que se diseña.
///
/// La diferencia de fondo está en el borde de salida: el radial cierra en un
/// cilindro de radio d2a/2 y el semiaxial en un borde oblicuo, con el cubo en
/// d2i < d2a. Gülich 2020, §7.5, p. 445: el semiaxial se diseña entre nq 30 y
/// 200, con el óptimo entre 40 y 160; por debajo de 50 se parece al radial y
/// por encima de 150 el deslizamiento es incierto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpellerKind {
    /// Borde de salida cilíndrico, d2i = d2a.
    Radial,
    /// Borde de salida oblicuo, d2i/d2a de las ecs. (7.13) y (7.14).
    SemiAxial,
}

impl ImpellerKind {
    /// El nombre que se escribe en el `.hmf`.
    #[must_use]
    pub fn token(self) -> &'static str {
        match self {
            Self::Radial => "radial",
            Self::SemiAxial => "semi_axial",
        }
    }
}

/// Rango de nq de un rodete radial de voluta de una etapa (Gülich 2020,
/// §2.3.3, p. 59). Fuera de él se avisa, pero se calcula.
pub const RADIAL_NQ_RANGE: (f64, f64) = (7.0, 100.0);

/// Rango de diseño de un rodete semiaxial (Gülich 2020, §7.5, p. 445). El
/// óptimo hidráulico es 40..160.
pub const SEMI_AXIAL_NQ_RANGE: (f64, f64) = (30.0, 200.0);

/// nq de referencia de la forma meridiana semiaxial (Gülich 2020, ec. 7.12).
const SEMI_AXIAL_NQ_REF: f64 = 200.0;
/// nq de referencia del diámetro medio de salida (Gülich 2020, ec. 7.13).
const SEMI_AXIAL_D2M_NQ_REF: f64 = 30.0;

/// Ángulo de la línea de corriente exterior con la normal al eje, grados
/// (Gülich 2020, ec. 7.12). 0 es radial; 90, axial.
#[must_use]
pub fn semi_axial_outlet_angle_deg(nq: f64) -> f64 {
    (90.0 * (nq / SEMI_AXIAL_NQ_REF).powf(0.74)).clamp(0.0, 90.0)
}

/// d2i/d2a de un rodete semiaxial (Gülich 2020, ecs. 7.13 y 7.14): el
/// diámetro de correlación d2m sale de la primera y el del cubo de la
/// segunda. Con nq = 30 da 1 (radial); con 200, 0,52.
fn semi_axial_hub_ratio(nq: f64) -> f64 {
    let mean = (-0.04 * (nq / SEMI_AXIAL_D2M_NQ_REF - 1.0)).exp();
    (2.0 * mean * mean - 1.0).sqrt()
}

/// Extremo inferior del intervalo de voluta de Pfleiderer, 0,65…0,85.
/// Gülich cita el intervalo y no elige un valor. El motor usa este cuando
/// no se escribe `pfleiderer_a`.
pub const PFLEIDERER_VOLUTE_A: f64 = 0.65;

/// Número de experiencia a que admite el motor: del álabe guiado (0,6) al
/// extremo de flujo mixto (1,2) de la tabla de Pfleiderer.
pub const PFLEIDERER_A_RANGE: (f64, f64) = (0.6, 1.2);

/// t/L del inductor que admite el motor. Gülich no acota el cociente: el
/// extremo superior es del motor. El 0 no entra.
pub const INDUCER_PITCH_MAX: f64 = 5.0;

/// f1 que ya multiplica `design.slip_factor`. El flujo mixto lo cambia por
/// `design.slip_f1` sin reescribir la fórmula radial.
const RADIAL_SLIP_F1: f64 = 0.98;

/// Selecciones que se pueden fijar desde el proyecto.
#[derive(Debug, Clone, Default)]
pub struct DesignOptions {
    pub psi: Option<f64>,
    pub phi: Option<f64>,
    pub beta2_rad: Option<f64>,
    pub blade_count: Option<u32>,
    pub c0: Option<f64>,
    pub cm0: Option<f64>,
    pub a: Option<f64>,
    pub j: Option<f64>,
    pub margin: Option<f64>,
    pub k3: Option<f64>,
    pub volute_width_factor: Option<f64>,
    pub k_eff: Option<f64>,
    /// Razón c3q/c2 de la garganta de la voluta. Sin dato,
    /// [`DEFAULT_VOLUTE_RATIO`]. Entre 0,5 y 1.
    pub volute_ratio: Option<f64>,
    /// Holgura diametral del anillo de desgaste delantero, m. Sin dato, la de
    /// Gülich ec. (3.12). Solo entra en el contraste de fugas `seal_eta_v`.
    pub seal_clearance: Option<f64>,
    /// Rendimiento volumétrico del rodete. Sin dato, el de Gülich 3.5.10
    /// ([`gulich_volumetric_efficiency`]). Entre 0 y 1, sin incluir los
    /// extremos. Dimensiona Qth, φ y b2 y entra en el análisis de pérdidas.
    pub eta_v: Option<f64>,
    /// Ángulo de envolvente de la voluta interior, en grados, de una voluta
    /// doble (90..180°). `None` es una voluta simple. Solo cambia el empuje
    /// radial (Gülich tabla 9.7 (1)): kR = FDsp·kR0 de 0 a 1,1·Qd.
    pub volute_wrap_deg: Option<f64>,
    /// Incidencia del álabe a la entrada i1, en grados: β1B es arctan(τ1·cm0/u1)
    /// más i1. Sin dato, [`geometry::DEFAULT_INCIDENCE_DEG`] (2°, centro de los
    /// 0..4° de Gülich p. 411). Entre 0 y [`INCIDENCE_RANGE_DEG`].1. Mueve
    /// QSF, QW, QPS y w1q/w1m (HM-DES-035), no el NPSH3.
    pub incidence_deg: Option<f64>,
    /// Desviación de β(r) respecto de la recta de β1 a β2, en grados, en las
    /// dos manijas de la Bézier cúbica ([`geometry::beta_profile`]). Sin dato,
    /// 0: la línea media recta de siempre. Entre [`BETA_BOW_RANGE_DEG`].
    pub beta_bow1_deg: Option<f64>,
    pub beta_bow2_deg: Option<f64>,
    /// Desviación de β en el cubo, en grados, en las dos manijas de la Bézier
    /// ([`geometry::beta_profile`]). Sin dato, la de [`Self::beta_bow1_deg`] y
    /// [`Self::beta_bow2_deg`]. Solo se usa por encima de
    /// [`CYLINDRICAL_BLADE_MAX_NQ`], donde el álabe tiene fibras.
    pub beta_bow1_hub_deg: Option<f64>,
    pub beta_bow2_hub_deg: Option<f64>,
    /// Desviación de β en la tapa. Mismo criterio que la del cubo.
    pub beta_bow1_shroud_deg: Option<f64>,
    pub beta_bow2_shroud_deg: Option<f64>,
    /// Ajustes opcionales de cubo a tapa, en el orden de `Fiber::SECTIONS`.
    pub blade_sections: Option<[geometry::BladeSectionAngles; 5]>,
    pub blade_edges: blade_edges::BladeEdges,
    /// Fracción de la abscisa en la que β se queda en β del borde de ataque.
    /// La abscisa es la de [`Self::beta_abscissa`]: sin dato, r en el álabe
    /// cilíndrico y el arco meridional en cada fibra. Sin dato, 0: no hay
    /// tramo plano. Entre 0 y 1, sin el 1, y con
    /// [`Self::beta_hold2`] la suma es menor que 1. No es una página de
    /// Gülich: el arco cúbico no deja un tramo plano sin mover sus manijas.
    pub beta_hold1: Option<f64>,
    /// Fracción de la abscisa en la que β se queda en β del borde de salida.
    /// Mismo criterio que [`Self::beta_hold1`].
    pub beta_hold2: Option<f64>,
    /// Abscisa sobre la que se reparte β ([`geometry::BladeAbscissa`]). Sin
    /// dato, el radio en el álabe cilíndrico (nq ≤ 40) y el arco meridional
    /// en las fibras (nq > 40), que es lo de siempre. No mueve los extremos
    /// ni cambia la definición de θ; mueve dónde caen la desviación cúbica y
    /// el tramo plano. No es una página de Gülich.
    pub beta_abscissa: Option<geometry::BladeAbscissa>,
    /// Espesor de metal del álabe en el cubo, m, normal a la línea media.
    /// Sin dato, el nominal de Gülich (tabla 14.3). El bloqueo de esa fibra
    /// lo usa en la entrada; en la salida usa la mitad (ec. T14.3.2).
    pub blade_thickness_hub: Option<f64>,
    pub blade_shape: BladeShape,
    /// Configuración moderna de línea media (`(t, m)`, `(x, β)`, apilamiento, spans).
    pub mean_line: Option<MeanLineSetup>,
    /// Ley de distribución de espesor de cuerpo (`None` conserva compatibilidad legacy).
    pub thickness_law: Option<ThicknessLaw>,
    /// Dirección en la que se aplica el espesor sobre la superficie media.
    pub thickness_direction: ThicknessDirection,
    pub blockage_mode: BlockageMode,
    pub shockless_ratio: Option<f64>,
    /// Prerrotación del flujo a la entrada. `None` es entrada axial (`c1u = 0`).
    pub pre_swirl: Option<PreSwirl>,
    pub draft_anchor: DraftAnchor,
    pub trailing_hub: Option<f64>,
    pub trailing_shroud: Option<f64>,
    /// Espesor de metal del álabe en la tapa, m. Mismo criterio que el cubo.
    /// La fibra media lleva el promedio de los dos: el triángulo que
    /// dimensiona no privilegia un extremo. Ese promedio no es una página
    /// de Gülich; es el mismo criterio con que el deslizamiento junta cubo
    /// y tapa. No se combina con [`Self::draft_angle_deg`]: los dos fijan
    /// este metal.
    pub blade_thickness_shroud: Option<f64>,
    /// Ángulo de desmoldeo, grados, de cubo a tapa. Sin dato, la tapa usa
    /// su espesor escrito o el nominal. Con dato, y sin espesor de tapa,
    /// e_tapa = e_cubo − b·tan δ, donde b es la longitud del borde de salida.
    /// Entre 0 y [`DRAFT_ANGLE_MAX_DEG`]. El 0 deja las dos fibras iguales.
    /// No es una página de Gülich. No mueve D2 ni un β2 escrito.
    pub draft_angle_deg: Option<f64>,
    /// Radio de salida del cubo, m. La forma 3D permite un borde oblicuo.
    /// Sin dato, coincide con la tapa en el radial y sigue Gülich §7.5 en el semiaxial.
    pub outlet_hub_radius: Option<f64>,
    /// Ancho de descarga medido sobre el borde, m. Vacío: automático.
    pub outlet_width: Option<f64>,
    /// Número de lenguas de la voluta zLe: 1 en una voluta simple (por
    /// defecto), 2 en una doble. Con un zLe par se evita un Z par (Gülich
    /// p. 491).
    pub volute_channels: Option<u32>,
    /// Rugosidad de arena equivalente del rodete, m (Gülich 3.10.5). Sin dato
    /// el rodete se trata como liso, que es lo que dejaba la v0.8. Multiplica
    /// el rozamiento de discos por fR (3.6.6).
    pub impeller_roughness: Option<f64>,
    /// El rodete tiene agujeros de equilibrio: la fuga de Gülich 3.5.10 se
    /// duplica (zH = 2).
    pub balance_holes: bool,
    /// Deslizamiento. Sin dato, [`SlipModel::GulichWiesner`].
    pub slip_model: SlipModel,
    /// γ escrito. Solo vale con [`SlipModel::User`]. Mayor que 0 y hasta 1.
    pub slip_user: Option<f64>,
    /// Número de experiencia de Pfleiderer. Sin dato, [`PFLEIDERER_VOLUTE_A`].
    pub pfleiderer_a: Option<f64>,
    /// Tipo de rodete (`None` = radial).
    pub impeller: Option<ImpellerKind>,
    /// t/L del inductor. Obligatorio con [`SlipModel::Inducer`], mayor que
    /// 0 y hasta [`INDUCER_PITCH_MAX`].
    pub inducer_pitch_ratio: Option<f64>,
    /// Aspiración radial: λc = [`NPSH_LAMBDA_C_RADIAL`] (1,25, centro de
    /// 1,2..1,35). `false` es entrada axial, λc = [`NPSH_LAMBDA_C`] (1,1,
    /// Gülich ec. 6.10–6.11). El 1,25 no es una página de Gülich.
    pub radial_inlet: bool,
    /// Velocidad específica de aspiración europea,
    /// nss = n[rpm]·√Q[m³/s] / NPSH^0,75. Si está y c0, cm0 y J no, el ojo
    /// se dimensiona para ese NPSH3. Si no, se minimiza el NPSH3. Un c0, cm0
    /// o J escrito manda.
    pub suction_specific_speed: Option<f64>,
    /// Diámetro físico de ojo D1, en m. Al fijarlo, se recalculan c0, cm0 y
    /// J con el área libre alrededor del cubo.
    pub eye_diameter: Option<f64>,
    /// cm2/cm1 pedido. Si está y φ no, fija φ = razón·cm0/u2 y con ello b2.
    /// Si φ también está, φ manda.
    pub meridional_ratio: Option<f64>,
    /// Carcasa existente. Con ella, D2 es dato y ψ, resultado.
    pub casing: Option<CasingFit>,
}

impl DesignOptions {
    /// El tipo de rodete aplicado (`Radial` por defecto).
    #[must_use]
    pub fn impeller_kind(&self) -> ImpellerKind {
        self.impeller.unwrap_or(ImpellerKind::Radial)
    }

    /// Anillos y agujeros reales, si la carcasa los declara.
    fn leakage_data(&self) -> Option<&CasingLeakage> {
        self.casing.as_ref()?.leakage.as_ref()
    }

    /// Valida las opciones que no dependen de valores calculados.
    pub fn validate(&self) -> Result<(), FieldError> {
        if let Some(casing) = &self.casing {
            casing.validate()?;
        }

        if let Some(value) = self.eta_v
            && (!value.is_finite() || value <= 0.0 || value >= 1.0)
        {
            return Err(FieldError {
                name: "eta_v_fixed",
                message: format!(
                    "`eta_v` (parámetro `eta_v_fixed`, opción `--eta-v`) = {value} no es válido; debe estar entre 0 y 1 sin incluirlos"
                ),
            });
        }

        if let Some(value) = self.volute_wrap_deg
            && (!value.is_finite()
                || !(VOLUTE_WRAP_RANGE_DEG.0..=VOLUTE_WRAP_RANGE_DEG.1).contains(&value))
        {
            return Err(FieldError {
                name: "volute_wrap_deg",
                message: format!(
                    "`volute_wrap_deg` = {value} no es válido; debe estar entre {} y {} grados",
                    VOLUTE_WRAP_RANGE_DEG.0, VOLUTE_WRAP_RANGE_DEG.1
                ),
            });
        }

        if let Some(value) = self.incidence_deg
            && (!value.is_finite()
                || !(INCIDENCE_RANGE_DEG.0..=INCIDENCE_RANGE_DEG.1).contains(&value))
        {
            return Err(FieldError {
                name: "incidence_deg",
                message: format!(
                    "`incidence_deg` = {value} no es válido; debe estar entre {} y {} grados",
                    INCIDENCE_RANGE_DEG.0, INCIDENCE_RANGE_DEG.1
                ),
            });
        }

        for (name, value) in [
            ("beta_bow1_deg", self.beta_bow1_deg),
            ("beta_bow2_deg", self.beta_bow2_deg),
            ("beta_bow1_hub_deg", self.beta_bow1_hub_deg),
            ("beta_bow2_hub_deg", self.beta_bow2_hub_deg),
            ("beta_bow1_shroud_deg", self.beta_bow1_shroud_deg),
            ("beta_bow2_shroud_deg", self.beta_bow2_shroud_deg),
        ] {
            if let Some(value) = value
                && (!value.is_finite()
                    || !(BETA_BOW_RANGE_DEG.0..=BETA_BOW_RANGE_DEG.1).contains(&value))
            {
                return Err(FieldError {
                    name,
                    message: format!(
                        "`{name}` = {value} no es válido; debe estar entre {} y {} grados",
                        BETA_BOW_RANGE_DEG.0, BETA_BOW_RANGE_DEG.1
                    ),
                });
            }
        }

        for (name, value) in [
            ("beta_hold1", self.beta_hold1),
            ("beta_hold2", self.beta_hold2),
        ] {
            if let Some(value) = value
                && !(value.is_finite() && (0.0..1.0).contains(&value))
            {
                return Err(FieldError {
                    name,
                    message: format!(
                        "`{name}` = {value} no es válido; debe estar entre 0 y 1, sin el 1"
                    ),
                });
            }
        }
        let hold1 = self.beta_hold1.unwrap_or(0.0);
        let hold2 = self.beta_hold2.unwrap_or(0.0);
        if hold1 + hold2 >= 1.0 {
            return Err(FieldError {
                name: "beta_hold1",
                message: format!(
                    "`beta_hold1` = {hold1} y `beta_hold2` = {hold2} no dejan tramo de \
                     transición: su suma tiene que ser menor que 1"
                ),
            });
        }

        for (name, value) in [
            ("blade_thickness_hub", self.blade_thickness_hub),
            ("blade_thickness_shroud", self.blade_thickness_shroud),
            ("trailing_hub", self.trailing_hub),
            ("trailing_shroud", self.trailing_shroud),
        ] {
            if let Some(value) = value
                && (!value.is_finite() || value <= 0.0 || value > BLADE_THICKNESS_MAX)
            {
                return Err(FieldError {
                    name,
                    message: format!(
                        "`{name}` = {value} no es válido; debe ser mayor que 0 y hasta \
                         {BLADE_THICKNESS_MAX} m"
                    ),
                });
            }
        }
        if self.draft_angle_deg.is_some()
            && match self.draft_anchor {
                DraftAnchor::Hub => self.blade_thickness_shroud.is_some(),
                DraftAnchor::Shroud => self.blade_thickness_hub.is_some(),
            }
        {
            return Err(FieldError {
                name: "draft_angle_deg",
                message: "El desmoldeo (`draft_angle_deg`) calcula el espesor de la pared opuesta a la seleccionada. Deja ese espesor en automático."
                    .to_string(),
            });
        }
        if let Some(value) = self.draft_angle_deg
            && (!value.is_finite() || !(0.0..=DRAFT_ANGLE_MAX_DEG).contains(&value))
        {
            return Err(FieldError {
                name: "draft_angle_deg",
                message: format!(
                    "`draft_angle_deg` = {value} no es válido; debe estar entre 0 y \
                     {DRAFT_ANGLE_MAX_DEG} grados"
                ),
            });
        }
        if let Some(value) = self.outlet_hub_radius
            && (!value.is_finite() || value <= 0.0)
        {
            return Err(FieldError {
                name: "outlet_hub_radius",
                message: format!(
                    "`outlet_hub_radius` = {value} no es válido; debe ser mayor que 0"
                ),
            });
        }
        if let Some(width) = self.outlet_width {
            if !width.is_finite() || width <= 0.0 {
                return Err(FieldError {
                    name: "outlet_width",
                    message: "El ancho de salida debe ser finito y positivo.".into(),
                });
            }
            if self.phi.is_some() || self.meridional_ratio.is_some() {
                return Err(FieldError {
                    name: "outlet_width",
                    message: "El ancho de salida fija cm₂ y φ por continuidad. Deja φ y cm₂/cm₁ en automático.".into(),
                });
            }
        }
        if let Some(value) = self.eye_diameter
            && (!value.is_finite() || value <= 0.0)
        {
            return Err(FieldError {
                name: "eye_diameter",
                message: "El diámetro de ojo D1 debe ser finito y positivo.".to_string(),
            });
        }

        if let Some(ratio) = self.shockless_ratio
            && (!ratio.is_finite() || ratio <= 0.0 || self.slip_model == SlipModel::Inducer)
        {
            return Err(FieldError {
                name: "shockless_ratio",
                message: "La relación de caudal sin choque debe ser positiva y requiere un rodete sin inductor.".into(),
            });
        }
        if let Some(swirl) = self.pre_swirl
            && !swirl.valid()
        {
            return Err(FieldError {
                name: "pre_swirl",
                message: "La prerrotación de entrada no es válida (α1 entre 15° y 165°, o velocidad/momento finitos).".into(),
            });
        }
        if self.slip_model == SlipModel::User && self.slip_user.is_none() {
            return Err(FieldError {
                name: "slip_user",
                message: "`slip_user` no es válido; con el deslizamiento escrito hace falta γ"
                    .to_string(),
            });
        }
        if let Some(value) = self.slip_user
            && (!value.is_finite() || value <= 0.0 || value > 1.0)
        {
            return Err(FieldError {
                name: "slip_user",
                message: format!(
                    "`slip_user` = {value} no es válido; debe ser mayor que 0 y hasta 1"
                ),
            });
        }
        if let Some(value) = self.pfleiderer_a
            && (!value.is_finite()
                || !(PFLEIDERER_A_RANGE.0..=PFLEIDERER_A_RANGE.1).contains(&value))
        {
            return Err(FieldError {
                name: "pfleiderer_a",
                message: format!(
                    "`pfleiderer_a` = {value} no es válido; debe estar entre {} y {}",
                    PFLEIDERER_A_RANGE.0, PFLEIDERER_A_RANGE.1
                ),
            });
        }

        if let Some(mean_line) = &self.mean_line
            && !mean_line.valid()
        {
            return Err(FieldError {
                name: "mean_line",
                message: "`mean_line` contiene parámetros fuera de rango (spans 2..=9, \
                          manijas 0.05..=0.95, tramo recto 0..=0.4 o polilínea inválida)"
                    .to_string(),
            });
        }

        if let Some(law) = self.thickness_law
            && !law.valid()
        {
            return Err(FieldError {
                name: "thickness_law",
                message: "`thickness_law` tiene puntos de control Bézier fuera de rango".to_string(),
            });
        }

        if self.slip_model == SlipModel::Wastewater
            && let Some(count) = self.blade_count
            && !(1..=3).contains(&count)
        {
            return Err(FieldError {
                name: "blade_count",
                message: format!(
                    "`blade_count` = {count} no es válido; el agua sucia usa 1, 2 o 3 álabes"
                ),
            });
        }

        if self.slip_model == SlipModel::Inducer && self.inducer_pitch_ratio.is_none() {
            return Err(FieldError {
                name: "inducer_pitch_ratio",
                message: "`inducer_pitch_ratio` no es válido; el inductor necesita t/L".to_string(),
            });
        }
        if let Some(value) = self.inducer_pitch_ratio
            && (!value.is_finite() || value <= 0.0 || value > INDUCER_PITCH_MAX)
        {
            return Err(FieldError {
                name: "inducer_pitch_ratio",
                message: format!(
                    "`inducer_pitch_ratio` = {value} no es válido; debe ser mayor que 0 y hasta \
                     {INDUCER_PITCH_MAX}"
                ),
            });
        }

        if self.volute_channels == Some(0) {
            return Err(FieldError {
                name: "volute_channels",
                message: "`volute_channels` = 0 no es válido; debe ser al menos 1".to_string(),
            });
        }

        if let Some(value) = self.volute_ratio
            && (!value.is_finite()
                || !(VOLUTE_RATIO_RANGE.0..=VOLUTE_RATIO_RANGE.1).contains(&value))
        {
            return Err(FieldError {
                name: "volute_ratio",
                message: format!(
                    "`volute_ratio` = {value} no es válido; debe estar entre {} y {}",
                    VOLUTE_RATIO_RANGE.0, VOLUTE_RATIO_RANGE.1
                ),
            });
        }

        if let Some(value) = self.suction_specific_speed
            && (!value.is_finite()
                || !(SUCTION_SPECIFIC_SPEED_RANGE.0..=SUCTION_SPECIFIC_SPEED_RANGE.1)
                    .contains(&value))
        {
            return Err(FieldError {
                name: "nss",
                message: format!(
                    "`nss` = {value} no es válido; debe estar entre {} y {}. \
                     Por encima de {} este impulsor radial no lo dimensiona",
                    SUCTION_SPECIFIC_SPEED_RANGE.0,
                    SUCTION_SPECIFIC_SPEED_RANGE.1,
                    SUCTION_SPECIFIC_SPEED_RANGE.1
                ),
            });
        }

        if let Some(value) = self.meridional_ratio
            && (!value.is_finite()
                || !(MERIDIONAL_RATIO_RANGE.0..=MERIDIONAL_RATIO_RANGE.1).contains(&value))
        {
            return Err(FieldError {
                name: "cm_ratio",
                message: format!(
                    "`cm_ratio` = {value} no es válido; debe estar entre {} y {}",
                    MERIDIONAL_RATIO_RANGE.0, MERIDIONAL_RATIO_RANGE.1
                ),
            });
        }

        Ok(())
    }

    /// Deslizamiento de este diseño. `eps_hub` es d_cubo/d2; vacío deja solo
    /// el ε de la tapa. β1 se completa después, cuando el borde de ataque
    /// ya está resuelto.
    fn slip_context(&self, nq: f64, eps_hub: Option<f64>) -> SlipContext {
        let gulich = self.slip_model == SlipModel::GulichWiesner;
        SlipContext {
            model: self.slip_model,
            user: self.slip_user,
            pfleiderer_a: self.pfleiderer_a.unwrap_or(PFLEIDERER_VOLUTE_A),
            nq,
            mixed_flow: self.impeller_kind() == ImpellerKind::SemiAxial && gulich,
            eps_hub: if gulich { eps_hub } else { None },
            splitter_extra: None,
            beta1_rad: None,
            pitch_ratio: self.inducer_pitch_ratio,
        }
    }
}

/// Caudales entre los que vale el ηh estadístico de Gülich (ec. 3.9.6,
/// tabla 3.9), m³/s. Fuera de ahí el motor lo extrapola.
pub const ETA_H_FLOW_RANGE: (f64, f64) = (0.005, 1.0);

/// Tope de D2 del diseño preliminar, m. El método ya dimensiona 30 m³/s a
/// 200 rpm, con D2 ≈ 2,9 m. Por encima de 5 m un giro muy bajo o una altura
/// muy alta dan un rodete de decenas de metros o de kilómetros.
pub const IMPELLER_DIAMETER_MAX: f64 = 5.0;

/// nq que separa los dos tramos de la fuga de Gülich 3.5.10.
const LEAKAGE_NQ_SPLIT: f64 = 27.0;

/// ηv de Gülich (ec. 3.5.9 y 3.5.10): `1/(1 + a·zH/nq^m)` con (a, m) =
/// (4,1, 1,6) si nq < 27 y (0,15, 0,6) si no; `zH = 2` con agujeros de
/// equilibrio. Es el único ηv del método desde la v0.9.
pub fn gulich_volumetric_efficiency(nq: f64, balance_holes: bool) -> Result<f64, DesignError> {
    let registry = Registry::all();
    let one = Unit::dimensionless();
    let (a, m) = if nq < LEAKAGE_NQ_SPLIT {
        (4.1, 1.6)
    } else {
        (0.15, 0.6)
    };
    Ok(evaluate(
        &registry,
        "design.volumetric_efficiency_gulich",
        &[
            ("nq", quantity(nq, one.clone())),
            (
                "zH",
                quantity(if balance_holes { 2.0 } else { 1.0 }, one.clone()),
            ),
            ("a", quantity(a, one.clone())),
            ("m", quantity(m, one)),
        ],
    )?
    .value())
}

/// Rugosidad relativa máxima ε/r2 que admite el motor para el rodete. Elección
/// del motor: una fundición rugosa da ε/r2 ≈ 1e-4..1e-3; por encima, la ec.
/// 3.6.6 deja de describir un rodete y el rozamiento de discos se dispara.
const MAX_RELATIVE_ROUGHNESS: f64 = 0.01;

/// Qc/Qd que se informa cuando la voluta no cruza c3q = c2: finito, para que el
/// informe lo escriba como número, y lejos del rango de la curva (hasta 1,3·Qd).
pub const NO_MATCHING_FLOW_RATIO: f64 = 10.0;

/// Intervalo de búsqueda de β2, en grados.
const BETA2_SEARCH_DEG: (f64, f64) = (1.0, 89.0);

/// Número de álabes con que empieza la búsqueda, el de D1.A1 y el mayor de los
/// recomendados. No es el de una bomba concreta.
const BLADE_COUNT_START: u32 = 7;

/// Z recomendado por Gülich 2020, p. 409: de 5 a 7 álabes con 10 < nq < 120.
const BLADE_COUNT_RECOMMENDED: (u32, u32) = (5, 7);

/// Z que solo se prueba si con 5..7 β2 no cabe en 15..45°: «8 o más no se
/// recomienda» por la estabilidad de la curva Q-H (p. 408). Pasar de 7 avisa
/// con HM-DES-034; fuera de 4..12 avisa además HM-DES-005.
const BLADE_COUNT_EXTENDED: (u32, u32) = (8, 9);

/// Z máximo sin aviso HM-DES-034.
const BLADE_COUNT_MAX_RECOMMENDED: u32 = BLADE_COUNT_RECOMMENDED.1;

/// Agua sucia: Gülich da el intervalo de γ solo para 1, 2 y 3 álabes. Se
/// prueban de 3 a 1. Con β2 fijado y Z libre se queda el 3.
const WASTEWATER_BLADE_COUNTS: [u32; 3] = [3, 2, 1];

/// Holgura mínima entre el cubo y el diámetro del álabe a la entrada, m.
const EYE_HUB_CLEARANCE: f64 = 0.005;

/// Tope del ojo automático frente a D2, para que el álabe tenga desarrollo.
const EYE_TO_IMPELLER: f64 = 0.85;

/// Metal del paso por encima del cual τ se congela: 60 % del paso.
const BLADE_BLOCKAGE_LIMIT: f64 = 0.6;

/// Tope del espesor de álabe escrito, m. El nominal de Gülich cabe holgado
/// en un rodete de hasta 5 m. El tope rechaza un valor en metros donde iban
/// milímetros. No es una página de Gülich.
const BLADE_THICKNESS_MAX: f64 = 0.5;

/// Desmoldeo que admite el motor, grados. No es una página de Gülich: el
/// cubo queda más grueso que la tapa, y 5° es el tope de modelo del motor.
pub const DRAFT_ANGLE_MAX_DEG: f64 = 5.0;

/// J por defecto cuando se fijan las velocidades de entrada y no el diámetro
/// del álabe. Es el de D1.A1 (Srinivasan 2017, p. 415), no una tabla de nq.
const DEFAULT_EYE_RATIO: f64 = 1.03;

/// Puntos con que se busca el máximo de potencia de la curva preliminar. El
/// mismo recuento que usa la mecánica del motor.
const POWER_CURVE_POINTS: usize = 101;

/// Selecciones que dependen solo de `nq`. Z, c0 y cm0 no salen de aquí: el
/// primero cierra β2 y los otros salen del ojo.
///
/// - ψ: Gülich 2020, ec. (3.26) con fT = 1,0.
/// - φ: el que da la anchura relativa media de Gülich, ec. (7.1), con ese ψ y
///   el ηv del método. Un φ constante por tramos no puede seguir esa curva,
///   porque b2* crece con nq² a φ fijo.
fn base_selection(
    registry: &Registry,
    nq: f64,
    eta_v: f64,
    fixed_psi: Option<f64>,
) -> Result<DesignSelection, DesignError> {
    let one = Unit::dimensionless();
    let psi = match fixed_psi {
        Some(psi) => psi,
        None => evaluate(
            registry,
            "design.head_coefficient",
            &[("nq", quantity(nq, one.clone()))],
        )?
        .value(),
    };
    let b2_star = evaluate(
        registry,
        "design.relative_outlet_width",
        &[("nq", quantity(nq, one.clone()))],
    )?
    .value();
    let phi = evaluate(
        registry,
        "design.flow_coefficient",
        &[
            ("nq", quantity(nq, one.clone())),
            ("psi", quantity(psi, one.clone())),
            ("eta_v", quantity(eta_v, one.clone())),
            ("b2_star", quantity(b2_star, one)),
        ],
    )?
    .value();
    Ok(DesignSelection {
        psi,
        phi,
        beta2_deg: f64::NAN,
        blade_count: BLADE_COUNT_START,
        c0: f64::NAN,
        cm0: f64::NAN,
        a: 4.5,
        j: DEFAULT_EYE_RATIO,
        margin: 1.1,
        blade_bow_deg: (0.0, 0.0),
        blade_bow_hub_deg: (0.0, 0.0),
        blade_bow_shroud_deg: (0.0, 0.0),
        blade_sections: None,
        blade_edges: blade_edges::BladeEdges::default(),
        blade_hold: (0.0, 0.0),
        blade_shape: resolve_blade_shape(BladeShape::LegacyByNq, nq, SlipModel::GulichWiesner),
        mean_line: None,
        thickness_law: None,
        thickness_direction: ThicknessDirection::default(),
        // Sin dato, la abscisa natural de cada modo: el radio en el álabe
        // cilíndrico y el arco meridional en las fibras.
        beta_abscissa: if nq > CYLINDRICAL_BLADE_MAX_NQ {
            geometry::BladeAbscissa::Arc
        } else {
            geometry::BladeAbscissa::Radius
        },
        // Provisional: el tipo de rodete se aplica al construir el resultado.
        impeller: ImpellerKind::Radial,
    })
}

/// ψ, φ y un β2 de Euler sin espesor ni relación de radios, para el `nq` dado.
///
/// Z, c0 y cm0 de este resultado no son la selección del motor: dependen del
/// caudal, del cubo y del espesor, y salen de [`design`].
pub fn table_selection(nq: f64, eta_h: f64) -> Result<DesignSelection, DesignError> {
    let registry = Registry::all();
    let eta_v = gulich_volumetric_efficiency(nq, false)?;
    let mut selection = base_selection(&registry, nq, eta_v, None)?;
    selection.beta2_deg = euler_blade_angle(
        &registry,
        &EulerTarget {
            psi: selection.psi,
            phi: selection.phi,
            eta_h,
            blade_count: BLADE_COUNT_START,
            outlet_diameter: 0.0,
            trailing_thickness: 0.0,
            blockage: BlockageMode::Tangential,
            radius_ratio: 0.0,
            casing_d2: None,
            blade_count_fixed: false,
            slip: radial_slip(nq),
            inlet_work_ratio: 0.0,
        },
    )?;
    Ok(selection)
}

/// Bloqueo de álabes τ ≥ 1.
///
/// τ = 1 / (1 − min(Z·e/(π·d·sen β), 0,6)). En la notación del pack, τ = 1
/// es paso libre: la meridional local del triángulo es τ veces la media.
pub fn blade_blockage(blade_count: u32, thickness: f64, diameter: f64, beta_rad: f64) -> f64 {
    blockage_factor(
        BlockageMode::Tangential,
        blade_count,
        thickness,
        diameter,
        beta_rad,
    )
}

/// Fracción bruta de metal bloqueado `Z·e/(π·d·proyección)` antes del tope [`BLADE_BLOCKAGE_LIMIT`].
#[must_use]
pub fn blockage_metal_fraction(
    mode: BlockageMode,
    blade_count: u32,
    thickness: f64,
    diameter: f64,
    beta_rad: f64,
) -> f64 {
    if blade_count == 0 || thickness <= 0.0 || diameter <= 0.0 {
        return 0.0;
    }
    let projection = match mode {
        BlockageMode::Tangential => beta_rad.sin().abs().max(1e-4),
        BlockageMode::Orthogonal => 1.0,
        BlockageMode::None => return 0.0,
    };
    f64::from(blade_count) * thickness / (std::f64::consts::PI * diameter * projection)
}

fn blockage_factor(
    mode: BlockageMode,
    blade_count: u32,
    thickness: f64,
    diameter: f64,
    beta_rad: f64,
) -> f64 {
    let metal = blockage_metal_fraction(mode, blade_count, thickness, diameter, beta_rad);
    1.0 / (1.0 - metal.min(BLADE_BLOCKAGE_LIMIT))
}

/// Metal del álabe en cubo, fibra media y tapa, m.
///
/// Metal del álabe en cubo, fibra media y tapa, m.
///
/// Sin espesor escrito, los tres son el nominal de Gülich. La fibra media
/// es el promedio de los extremos. `draft_drop` es el metal que el desmoldeo
/// quita a la tapa: e_tapa = e_cubo − b·tan δ, con b la longitud del borde
/// de salida. No es una página de Gülich.
fn fiber_metal(
    nominal: f64,
    hub: Option<f64>,
    shroud: Option<f64>,
    draft_drop: Option<f64>,
    anchor: DraftAnchor,
) -> Result<(f64, f64, f64), DesignError> {
    let (hub, shroud) = (hub.unwrap_or(nominal), shroud.unwrap_or(nominal));
    let (hub, shroud) = match (draft_drop, anchor) {
        (Some(drop), DraftAnchor::Hub) => (hub, hub - drop),
        (Some(drop), DraftAnchor::Shroud) => (shroud + drop, shroud),
        (None, _) => (hub, shroud),
    };
    if [hub, shroud]
        .iter()
        .any(|&value| !(value.is_finite() && value > 0.0 && value <= BLADE_THICKNESS_MAX))
    {
        return Err(DesignError::Input(format!(
            "El desmoldeo produce un espesor fuera de rango · cubo {:.2} mm · tapa {:.2} mm",
            hub * 1000.0,
            shroud * 1000.0,
        )));
    }
    Ok((hub, 0.5 * (hub + shroud), shroud))
}

/// Frase que explica que el caudal queda fuera del rango del ηh estadístico.
fn eta_h_range_note(q: f64) -> String {
    format!(
        "El caudal ({q:.4} m³/s) está fuera de 0,005..1 m³/s, el rango del ηh estadístico de \
         Gülich (ec. 3.9.6); fuera de él ηh se extrapola y puede quedar muy bajo"
    )
}

fn eta_h_flow_in_range(q: f64) -> bool {
    (ETA_H_FLOW_RANGE.0..=ETA_H_FLOW_RANGE.1).contains(&q)
}

/// Re* de transición laminar/turbulento del anillo (Gülich 3.7.10).
const SEAL_TRANSITION_REYNOLDS: f64 = 2000.0;

/// El flujo del anillo se trata como laminar para el factor de rotación si
/// `Re* = √(Re² + ¼·Reu²) < 2000` (Gülich 3.7.10): entonces vale 3.7.14, y si
/// no 3.7.13. `re = 2·s·cax/ν` y `reu = 2·s·usp/ν`.
pub fn seal_rotation_is_laminar(re: f64, reu: f64) -> bool {
    (re * re + 0.25 * reu * reu).sqrt() < SEAL_TRANSITION_REYNOLDS
}

/// nq de referencia de la carga admisible del álabe (Gülich 7.1.11).
const BLADE_LOADING_REF_NQ: f64 = 40.0;

/// Margen sobre la carga admisible a partir del cual se avisa: la banda de
/// 7.1.11 es ±15 %.
pub const BLADE_LOADING_MARGIN: f64 = 0.15;

/// Carga admisible del álabe ξal = (40/nq)^0,77 (Gülich 2020, ec. 7.1.11,
/// p. 407; banda ±15 %). Con nq no positivo la ecuación no está definida y
/// devuelve un número finito grande, para no propagar Inf al informe.
pub fn blade_loading_allowable(nq: f64) -> f64 {
    if !nq.is_finite() || nq <= 0.0 {
        return f64::MAX;
    }
    let allowable = (BLADE_LOADING_REF_NQ / nq).powf(0.77);
    if allowable.is_finite() {
        allowable
    } else {
        f64::MAX
    }
}

/// Banda de w1q/w1m en el BEP con entrada axial (Gülich 2020, p. 415).
pub const INLET_THROAT_RATIO_BAND: (f64, f64) = (0.75, 0.85);

/// Deceleración de la velocidad relativa de entrada a la de la garganta,
/// `w1q/w1m = (QLa/A1q)/√(c1m² + u1m²)` (Gülich 2020, §7.2.1 paso 15). `a1q_total`
/// es `zLa·A1q`. El borde de ataque 2D es cilíndrico: d1m = d1 y `u1m = u1`.
pub fn inlet_throat_ratio(q_la: f64, a1q_total: f64, c1m: f64, u1m: f64) -> f64 {
    let relative = c1m.hypot(u1m);
    if !q_la.is_finite()
        || !a1q_total.is_finite()
        || !relative.is_finite()
        || a1q_total == 0.0
        || relative == 0.0
    {
        // Garganta cerrada o velocidad nula: la razón no existe. Un número
        // finito grande sigue fuera de la banda de Gülich y no rompe el informe.
        return f64::MAX;
    }
    let ratio = (q_la / a1q_total) / relative;
    if ratio.is_finite() { ratio } else { f64::MAX }
}

/// Área total de garganta de la entrada, `zLa·A1q`, con el espesor de los
/// álabes: `A1·sen β1B/τ1`. La ec. 6.18 de Gülich 2020 usa A1q; esta forma de
/// estimarla es del motor. Con τ1 = 1 (sin espesor) es `A1·sen β1B` y QW
/// coincide con QSF.
pub fn inlet_throat_area(a1: f64, beta1b_rad: f64, tau1: f64) -> f64 {
    if !a1.is_finite() || !beta1b_rad.is_finite() || !tau1.is_finite() || tau1 == 0.0 {
        return 0.0;
    }
    let area = a1 * beta1b_rad.sin() / tau1;
    if area.is_finite() { area } else { 0.0 }
}

/// Lo que la ec. (T3.8.9) exige de w1q/w1m (Gülich 2020, tabla 3.8).
const SHOCK_MIN_THROAT_RATIO: f64 = 0.65;

/// Datos del rodete para [`impeller_losses`], en SI.
pub(crate) struct ImpellerChannel {
    /// Qth, el caudal del rodete.
    pub(crate) flow: f64,
    pub(crate) blades: f64,
    pub(crate) d2: f64,
    pub(crate) b1: f64,
    pub(crate) b2: f64,
    /// Área de garganta de un canal a la entrada.
    pub(crate) inlet_throat: f64,
    /// Ancho de garganta a la salida.
    pub(crate) outlet_throat: f64,
    pub(crate) blade_length: f64,
    pub(crate) c1m: f64,
    pub(crate) u1: f64,
    pub(crate) u2: f64,
    pub(crate) nu: f64,
    pub(crate) roughness: f64,
    pub(crate) psi: f64,
    pub(crate) eta_h: f64,
}

/// Tabla 3.8 (1). Entrada axial, c1u = 0, y un solo flujo, fq = 1.
pub(crate) fn impeller_losses(
    registry: &Registry,
    channel: &ImpellerChannel,
) -> Result<ImpellerLosses, DesignError> {
    let m = unit("m")?;
    let ms = unit("m/s")?;
    let m2 = unit("m2")?;
    let m3s = unit("m3/s")?;
    let one = unit("1")?;
    let metres = |value: f64| Quantity::from_si(value, m.clone());
    let speed = |value: f64| Quantity::from_si(value, ms.clone());
    let number = |value: f64| Quantity::from_si(value, one.clone());
    let flow = Quantity::from_si(channel.flow, m3s.clone());
    let inlet_throat = Quantity::from_si(channel.inlet_throat, m2.clone());
    let w_av = evaluate(
        registry,
        "design.impeller_mean_velocity",
        &[
            ("Q", flow.clone()),
            ("z", number(channel.blades)),
            ("a2", metres(channel.outlet_throat)),
            ("b2", metres(channel.b2)),
            ("A1q", inlet_throat.clone()),
        ],
    )?;
    let reynolds = w_av.si * channel.blade_length / channel.nu;
    let dh = evaluate(
        registry,
        "design.impeller_hydraulic_diameter",
        &[
            ("a1", metres(channel.inlet_throat / channel.b1)),
            ("b1", metres(channel.b1)),
            ("a2", metres(channel.outlet_throat)),
            ("b2", metres(channel.b2)),
            ("A1q", inlet_throat.clone()),
        ],
    )?;
    let with_roughness = |eps: f64| -> Result<(f64, f64), DesignError> {
        let cf = evaluate(
            registry,
            "design.impeller_friction_coefficient",
            &[
                ("eps", metres(eps)),
                ("L", metres(channel.blade_length)),
                ("Re", number(reynolds)),
            ],
        )?;
        let cd = evaluate(
            registry,
            "design.impeller_dissipation_coefficient",
            &[
                ("cf", cf.clone()),
                ("b2", metres(channel.b2)),
                ("d2", metres(channel.d2)),
            ],
        )?;
        let friction = evaluate(
            registry,
            "design.impeller_friction_loss",
            &[
                ("cd", cd),
                ("L", metres(channel.blade_length)),
                ("Dh", dh.clone()),
                ("w_av", w_av.clone()),
                ("u2", speed(channel.u2)),
            ],
        )?;
        Ok((cf.si, friction.si))
    };
    let (cf_smooth, friction_smooth) = with_roughness(0.0)?;
    let (cf_rough, friction_rough) = with_roughness(channel.roughness)?;

    let w1m = evaluate(
        registry,
        "design.impeller_inlet_relative_velocity",
        &[
            ("c1m", speed(channel.c1m)),
            ("u1", speed(channel.u1)),
            ("c1u", speed(0.0)),
        ],
    )?;
    let w1q = evaluate(
        registry,
        "design.impeller_throat_velocity",
        &[
            ("Q", flow),
            ("z", number(channel.blades)),
            ("A1q", inlet_throat),
        ],
    )?;
    let throat_ratio = w1q.si / w1m.si;
    let shock = if throat_ratio > SHOCK_MIN_THROAT_RATIO {
        let loss = evaluate(
            registry,
            "design.impeller_shock_loss",
            &[("w1m", w1m), ("w1q", w1q), ("u2", speed(channel.u2))],
        )?;
        Some(loss.si)
    } else {
        None
    };

    // T3.8.1: ψ/ηh = ψ + Σζ, así que la pérdida extra no necesita conocer Σζ.
    let roughness_eta_h = (channel.roughness > 0.0).then(|| {
        channel.psi / (channel.psi / channel.eta_h + friction_rough - friction_smooth)
            - channel.eta_h
    });
    Ok(ImpellerLosses {
        blade_length: channel.blade_length,
        reynolds,
        cf_smooth,
        cf_rough,
        friction_smooth,
        friction_rough,
        throat_ratio,
        shock,
        roughness_eta_h,
    })
}

/// Viscosidad cinemática que usan discos y anillo, m²/s.
fn fluid_nu(input: &DesignInput) -> f64 {
    match input.nu {
        Some(nu) if nu.is_finite() && nu > 0.0 => nu,
        _ => REFERENCE_WATER_NU,
    }
}

/// Datos de Euler para resolver β2. Diámetro o espesor nulos dejan τ2 = 1.
struct EulerTarget {
    psi: f64,
    phi: f64,
    eta_h: f64,
    /// Término adimensional de prerrotación: `u1m·c1u_m / u2²`.
    inlet_work_ratio: f64,
    blade_count: u32,
    outlet_diameter: f64,
    /// Borde de salida, e/2, m.
    trailing_thickness: f64,
    blockage: BlockageMode,
    /// d1/d2. Wiesner aplica kw cuando supera εLim.
    radius_ratio: f64,
    /// D2 impuesto por una carcasa: cambia el consejo del error.
    casing_d2: Option<f64>,
    /// Z impuesto: la búsqueda no lo ha cambiado.
    blade_count_fixed: bool,
    slip: SlipContext,
}

/// Lo que no cambia con β2. El radial de la tabla deja el cubo, el f1 mixto
/// y los álabes partidos vacíos.
#[derive(Debug, Clone, Copy)]
struct SlipContext {
    model: SlipModel,
    user: Option<f64>,
    pfleiderer_a: f64,
    nq: f64,
    mixed_flow: bool,
    /// d_cubo/d2. Vacío: solo el ε de la tapa.
    eps_hub: Option<f64>,
    /// Zs·Ls/Lm. Vacío: sin álabes partidos.
    splitter_extra: Option<f64>,
    /// β1B, rad. Lo necesita el inductor.
    beta1_rad: Option<f64>,
    /// t/L del inductor.
    pitch_ratio: Option<f64>,
}

/// Gülich radial de la tabla de selección: un solo ε, f1 = 0,98.
fn radial_slip(nq: f64) -> SlipContext {
    SlipContext {
        model: SlipModel::GulichWiesner,
        user: None,
        pfleiderer_a: PFLEIDERER_VOLUTE_A,
        nq,
        mixed_flow: false,
        eps_hub: None,
        splitter_extra: None,
        beta1_rad: None,
        pitch_ratio: None,
    }
}

/// Datos para un γ. `phi` es cm2/u2.
struct SlipRequest<'a> {
    context: &'a SlipContext,
    beta2: &'a Quantity,
    blade_count: u32,
    eps: f64,
    /// `2·S/r2²` con S = ∫ r ds integrado sobre la línea de corriente meridional.
    /// `None` usa la expresión radial `1 − eps²` en Pfleiderer.
    static_moment_star: Option<f64>,
    phi: f64,
    tau: f64,
}

/// γ del modelo pedido. Gülich promedia cubo y tapa cuando hay cubo, y solo
/// entonces cambia el 0,98 por el f1 de flujo mixto.
fn slip_factor(registry: &Registry, request: SlipRequest<'_>) -> Result<f64, DesignError> {
    let one = Unit::dimensionless();
    let context = request.context;
    let beta2 = request.beta2;
    let z_count = match context.model {
        SlipModel::AungierWiesner => {
            f64::from(request.blade_count) + context.splitter_extra.unwrap_or(0.0)
        }
        _ => f64::from(request.blade_count),
    };
    let z = quantity(z_count, one.clone());
    let eps = quantity(request.eps, one.clone());
    let value = match context.model {
        SlipModel::User => context.user.ok_or_else(|| {
            DesignError::Input("falta el γ escrito del deslizamiento".to_string())
        })?,
        SlipModel::GulichWiesner => {
            let gulich_at = |eps_value: f64| -> Result<f64, DesignError> {
                let gamma = evaluate(
                    registry,
                    "design.slip_factor",
                    &[
                        ("beta2", beta2.clone()),
                        ("Z", z.clone()),
                        ("eps", quantity(eps_value, one.clone())),
                    ],
                )?
                .value();
                if !context.mixed_flow {
                    return Ok(gamma);
                }
                let f1 = evaluate(
                    registry,
                    "design.slip_f1",
                    &[("nq", quantity(context.nq, one.clone()))],
                )?
                .value();
                Ok(gamma * f1 / RADIAL_SLIP_F1)
            };
            let shroud = gulich_at(request.eps)?;
            match context.eps_hub {
                Some(hub) => 0.5 * (shroud + gulich_at(hub)?),
                None => shroud,
            }
        }
        SlipModel::AungierWiesner => evaluate(
            registry,
            "design.slip_factor_aungier",
            &[("beta2", beta2.clone()), ("Z", z), ("eps", eps)],
        )?
        .value(),
        SlipModel::Backstrom => evaluate(
            registry,
            "design.slip_factor_backstrom",
            &[("beta2", beta2.clone()), ("Z", z), ("eps", eps)],
        )?
        .value(),
        SlipModel::Pfleiderer => match request.static_moment_star {
            Some(s_star) => evaluate(
                registry,
                "design.slip_factor_pfleiderer_meridional",
                &[
                    ("beta2", beta2.clone()),
                    ("Z", z),
                    ("S_star", quantity(s_star, one.clone())),
                    ("phi", quantity(request.phi, one.clone())),
                    ("tau", quantity(request.tau, one.clone())),
                    ("a", quantity(context.pfleiderer_a, one)),
                ],
            )?
            .value(),
            None => evaluate(
                registry,
                "design.slip_factor_pfleiderer",
                &[
                    ("beta2", beta2.clone()),
                    ("Z", z),
                    ("eps", eps),
                    ("phi", quantity(request.phi, one.clone())),
                    ("tau", quantity(request.tau, one.clone())),
                    ("a", quantity(context.pfleiderer_a, one)),
                ],
            )?
            .value(),
        },
        SlipModel::Wastewater => {
            if !(1..=3).contains(&request.blade_count) {
                return Err(DesignError::Input(format!(
                    "`blade_count` = {} no es válido; el agua sucia usa 1, 2 o 3 álabes",
                    request.blade_count
                )));
            }
            evaluate(registry, "design.slip_factor_wastewater", &[("Z", z)])?.value()
        }
        SlipModel::Inducer => inducer_slip(registry, &request)?,
    };
    if !value.is_finite() {
        return Err(DesignError::Input(
            "el factor de deslizamiento no es finito".to_string(),
        ));
    }
    Ok(value)
}

/// γ que iguala `design.cu2` con el triángulo del inductor.
///
/// El ángulo se mide desde la tangente. El deslizamiento baja cu, así que
/// el flujo sale a β2B − δ, no a β2B + δ.
fn inducer_slip(registry: &Registry, request: &SlipRequest<'_>) -> Result<f64, DesignError> {
    let beta1 = request.context.beta1_rad.ok_or_else(|| {
        DesignError::Input("el inductor necesita el ángulo de entrada".to_string())
    })?;
    let pitch = request
        .context
        .pitch_ratio
        .ok_or_else(|| DesignError::Input("falta t/L del inductor".to_string()))?;
    let delta = evaluate(
        registry,
        "design.inducer_deviation",
        &[
            ("beta2", request.beta2.clone()),
            ("beta1", Quantity::from_si(beta1, unit("deg")?)),
            ("pitch", quantity(pitch, Unit::dimensionless())),
        ],
    )?
    .si;
    let beta_b = request.beta2.si;
    if !delta.is_finite() || delta <= 0.0 || delta >= beta_b {
        return Err(DesignError::Input(format!(
            "la desviación del inductor ({:.2}°) no cabe antes de β2 ({:.2}°)",
            delta.to_degrees(),
            beta_b.to_degrees()
        )));
    }
    let beta_f = beta_b - delta;
    Ok(1.0 + request.tau * request.phi * (1.0 / beta_b.tan() - 1.0 / beta_f.tan()))
}

/// Ángulo de salida del álabe β2, en grados, que hace que el rodete dé la
/// altura pedida (Gülich 2020, p. 412, paso 10).
///
/// Resuelve `design.cu2` con el deslizamiento pedido igual a `ψ/(2ηh)`.
/// `u2` = 1 y `cm2/u2` = φ.
fn euler_blade_angle(registry: &Registry, target: &EulerTarget) -> Result<f64, DesignError> {
    let one = Unit::dimensionless();
    let ms = unit("m/s")?;
    let deg = unit("deg")?;
    let needed = target.psi / (2.0 * target.eta_h) + target.inlet_work_ratio;
    let cu2_over_u2 = |beta2_rad: f64| -> Result<f64, DesignError> {
        let beta2 = Quantity::from_si(beta2_rad, deg.clone());
        let tau = blockage_factor(
            target.blockage,
            target.blade_count,
            target.trailing_thickness,
            target.outlet_diameter,
            beta2_rad,
        );
        let slip = quantity(
            slip_factor(
                registry,
                SlipRequest {
                    context: &target.slip,
                    beta2: &beta2,
                    blade_count: target.blade_count,
                    eps: target.radius_ratio,
                    static_moment_star: None,
                    phi: target.phi,
                    tau,
                },
            )?,
            one.clone(),
        );
        Ok(evaluate(
            registry,
            "design.cu2",
            &[
                ("slip", slip),
                ("u2", Quantity::from_si(1.0, ms.clone())),
                ("cm2", Quantity::from_si(target.phi, ms.clone())),
                ("beta2", beta2),
                ("tau", quantity(tau, one.clone())),
            ],
        )?
        .si)
    };

    let (low, high) = (
        BETA2_SEARCH_DEG.0.to_radians(),
        BETA2_SEARCH_DEG.1.to_radians(),
    );
    // cu2/u2 = γ(β2) − τ·φ/tan β2 no es monótona: √sen β2 en el deslizamiento
    // la hace pasar por un máximo antes de 89°. La altura es alcanzable si
    // ese máximo llega a `needed`, y la raíz buscada es la de la rama
    // creciente (menor β2), donde más β2 da más altura.
    let peak = golden_section_min(
        |beta2| cu2_over_u2(beta2).map_or(f64::INFINITY, |value| -value),
        low,
        high,
    );
    let reachable = cu2_over_u2(peak)?;
    if reachable < needed {
        // cu2/u2 no llega a 1 con ningún Z: más álabes solo acercan a ese límite.
        let advice = match target.casing_d2 {
            // Con carcasa ψ es resultado: solo queda Z, si la búsqueda no lo probó.
            Some(d2) if target.blade_count_fixed && needed < 1.0 => format!(
                "con D2 = {:.1} mm y este Z no se alcanza: sube Z o déjalo sin fijar",
                d2 * 1000.0
            ),
            Some(d2) => format!(
                "con D2 = {:.1} mm no se alcanza: cambia H, n o la carcasa",
                d2 * 1000.0
            ),
            None if needed >= 1.0 => "ningún número de álabes la alcanza: reduce ψ".to_string(),
            None => "aumenta Z o reduce ψ".to_string(),
        };
        return Err(DesignError::Input(format!(
            "con ψ = {psi:.3}, φ = {phi:.3} y Z = {blade_count}, ningún β2 da la altura: \
             hace falta cu2/u2 = {needed:.3} y el máximo es {reachable:.3}; {advice}",
            psi = target.psi,
            phi = target.phi,
            blade_count = target.blade_count,
        )));
    }
    let root = hm_math::bisect(
        |beta2| cu2_over_u2(beta2).map_or(f64::NAN, |value| value - needed),
        low,
        peak,
        1e-10,
        200,
    )
    .map_err(|error| DesignError::Input(format!("β2 por Euler: {error}")))?;

    let residual = cu2_over_u2(root)? - needed;
    if !residual.is_finite() || residual.abs() > 1e-6 {
        return Err(DesignError::Input(format!(
            "β2 por Euler no converge (residuo {residual:e})"
        )));
    }
    Ok(root.to_degrees())
}

struct OutletGeometry {
    blade_count: u32,
    beta2_deg: f64,
    tau2: f64,
    /// Metal en el cubo, m. El borde de salida de la fibra es la mitad.
    hub: f64,
    /// Metal de la fibra media, m. Su mitad es el espesor del triángulo que
    /// dimensiona.
    mean: f64,
    /// Metal en la tapa, m.
    shroud: f64,
    trailing: (f64, f64, f64),
}

/// Pedido de salida. `blade_count` y `beta2_rad` vacíos activan el recorrido.
struct OutletRequest {
    psi: f64,
    phi: f64,
    eta_h: f64,
    inlet_work_ratio: f64,
    nq: f64,
    u2: f64,
    d2: f64,
    d1: f64,
    blade_count: Option<u32>,
    beta2_rad: Option<f64>,
    /// Lenguas de la voluta, zLe.
    volute_channels: u32,
    casing_d2: Option<f64>,
    slip: SlipContext,
    incidence_deg: f64,
    cm0: f64,
    u1: f64,
    c1u_shroud: f64,
    /// Espesor escrito del cubo, m. Vacío: el nominal de Gülich.
    metal_hub: Option<f64>,
    /// Espesor escrito de la tapa, m. Vacío: el nominal de Gülich.
    metal_shroud: Option<f64>,
    /// Metal que el desmoldeo quita a la tapa, m. Vacío: no hay desmoldeo.
    draft_drop: Option<f64>,
    draft_anchor: DraftAnchor,
    trailing_hub: Option<f64>,
    trailing_shroud: Option<f64>,
    trailing_edge: blade_edges::EdgeProfile,
    blockage: BlockageMode,
}

/// Z y β2. Con Z manual se resuelve solo β2. Con β2 manual, Z se queda en
/// [`BLADE_COUNT_START`] salvo que también se haya fijado; en agua sucia, en
/// 3. Sin ninguno, el libro fija Z antes que β2 (§7.2.1, pasos 5 y 10) y no
/// da un criterio entre 5, 6 y 7: se prueba de 7 a 5 y luego 8 y 9, y se
/// queda el primero cuyo β2 cabe en 15..45°. El agua sucia prueba 3, 2 y 1.
/// Con un número par de lenguas solo se prueban Z impares. Un Z cuyo β2 no
/// alcanza la altura se salta; si ninguno cabe, el de β2 más cercano al
/// rango (HM-DES-004), y si ninguno resuelve, el error del último.
fn select_outlet(
    registry: &Registry,
    request: &OutletRequest,
) -> Result<OutletGeometry, DesignError> {
    let eps = if request.d2 > 0.0 {
        (request.d1 / request.d2).clamp(0.0, 0.999)
    } else {
        0.0
    };
    let solve = |z: u32| -> Result<OutletGeometry, DesignError> {
        let (_, nominal, _) = mechanics::blade_thicknesses(z, request.u2, request.nq, request.d2)?;
        let (hub, mean, shroud) = fiber_metal(
            nominal,
            request.metal_hub,
            request.metal_shroud,
            request.draft_drop,
            request.draft_anchor,
        )?;
        // El triángulo que da la altura usa la fibra media. Cuando el borde de salida
        // lleva limado (`FiledSuction` / `FiledPressure`), el espesor efectivo final
        // en TE es `end_fraction · e_cuerpo` (sin doble reducción).
        let trailing_hub = request.trailing_hub.unwrap_or_else(|| {
            if request.trailing_edge.shape.filed() {
                hub * request.trailing_edge.hub_end_fraction
            } else {
                hub / 2.0
            }
        });
        let trailing_shroud = request.trailing_shroud.unwrap_or_else(|| {
            if request.trailing_edge.shape.filed() {
                let frac = if request.trailing_edge.uniform {
                    request.trailing_edge.hub_end_fraction
                } else {
                    request.trailing_edge.shroud_end_fraction
                };
                shroud * frac
            } else {
                shroud / 2.0
            }
        });
        let trailing = 0.5 * (trailing_hub + trailing_shroud);
        let mut slip = request.slip;
        if slip.model == SlipModel::Inducer {
            let (beta1, _) = leading_edge(
                registry,
                request.incidence_deg,
                request.cm0,
                request.u1,
                request.c1u_shroud,
                request.d1,
                shroud,
                (z, request.blockage),
            )?;
            slip.beta1_rad = Some(beta1);
        }
        let beta2_deg = if let Some(beta2_rad) = request.beta2_rad {
            beta2_rad.to_degrees()
        } else {
            euler_blade_angle(
                registry,
                &EulerTarget {
                    psi: request.psi,
                    phi: request.phi,
                    eta_h: request.eta_h,
                    inlet_work_ratio: request.inlet_work_ratio,
                    blade_count: z,
                    outlet_diameter: request.d2,
                    trailing_thickness: trailing,
                    blockage: request.blockage,
                    radius_ratio: eps,
                    casing_d2: request.casing_d2,
                    blade_count_fixed: request.blade_count.is_some(),
                    slip,
                },
            )?
        };
        let tau2 = blockage_factor(
            request.blockage,
            z,
            trailing,
            request.d2,
            beta2_deg.to_radians(),
        );
        Ok(OutletGeometry {
            blade_count: z,
            beta2_deg,
            tau2,
            hub,
            mean,
            shroud,
            trailing: (trailing_hub, trailing, trailing_shroud),
        })
    };

    if let Some(z) = request.blade_count {
        return solve(z);
    }
    let wastewater = request.slip.model == SlipModel::Wastewater;
    if request.beta2_rad.is_some() {
        let z = if wastewater {
            WASTEWATER_BLADE_COUNTS[0]
        } else {
            BLADE_COUNT_START
        };
        return solve(z);
    }

    let allowed = |z: &u32| !request.volute_channels.is_multiple_of(2) || !z.is_multiple_of(2);
    let search: Vec<u32> = if wastewater {
        WASTEWATER_BLADE_COUNTS.to_vec()
    } else {
        (BLADE_COUNT_RECOMMENDED.0..=BLADE_COUNT_RECOMMENDED.1)
            .rev()
            .chain(BLADE_COUNT_EXTENDED.0..=BLADE_COUNT_EXTENDED.1)
            .collect()
    };
    let candidates = search.into_iter().filter(allowed);
    let (low, high) = BETA2_RANGE_DEG;
    let mut nearest: Option<(f64, OutletGeometry)> = None;
    let mut last_error = None;
    for z in candidates {
        match solve(z) {
            Ok(outlet) if (low..=high).contains(&outlet.beta2_deg) => return Ok(outlet),
            Ok(outlet) => {
                let miss = (low - outlet.beta2_deg).max(outlet.beta2_deg - high);
                if nearest.as_ref().is_none_or(|(best, _)| miss < *best) {
                    nearest = Some((miss, outlet));
                }
            }
            Err(error) => last_error = Some(error),
        }
    }
    match (nearest, last_error) {
        (Some((_, outlet)), _) => Ok(outlet),
        (None, Some(error)) => Err(error),
        (None, None) => Err(DesignError::Input(
            "no hay un número de álabes que resuelva la altura".to_string(),
        )),
    }
}

/// Mínimo de `f` en `[a, b]` por sección áurea. `f` se supone unimodal.
fn golden_section_min(mut f: impl FnMut(f64) -> f64, mut a: f64, mut b: f64) -> f64 {
    let phi = (1.0 + 5.0_f64.sqrt()) / 2.0;
    let mut c = b - (b - a) / phi;
    let mut d = a + (b - a) / phi;
    let mut fc = f(c);
    let mut fd = f(d);
    for _ in 0..64 {
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - (b - a) / phi;
            fc = f(c);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + (b - a) / phi;
            fd = f(d);
        }
    }
    if fc < fd { c } else { d }
}

/// Lo que comparten cubo y tapa al cerrar sus triángulos.
#[derive(Clone, Copy)]
struct SpanShared<'a> {
    context: &'a SlipContext,
    blade_count: u32,
    phi: f64,
    u2: f64,
    cm2: f64,
    d2: f64,
    trailing: f64,
    blockage: BlockageMode,
    /// cu·r del triángulo medio, m²/s.
    momentum: f64,
    beta_mean: f64,
    /// Buscar el β2B de la fibra en forma 3D con β2 automático.
    equalize: bool,
}

/// cu y γ de una fibra en `beta_rad`. El promedio de cubo y tapa no entra:
/// el γ es el de este ε. Usa el coeficiente de caudal local `cm2/u` y, si está
/// disponible, el momento estático meridional `S* = 2·S/r2²` para Pfleiderer.
fn span_triangle(
    registry: &Registry,
    shared: &SpanShared<'_>,
    eps: f64,
    beta_rad: f64,
    diameter: f64,
    u: f64,
    static_moment_star: Option<f64>,
) -> Result<(f64, f64), DesignError> {
    let mut span = *shared.context;
    span.eps_hub = None;
    let tau = blockage_factor(
        shared.blockage,
        shared.blade_count,
        shared.trailing,
        diameter,
        beta_rad,
    );
    let one = Unit::dimensionless();
    let beta2 = Quantity::from_si(beta_rad, unit("deg")?);
    let local_phi = if u > 1.0e-9 {
        shared.cm2 / u
    } else {
        shared.phi
    };
    let slip = slip_factor(
        registry,
        SlipRequest {
            context: &span,
            beta2: &beta2,
            blade_count: shared.blade_count,
            eps,
            static_moment_star,
            phi: local_phi,
            tau,
        },
    )?;
    let ms = unit("m/s")?;
    let cu = evaluate(
        registry,
        "design.cu2",
        &[
            ("slip", quantity(slip, one.clone())),
            ("u2", Quantity::from_si(u, ms.clone())),
            ("cm2", Quantity::from_si(shared.cm2, ms)),
            ("beta2", beta2),
            ("tau", quantity(tau, one)),
        ],
    )?
    .si;
    Ok((cu, slip))
}

/// Triángulo de una fibra. Con `equalize`, β2B es el de la rama creciente
/// que entrega el cambio de momento angular `shared.momentum + inlet_momentum`.
/// Si no cabe entre 1° y 89°, se queda el β2 medio.
fn outlet_span_with_meridian(
    registry: &Registry,
    shared: &SpanShared<'_>,
    eps: f64,
    radius: f64,
    inlet_momentum: f64,
    static_moment_star: Option<f64>,
) -> Result<OutletSpan, DesignError> {
    let diameter = (2.0 * radius).max(0.0);
    let u = if shared.d2 > 0.0 {
        shared.u2 * diameter / shared.d2
    } else {
        shared.u2
    };
    let target_momentum = shared.momentum + inlet_momentum;
    let target_cu = if radius > 0.0 {
        target_momentum / radius
    } else {
        target_momentum
    };
    let finish = |beta: f64, matched: bool| -> Result<OutletSpan, DesignError> {
        let (cu, slip) = span_triangle(
            registry,
            shared,
            eps,
            beta,
            diameter,
            u,
            static_moment_star,
        )?;
        let beta_f = shared.cm2.atan2(u - cu);
        let momentum = cu * radius;
        let reached = matched
            && radius > 0.0
            && (momentum - target_momentum).abs() <= 1e-4 * radius.max(1e-6);
        Ok(OutletSpan {
            beta_b: beta,
            beta_f,
            deviation: beta - beta_f,
            slip,
            cu,
            radius,
            angular_momentum: momentum,
            radius_ratio: eps,
            matched: reached,
            w: shared.cm2.hypot(u - cu),
            thickness: shared.trailing,
        })
    };

    let at_mean = span_triangle(
        registry,
        shared,
        eps,
        shared.beta_mean,
        diameter,
        u,
        static_moment_star,
    );
    if let Ok((cu, _)) = at_mean {
        let close = (cu - target_cu).abs() <= 1e-4;
        if !shared.equalize || close || radius <= 0.0 {
            return finish(shared.beta_mean, shared.equalize && close);
        }
    }

    let (low, high) = (
        BETA2_SEARCH_DEG.0.to_radians(),
        BETA2_SEARCH_DEG.1.to_radians(),
    );
    let cu_of = |beta: f64| -> f64 {
        span_triangle(registry, shared, eps, beta, diameter, u, static_moment_star)
            .map(|(cu, _)| cu)
            .unwrap_or(f64::NAN)
    };
    let peak = golden_section_min(
        |beta| {
            let cu = cu_of(beta);
            if cu.is_finite() { -cu } else { f64::INFINITY }
        },
        low,
        high,
    );
    let reachable = cu_of(peak);
    if !reachable.is_finite() || reachable < target_cu - 1e-4 {
        return finish(shared.beta_mean, false);
    }
    let root = match hm_math::bisect(|beta| cu_of(beta) - target_cu, low, peak, 1e-10, 200) {
        Ok(root) => root,
        Err(_) => return finish(shared.beta_mean, false),
    };
    finish(root, true)
}

/// Resuelve el triángulo de salida de una fibra meridional con su `cm2` bruta,
/// radio local, prerrotación de entrada y momento estático meridional `S*`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn outlet_span_for_section(
    registry: &Registry,
    shared: &SpanShared<'_>,
    eps: f64,
    radius: f64,
    inlet_momentum: f64,
    static_moment_star: Option<f64>,
) -> Result<OutletSpan, DesignError> {
    outlet_span_with_meridian(
        registry,
        shared,
        eps,
        radius,
        inlet_momentum,
        static_moment_star,
    )
}

/// Comprueba que el borde de salida se pueda construir sobre el canal.
fn validate_outlet_edge(
    d1: f64,
    b1: f64,
    r_hub: f64,
    r_shroud: f64,
    b2: f64,
) -> Result<(), DesignError> {
    if r_hub == r_shroud {
        return Ok(());
    }
    let inlet_squared = d1 * d1 - 4.0 * d1 * b1;
    if inlet_squared > 0.0 && r_hub <= 0.5 * inlet_squared.sqrt() {
        return Err(DesignError::Input(format!(
            "el radio de salida del cubo {:.1} mm debe superar al de entrada ({:.1} mm)",
            r_hub * 1000.0,
            500.0 * inlet_squared.sqrt()
        )));
    }
    let delta_r = r_shroud - r_hub;
    if delta_r > b2 {
        return Err(DesignError::Input(format!(
            "el ancho de salida b2 = {:.1} mm no llega al borde oblicuo: la diferencia de radios es {:.1} mm",
            b2 * 1000.0,
            delta_r * 1000.0
        )));
    }
    Ok(())
}

fn outlet_spans(
    registry: &Registry,
    shared: &SpanShared<'_>,
    radii: (f64, f64, f64),
    eps: (f64, f64, f64),
    inlet_momenta: (f64, f64, f64),
    trailing: (f64, f64, f64),
) -> Result<(OutletSpan, OutletSpan, OutletSpan), DesignError> {
    let at = |eps: f64, radius: f64, inlet_momentum: f64, thickness: f64| {
        let local = SpanShared {
            trailing: thickness,
            ..*shared
        };
        outlet_span_with_meridian(registry, &local, eps, radius, inlet_momentum, None)
    };
    Ok((
        at(eps.0, radii.0, inlet_momenta.0, trailing.0)?,
        at(eps.1, radii.1, inlet_momenta.1, trailing.1)?,
        at(eps.2, radii.2, inlet_momenta.2, trailing.2)?,
    ))
}

/// λc·c² + λw·(c² + u²), proporcional al NPSH3, con el cubo restado del área.
fn inlet_speed_shape(lambda_c: f64, qth: f64, n: f64, hub: f64, d1: f64) -> f64 {
    let free = d1 * d1 - hub * hub;
    if free <= 1.0e-8 {
        return f64::INFINITY;
    }
    let c = qth / (std::f64::consts::PI / 4.0 * free);
    let u = std::f64::consts::PI * d1 * n;
    lambda_c * c * c + NPSH_LAMBDA_W * (c * c + u * u)
}

/// Diámetro del álabe a la entrada que minimiza λc·c² + λw·(c² + u²), con el
/// cubo restado del área. Devuelve `(d1, c1m, d0 equivalente)`.
///
/// `eye_max` es el tope de una carcasa. Si el óptimo queda por encima, el ojo
/// es exactamente ese tope: NPSH3(d1) baja hasta el óptimo, así que el mejor
/// ojo admisible está en el borde.
fn minimize_eye(
    qth: f64,
    n: f64,
    d2: f64,
    hub: f64,
    eye_max: Option<f64>,
    lambda_c: f64,
) -> Result<(f64, f64, f64), DesignError> {
    let low = hub + EYE_HUB_CLEARANCE;
    let high = (EYE_TO_IMPELLER * d2).max(low + 1.0e-3);
    if let Some(limit) = eye_max
        && limit <= low
    {
        return Err(DesignError::Input(format!(
            "el ojo máximo de [casing] ({:.1} mm) no deja paso alrededor del cubo ({:.1} mm)",
            limit * 1000.0,
            hub * 1000.0
        )));
    }
    if !high.is_finite() || !low.is_finite() || high <= low || hub >= d2 {
        return Err(DesignError::Input(format!(
            "el cubo ({:.1} mm) no cabe en el rodete (D2 = {:.1} mm)",
            hub * 1000.0,
            d2 * 1000.0
        )));
    }
    let best = golden_section_min(|d1| inlet_speed_shape(lambda_c, qth, n, hub, d1), low, high);
    let d1 = eye_max.map_or(best, |limit| best.min(limit));
    eye_from_diameter(qth, hub, d1)
}

/// `(d1, c1m, d0 equivalente)` con el cubo restado.
fn eye_from_diameter(qth: f64, hub: f64, d1: f64) -> Result<(f64, f64, f64), DesignError> {
    let free = d1 * d1 - hub * hub;
    if free <= 0.0 {
        return Err(DesignError::Input(
            "el ojo automático no deja área libre alrededor del cubo".to_string(),
        ));
    }
    let c1m = qth / (std::f64::consts::PI / 4.0 * free);
    Ok((d1, c1m, free.sqrt()))
}

/// c0 que minimiza el NPSH3 sin cubo, con el J dado. Forma cerrada
/// c/u = √(λw / (2(λc+λw))).
fn hubless_inlet_speed(qth: f64, n: f64, j: f64, lambda_c: f64) -> Result<f64, DesignError> {
    if j <= 0.0 || n <= 0.0 || qth <= 0.0 {
        return Err(DesignError::Input(
            "el ojo sin cubo necesita J, n y Qth positivos".to_string(),
        ));
    }
    let k = (NPSH_LAMBDA_W / (2.0 * (lambda_c + NPSH_LAMBDA_W))).sqrt();
    let d0 = (4.0 * qth / (k * std::f64::consts::PI.powi(2) * j * n)).cbrt();
    Ok(qth / (std::f64::consts::PI / 4.0 * d0 * d0))
}

/// Gravedad del NPSH3, m/s². La misma que entra en `design.npsh3_inlet`.
const NPSH_GRAVITY: f64 = 9.806_65;

/// NPSH3 en metros a partir de la forma λc·c² + λw·(c² + u²).
fn npsh_from_shape(shape: f64) -> f64 {
    shape / (2.0 * NPSH_GRAVITY)
}

/// nss europeo: n[rpm]·√Q[m³/s] / NPSH^0,75.
fn european_suction_speed(n_rpm: f64, q: f64, npsh: f64) -> f64 {
    n_rpm * q.sqrt() / npsh.powf(0.75)
}

/// NPSH3 que corresponde a un nss europeo.
fn npsh_for_suction_speed(n_rpm: f64, q: f64, nss: f64) -> f64 {
    (n_rpm * q.sqrt() / nss).powf(4.0 / 3.0)
}

/// Raíz de `shape(d) = target` en `(a, b)`. `decreasing` dice si la forma baja
/// al crecer el diámetro.
fn bisect_shape(
    mut shape: impl FnMut(f64) -> f64,
    target: f64,
    mut a: f64,
    mut b: f64,
    decreasing: bool,
) -> f64 {
    for _ in 0..64 {
        let mid = 0.5 * (a + b);
        let above = if decreasing {
            shape(mid) > target
        } else {
            shape(mid) < target
        };
        if above {
            a = mid;
        } else {
            b = mid;
        }
    }
    0.5 * (a + b)
}

/// Datos del ojo que se dimensiona para un nss.
struct SuctionEye {
    q: f64,
    qth: f64,
    n: f64,
    d2: f64,
    hub: f64,
    eye_max: Option<f64>,
    lambda_c: f64,
    nss: f64,
}

/// Ojo cuyo NPSH3 es el del nss pedido. Si el pedido queda por debajo del
/// mínimo, error con el nss de ese mínimo. Si queda por encima hay dos
/// diámetros: se queda el más cercano al ojo de NPSH mínimo.
fn inlet_for_suction_speed(eye: SuctionEye) -> Result<Inlet, DesignError> {
    let SuctionEye {
        q,
        qth,
        n,
        d2,
        hub,
        eye_max,
        lambda_c,
        nss,
    } = eye;
    // El mismo tope y el mismo cubo que el ojo de NPSH mínimo.
    minimize_eye(qth, n, d2, hub, eye_max, lambda_c)?;
    let (d_opt, _, _) = minimize_eye(qth, n, d2, hub, None, lambda_c)?;
    let low = hub + EYE_HUB_CLEARANCE;
    let high = (EYE_TO_IMPELLER * d2).max(low + 1.0e-3);
    let high_adm = eye_max.map_or(high, |limit| limit.min(high));
    let d_best = d_opt.clamp(low, high_adm);
    let shape = |d1: f64| inlet_speed_shape(lambda_c, qth, n, hub, d1);
    let best_npsh = npsh_from_shape(shape(d_best));
    let n_rpm = n * 60.0;
    let target = npsh_for_suction_speed(n_rpm, q, nss);
    if !target.is_finite() || target <= 0.0 {
        return Err(DesignError::Input(format!(
            "nss = {nss} no deja un NPSH3 finito y positivo"
        )));
    }
    if target < best_npsh * (1.0 - 1.0e-4) {
        let best_nss = european_suction_speed(n_rpm, q, best_npsh);
        return Err(DesignError::Input(format!(
            "nss = {nss:.0} pide un NPSH3 de {target:.2} m, por debajo del mínimo de este ojo \
             ({best_npsh:.2} m, nss = {best_nss:.0}). Un nss mayor no cabe en este impulsor radial"
        )));
    }
    let d1 = if (target - best_npsh).abs() <= 1.0e-4 * best_npsh.max(1.0e-9) {
        d_best
    } else {
        let target_shape = target * 2.0 * NPSH_GRAVITY;
        let mut roots = Vec::new();
        if d_best - low > 1.0e-6 && shape(low) >= target_shape {
            roots.push(bisect_shape(&shape, target_shape, low, d_best, true));
        }
        if high_adm - d_best > 1.0e-6 && shape(high_adm) >= target_shape {
            roots.push(bisect_shape(&shape, target_shape, d_best, high_adm, false));
        }
        let Some(chosen) = roots.into_iter().min_by(|left, right| {
            let by_opt = (left - d_opt)
                .abs()
                .partial_cmp(&(right - d_opt).abs())
                .unwrap_or(std::cmp::Ordering::Equal);
            by_opt.then(left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal))
        }) else {
            return Err(DesignError::Input(format!(
                "nss = {nss:.0} pide un NPSH3 de {target:.2} m y el ojo admisible no lo alcanza"
            )));
        };
        chosen
    };
    let (d1, c1m, d0) = eye_from_diameter(qth, hub, d1)?;
    Ok(Inlet {
        c0: c1m,
        cm0: c1m,
        j: d1 / d0,
        eye_excludes_hub: true,
        limited_from: None,
    })
}

/// Lo que `choose_inlet` decide.
struct Inlet {
    c0: f64,
    cm0: f64,
    j: f64,
    eye_excludes_hub: bool,
    /// Ojo óptimo, si el cuello no lo dejó usar.
    limited_from: Option<f64>,
}

fn choose_inlet(
    options: &DesignOptions,
    q: f64,
    qth: f64,
    n: f64,
    d2: f64,
    hub: f64,
) -> Result<Inlet, DesignError> {
    if let Some(diameter) = options.eye_diameter {
        let maximum = options
            .casing
            .as_ref()
            .map_or(EYE_TO_IMPELLER * d2, |casing| {
                casing.eye_diameter_max.min(EYE_TO_IMPELLER * d2)
            });
        let minimum = hub + EYE_HUB_CLEARANCE;
        if !(minimum..=maximum).contains(&diameter) {
            return Err(DesignError::Input(format!(
                "El ojo D1 de {:.2} mm queda fuera del intervalo admisible de {:.2} a {:.2} mm para el cubo, D2 y la carcasa.",
                diameter * 1000.0,
                minimum * 1000.0,
                maximum * 1000.0,
            )));
        }
        let (d1, cm, d0) = eye_from_diameter(qth, hub, diameter)?;
        return Ok(Inlet {
            c0: cm,
            cm0: cm,
            j: d1 / d0,
            eye_excludes_hub: true,
            limited_from: None,
        });
    }
    let lambda_c = npsh_lambda_c(options.radial_inlet);
    if options.c0.is_none() && options.cm0.is_none() && options.j.is_none() {
        let eye_max = options
            .casing
            .as_ref()
            .map(|casing| casing.eye_diameter_max);
        if let Some(nss) = options.suction_specific_speed {
            return inlet_for_suction_speed(SuctionEye {
                q,
                qth,
                n,
                d2,
                hub,
                eye_max,
                lambda_c,
                nss,
            });
        }
        let (d1, c1m, d0) = minimize_eye(qth, n, d2, hub, eye_max, lambda_c)?;
        let limited_from = match eye_max {
            Some(_) => {
                let (free_d1, _, _) = minimize_eye(qth, n, d2, hub, None, lambda_c)?;
                (d1 < free_d1).then_some(free_d1)
            }
            None => None,
        };
        return Ok(Inlet {
            c0: c1m,
            cm0: c1m,
            j: d1 / d0,
            eye_excludes_hub: true,
            limited_from,
        });
    }
    let c0 = match (options.c0, options.cm0) {
        (Some(c0), _) => c0,
        (None, Some(cm0)) => cm0,
        (None, None) => {
            hubless_inlet_speed(qth, n, options.j.unwrap_or(DEFAULT_EYE_RATIO), lambda_c)?
        }
    };
    let cm0 = options.cm0.unwrap_or(c0);
    let j = options.j.unwrap_or(DEFAULT_EYE_RATIO);
    Ok(Inlet {
        c0,
        cm0,
        j,
        eye_excludes_hub: false,
        limited_from: None,
    })
}

/// Intervalo admitido de la incidencia i1, en grados. Gülich p. 411 da 0..4°;
/// el tope de 10° deja margen a una medida de planta sin admitir un ángulo
/// que ya no es incidencia.
pub const INCIDENCE_RANGE_DEG: (f64, f64) = (0.0, 10.0);

/// Rango de la desviación de β(r) en cada manija, en grados.
pub const BETA_BOW_RANGE_DEG: (f64, f64) = (-30.0, 30.0);

/// β de la línea media en cada tramo, para comprobar que no baja de
/// [`geometry::BLADE_BETA_MIN_DEG`] ni llega a 90° y si es monótona. Devuelve
/// (mínimo, máximo, monótona), en rad. La interfaz usa esta misma función para
/// no aceptar lo que el motor rechaza.
pub fn beta_profile_range(beta1: f64, beta2: f64, bow_deg: (f64, f64)) -> (f64, f64, bool) {
    let steps = geometry::BLADE_STEPS_SHAPED;
    let betas: Vec<f64> = (0..=steps)
        .map(|index| geometry::beta_profile(beta1, beta2, bow_deg, index as f64 / steps as f64))
        .collect();
    let min = betas.iter().copied().fold(f64::INFINITY, f64::min);
    let max = betas.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let rising = beta2 >= beta1;
    let monotonic = betas.windows(2).all(|pair| {
        let delta = pair[1] - pair[0];
        if rising {
            delta >= -1.0e-12
        } else {
            delta <= 1.0e-12
        }
    });
    (min, max, monotonic)
}

/// β1B y τ1. β1B = arctan(τ1·cm0/(u1 − c1u)) + i1, y τ1 depende de β1B.
#[allow(clippy::too_many_arguments)]
fn leading_edge(
    registry: &Registry,
    incidence_deg: f64,
    cm0: f64,
    u1: f64,
    c1u: f64,
    d1: f64,
    thickness: f64,
    (blade_count, blockage): (u32, BlockageMode),
) -> Result<(f64, f64), DesignError> {
    let u_eff = u1 - c1u;
    if !u_eff.is_finite() || u_eff <= 1.0e-6 {
        return Err(DesignError::Input(format!(
            "la prerrotación c1u = {c1u:.2} m/s iguala o supera la velocidad periférica u1 = {u1:.2} m/s"
        )));
    }
    let deg = unit("deg")?;
    let ms = unit("m/s")?;
    let incidence = incidence_deg.to_radians();
    let mut beta = (cm0 / u_eff).atan() + incidence;
    let mut tau = blockage_factor(blockage, blade_count, thickness, d1, beta);
    for _ in 0..20 {
        let next = evaluate(
            registry,
            "design.blade_inlet_angle",
            &[
                ("c1m", Quantity::from_si(tau * cm0, ms.clone())),
                ("u1", Quantity::from_si(u_eff, ms.clone())),
                ("i1", Quantity::from_si(incidence, deg.clone())),
            ],
        )?
        .si;
        if (next - beta).abs() < 1.0e-10 {
            beta = next;
            break;
        }
        beta = next;
        tau = blockage_factor(blockage, blade_count, thickness, d1, beta);
    }
    tau = blockage_factor(blockage, blade_count, thickness, d1, beta);
    Ok((beta, tau))
}

/// Resuelve `(β1B, τ1, incidencia_rad)` en una fibra.
///
/// Cuando `shockless_ratio = Some(ratio)`, aplica `cm_ataque = ratio · cm` en
/// esta fibra (con `i = 0`), de modo que `tan(β1B) / tan(β1_flujo) = ratio`
/// en cada sección, devolviendo la incidencia resultante propia de la fibra.
#[allow(clippy::too_many_arguments)]
pub(crate) fn leading_edge_for_span(
    registry: &Registry,
    shockless_ratio: Option<f64>,
    incidence_deg: f64,
    cm: f64,
    u: f64,
    c1u: f64,
    diameter: f64,
    thickness: f64,
    (blade_count, blockage): (u32, BlockageMode),
) -> Result<(f64, f64, f64), DesignError> {
    if let Some(ratio) = shockless_ratio {
        let (beta_b, tau) = leading_edge(
            registry,
            0.0,
            ratio * cm,
            u,
            c1u,
            diameter,
            thickness,
            (blade_count, blockage),
        )?;
        let beta_flow = (tau * cm).atan2(u - c1u);
        Ok((beta_b, tau, beta_b - beta_flow))
    } else {
        let (beta_b, tau) = leading_edge(
            registry,
            incidence_deg,
            cm,
            u,
            c1u,
            diameter,
            thickness,
            (blade_count, blockage),
        )?;
        Ok((beta_b, tau, incidence_deg.to_radians()))
    }
}

#[allow(clippy::too_many_arguments)]
fn inlet_span(
    beta_b: f64,
    tau: f64,
    incidence_rad: f64,
    cm: f64,
    u: f64,
    cu: f64,
    diameter: f64,
    thickness: f64,
) -> InletSpan {
    InletSpan {
        beta_b,
        beta_f: beta_b - incidence_rad,
        incidence: incidence_rad,
        tau,
        thickness,
        u,
        cu,
        cm,
        radius: diameter / 2.0,
        w: cm.hypot(u - cu),
    }
}

/// Calcula un diseño preliminar end-suction.
pub fn design(input: &DesignInput) -> Result<DesignResult, DesignError> {
    design_with_options(input, &DesignOptions::default())
}

/// Holgura, en m, con que un ojo guardado se considera dentro del tope: c0 y J
/// se escriben por separado y su producto no vuelve exacto.
const CASING_EYE_ROUNDING: f64 = 1.0e-9;

/// Diferencia relativa con que un valor escrito se considera el de la carcasa:
/// ψ y k3 vuelven del `.hmf` como texto.
const CASING_AGREEMENT: f64 = 1.0e-9;

/// Diferencia, en grados, con que una envolvente se considera la de la carcasa:
/// el `.hmf` las guarda en grados y `[casing]` pasa por radianes.
const CASING_WRAP_AGREEMENT_DEG: f64 = 1.0e-9;

/// Opciones con la voluta de la carcasa. Una opción escrita que no coincide es
/// un error: de otro modo se ignoraría sin avisar.
fn with_casing_volute(options: &DesignOptions) -> Result<DesignOptions, DesignError> {
    let mut fitted = options.clone();
    let Some(casing) = &options.casing else {
        return Ok(fitted);
    };
    let contradiction = |name: &str, value: String, wanted: String| {
        DesignError::Input(format!("`{name}` = {value} contradice [casing]: {wanted}"))
    };
    let k3 = 2.0 * casing.cutwater_radius / casing.d2;
    if let Some(value) = options.k3
        && (value / k3 - 1.0).abs() > CASING_AGREEMENT
    {
        return Err(contradiction(
            "k3",
            value.to_string(),
            format!("sale {k3:.4}"),
        ));
    }
    if let Some(value) = options.volute_width_factor {
        return Err(contradiction(
            "volute_c",
            value.to_string(),
            "b3 ya es dato de la carcasa".to_string(),
        ));
    }
    if let Some(value) = options.volute_ratio {
        return Err(contradiction(
            "volute_ratio",
            value.to_string(),
            "la garganta es dato de la carcasa, no una razón".to_string(),
        ));
    }
    if let Some(value) = options.volute_channels
        && value != casing.channels
    {
        return Err(contradiction(
            "volute_channels",
            value.to_string(),
            format!("tiene {}", casing.channels),
        ));
    }
    let wrap = casing.wrap_deg;
    if let Some(value) = options.volute_wrap_deg
        && wrap.is_none_or(|wrap| (value - wrap).abs() > CASING_WRAP_AGREEMENT_DEG)
    {
        return Err(contradiction(
            "volute_wrap_deg",
            value.to_string(),
            wrap.map_or("es de un canal".to_string(), |wrap| {
                format!("tiene {wrap}°")
            }),
        ));
    }
    if let Some(leakage) = &casing.leakage {
        if let Some(value) = options.seal_clearance
            && (value / leakage.seal_clearance - 1.0).abs() > CASING_AGREEMENT
        {
            return Err(contradiction(
                "seal_clearance",
                value.to_string(),
                format!("declara {}", leakage.seal_clearance),
            ));
        }
        fitted.seal_clearance = Some(leakage.seal_clearance);
    }
    fitted.k3 = Some(k3);
    fitted.volute_channels = Some(casing.channels);
    fitted.volute_wrap_deg = wrap;
    Ok(fitted)
}

/// ψ que impone el D2 de la carcasa, si hay carcasa.
fn casing_psi(
    registry: &Registry,
    input: &DesignInput,
    options: &DesignOptions,
) -> Result<Option<f64>, DesignError> {
    options
        .casing
        .as_ref()
        .map(|casing| {
            Ok(evaluate(
                registry,
                "design.psi_from_d2",
                &[
                    ("H", input.h.clone()),
                    ("n", input.n.clone()),
                    ("d2", Quantity::from_si(casing.d2, unit("m")?)),
                ],
            )?
            .value())
        })
        .transpose()
}

/// ψ de la tabla o manual; con carcasa, el suyo. Un manual que no coincide
/// con la carcasa es un error, también si no es un número.
fn selected_psi(
    options: &DesignOptions,
    casing_psi: Option<f64>,
    table_psi: f64,
) -> Result<f64, DesignError> {
    let Some(psi) = casing_psi else {
        return Ok(options.psi.unwrap_or(table_psi));
    };
    if let Some(manual) = options.psi {
        let agrees = (manual / psi - 1.0).abs() <= CASING_AGREEMENT;
        if !agrees {
            return Err(DesignError::Input(format!(
                "`psi` = {manual} contradice [casing]: con ese D2 sale ψ = {psi:.3}"
            )));
        }
    }
    Ok(psi)
}

/// Rendimiento mecánico por defecto, sin rozamiento de discos: la estimación
/// de Gülich 2020, ec. (3.10.14), con QRef = 1 m³/s y nRef = 1500 rpm.
pub fn default_mechanical_efficiency(q: &Quantity, n: &Quantity) -> Result<f64, DesignError> {
    let registry = Registry::all();
    Ok(evaluate(
        &registry,
        "design.mechanical_efficiency_estimate",
        &[
            ("Q", q.clone()),
            ("n", n.clone()),
            ("Q_ref", Quantity::from_si(1.0, unit("m3/s")?)),
            ("n_ref", Quantity::from_si(1500.0 / 60.0, unit("1/s")?)),
        ],
    )?
    .value())
}

/// Calcula un diseño preliminar con selecciones explícitas.
pub fn design_with_options(
    input: &DesignInput,
    options: &DesignOptions,
) -> Result<DesignResult, DesignError> {
    if options.leakage_data().is_none() || options.eta_v.is_some() {
        return design_once(input, options, true);
    }

    // ηv depende de la fuga, y la fuga de cu2, que depende de ηv. El acople es
    // débil: el punto fijo converge en pocas pasadas. Mientras tanto no se juzga
    // si el rodete cabe: la primera pasada usa el ηv estadístico, y b2 y el ojo
    // salen distintos de los del diseño final.
    let mut current = design_once(input, options, false)?;
    for _ in 0..ETA_V_ITERATIONS {
        let next = current.seal_eta_v;
        // Sin fuga por ningún anillo no hay ηv que calcular: se queda el
        // estadístico, y `HM-DES-032` lo dice.
        if next >= 1.0 {
            return design_once(input, options, true);
        }
        let fixed = DesignOptions {
            eta_v: Some(next),
            ..options.clone()
        };
        if (next - current.eta_v).abs() <= ETA_V_TOLERANCE {
            return design_once(input, &fixed, true);
        }
        current = design_once(input, &fixed, false)?;
    }
    Err(DesignError::Input(
        "ηv por la fuga de los anillos no converge".to_string(),
    ))
}

/// Pasadas máximas del punto fijo de ηv.
const ETA_V_ITERATIONS: usize = 30;

/// Holgura relativa para reconocer un ojo guardado con su texto redondeado.
const EYE_AREA_TOLERANCE: f64 = 1.0e-9;

/// Diferencia de ηv con que se da por convergido.
const ETA_V_TOLERANCE: f64 = 1.0e-10;

/// `judge_fit`: si comprueba que el rodete cabe en la carcasa. La iteración de ηv
/// solo lo pide en la pasada final.
fn design_once(
    input: &DesignInput,
    options: &DesignOptions,
    judge_fit: bool,
) -> Result<DesignResult, DesignError> {
    input
        .validate()
        .map_err(|error| DesignError::Input(error.message))?;

    let registry = Registry::all();

    let m = unit("m")?;
    let m3s = unit("m3/s")?;
    let ms = unit("m/s")?;
    let w = unit("W")?;
    let nm = unit("N*m")?;
    let one = Unit::dimensionless();

    let nq = evaluate(
        &registry,
        "similarity.nq",
        &[
            ("n", input.n.clone()),
            ("Q", input.q.clone()),
            ("H", input.h.clone()),
        ],
    )?
    .value();

    options
        .validate()
        .map_err(|error| DesignError::Input(error.message))?;
    let fitted = with_casing_volute(options)?;
    let options = &fitted;

    let eta_v = match options.eta_v {
        Some(value) => value,
        None => gulich_volumetric_efficiency(nq, options.balance_holes)?,
    };
    let casing_psi = casing_psi(&registry, input, options)?;
    let blade_shape = resolve_blade_shape(options.blade_shape, nq, options.slip_model);
    let impeller = options.impeller_kind();
    if blade_shape.is_2d()
        && (options.outlet_hub_radius.is_some()
            || (impeller == ImpellerKind::SemiAxial
                && options.blade_shape != BladeShape::LegacyByNq))
    {
        return Err(DesignError::Input(
            "Una descarga oblicua requiere forma 3D. El álabe cilíndrico 2D usa el mismo radio en cubo y tapa.".into(),
        ));
    }
    let auto_hub_ratio = if impeller == ImpellerKind::SemiAxial
        && blade_shape.is_3d()
        && nq > SEMI_AXIAL_NQ_RANGE.0
        && options.outlet_hub_radius.is_none()
    {
        let ratio = semi_axial_hub_ratio(nq);
        if !ratio.is_finite() || ratio <= 0.0 {
            return Err(DesignError::Input(format!(
                "la correlación semiaxial no da un radio de cubo positivo para nq = {nq:.1}; fija el radio de salida"
            )));
        }
        ratio
    } else {
        1.0
    };
    let table = base_selection(&registry, nq, eta_v, casing_psi)?;
    let manual_beta2 = options.beta2_rad.map(f64::to_degrees);
    let blade_bow = (
        options.beta_bow1_deg.unwrap_or(0.0),
        options.beta_bow2_deg.unwrap_or(0.0),
    );
    let blade_bow_hub = (
        options.beta_bow1_hub_deg.unwrap_or(blade_bow.0),
        options.beta_bow2_hub_deg.unwrap_or(blade_bow.1),
    );
    let blade_bow_shroud = (
        options.beta_bow1_shroud_deg.unwrap_or(blade_bow.0),
        options.beta_bow2_shroud_deg.unwrap_or(blade_bow.1),
    );
    let blade_hold = (
        options.beta_hold1.unwrap_or(0.0),
        options.beta_hold2.unwrap_or(0.0),
    );
    let mut selection = DesignSelection {
        psi: selected_psi(options, casing_psi, table.psi)?,
        phi: options.phi.unwrap_or(table.phi),
        // Provisional, solo para rechazar un manual absurdo. El definitivo
        // sale de select_outlet, con el espesor y d1/d2.
        beta2_deg: manual_beta2.unwrap_or(20.0),
        blade_count: options.blade_count.unwrap_or(BLADE_COUNT_START),
        // Provisional. choose_inlet lo sustituye; aquí basta un positivo
        // para que un c0 o cm0 manual no finito falle antes.
        c0: options.c0.or(options.cm0).unwrap_or(3.0),
        cm0: options.cm0.or(options.c0).unwrap_or(3.0),
        a: options.a.unwrap_or(table.a),
        j: options.j.unwrap_or(table.j),
        margin: options.margin.unwrap_or(table.margin),
        blade_bow_deg: blade_bow,
        blade_bow_hub_deg: blade_bow_hub,
        blade_bow_shroud_deg: blade_bow_shroud,
        blade_sections: options.blade_sections,
        blade_edges: options.blade_edges,
        blade_hold,
        blade_shape,
        mean_line: options.mean_line.clone(),
        thickness_law: options.thickness_law,
        thickness_direction: options.thickness_direction,
        beta_abscissa: options
            .beta_abscissa
            .unwrap_or(if blade_shape.is_3d() {
                geometry::BladeAbscissa::Arc
            } else {
                geometry::BladeAbscissa::Radius
            }),
        impeller,
    };
    if options.blade_shape != BladeShape::LegacyByNq
        && blade_shape.is_2d()
        && options.blade_sections.is_some()
    {
        return Err(DesignError::Input(
            "Desactiva Cinco secciones en Parámetros para usar el perfil 2D.".into(),
        ));
    }
    // R3 = k3·D2/2 (Srinivasan 2017, ec. 5.7) con k3 por defecto el dz/d2
    // mínimo de Gülich 2020, tabla 10.2, para pulsaciones de presión bajas.
    let cutwater_min_ratio = geometry::cutwater_min_ratio(&registry, input, nq)?;
    let k3_value = options.k3.unwrap_or(cutwater_min_ratio);
    let volute_width_value = options.volute_width_factor.unwrap_or(DEFAULT_VOLUTE_C);
    let k_eff_value = options.k_eff.unwrap_or(DEFAULT_K_EFF);
    let incidence_deg = options
        .incidence_deg
        .unwrap_or(geometry::DEFAULT_INCIDENCE_DEG);
    let volute_channels = options.volute_channels.unwrap_or(1);
    let volute_ratio_value = options.volute_ratio.unwrap_or(DEFAULT_VOLUTE_RATIO);
    validate_selection(&selection, k3_value, volute_width_value, k_eff_value)?;

    let specific_diameter_mm = evaluate(
        &registry,
        "design.specific_diameter",
        &[
            ("A", quantity(selection.a, one.clone())),
            ("Q", input.q.clone()),
            ("n", input.n.clone()),
            ("mm", Quantity::from_si(0.001, m.clone())),
        ],
    )?
    .value();

    // end_suction_v0.7: un solo ηh, el estadístico de Gülich (ec. 3.9.6),
    // para cerrar Euler (β2) y para el análisis de pérdidas. Hasta la v0.6
    // Euler usaba el de Srinivasan (diámetro específico) y la potencia el de
    // Gülich: la geometría no daba la altura con el ηh de las pérdidas.
    let eta_h = evaluate(
        &registry,
        "design.statistical_hydraulic_efficiency",
        &[
            ("Q", input.q.clone()),
            ("Q_ref", quantity(1.0, m3s.clone())),
            ("nq", quantity(nq, one.clone())),
        ],
    )?
    .value();

    if !eta_h.is_finite() || eta_h <= 0.0 || eta_h >= 1.0 {
        let note = if eta_h_flow_in_range(input.q.si) {
            String::new()
        } else {
            format!(". {}", eta_h_range_note(input.q.si))
        };
        return Err(DesignError::Input(format!(
            "el ηh estadístico de Gülich sale {eta_h:.3} (nq = {nq:.1}), fuera de (0, 1){note}"
        )));
    }

    let p_hyd = evaluate(
        &registry,
        "perf.hydraulic_power",
        &[
            ("rho", input.rho.clone()),
            ("Q", input.q.clone()),
            ("H", input.h.clone()),
        ],
    )?;

    let qth = evaluate(
        &registry,
        "design.qth",
        &[
            ("Q", input.q.clone()),
            ("eta_v", quantity(eta_v, one.clone())),
        ],
    )?;

    let u2 = evaluate(
        &registry,
        "design.u2",
        &[
            ("H", input.h.clone()),
            ("psi", quantity(selection.psi, one.clone())),
        ],
    )?;

    let d2 = evaluate(
        &registry,
        "design.d2",
        &[
            ("H", input.h.clone()),
            ("n", input.n.clone()),
            ("psi", quantity(selection.psi, one.clone())),
        ],
    )?;
    if !d2.si.is_finite() || d2.si <= 0.0 || d2.si > IMPELLER_DIAMETER_MAX {
        let advice = if options.casing.is_some() {
            "Ese D2 es el de la carcasa y no cabe en el diseño preliminar de una etapa."
        } else {
            "Sube n o baja H."
        };
        return Err(DesignError::Input(format!(
            "`d2` = {:.3} m no es válido; el diseño preliminar admite hasta \
             {IMPELLER_DIAMETER_MAX} m. {advice}",
            d2.si
        )));
    }

    let r_shroud = d2.si / 2.0;
    let r_hub = options
        .outlet_hub_radius
        .unwrap_or(r_shroud * auto_hub_ratio);
    if options.outlet_hub_radius.is_some() && r_hub >= r_shroud {
        return Err(DesignError::Input(format!(
            "el radio de salida del cubo debe ser menor que el de la tapa ({:.1} mm)",
            r_shroud * 1000.0
        )));
    }
    // En descarga oblicua semiaxial el diámetro energético es d2m = √((d2a² + d2i²)/2)
    // (Gülich §7.5, ecs. 7.13–7.14), mientras el área de continuidad usa d2b = (d2a + d2i)/2.
    let r_energy = (0.5 * (r_hub * r_hub + r_shroud * r_shroud)).sqrt();
    let semi_oblique = impeller == ImpellerKind::SemiAxial && (r_shroud - r_hub).abs() > 1.0e-12;
    let d2m = if semi_oblique {
        quantity(2.0 * r_energy, m.clone())
    } else {
        d2.clone()
    };
    let u2m = if semi_oblique && d2.si > 0.0 {
        quantity(u2.si * d2m.si / d2.si, ms.clone())
    } else {
        u2.clone()
    };
    let r_mean = if semi_oblique {
        r_energy
    } else {
        0.5 * (r_hub + r_shroud)
    };
    // A₂ = π·(r_cubo + r_tapa)·b₂ (Gülich, tabla 7.1).
    // En el radial con ancho automático, un radio escrito conserva el dimensionamiento de referencia.
    let d2b = if impeller == ImpellerKind::SemiAxial || options.outlet_width.is_some() {
        quantity(r_hub + r_shroud, m.clone())
    } else {
        d2.clone()
    };

    // Discos y potencia antes del ojo: no dependen de d1, β2 ni Z. El cubo
    // del ojo sale de este par (P·margen). Si la curva pide más potencia,
    // torque_max sube al final y la mecánica del eje usa ese par mayor; el
    // ojo no se redimensiona.
    // Un solo ηv (v0.9): el de Gülich 3.5.10 dimensiona y entra en las pérdidas.
    let leakage_eta_v = eta_v;
    let mechanical_eta_estimate = evaluate(
        &registry,
        "design.mechanical_efficiency_estimate",
        &[
            ("Q", input.q.clone()),
            ("n", input.n.clone()),
            ("Q_ref", quantity(1.0, m3s.clone())),
            ("n_ref", Quantity::from_si(1500.0 / 60.0, unit("1/s")?)),
        ],
    )?
    .value();
    let nu = Quantity::from_si(fluid_nu(input), unit("m2/s")?);
    let disk_reynolds = evaluate(
        &registry,
        "design.disk_reynolds",
        &[
            ("n", input.n.clone()),
            ("d2", d2.clone()),
            ("nu", nu.clone()),
        ],
    )?;
    let disk_roughness_factor = match options.impeller_roughness {
        None => 1.0,
        Some(eps) => {
            let eps_over_r2 = eps / (0.5 * d2.si);
            let inside_log = 0.2 * eps_over_r2 + 12.5 / disk_reynolds.value();
            if !eps.is_finite()
                || eps < 0.0
                || eps_over_r2 > MAX_RELATIVE_ROUGHNESS
                || !inside_log.is_finite()
                || inside_log >= 1.0
            {
                return Err(DesignError::Input(format!(
                    "`impeller_roughness` = {eps} m no es válida; debe ser finita, no \
                     negativa, con ε/r2 ≤ {MAX_RELATIVE_ROUGHNESS} y 0,2·ε/r2 + 12,5/Re < 1"
                )));
            }
            evaluate(
                &registry,
                "design.disk_roughness_factor",
                &[
                    ("Re", disk_reynolds.clone()),
                    ("eps_over_r2", quantity(eps_over_r2, one.clone())),
                ],
            )?
            .value()
        }
    };
    let disk_friction_coefficient = evaluate(
        &registry,
        "design.disk_friction_coefficient",
        &[
            ("Re", disk_reynolds),
            ("k0", quantity(DISK_K0, one.clone())),
        ],
    )?;
    let disk_friction_coefficient = quantity(
        disk_friction_coefficient.value() * disk_roughness_factor,
        one.clone(),
    );
    let disk_friction_ratio = evaluate(
        &registry,
        "design.disk_friction_ratio",
        &[
            ("k_rr", disk_friction_coefficient),
            ("f_geo", quantity(DISK_F_GEO, one.clone())),
            ("nq", quantity(nq, one.clone())),
            ("psi", quantity(selection.psi, one.clone())),
        ],
    )?
    .value();
    let statistical_eta_h = eta_h;
    let loss_eta = evaluate(
        &registry,
        "design.loss_efficiency",
        &[
            ("eta_h", quantity(statistical_eta_h, one.clone())),
            ("eta_v", quantity(leakage_eta_v, one.clone())),
            ("eta_m", quantity(input.eta_m, one.clone())),
            ("disk_ratio", quantity(disk_friction_ratio, one.clone())),
        ],
    )?
    .value();
    let eta = loss_eta;
    let p_hyd_loss = evaluate(
        &registry,
        "design.hydraulic_loss",
        &[
            ("P_hyd", p_hyd.clone()),
            ("eta_h", quantity(statistical_eta_h, one.clone())),
        ],
    )?;
    let p_vol_loss = evaluate(
        &registry,
        "design.volumetric_loss",
        &[
            ("P_hyd", p_hyd.clone()),
            ("eta_h", quantity(statistical_eta_h, one.clone())),
            ("eta_v", quantity(leakage_eta_v, one.clone())),
        ],
    )?;
    let p_disk_loss = evaluate(
        &registry,
        "design.disk_friction_loss",
        &[
            ("P_hyd", p_hyd.clone()),
            ("disk_ratio", quantity(disk_friction_ratio, one.clone())),
        ],
    )?;
    let p_shaft = evaluate(
        &registry,
        "design.shaft_power",
        &[
            ("P_hyd", p_hyd.clone()),
            ("eta", quantity(eta, one.clone())),
        ],
    )?;
    let p_mech_loss = evaluate(
        &registry,
        "design.bearing_seal_loss",
        &[
            ("P_shaft", p_shaft.clone()),
            ("eta_m", quantity(input.eta_m, one.clone())),
        ],
    )?;
    let p_max = evaluate(
        &registry,
        "design.max_power",
        &[
            ("P_shaft", p_shaft.clone()),
            ("margin", quantity(selection.margin, one.clone())),
        ],
    )?;
    let torque = evaluate(
        &registry,
        "mech.shaft_torque",
        &[("P", p_shaft.clone()), ("n", input.n.clone())],
    )?;
    let torque_max = evaluate(
        &registry,
        "mech.shaft_torque",
        &[("P", p_max.clone()), ("n", input.n.clone())],
    )?;

    let (_, shaft_hub) =
        mechanics::shaft_and_hub(torque_max.si, mechanics::DEFAULT_SHAFT_SHEAR_STRESS)?;
    let hub = options
        .casing
        .as_ref()
        .map_or(shaft_hub, |casing| casing.hub_diameter);
    let inlet = choose_inlet(options, input.q.si, qth.si, input.n.si, d2.si, hub)?;
    selection.c0 = inlet.c0;
    selection.cm0 = inlet.cm0;
    selection.j = inlet.j;

    let d0 = evaluate(
        &registry,
        "design.d0",
        &[
            ("Qth", qth.clone()),
            ("c0", quantity(selection.c0, ms.clone())),
        ],
    )?;
    let d1 = evaluate(
        &registry,
        "design.d1",
        &[
            ("D0", d0.clone()),
            ("J", quantity(selection.j, one.clone())),
        ],
    )?;
    if let Some(casing) = &options.casing
        && judge_fit
        && d1.si > casing.eye_diameter_max + CASING_EYE_ROUNDING
    {
        return Err(DesignError::Input(format!(
            "con c0 = {:.3} m/s y J = {:.3} el ojo sale {:.1} mm y [casing] admite {:.1} mm; \
             ajústalos o quítalos de `locked`",
            selection.c0,
            selection.j,
            d1.si * 1000.0,
            casing.eye_diameter_max * 1000.0
        )));
    }
    if options.casing.is_some() && judge_fit && d1.si <= hub {
        return Err(DesignError::Input(format!(
            "con c0 = {:.3} m/s y J = {:.3} el ojo sale {:.1} mm, sin paso alrededor del cubo \
             de {:.1} mm; ajústalos o quítalos de `locked`",
            selection.c0,
            selection.j,
            d1.si * 1000.0,
            hub * 1000.0
        )));
    }
    let b1 = evaluate(
        &registry,
        "design.b1",
        &[
            ("Qth", qth.clone()),
            ("D1", d1.clone()),
            ("cm0", quantity(selection.cm0, ms.clone())),
        ],
    )?;

    // Una cota fija b₂ y deja que continuidad determine el triángulo.
    // En automático, la tabla conserva el ancho nominal con los radios efectivos.
    if let Some(width) = options.outlet_width {
        selection.phi = qth.si / (std::f64::consts::PI * d2b.si * width * u2.si);
    } else if options.phi.is_none() {
        selection.phi = options.meridional_ratio.map_or_else(
            || table.phi * d2.si / d2b.si,
            |ratio| ratio * selection.cm0 / u2.si,
        );
    }
    if !selection.phi.is_finite() || selection.phi <= 0.0 {
        return Err(DesignError::Input(
            "las cotas de salida no dejan un coeficiente de caudal φ válido".into(),
        ));
    }
    let cm2 = evaluate(
        &registry,
        "design.cm2",
        &[
            ("phi", quantity(selection.phi, one.clone())),
            ("u2", u2.clone()),
        ],
    )?;
    let b2 = if let Some(width) = options.outlet_width {
        quantity(width, m.clone())
    } else {
        evaluate(
            &registry,
            "design.b2",
            &[
                ("Qth", qth.clone()),
                ("D2", d2b.clone()),
                ("cm2", cm2.clone()),
            ],
        )?
    };
    validate_outlet_edge(d1.si, b1.si, r_hub, r_shroud, b2.si)?;

    let u1 = evaluate(
        &registry,
        "impeller.peripheral_speed",
        &[("d2", d1.clone()), ("n", input.n.clone())],
    )?;
    let d_mean = (0.5 * (hub * hub + d1.si * d1.si)).sqrt();
    let u_mean = if d1.si > 0.0 {
        u1.si * d_mean / d1.si
    } else {
        u1.si
    };
    let c1u_shroud = options
        .pre_swirl
        .map_or(0.0, |swirl| swirl.c1u_at(0.5 * d1.si, selection.cm0));
    let c1u_mean = options
        .pre_swirl
        .map_or(0.0, |swirl| swirl.c1u_at(0.5 * d_mean, selection.cm0));
    let c1u_hub = if hub > 1.0e-4 && d1.si > hub {
        options
            .pre_swirl
            .map_or(0.0, |swirl| swirl.c1u_at(0.5 * hub, selection.cm0))
    } else {
        0.0
    };
    // En descarga oblicua semiaxial, el triángulo de dimensionamiento se cierra
    // en el diámetro medio energético d2m (Gülich §7.5).
    let d2_ref = d2m.si;
    let u2_ref = u2m.si;
    let psi_ref = if semi_oblique {
        2.0 * 9.806_65 * input.h.si / (u2_ref * u2_ref)
    } else {
        selection.psi
    };
    let phi_ref = if semi_oblique && u2_ref > 0.0 {
        cm2.si / u2_ref
    } else {
        selection.phi
    };
    let d1_ref = if semi_oblique { d_mean } else { d1.si };
    let inlet_work_ratio = if u2_ref > 0.0 {
        u_mean * c1u_mean / (u2_ref * u2_ref)
    } else {
        0.0
    };
    let edge_span = b2.si;
    let draft_drop = options
        .draft_angle_deg
        .map(|angle| edge_span * angle.to_radians().tan());
    let eps_hub = (d2_ref > 0.0).then_some((hub / d2_ref).clamp(0.0, 0.999));
    let mut slip_context = options.slip_context(nq, eps_hub);
    let outlet = select_outlet(
        &registry,
        &OutletRequest {
            psi: psi_ref,
            casing_d2: options.casing.as_ref().map(|casing| casing.d2),
            phi: phi_ref,
            eta_h,
            inlet_work_ratio,
            nq,
            u2: u2_ref,
            d2: d2_ref,
            d1: d1_ref,
            blade_count: options.blade_count,
            beta2_rad: options.beta2_rad,
            volute_channels,
            slip: slip_context,
            incidence_deg,
            cm0: selection.cm0,
            u1: u1.si,
            c1u_shroud,
            metal_hub: options.blade_thickness_hub,
            metal_shroud: options.blade_thickness_shroud,
            draft_drop,
            draft_anchor: options.draft_anchor,
            trailing_hub: options.trailing_hub,
            trailing_shroud: options.trailing_shroud,
            trailing_edge: options.blade_edges.trailing,
            blockage: options.blockage_mode,
        },
    )
    .map_err(|error| match error {
        DesignError::Input(text) if !eta_h_flow_in_range(input.q.si) => {
            DesignError::Input(format!("{text}. {}", eta_h_range_note(input.q.si)))
        }
        other => other,
    })?;
    selection.blade_count = outlet.blade_count;
    selection.beta2_deg = outlet.beta2_deg;
    let tau2 = outlet.tau2;
    let specified_ratio = options.shockless_ratio;
    let (beta1b, tau1, shroud_incidence) = leading_edge_for_span(
        &registry,
        specified_ratio,
        incidence_deg,
        selection.cm0,
        u1.si,
        c1u_shroud,
        d1.si,
        outlet.shroud,
        (selection.blade_count, options.blockage_mode),
    )?;
    // β1B = arctan(τ·cm0/(u1 − c1u)) + i1. Por encima de 90° la ec. (6.17) cambia de
    // signo (tan β1B < 0), QSF sale negativo y el NPSHr de la curva es NaN.
    if !beta1b.is_finite() || beta1b <= 0.0 || beta1b >= std::f64::consts::FRAC_PI_2 {
        return Err(DesignError::Input(format!(
            "`beta1b` = {:.2}° no es válido; debe estar entre 0 y 90 grados. Con c0 = {:.3} m/s \
             e i1 = {:.2}° la tangente del caudal sin choque cambia de signo",
            beta1b.to_degrees(),
            selection.c0,
            shroud_incidence.to_degrees(),
        )));
    }
    slip_context.beta1_rad = Some(beta1b);
    let inlet_shroud = inlet_span(
        beta1b,
        tau1,
        shroud_incidence,
        selection.cm0,
        u1.si,
        c1u_shroud,
        d1.si,
        outlet.shroud,
    );
    let inlet_hub = if hub > 1.0e-4 && d1.si > hub {
        let u_hub = u1.si * hub / d1.si;
        let (beta_hub, tau_hub, hub_incidence) = leading_edge_for_span(
            &registry,
            specified_ratio,
            incidence_deg,
            selection.cm0,
            u_hub,
            c1u_hub,
            hub,
            outlet.hub,
            (selection.blade_count, options.blockage_mode),
        )?;
        inlet_span(
            beta_hub,
            tau_hub,
            hub_incidence,
            selection.cm0,
            u_hub,
            c1u_hub,
            hub,
            outlet.hub,
        )
    } else {
        inlet_span(
            std::f64::consts::FRAC_PI_2,
            1.0,
            shroud_incidence,
            selection.cm0,
            0.0,
            0.0,
            0.0,
            0.0,
        )
    };
    let (beta_mean, tau_mean, mean_incidence) = leading_edge_for_span(
        &registry,
        specified_ratio,
        incidence_deg,
        selection.cm0,
        u_mean,
        c1u_mean,
        d_mean,
        outlet.mean,
        (selection.blade_count, options.blockage_mode),
    )?;
    let inlet_mean = inlet_span(
        beta_mean,
        tau_mean,
        mean_incidence,
        selection.cm0,
        u_mean,
        c1u_mean,
        d_mean,
        outlet.mean,
    );

    let beta2 = Quantity::from_si(selection.beta2_deg.to_radians(), unit("deg")?);
    let radius_ratio = if d2_ref > 0.0 {
        (d1_ref / d2_ref).clamp(0.0, 0.999)
    } else {
        0.0
    };
    let slip = slip_factor(
        &registry,
        SlipRequest {
            context: &slip_context,
            beta2: &beta2,
            blade_count: selection.blade_count,
            eps: radius_ratio,
            static_moment_star: None,
            phi: phi_ref,
            tau: tau2,
        },
    )?;
    let cu2_ref = evaluate(
        &registry,
        "design.cu2",
        &[
            ("slip", quantity(slip, one.clone())),
            ("u2", Quantity::from_si(u2_ref, ms.clone())),
            ("cm2", cm2.clone()),
            ("beta2", beta2.clone()),
            ("tau", quantity(tau2, one.clone())),
        ],
    )?;
    // Conservación del momento angular a la salida: cu2 en D2 equivale a
    // r2m·cu2m / r2a, preservando u2·cu2 = u2m·cu2m y r2·cu2 = r2m·cu2m.
    let cu2 = if semi_oblique && d2.si > 0.0 {
        Quantity::from_si(cu2_ref.si * d2_ref / d2.si, ms.clone())
    } else {
        with_unit(cu2_ref, &ms)
    };
    let euler_momentum_net = cu2.si * (d2.si / 2.0) - inlet_mean.radius * inlet_mean.cu;
    let zero_head_flow_ratio = evaluate(
        &registry,
        "design.zero_head_flow_ratio",
        &[
            ("slip", quantity(slip, one.clone())),
            ("beta2", beta2),
            ("phi", quantity(selection.phi, one.clone())),
            ("tau", quantity(tau2, one.clone())),
        ],
    )?
    .value();
    let head_slope = evaluate(
        &registry,
        "design.design_head_slope",
        &[("q0", quantity(zero_head_flow_ratio, one.clone()))],
    )?
    .value();

    let k3 = quantity(k3_value, one.clone());
    let volute_width_factor = quantity(volute_width_value, one.clone());
    let k_eff = quantity(k_eff_value, one.clone());

    let r3 = evaluate(
        &registry,
        "design.volute_base_radius",
        &[("D2", d2.clone()), ("k3", k3)],
    )?;
    let b3 = match &options.casing {
        Some(casing) if judge_fit && b2.si >= casing.b3 => {
            return Err(DesignError::Input(format!(
                "b2 = {:.1} mm no cabe en el b3 = {:.1} mm de [casing]: sube φ",
                b2.si * 1000.0,
                casing.b3 * 1000.0
            )));
        }
        Some(casing) => Quantity::from_si(casing.b3, m.clone()),
        None => evaluate(
            &registry,
            "design.volute_width",
            &[
                ("B2", b2.clone()),
                ("D2", d2.clone()),
                ("c", volute_width_factor),
            ],
        )?,
    };
    let c3 = evaluate(
        &registry,
        "design.volute_inlet_velocity",
        &[("cm2", cm2.clone()), ("cu2", cu2.clone())],
    )?;
    let model_volute = if options.casing.is_some() {
        None
    } else {
        let a360 = evaluate(
            &registry,
            "design.volute_throat_area_ratio",
            &[
                ("Q", input.q.clone()),
                ("c2", c3.clone()),
                ("ratio", quantity(volute_ratio_value, one.clone())),
            ],
        )?;
        let d360 = evaluate(
            &registry,
            "design.volute_throat_diameter",
            &[("A360", a360.clone()), ("k_eff", k_eff)],
        )?;
        let r4 = evaluate(
            &registry,
            "design.volute_outer_radius",
            &[("R3", r3.clone()), ("D360", d360.clone())],
        )?;

        let m2 = Unit::new("m2", Dimension::AREA, 1.0);
        let mut sections = Vec::with_capacity(9);
        for index in 0..=8 {
            let angle_deg = 45.0 * index as f64;
            let area_si = a360.si * angle_deg / 360.0;
            let diameter_si = k_eff_value * (4.0 * area_si / std::f64::consts::PI).sqrt();
            let outer_si = r3.si + diameter_si / 2.0;
            sections.push(VoluteSection {
                angle_deg,
                area: Quantity::from_si(area_si, m2.clone()),
                diameter: Quantity::from_si(diameter_si, m.clone()),
                outer_radius: Quantity::from_si(outer_si, m.clone()),
            });
        }

        let momentum_throat_diameter = evaluate(
            &registry,
            "design.volute_momentum_throat_diameter",
            &[
                ("Q", input.q.clone()),
                ("c2u", cu2.clone()),
                ("r2", Quantity::from_si(0.5 * d2.si, m.clone())),
                (
                    "dz",
                    Quantity::from_si((k3_value + CUTWATER_THICKNESS_RATIO) * d2.si, m.clone()),
                ),
                ("eps_sp", quantity(2.0 * std::f64::consts::PI, one.clone())),
            ],
        )?;
        Some(ModelVolute {
            throat_area: with_unit(a360, &m2),
            throat_diameter: with_unit(d360, &m),
            outer_radius: with_unit(r4, &m),
            momentum_throat_diameter: with_unit(momentum_throat_diameter, &m),
            sections,
        })
    };

    let volute = VoluteResult {
        base_radius: with_unit(r3, &m),
        width: with_unit(b3, &m),
        inlet_velocity: with_unit(c3, &ms),
        wrap_deg: options.volute_wrap_deg,
    };

    let leakage = options.leakage_data();
    let (seal_leakage_ratio, front_eta_v, front_without_drive) = seal_leakage(
        &registry,
        input,
        SealRing {
            diameter: options
                .casing
                .as_ref()
                .map_or(d1.si, |casing| casing.neck_diameter),
            clearance: options.seal_clearance,
            length: leakage.map(|leakage| leakage.seal_length),
        },
        d2.si,
        u2.si,
        cu2.si,
    )?;
    let (rear_seal_leakage_ratio, seal_eta_v, rear_without_drive) = match leakage {
        Some(leakage) => {
            let (ratio, _, without_drive) = seal_leakage(
                &registry,
                input,
                SealRing {
                    diameter: leakage.rear_seal_diameter,
                    clearance: Some(leakage.seal_clearance),
                    length: Some(leakage.rear_seal_length),
                },
                d2.si,
                u2.si,
                cu2.si,
            )?;
            let both = evaluate(
                &registry,
                "design.seal_volumetric_efficiency_both",
                &[
                    ("Q", input.q.clone()),
                    (
                        "Qsp",
                        Quantity::from_si(seal_leakage_ratio * input.q.si, m3s.clone()),
                    ),
                    ("QE", Quantity::from_si(ratio * input.q.si, m3s.clone())),
                ],
            )?
            .value();
            (ratio, both, without_drive)
        }
        None => (0.0, front_eta_v, false),
    };

    let sigma = evaluate(
        &registry,
        "design.thoma_sigma",
        &[("nq", quantity(nq, one.clone()))],
    )?
    .value();
    let shutoff_head = evaluate(
        &registry,
        "design.shutoff_head",
        &[("nq", quantity(nq, one.clone())), ("u2", u2.clone())],
    )?;
    let w1 = Quantity::from_si(selection.cm0.hypot(u1.si - c1u_shroud), ms.clone());
    // NPSH3 del punto con la meridional del álabe, cm0 (Gülich ec. 6.10).
    // En el ojo automático cm0 = c0. Si se fija c0 y no cm0, cm0 toma c0.
    // λc es 1,1 con entrada axial y 1,25 con aspiración radial.
    let lambda_c = npsh_lambda_c(options.radial_inlet);
    let npshr_design = evaluate(
        &registry,
        "design.npsh3_inlet",
        &[
            ("c1m", Quantity::from_si(selection.cm0, ms.clone())),
            ("u1", u1.clone()),
            ("lambda_c", quantity(lambda_c, one.clone())),
            ("lambda_w", quantity(NPSH_LAMBDA_W, one.clone())),
            ("g", Quantity::from_si(NPSH_GRAVITY, unit("m/s2")?)),
        ],
    )?;
    let w2 = Quantity::from_si(cm2.si.hypot(u2.si - cu2.si), ms.clone());

    // Transición del NPSH3 (Gülich §6.3.3, ec. 6.17–6.20). τ1 entra en β1B
    // y en QSF. A1q es la garganta con espesor (A1·sen β1B/τ1): con τ1 > 1, QW < QSF.
    let deg = unit("deg")?;
    let m2 = unit("m2")?;
    let beta1b_quantity = Quantity::from_si(beta1b, deg.clone());
    let eta_v_quantity = quantity(eta_v, one.clone());
    let shockless_flow = evaluate(
        &registry,
        "design.shockless_flow",
        &[
            ("d1", d1.clone()),
            ("b1", b1.clone()),
            ("beta1b", beta1b_quantity.clone()),
            ("u1", u1.clone()),
            ("eta_v", eta_v_quantity.clone()),
            ("tau", quantity(tau1, one.clone())),
        ],
    )?;
    let inlet_area = std::f64::consts::PI * d1.si * b1.si;
    let inlet_deceleration = inlet_throat_ratio(
        qth.si,
        inlet_throat_area(inlet_area, beta1b, tau1),
        selection.cm0,
        u1.si,
    );
    let throat_flow = evaluate(
        &registry,
        "design.throat_flow",
        &[
            ("A1", Quantity::from_si(inlet_area, m2.clone())),
            (
                "A1q",
                Quantity::from_si(inlet_throat_area(inlet_area, beta1b, tau1), m2.clone()),
            ),
            ("u1m", u1.clone()),
            ("eta_v", eta_v_quantity.clone()),
        ],
    )?;
    // Qc de Gülich 6.22a (con c2m): caudal del rodete en que c3q = c2, con
    // `a = fq·A2·QLe/(zLe·A3q·QLa)`, fq = zLe = 1, QLe = Q (lo que pasa por la
    // voluta) y QLa = Qth (lo que pasa por el rodete). QLa,c pasa al caudal de
    // la bomba con QLe/QLa. Existe siempre que a > 1; con a ≤ 1 la garganta es
    // mayor que A2·ηv, c3q no llega a c2 en ningún caudal y Qc se toma como
    // `NO_MATCHING_FLOW_RATIO`·Qd.
    let a2_outlet = std::f64::consts::PI * d2.si * b2.si;
    //
    // Con carcasa, zLe·A3q son sus canales por su garganta. Sin ese dato no se
    // usa la de voluta simple, que no es la de esta carcasa: Qc no limita.
    let total_throat = match &options.casing {
        Some(casing) => casing
            .throat_area
            .map(|area| f64::from(casing.channels) * area),
        None => model_volute.as_ref().map(|model| model.throat_area.si),
    };
    let a_ratio = total_throat.map(|area| a2_outlet * input.q.si / (area * qth.si));
    let volute_matching_flow = if let Some(a_ratio) = a_ratio.filter(|a_ratio| *a_ratio > 1.0) {
        let impeller_flow = evaluate(
            &registry,
            "design.volute_matching_flow_cm",
            &[
                ("u2", u2.clone()),
                ("A2", Quantity::from_si(a2_outlet, m2.clone())),
                ("slip", quantity(slip, one.clone())),
                ("a", quantity(a_ratio, one.clone())),
                ("tau", quantity(tau2, one.clone())),
                (
                    "beta2",
                    Quantity::from_si(selection.beta2_deg.to_radians(), deg.clone()),
                ),
            ],
        )?;
        Quantity::from_si(impeller_flow.si * input.q.si / qth.si, m3s.clone())
    } else {
        Quantity::from_si(NO_MATCHING_FLOW_RATIO * input.q.si, m3s.clone())
    };
    let pressure_side_flow = 0.5 * (shockless_flow.si + throat_flow.si);
    let transition_ratio = volute_matching_flow.si.min(pressure_side_flow) / input.q.si;
    let recirculation_onset = evaluate(
        &registry,
        "design.recirculation_onset",
        &[("nq", quantity(nq, one.clone()))],
    )?
    .value();
    let blade_bow = selection.blade_bow_deg;
    if blade_bow != (0.0, 0.0) {
        let (min, max, _) = beta_profile_range(beta1b, selection.beta2_deg.to_radians(), blade_bow);
        if min < geometry::BLADE_BETA_MIN_DEG.to_radians() || max >= std::f64::consts::FRAC_PI_2 {
            return Err(DesignError::Input(format!(
                "`beta_bow1_deg` = {} y `beta_bow2_deg` = {} sacan β de (5°, 90°): va de {:.1}° a {:.1}°",
                blade_bow.0,
                blade_bow.1,
                min.to_degrees(),
                max.to_degrees()
            )));
        }
    }
    let blade = geometry::camber_line_shaped(
        (0.5 * d1.si, 0.5 * d2.si),
        (beta1b, selection.beta2_deg.to_radians()),
        (selection.cm0, cm2.si),
        qth.si,
        blade_bow,
        selection.blade_hold,
        selection.beta_abscissa,
        geometry::blade_step_count(blade_bow, selection.blade_hold, selection.beta_abscissa),
    );
    let blades = f64::from(selection.blade_count);
    let impeller_losses = options
        .casing
        .as_ref()
        .map(|_| {
            impeller_losses(
                &registry,
                &ImpellerChannel {
                    flow: qth.si,
                    blades,
                    d2: d2.si,
                    b1: b1.si,
                    b2: b2.si,
                    inlet_throat: inlet_throat_area(inlet_area, beta1b, tau1) / blades,
                    outlet_throat: std::f64::consts::PI
                        * d2.si
                        * selection.beta2_deg.to_radians().sin()
                        / tau2
                        / blades,
                    blade_length: geometry::blade_length(&blade),
                    c1m: selection.cm0,
                    u1: u1.si,
                    u2: u2.si,
                    nu: fluid_nu(input),
                    roughness: options.impeller_roughness.unwrap_or(0.0),
                    psi: selection.psi,
                    eta_h,
                },
            )
        })
        .transpose()?;
    let blade_loading = 2.0 * std::f64::consts::PI * selection.psi
        / (eta_h
            * f64::from(selection.blade_count)
            * (geometry::blade_length(&blade) / d2.si)
            * ((w1.si + w2.si) / u2.si));
    // Con carcasa, un ojo fijado también descuenta el cubo si su área libre llega
    // al D0 pedido: es el caso de una copia del ojo automático.
    let eye_excludes_hub = inlet.eye_excludes_hub
        || (options.casing.is_some()
            && d1.si * d1.si - hub * hub >= d0.si * d0.si * (1.0 - EYE_AREA_TOLERANCE));
    let cm_ratio = cm2.si / selection.cm0;
    let eps_at = |inlet_diameter: f64, outlet_radius: f64| {
        if outlet_radius > 0.0 {
            (0.5 * inlet_diameter / outlet_radius).clamp(0.0, 0.999)
        } else {
            0.0
        }
    };
    let (outlet_hub, outlet_mean, outlet_shroud) = outlet_spans(
        &registry,
        &SpanShared {
            context: &slip_context,
            blade_count: selection.blade_count,
            phi: selection.phi,
            u2: u2.si,
            cm2: cm2.si,
            d2: d2.si,
            trailing: outlet.trailing.1,
            blockage: options.blockage_mode,
            momentum: euler_momentum_net,
            beta_mean: selection.beta2_deg.to_radians(),
            equalize: selection.uses_blade_fibers() && options.beta2_rad.is_none(),
        },
        (r_hub, r_mean, r_shroud),
        (
            eps_at(hub, r_hub),
            eps_at(d_mean, r_mean),
            eps_at(d1.si, r_shroud),
        ),
        (
            inlet_hub.radius * inlet_hub.cu,
            inlet_mean.radius * inlet_mean.cu,
            inlet_shroud.radius * inlet_shroud.cu,
        ),
        outlet.trailing,
    )?;
    // Cada fibra puede llevar su propia desviación de β. La del cubo y la de la
    // tapa se comprueban con los ángulos de su triángulo, que no son los del
    // álabe 2D. `geometry()` vuelve sobre la curva real con el β de nacimiento.
    // En forma 2D no se usa la desviación propia de las fibras.
    if selection.uses_blade_fibers() {
        for (fiber, bow, beta1, beta2, first, second) in [
            (
                "cubo",
                selection.blade_bow_hub_deg,
                inlet_hub.beta_b,
                outlet_hub.beta_b,
                "beta_bow1_hub_deg",
                "beta_bow2_hub_deg",
            ),
            (
                "fibra media",
                selection.blade_bow_deg,
                inlet_mean.beta_b,
                outlet_mean.beta_b,
                "beta_bow1_deg",
                "beta_bow2_deg",
            ),
            (
                "tapa",
                selection.blade_bow_shroud_deg,
                inlet_shroud.beta_b,
                outlet_shroud.beta_b,
                "beta_bow1_shroud_deg",
                "beta_bow2_shroud_deg",
            ),
        ] {
            if bow == (0.0, 0.0) {
                continue;
            }
            let (min, max, _) = beta_profile_range(beta1, beta2, bow);
            if min < geometry::BLADE_BETA_MIN_DEG.to_radians() || max >= std::f64::consts::FRAC_PI_2
            {
                return Err(DesignError::Input(format!(
                    "`{first}` = {} y `{second}` = {} sacan β de la {fiber} de (5°, 90°): va de {:.1}° a {:.1}°",
                    bow.0,
                    bow.1,
                    min.to_degrees(),
                    max.to_degrees()
                )));
            }
        }
    }
    let mut result = DesignResult {
        blockage_mode: options.blockage_mode,
        slip_context,
        shockless_ratio: options.shockless_ratio,
        pre_swirl: options.pre_swirl,
        outlet_beta_auto: options.beta2_rad.is_none(),
        euler_momentum_net,
        nq,
        specific_diameter_mm,
        sigma,
        selection,
        d0: with_unit(d0, &m),
        d1: with_unit(d1, &m),
        b1: with_unit(b1, &m),
        u2: with_unit(u2, &ms),
        d2: with_unit(d2, &m),
        d2m: with_unit(d2m, &m),
        u2m: with_unit(u2m, &ms),
        qth: with_unit(qth, &m3s),
        cm2: with_unit(cm2, &ms),
        b2: with_unit(b2, &m),
        eta_h,
        eta_v,
        eta,
        p_hyd: with_unit(p_hyd, &w),
        p_shaft: with_unit(p_shaft, &w),
        p_max: with_unit(p_max, &w),
        p_hyd_loss: with_unit(p_hyd_loss, &w),
        p_vol_loss: with_unit(p_vol_loss, &w),
        p_mech_loss: with_unit(p_mech_loss, &w),
        p_disk_loss: with_unit(p_disk_loss, &w),
        torque: with_unit(torque, &nm),
        torque_max: with_unit(torque_max, &nm),
        npshr_design,
        lambda_c,
        cm_ratio,
        shutoff_head: with_unit(shutoff_head, &m),
        cutwater_min_ratio,
        u1: with_unit(u1, &ms),
        w1,
        w2,
        beta1b,
        inlet_hub,
        inlet_mean,
        inlet_shroud,
        shockless_flow: with_unit(shockless_flow, &m3s),
        throat_flow: with_unit(throat_flow, &m3s),
        inlet_deceleration,
        blade_loading,
        volute_matching_flow: with_unit(volute_matching_flow, &m3s),
        transition_ratio,
        recirculation_onset,
        leakage_eta_v,
        // Con datos de fuga siempre hay agujeros: la fuga exige al menos uno.
        statistical_eta_v: gulich_volumetric_efficiency(
            nq,
            options.balance_holes || options.leakage_data().is_some(),
        )?,
        impeller_losses,
        mechanical_eta_estimate,
        disk_friction_ratio,
        statistical_eta_h,
        loss_eta,
        seal_leakage_ratio,
        seal_eta_v,
        rear_seal_leakage_ratio,
        slip,
        cu2,
        outlet_hub,
        outlet_mean,
        outlet_shroud,
        zero_head_flow_ratio,
        head_slope,
        volute,
        model_volute,
        eye_excludes_hub,
        eye_limited_from: inlet.limited_from,
        casing: options.casing.clone(),
        draft_angle_deg: options.draft_angle_deg,
        draft_anchor: options.draft_anchor,
        diagnostics: Diagnostics::new(),
    };

    let curve_max = performance_curve(input, &result, POWER_CURVE_POINTS)
        .iter()
        .map(|point| point.p_shaft.si)
        .fold(result.p_shaft.si, f64::max);
    if curve_max > result.p_max.si {
        result.p_max = Quantity::from_si(curve_max, w);
        result.torque_max = evaluate(
            &registry,
            "mech.shaft_torque",
            &[("P", result.p_max.clone()), ("n", input.n.clone())],
        )?;
    }

    result.diagnostics = diagnostics_for(&result, input, options);
    let rings_without_drive = match (front_without_drive, rear_without_drive) {
        (true, true) => Some(("de los anillos delantero y trasero", "Qsp = QE = 0")),
        (true, false) => Some(("del anillo delantero", "Qsp = 0")),
        (false, true) => Some(("del anillo trasero", "QE = 0")),
        (false, false) => None,
    };
    if let Some((rings, zeroed)) = rings_without_drive {
        // Con datos de fuga no es un contraste: ηv = 1 no vale para el método.
        let (flows, effect) = match (leakage.is_some(), front_without_drive && rear_without_drive) {
            (false, _) => (format!("{zeroed}, ηv = 1"), "El ηv del método no cambia."),
            (true, true) => (
                zeroed.to_string(),
                "Sin fuga por ningún anillo, el ηv del método no cambia: sigue el estadístico o \
                 el escrito.",
            ),
            (true, false) => (
                zeroed.to_string(),
                "Si ηv no está escrito, sale de la fuga del otro anillo.",
            ),
        };
        let kind = if leakage.is_some() {
            "la fuga"
        } else {
            "la fuga de contraste"
        };
        result.diagnostics.push(
            Diagnostic::info(
                "HM-DES-032",
                format!("la altura a través {rings} no es positiva: {kind} se tomó nula ({flows})"),
            )
            .with_hint(format!(
                "El grado de reacción cinemático y la rotación de la cámara lateral no dejan ΔH. \
                 {effect}"
            )),
        );
    }
    Ok(result)
}

/// Región de operación preferente de API 610: del 70 % al 120 % del caudal
/// de diseño. El margen de NPSH se exige dentro de ella.
pub const PREFERRED_OPERATING_REGION: (f64, f64) = (0.7, 1.2);

/// Extremos de la curva preliminar, en fracción del caudal de diseño.
pub const CURVE_RANGE: (f64, f64) = (0.3, 1.3);

/// Coeficiente de la velocidad absoluta en `NPSH3 = λc·c1m²/2g + λw·w1²/2g`
/// para entrada axial (Gülich 2020, ec. (6.10)–(6.11), p. 337).
pub const NPSH_LAMBDA_C: f64 = 1.1;

/// λc con carcasa de aspiración radial. Centro de 1,2..1,35. No es una
/// página de Gülich: la entrada axial sigue en [`NPSH_LAMBDA_C`].
pub const NPSH_LAMBDA_C_RADIAL: f64 = 1.25;

/// λc del NPSH3 según la entrada.
pub fn npsh_lambda_c(radial_inlet: bool) -> f64 {
    if radial_inlet {
        NPSH_LAMBDA_C_RADIAL
    } else {
        NPSH_LAMBDA_C
    }
}

/// nss europeo que admite el motor, n[rpm]·√Q[m³/s] / NPSH^0,75.
/// Por encima de 300 el ojo ya no es el de este impulsor radial.
pub const SUCTION_SPECIFIC_SPEED_RANGE: (f64, f64) = (80.0, 300.0);

/// cm2/cm1 que admite el bloqueo. Límite del motor, no una banda de Gülich.
pub const MERIDIONAL_RATIO_RANGE: (f64, f64) = (0.3, 1.5);

/// β1' = atan(cm0/u1) recomendado para aspiración, en grados. Banda del
/// manual público (12..17°). No es una ecuación de Gülich: la p. 411 es la
/// incidencia.
pub const INLET_FLOW_ANGLE_RANGE_DEG: (f64, f64) = (12.0, 17.0);

/// Coeficiente de la velocidad relativa para NPSH3 con entrada sin choque.
/// Gülich 2020, tabla D6.3, p. 338, da 0,1..0,3; se toma el valor central.
pub const NPSH_LAMBDA_W: f64 = 0.2;

/// Exponente de `λw ∝ (tan β1)^0,57` fuera del punto de diseño
/// (Gülich 2020, ec. (6.21), p. 343). Sin prerrotación, tan β1 ∝ Q.
pub const NPSH_LAMBDA_W_EXPONENT: f64 = 0.57;

/// Exponente de `NPSH3 ∝ Q^x` por encima de Qsa, el caudal desde el que el NPSH3
/// sube con fuerza (Gülich 2020, p. 343).
/// Gülich 2020, ec. (6.22), p. 343, da x = 2..3; se toma 3, el extremo
/// conservador.
pub const NPSH_OVERLOAD_EXPONENT: f64 = 3.0;

/// NPSH3 por velocidades de entrada para la fracción `ratio = Q/Qd`, sin la
/// constante 1/2g (solo se usa como cociente).
fn npsh3_velocity_shape(result: &DesignResult, ratio: f64) -> f64 {
    // La misma c1m que el NPSH3 del punto: cm0 en el álabe. Un caudal
    // negativo no tiene forma: la potencia fraccionaria sería NaN.
    if !ratio.is_finite() || ratio < 0.0 {
        return 0.0;
    }
    let c1m = result.selection.cm0 * ratio;
    let u1 = result.u1.si;
    let lambda_w = NPSH_LAMBDA_W * ratio.powf(NPSH_LAMBDA_W_EXPONENT);
    result.lambda_c * c1m.powi(2) + lambda_w * (c1m.powi(2) + u1.powi(2))
}

/// NPSHr relativo al de diseño para una fracción `ratio = Q/Qd`.
///
/// La transición a la subida brusca es Qsa (`transition_ratio`), calculada
/// de la geometría con Gülich ec. (6.17)–(6.20):
///
/// - Hasta Qsa, la forma de `NPSH3 = λc·c1m²/2g + λw·w1²/2g` con
///   `c1m ∝ Q`, `w1² = c1m² + u1²` y `λw ∝ (Q/Qd)^0,57` (ec. (6.10) y
///   (6.21)). El NPSH3 baja al reducir el caudal, como en la fig. 6.23 para
///   nq bajos y medios.
/// - Por encima, `NPSH(Qsa)·(Q/Qsa)^3` (ec. (6.22)).
///
/// La parte plana vale 1 en Qd: `npshr_design` es su nivel. Si Qsa < Qd, el
/// punto de diseño ya está en la subida y su NPSHr supera `npshr_design`.
pub fn npshr_ratio(result: &DesignResult, ratio: f64) -> f64 {
    let transition = result.transition_ratio;
    let flat = |q: f64| {
        let shape = npsh3_velocity_shape(result, q);
        let design = npsh3_velocity_shape(result, 1.0);
        if !shape.is_finite() || !design.is_finite() || design == 0.0 {
            1.0
        } else {
            shape / design
        }
    };
    // Qsa no positivo deja (Q/Qsa)^3 y λw ∝ Q^0,57 sin definir. La forma por
    // velocidades sigue siendo un número; la subida brusca no se aplica.
    if !transition.is_finite() || transition <= 0.0 || ratio <= transition {
        let value = flat(ratio);
        return if value.is_finite() { value } else { 1.0 };
    }
    let overload = flat(transition) * (ratio / transition).powf(NPSH_OVERLOAD_EXPONENT);
    if overload.is_finite() {
        overload
    } else {
        flat(ratio)
    }
}

/// NPSH disponible necesario según Gülich 2020, tabla 6.2, p. 379.
///
/// - Siempre: `NPSHA ≥ max(1,25·NPSH3; NPSH3 + 0,6 m)`.
/// - Con 10 ≤ u1 ≤ 50 m/s (agua): `σA ≥ σ3 + FR·FF·{0,05 + 2(u1/100)³}`, con
///   `σ = 2g·NPSH/u1²` (ec. (6.5)) y FF = 1 (agua). FR = 1 solo si
///   0,8 < q ≤ 1,1 y q ≤ qSF; si no, 1,2. q = 0,8 exacto se queda en 1,2.
///
/// `shockless_ratio` es QSF/Qd. Por encima de 50 m/s la tabla pide
/// experiencia o datos de cavidad; se aplica solo el mínimo y
/// `npsh_diagnostics` lo avisa.
pub fn required_npsha(npsh3: f64, u1: f64, ratio: f64, shockless_ratio: f64) -> f64 {
    let minimum = (1.25 * npsh3).max(npsh3 + 0.6);
    if !(10.0..=50.0).contains(&u1) {
        return minimum;
    }
    let risk = if ratio > 0.8 && ratio <= 1.1 && ratio <= shockless_ratio {
        1.0
    } else {
        1.2
    };
    let fluid = 1.0;
    let g = 9.806_65;
    let extra = risk * fluid * (0.05 + 2.0 * (u1 / 100.0).powi(3)) * u1.powi(2) / (2.0 * g);
    (npsh3 + extra).max(minimum)
}

/// Media de la anchura relativa de salida `b2* = b2/d2` de Gülich 2020,
/// ec. (7.1), p. 412.
pub fn gulich_b2_star(nq: f64) -> f64 {
    let x = nq / 100.0;
    0.017 + 0.262 * x - 0.08 * x.powi(2) + 0.0093 * x.powi(3)
}

/// Intervalo admitido para `b2*/b2*(ec. 7.1)`.
///
/// La fig. 7.2 de Gülich muestra una banda de unos ±20 % alrededor de la
/// media, leída a ojo. D1.A1, un diseño publicado, queda un 30 % por debajo,
/// así que se usa un intervalo más ancho para no marcar diseños válidos.
pub const B2_STAR_BAND: (f64, f64) = (0.6, 1.4);

/// Intervalo habitual del ángulo de salida del álabe, en grados
/// (Gülich 2020, p. 412).
pub const BETA2_RANGE_DEG: (f64, f64) = (15.0, 45.0);

/// Subida mínima deseada `H0/Hd` con nq < 40 (Gülich 2020, §7.1.2, p. 403).
pub const MIN_HEAD_RISE: f64 = 1.2;

/// Diferencia admitida entre la altura de Euler y la pedida cuando β2 se
/// fija a mano. Con β2 calculado por Euler la diferencia es nula.
pub const EULER_HEAD_TOLERANCE: f64 = 0.03;

/// Qsa/Qd mínimo sin aviso: Gülich (p. 411) quiere la entrada sin choque
/// cerca o algo por encima del punto de diseño; el 5 % de tolerancia es del
/// motor.
pub const MIN_TRANSITION_RATIO: f64 = 0.95;

/// Parámetros que describen la voluta del modelo. Con carcasa no existen, y un
/// `.hmf` no tiene por qué traerlos.
pub const MODEL_VOLUTE_PARAMS: [&str; 3] = ["a360", "d360", "r4"];

/// Parámetros que un `.hmf` puede no traer. Sin ellos vale el defecto: β
/// recta, entrada axial, ojo por NPSH3 mínimo y b2 por φ. El diseño solo los
/// escribe si el proyecto ya los tiene, así un proyecto anterior sigue siendo
/// válido. `nss` y `cm_ratio` no están en las selecciones que `reselect`
/// borra: sobreviven y vuelven a fijar el ojo y b2 cuando se sueltan c0 y φ.
pub const OPTIONAL_PARAMS: [&str; 17] = [
    "beta_bow1_deg",
    "beta_bow2_deg",
    "beta_bow1_hub_deg",
    "beta_bow2_hub_deg",
    "beta_bow1_shroud_deg",
    "beta_bow2_shroud_deg",
    "beta_hold1",
    "beta_hold2",
    "blade_thickness_hub",
    "blade_thickness_shroud",
    "draft_angle_deg",
    "outlet_hub_radius",
    "outlet_width",
    "eye_diameter",
    "radial_inlet",
    "nss",
    "cm_ratio",
];

/// Dispersión del inicio de la recirculación según Gülich 2020, p. 237.
pub const RECIRCULATION_SCATTER: f64 = 0.1;

/// nq por encima del cual el álabe cilíndrico de la geometría es solo una
/// simplificación (Gülich 2020, p. 413: β2B variable a lo ancho por encima de
/// nq ≈ 40..60; se toma el extremo inferior). Desde ahí cada fibra busca el
/// β2B que deja el mismo cu·r que el triángulo medio. Por debajo hay un solo β2.
pub const CYLINDRICAL_BLADE_MAX_NQ: f64 = 40.0;

/// Rotación del fluido en las cámaras laterales sin fuga y con cámaras
/// abiertas (Gülich 2020, ec. 3.10.8 con rw = r2 y tax = 0).
const DISK_K0: f64 = 0.5;

/// Pérdidas de todas las superficies del rodete frente a las de las caras
/// planas de las tapas (Gülich 2020, tabla 3.10, rodetes radiales típicos).
const DISK_F_GEO: f64 = 1.22;

/// Longitud del anillo de desgaste frente a su diámetro: Gülich 2020, p. 111,
/// da 0,1..0,14; se toma el centro.
const SEAL_LENGTH_RATIO: f64 = 0.12;

/// Pérdida de entrada y salida de la holgura (Gülich 2020, ec. 3.7.8: 1..1,2).
const SEAL_ZETA: f64 = 1.1;

/// Rugosidad equivalente de un anillo mecanizado, m (el ejemplo de Gülich 2020,
/// p. 111: 4 µm).
const SEAL_ROUGHNESS: f64 = 4.0e-6;

/// Grado de reacción cinemático, acotado.
pub(crate) fn kinematic_reaction(cu2: f64, u2: f64) -> f64 {
    (1.0 - cu2 / (2.0 * u2)).clamp(0.2, 0.95)
}

/// Un anillo de desgaste. Sin holgura ni largo, los típicos de Gülich.
struct SealRing {
    diameter: f64,
    clearance: Option<f64>,
    length: Option<f64>,
}

/// Fuga por un anillo de desgaste (Gülich 2020, tabla 3.7).
///
/// Devuelve `(Qsp/Q, ηv, sin altura motriz)`. RG es cinemático,
/// `(1 − cu2/(2·u2))` entre 0,2 y 0,95, no la constante 0,75. λ se resuelve por
/// bisección: cax(λ) y λ(cax) se cruzan, y la sustitución directa oscila cuando
/// manda el régimen laminar. Se acepta cuando el cambio relativo baja de 1e-4 y
/// entonces se recalcula cax con esa λ. Si ΔH ≤ 0 no hay fuga (Qsp = 0, ηv = 1)
/// y el tercer valor es verdadero. Si no hay raíz, error.
fn seal_leakage(
    registry: &Registry,
    input: &DesignInput,
    ring: SealRing,
    d2: f64,
    u2: f64,
    cu2: f64,
) -> Result<(f64, f64, bool), DesignError> {
    let SealRing {
        diameter: d1,
        clearance,
        length: seal_length,
    } = ring;
    let one = Unit::dimensionless();
    let m = unit("m")?;
    let ms = unit("m/s")?;
    let m2s = unit("m2/s")?;
    let g = Quantity::from_si(9.806_65, unit("m/s2")?);
    let metres = |value: f64| Quantity::from_si(value, m.clone());
    let diametral = match clearance {
        Some(value) => value,
        None => {
            evaluate(
                registry,
                "mech.seal_clearance",
                &[("dsp", metres(d1)), ("d_ref", metres(0.1))],
            )?
            .si
        }
    };
    if !diametral.is_finite() || diametral <= 0.0 || !d1.is_finite() || d1 <= 0.0 {
        return Err(DesignError::Input(
            "la holgura y el diámetro del anillo tienen que ser positivos".to_string(),
        ));
    }
    let s = 0.5 * diametral;
    let length = seal_length.unwrap_or(SEAL_LENGTH_RATIO * d1);
    let nu = Quantity::from_si(fluid_nu(input), m2s.clone());
    let reaction = if u2 > 0.0 && cu2.is_finite() {
        kinematic_reaction(cu2, u2)
    } else {
        return Err(DesignError::Input(
            "el grado de reacción del anillo necesita u2 positivo y cu2 finito".to_string(),
        ));
    };
    let k = evaluate(
        registry,
        "design.seal_rotation_factor",
        &[
            ("u2", Quantity::from_si(u2, ms.clone())),
            ("d2", metres(d2)),
            ("nu", nu.clone()),
            ("s", metres(s)),
            ("dsp", metres(d1)),
            ("L", metres(length)),
        ],
    )?;
    let dh = evaluate(
        registry,
        "design.seal_pressure_difference",
        &[
            ("RG", quantity(reaction, one.clone())),
            ("H", input.h.clone()),
            ("k", k),
            ("u2", Quantity::from_si(u2, ms.clone())),
            ("g", g.clone()),
            ("dsp", metres(d1)),
            ("d2", metres(d2)),
        ],
    )?;
    if !dh.si.is_finite() {
        return Err(DesignError::Input(
            "la altura a través del anillo no es finita".to_string(),
        ));
    }
    if dh.si <= 0.0 {
        return Ok((0.0, 1.0, true));
    }
    let usp = Quantity::from_si(
        0.5 * d1 * 2.0 * std::f64::consts::PI * input.n.si,
        ms.clone(),
    );
    let axial = |lambda: f64| {
        evaluate(
            registry,
            "design.seal_axial_velocity",
            &[
                ("g", g.clone()),
                ("dH", dh.clone()),
                ("zeta", quantity(SEAL_ZETA, one.clone())),
                ("lambda", quantity(lambda, one.clone())),
                ("L", metres(length)),
                ("s", metres(s)),
            ],
        )
    };
    let friction_at = |lambda: f64| -> Result<(f64, f64), DesignError> {
        let cax = axial(lambda)?.si;
        if !cax.is_finite() || cax <= 0.0 {
            return Err(DesignError::Input(
                "la velocidad en el anillo no es positiva".to_string(),
            ));
        }
        // 3.7.13 (turbulento) va dentro de la fórmula del pack. Con Re* < 2000
        // (y por tanto Re < 2000) vale el régimen laminar: λ0 = 96/Re (3.7.11,
        // sin excentricidad) por el factor de rotación 3.7.14. La regla
        // máx(λlam; λtur) es solo para la transición y con Re ≲ 6 la
        // correlación turbulenta tiene un polo.
        let re = 2.0 * s * cax / nu.si;
        let reu = 2.0 * s * usp.si / nu.si;
        let laminar = seal_rotation_is_laminar(re, reu);
        let friction = |usp: Quantity| {
            evaluate(
                registry,
                "design.seal_friction_coefficient",
                &[
                    ("s", metres(s)),
                    ("cax", Quantity::from_si(cax, ms.clone())),
                    ("nu", nu.clone()),
                    ("eps", metres(SEAL_ROUGHNESS)),
                    ("usp", usp),
                ],
            )
        };
        let next = if laminar {
            let lambda0 = evaluate(
                registry,
                "design.seal_friction_laminar",
                &[("Re", quantity(re, one.clone()))],
            )?
            .si;
            let factor = evaluate(
                registry,
                "design.seal_rotation_laminar",
                &[("Reu", quantity(reu, one.clone()))],
            )?
            .si;
            lambda0 * factor
        } else {
            friction(usp.clone())?.si
        };
        if !next.is_finite() || next <= 0.0 {
            return Err(DesignError::Input(
                "el coeficiente de rozamiento del anillo no es positivo".to_string(),
            ));
        }
        Ok((cax, next))
    };
    // A λ chico la fricción queda por encima de λ; a λ grande la rama
    // laminar crece como λ^0,875 y el residuo pasa a negativo.
    let mut low = 1.0e-4;
    let mut high = 0.2;
    let mut low_gap = friction_at(low)?.1 - low;
    let mut high_gap = friction_at(high)?.1 - high;
    for _ in 0..24 {
        if low_gap < 0.0 {
            low *= 0.5;
            low_gap = friction_at(low)?.1 - low;
        } else if high_gap > 0.0 {
            high *= 2.0;
            high_gap = friction_at(high)?.1 - high;
        } else {
            break;
        }
    }
    if low_gap < 0.0 || high_gap > 0.0 || !low_gap.is_finite() || !high_gap.is_finite() {
        return Err(DesignError::Input(
            "la fuga del anillo no converge".to_string(),
        ));
    }
    let lambda = hm_math::bisect(
        |lambda| friction_at(lambda).map_or(f64::NAN, |(_, next)| next - lambda),
        low,
        high,
        1.0e-10,
        80,
    )
    .map_err(|error| DesignError::Input(format!("la fuga del anillo no converge: {error}")))?;
    let (cax, next) = friction_at(lambda)?;
    if (next - lambda).abs() > 1.0e-4 * lambda.max(1.0e-12) {
        // Entre laminar y turbulento λ salta: la solución cae en el salto y no
        // hay punto exacto. Si el residuo cambia de signo ahí, vale ese λ.
        let gap = |value: f64| friction_at(value).map(|(_, next)| next - value);
        let (below, above) = (gap(lambda * (1.0 - 1.0e-6))?, gap(lambda * (1.0 + 1.0e-6))?);
        if below * above > 0.0 {
            return Err(DesignError::Input(
                "la fuga del anillo no converge".to_string(),
            ));
        }
    }
    if !cax.is_finite() || cax <= 0.0 {
        return Err(DesignError::Input(
            "la velocidad en el anillo no es positiva".to_string(),
        ));
    }
    let qsp = evaluate(
        registry,
        "design.seal_leakage_flow",
        &[
            ("dsp", metres(d1)),
            ("s", metres(s)),
            ("cax", Quantity::from_si(cax, ms)),
        ],
    )?;
    let eta_v = evaluate(
        registry,
        "design.seal_volumetric_efficiency",
        &[("Q", input.q.clone()), ("Qsp", qsp.clone())],
    )?
    .value();
    if !qsp.si.is_finite() || !eta_v.is_finite() {
        return Err(DesignError::Input(
            "la fuga del anillo no es finita".to_string(),
        ));
    }
    Ok((qsp.si / input.q.si, eta_v, false))
}

/// Deceleración mínima `w2/w1` (criterio de de Haller; Gülich 2020, p. 413).
pub const DE_HALLER_MIN: f64 = 0.7;

/// Altura de la curva preliminar en `ratio` veces el caudal de diseño, m.
///
/// Desde `end_suction_v0.5`: parábola que vale H0 a caudal cero (Gülich ec.
/// 3.28), Hd en el punto de diseño y tiene allí la pendiente de la tangente a
/// la recta que pasa por Q(Hth = 0) (Gülich §4.3.5). La pendiente depende de
/// la geometría (β2, Z por el deslizamiento y b2 por φ). Es la fórmula
/// `design.curve_head_ratio`.
pub fn curve_head(input: &DesignInput, result: &DesignResult, ratio: f64) -> f64 {
    let (a, b) = curve_head_coefficients(input, result);
    let h0 = result.shutoff_head.si / input.h.si;
    input.h.si * (h0 + a * ratio + b * ratio * ratio)
}

/// Coeficientes lineal y cuadrático de H/Hd en función de Q/Qd.
fn curve_head_coefficients(input: &DesignInput, result: &DesignResult) -> (f64, f64) {
    let h0 = result.shutoff_head.si / input.h.si;
    let slope = result.head_slope;
    (2.0 * (1.0 - h0) - slope, slope - (1.0 - h0))
}

/// Caudal, en fracción de Qd, donde la parábola H(Q) tiene su máximo, si está
/// entre caudal cero y el de diseño. H0 es estadístico y no ve Z ni β2: el
/// máximo es una incompatibilidad de esa parábola.
pub fn curve_head_peak(input: &DesignInput, result: &DesignResult) -> Option<f64> {
    let (a, b) = curve_head_coefficients(input, result);
    if b >= 0.0 {
        return None;
    }
    let peak = -a / (2.0 * b);
    (peak > 0.0 && peak < 1.0).then_some(peak)
}

/// Gravedad que usa la curva, la misma de las fórmulas.
const CURVE_GRAVITY: f64 = 9.806_65;

/// Curva preliminar de prestaciones entre 0.3 y 1.3 veces el caudal de diseño.
///
/// H(Q) sigue la parábola de Gülich §4.3.5. η(Q) y P(Q) salen del balance de
/// la tabla 3.5: ηh con la ec. (4.14), la fuga del punto de diseño, el disco
/// fijo y la recirculación de la ec. (4.11) por debajo de su inicio. En el
/// caudal de diseño la curva pasa por η y P del diseño. La ec. (4.14a) no
/// entra en la altura: con la geometría real se apartaba del catálogo.
pub fn performance_curve(
    input: &DesignInput,
    result: &DesignResult,
    points: usize,
) -> Vec<CurvePoint> {
    let count = points.clamp(2, 1000);
    let registry = Registry::all();
    let npshr_design = result.npshr_design.si;

    let m = Unit::new("m", Dimension::LENGTH, 1.0);
    let m3h = Unit::new("m3/h", Dimension::VOLUME.div(Dimension::TIME), 1.0 / 3600.0);
    let kw = Unit::new("kW", Dimension::POWER, 1000.0);

    let mut curve = Vec::with_capacity(count);

    for index in 0..count {
        let ratio =
            CURVE_RANGE.0 + (CURVE_RANGE.1 - CURVE_RANGE.0) * index as f64 / (count - 1) as f64;
        let q = input.q.si * ratio;
        let h = curve_head(input, result, ratio);
        let (eta, p_shaft) = curve_efficiency(&registry, input, result, ratio, h);
        let npshr = npshr_design * npshr_ratio(result, ratio);

        curve.push(CurvePoint {
            q: Quantity::from_si(q, m3h.clone()),
            h: Quantity::from_si(h, m.clone()),
            eta,
            p_shaft: Quantity::from_si(p_shaft, kw.clone()),
            npshr: Quantity::from_si(npshr, m.clone()),
        });
    }

    curve
}

/// η y potencia en el eje, W, en `ratio` veces el caudal de diseño.
///
/// En el punto de diseño reproduce `design.loss_efficiency`: el disco no
/// depende del caudal y ηm es el de la entrada, sin el disco.
fn curve_efficiency(
    registry: &Registry,
    input: &DesignInput,
    result: &DesignResult,
    ratio: f64,
    head: f64,
) -> (f64, f64) {
    let one = Unit::dimensionless();
    let kg = Unit::new("kg/m3", Dimension::MASS.div(Dimension::LENGTH.powi(3)), 1.0);
    let ms = Unit::new("m/s", Dimension::LENGTH.div(Dimension::TIME), 1.0);
    let metres = Unit::new("m", Dimension::LENGTH, 1.0);
    let rho = input.rho.si;
    let useful = rho * CURVE_GRAVITY * input.q.si * ratio * head;
    if ratio <= 0.0 || !useful.is_finite() || useful <= 0.0 {
        return (1e-4, 0.0);
    }
    let number = |value: f64| Quantity::from_si(value, one.clone());
    let q_hydraulic = ratio.max(result.recirculation_onset);
    let shape = |q: f64| {
        evaluate(
            registry,
            "design.hydraulic_efficiency_ratio",
            &[("q", number(q))],
        )
        .expect("design.hydraulic_efficiency_ratio")
        .si
    };
    let eta_h = result.eta_h * shape(q_hydraulic) / shape(1.0);
    let eta_h = match result.volute_matching_ratio(input.q.si) {
        Some(matching) if matching > 0.0 && result.selection.psi > 0.0 && eta_h > 0.0 => {
            let excess = |flow_ratio: f64| {
                evaluate(
                    registry,
                    "design.volute_deceleration_loss",
                    &[("x", number(flow_ratio / matching))],
                )
                .expect("design.volute_deceleration_loss")
                .si
            };
            let delta = excess(ratio) - excess(1.0);
            let corrected = result.selection.psi / (result.selection.psi / eta_h + delta);
            if (0.0..1.0).contains(&corrected) {
                corrected
            } else {
                eta_h
            }
        }
        _ => eta_h,
    };
    let eta_v = evaluate(
        registry,
        "design.curve_volumetric_efficiency",
        &[("q", number(ratio)), ("eta_v", number(result.eta_v))],
    )
    .expect("design.curve_volumetric_efficiency")
    .si;
    let coefficient = evaluate(
        registry,
        "design.inlet_recirculation_coefficient",
        &[
            ("q", number(ratio)),
            ("onset", number(result.recirculation_onset.max(1e-9))),
        ],
    )
    .expect("design.inlet_recirculation_coefficient")
    .si;
    let recirculation = evaluate(
        registry,
        "design.inlet_recirculation_power",
        &[
            ("k", number(coefficient)),
            ("rho", Quantity::from_si(rho, kg.clone())),
            ("u1", Quantity::from_si(result.u1.si, ms.clone())),
            ("r1", Quantity::from_si(0.5 * result.d1.si, metres.clone())),
        ],
    )
    .expect("design.inlet_recirculation_power")
    .si;
    let hydraulic = useful / (eta_h * eta_v);
    let shaft = (hydraulic + result.p_disk_loss.si) / input.eta_m + recirculation;
    let eta = if shaft > 0.0 { useful / shaft } else { 1e-4 };
    (eta.max(1e-4), shaft.max(0.0))
}

/// Valor en SI que el diseño asigna a un parámetro `auto` conocido.
///
/// `nq`, `dn`, `sigma` y las eficiencias son números adimensionales. El resto
/// usa la unidad SI de su magnitud.
pub fn designed_si(result: &DesignResult, name: &str) -> Option<f64> {
    Some(match name {
        "nq" => result.nq,
        "dn" => result.specific_diameter_mm,
        "sigma" => result.sigma,
        "d0" => result.d0.si,
        "d1" => result.d1.si,
        "b1" => result.b1.si,
        "u2" => result.u2.si,
        "d2" => result.d2.si,
        "qth" => result.qth.si,
        "cm2" => result.cm2.si,
        "b2" => result.b2.si,
        "eta_h" => result.eta_h,
        "eta_v" => result.eta_v,
        "eta" => result.eta,
        "p_hyd" => result.p_hyd.si,
        "p_shaft" => result.p_shaft.si,
        "p_max" => result.p_max.si,
        "p_hyd_loss" => result.p_hyd_loss.si,
        "p_vol_loss" => result.p_vol_loss.si,
        "p_mech_loss" => result.p_mech_loss.si,
        "p_disk_loss" => result.p_disk_loss.si,
        "torque" => result.torque.si,
        "slip" => result.slip,
        "cu2" => result.cu2.si,
        "npshr_d" => result.npshr_design.si,
        "h0" => result.shutoff_head.si,
        "r3" => result.volute.base_radius.si,
        "b3" => result.volute.width.si,
        "c3" => result.volute.inlet_velocity.si,
        "a360" => result.model_volute.as_ref()?.throat_area.si,
        "d360" => result.model_volute.as_ref()?.throat_diameter.si,
        "r4" => result.model_volute.as_ref()?.outer_radius.si,
        _ => return None,
    })
}

/// Acepta el redondeo con el que se escriben los `auto` y rechaza un valor
/// sustituido a mano.
pub fn stored_si_matches(expected: f64, actual: f64) -> bool {
    if !expected.is_finite() || !actual.is_finite() {
        return false;
    }
    let scale = expected.abs().max(1e-9);
    (expected - actual).abs() <= 1e-4 * scale
}

/// w2/w1 de una fibra. El cubo sin radio (el mismo umbral que la entrada) no cuenta.
fn span_de_haller(outlet_w: f64, inlet: &InletSpan) -> Option<f64> {
    if inlet.radius <= 1.0e-4 || inlet.w <= 1.0e-9 {
        None
    } else {
        Some(outlet_w / inlet.w)
    }
}

fn de_haller_warning(ratios: DeHaller) -> Option<String> {
    let slow = [
        ("cubo", ratios.hub),
        ("fibra media", ratios.mean),
        ("tapa", ratios.shroud),
    ]
    .into_iter()
    .filter_map(|(name, ratio)| {
        ratio.and_then(|ratio| (ratio < DE_HALLER_MIN).then_some((name, ratio)))
    })
    .collect::<Vec<_>>();
    if slow.is_empty() {
        return None;
    }
    let which = join_spanish(
        &slow
            .iter()
            .map(|(name, ratio)| fiber_de_haller_phrase(name, *ratio))
            .collect::<Vec<_>>(),
    );
    let listed = [
        ("cubo", ratios.hub),
        ("fibra media", ratios.mean),
        ("tapa", ratios.shroud),
    ]
    .into_iter()
    .filter_map(|(name, ratio)| ratio.map(|ratio| format!("{name} {ratio:.2}")))
    .collect::<Vec<_>>()
    .join(", ");
    Some(format!(
        "w2/w1 {which} por debajo de {DE_HALLER_MIN} (criterio de de Haller): \
         riesgo de desprendimiento en el rodete. Fibras: {listed}"
    ))
}

fn fiber_de_haller_phrase(name: &str, ratio: f64) -> String {
    let of = match name {
        "cubo" => "del cubo",
        "fibra media" => "de la fibra media",
        "tapa" => "de la tapa",
        other => other,
    };
    format!("{of} ({ratio:.2})")
}

fn join_spanish(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} y {second}"),
        [rest @ .., last] => format!("{} y {last}", rest.join(", ")),
    }
}

fn diagnostics_for(
    result: &DesignResult,
    input: &DesignInput,
    options: &DesignOptions,
) -> Diagnostics {
    let mut diagnostics = Diagnostics::new();

    if options
        .casing
        .as_ref()
        .is_some_and(|casing| casing.throat_area.is_none())
    {
        diagnostics.push(
            Diagnostic::info(
                "HM-DES-040",
                "[casing] sin `throat_area`: la voluta no limita la subida del NPSH3 con \
                 sobrecarga",
            )
            .with_hint("Mide la garganta de cada canal para contrastar ese tramo."),
        );
    }

    if let Some(free) = result.eye_limited_from {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-039",
                format!(
                    "`eye_diameter_max` limita el ojo a {:.1} mm; el óptimo para el NPSH3 sería \
                     {:.1} mm",
                    result.d1.si * 1000.0,
                    free * 1000.0
                ),
            )
            .with_hint(
                "Sube `eye_diameter_max` si el cuello deja sitio para las tapas; si no, un ojo \
                 mayor exige otro cuello y otro anillo.",
            ),
        );
    }

    let (low, high, kind) = match options.impeller_kind() {
        ImpellerKind::Radial => (
            RADIAL_NQ_RANGE.0,
            RADIAL_NQ_RANGE.1,
            "radial (Gülich 2020, p. 59)",
        ),
        ImpellerKind::SemiAxial => (
            SEMI_AXIAL_NQ_RANGE.0,
            SEMI_AXIAL_NQ_RANGE.1,
            "semiaxial (Gülich 2020, §7.5, p. 445)",
        ),
    };
    if !(low..=high).contains(&result.nq) {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-001",
                format!(
                    "nq = {:.1} fuera del rango {low}..{high} del rodete {kind}",
                    result.nq
                ),
            )
            .with_hint(
                "El semiaxial se diseña entre 30 y 200, con el óptimo entre 40 y 160; por \
                 encima de 150 el deslizamiento es incierto. El radial de voluta, entre 7 y 100.",
            ),
        );
    }

    if result.u2.si > 60.0 {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-002",
                format!(
                    "u2 = {:.1} m/s supera el límite preliminar de 60 m/s",
                    result.u2.si
                ),
            )
            .with_hint(if result.casing.is_some() {
                "Con el D2 de la carcasa, u2 solo depende de la velocidad de giro."
            } else {
                "Revisa el coeficiente de altura o la velocidad de giro."
            }),
        );
    }

    if !eta_h_flow_in_range(input.q.si) {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-033",
                format!(
                    "Q = {:.4} m³/s fuera de {}..{} m³/s, el rango del ηh estadístico de Gülich \
                     (ec. 3.9.6): ηh = {:.3} es una extrapolación",
                    input.q.si, ETA_H_FLOW_RANGE.0, ETA_H_FLOW_RANGE.1, result.eta_h
                ),
            )
            .with_hint("Contrasta ηh, y con él β2 y la potencia, con una bomba semejante."),
        );
    }

    let width_ratio = result.b2.si / result.d2.si;
    let reference_width = gulich_b2_star(result.nq);
    let (low, high) = B2_STAR_BAND;
    if !(low * reference_width..=high * reference_width).contains(&width_ratio) {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-003",
                format!(
                    "B2/D2 = {width_ratio:.3} lejos de la media de Gülich para nq = {:.1} \
                     ({reference_width:.3}; se admite {:.3}..{:.3})",
                    result.nq,
                    low * reference_width,
                    high * reference_width
                ),
            )
            .with_hint(if result.casing.is_some() {
                "Revisa el coeficiente de caudal; el diámetro exterior es el de la carcasa \
                 (Gülich 2020, ec. 7.1)."
            } else {
                "Revisa el coeficiente de caudal y el diámetro exterior (Gülich 2020, ec. 7.1)."
            }),
        );
    }

    let (beta_low, beta_high) = BETA2_RANGE_DEG;
    if !(beta_low..=beta_high).contains(&result.selection.beta2_deg) {
        diagnostics.push(Diagnostic::warning(
            "HM-DES-004",
            format!(
                "β2 = {:.1}° fuera del rango habitual {beta_low}..{beta_high}° (Gülich 2020, p. 412)",
                result.selection.beta2_deg
            ),
        ));
    }

    let head_rise = result.shutoff_head.si / input.h.si;
    if head_rise < 1.0 {
        diagnostics.push(
            Diagnostic::error(
                "HM-DES-016",
                format!(
                    "H0/Hd = {head_rise:.2}: la altura a caudal cero queda por debajo de la de diseño \
                     y la curva H(Q) subiría con el caudal"
                ),
            )
            .with_hint(if options.casing.is_some() {
                "ψ es mayor que ψo = 1,25·e^(−0,3·nq/100) (Gülich ec. 3.28) y sale del D2 de la \
                 carcasa: esta carcasa no sirve para este punto."
            } else {
                "ψ es mayor que ψo = 1,25·e^(−0,3·nq/100) (Gülich ec. 3.28); reduce el coeficiente de altura."
            }),
        );
    } else if result.nq < 40.0 && head_rise < MIN_HEAD_RISE {
        // Las correlaciones medias de Gülich (3.26) y (3.28) ya dan
        // H0/Hd = 1,08..1,24 con nq < 40: es informativo, no un defecto.
        diagnostics.push(
            Diagnostic::info(
                "HM-DES-017",
                format!(
                    "H0/Hd = {head_rise:.2}, por debajo del {MIN_HEAD_RISE} que Gülich recomienda con \
                     nq < 40 (p. 403): curva Q-H plana"
                ),
            )
            .with_hint(if options.casing.is_some() {
                "ψ y la voluta son datos de la carcasa: el rodete no cambia esto."
            } else {
                "Si hace falta una curva más estable, reduce ψ o estrecha la voluta."
            }),
        );
    }

    if let Some(peak) = curve_head_peak(input, result) {
        diagnostics.push(
            Diagnostic::info(
                "HM-DES-031",
                format!(
                    "la parábola H(Q) tiene un máximo en {peak:.2}·Qd ({:.1} m), por encima de H0 \
                     = {:.1} m. H0 estadístico (ec. 3.28) no ve Z ni β2, así que no casa con la \
                     pendiente de §4.3.5",
                    curve_head(input, result, peak),
                    result.shutoff_head.si
                ),
            )
            .with_hint(
                "Esto no demuestra por sí solo una bomba inestable: la parábola junta un H0 \
                 estadístico con una pendiente geométrica.",
            ),
        );
    }

    let g = 9.806_65;
    let euler_head =
        result.eta_h * (result.u2.si * result.cu2.si - result.inlet_mean.u * result.inlet_mean.cu)
            / g;
    let head_error = euler_head / input.h.si - 1.0;
    if head_error.abs() > EULER_HEAD_TOLERANCE {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-019",
                format!(
                    "con β2 = {:.1}°, Euler da H = ηh·u2·cu2/g = {euler_head:.2} m, un {:+.1} % \
                     respecto a la altura pedida",
                    result.selection.beta2_deg,
                    100.0 * head_error
                ),
            )
            .with_hint(if result.casing.is_some() {
                "Deja β2 sin fijar para que se calcule por Euler, o ajusta φ o Z: ψ sale del D2 \
                 de la carcasa (recalc --reselect lo vuelve a calcular si el rodete cabe)."
            } else {
                "Deja β2 sin fijar para que se calcule por Euler, o ajusta ψ, φ o Z \
                 (recalc --reselect lo vuelve a calcular)."
            }),
        );
    }

    let k3 = result.volute.base_radius.si / (result.d2.si / 2.0);
    if k3 < result.cutwater_min_ratio - 1e-9 {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-023",
                format!(
                    "lengua de la voluta en dz/d2 = {k3:.3}, por debajo del {:.3} de Gülich \
                     (tabla 10.2): riesgo de pulsaciones de presión",
                    result.cutwater_min_ratio
                ),
            )
            .with_hint(if options.casing.is_some() {
                "La lengua es de la carcasa: un rodete nuevo no la cambia."
            } else {
                "Aumenta k3 o déjalo sin fijar para que tome el valor de Gülich."
            }),
        );
    }

    if result.transition_ratio < MIN_TRANSITION_RATIO {
        let pressure_side = 0.5 * (result.shockless_flow.si + result.throat_flow.si);
        let matching = result.volute_matching_ratio(input.q.si);
        let qc = matching.map_or(String::new(), |ratio| format!(" y Qc = {ratio:.2}·Qd"));
        let hint = if result.casing.is_none() {
            "Con Qc bajo, agranda la garganta de la voluta; con QSF bajo, sube β1B o el área de \
             entrada."
                .to_string()
        } else {
            // Solo el término que queda bajo: la garganta de una carcasa no se
            // cambia, y Qc no depende de la entrada del rodete.
            let low = MIN_TRANSITION_RATIO * input.q.si;
            let mut advice = Vec::new();
            if matching.is_some() && result.volute_matching_flow.si < low {
                advice.push(
                    "Qc lo limita la garganta de la carcasa: la entrada no lo mueve, solo la \
                     salida del rodete (φ, β2, Z).",
                );
            }
            if pressure_side < low {
                advice.push(if result.eye_limited_from.is_some() {
                    "Sube β1B; el tope del ojo ya está alcanzado."
                } else {
                    "Sube β1B o el área de entrada."
                });
            }
            advice.join(" ")
        };
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-025",
                format!(
                    "el NPSH3 empieza a subir con fuerza en {:.2}·Qd, antes del punto de diseño \
                     (Gülich 2020, §6.3.3): QSF = {:.2}·Qd, QPS = {:.2}·Qd{qc}",
                    result.transition_ratio,
                    result.shockless_flow.si / input.q.si,
                    pressure_side / input.q.si,
                ),
            )
            .with_hint(hint),
        );
    }

    let (ratio_low, ratio_high) = INLET_THROAT_RATIO_BAND;
    if !(ratio_low..=ratio_high).contains(&result.inlet_deceleration) {
        let (what, hint) = if result.inlet_deceleration > ratio_high {
            (
                "garganta estrecha",
                if result.eye_limited_from.is_some() {
                    "Riesgo de cavitación a caudal alto: sube β1B; el tope del ojo ya está \
                     alcanzado."
                } else {
                    "Riesgo de cavitación a caudal alto: sube β1B o el área de entrada."
                },
            )
        } else {
            (
                "deceleración excesiva",
                "Riesgo de recirculación anticipada a la entrada: baja β1B o el área de entrada.",
            )
        };
        diagnostics.push(
            Diagnostic::info(
                "HM-DES-035",
                format!(
                    "w1q/w1m = {:.2} en el punto de diseño, fuera de {ratio_low}..{ratio_high} \
                     (Gülich 2020, p. 415): {what}. Depende de la incidencia i1 (por \
                     defecto 2°) y se calcula con el borde de ataque 2D, que no \
                     distingue líneas de corriente",
                    result.inlet_deceleration
                ),
            )
            .with_hint(format!(
                "{hint} Si conoces la incidencia real, fíjala con `incidence_deg` (0..4°, p. 411)."
            )),
        );
    }

    let (por_low, _) = PREFERRED_OPERATING_REGION;
    if result.recirculation_onset + RECIRCULATION_SCATTER >= por_low {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-026",
                format!(
                    "la recirculación a la entrada puede empezar en {:.2}·Qd (±{RECIRCULATION_SCATTER}), \
                     dentro de la región preferente desde {por_low}·Qd (Gülich 2020, p. 237)",
                    result.recirculation_onset
                ),
            )
            .with_hint("Evita operar por debajo de ese caudal o confírmalo con ensayo."),
        );
    }

    if result.selection.uses_blade_fibers() {
        let hub_deg = result.outlet_hub.beta_b.to_degrees();
        let shroud_deg = result.outlet_shroud.beta_b.to_degrees();
        let (message, hint) = if result.outlet_hub.matched && result.outlet_shroud.matched {
            let band = |name: &str, deg: f64| {
                if (BETA2_RANGE_DEG.0..=BETA2_RANGE_DEG.1).contains(&deg) {
                    String::new()
                } else {
                    format!(" {name} queda en {deg:.1}°, fuera de 15..45°.")
                }
            };
            if (hub_deg - shroud_deg).abs() < 0.05 {
                (
                    format!(
                        "con nq = {:.1} cubo y tapa igualan el cu·r con el mismo β2B = {hub_deg:.1}° \
                         (Gülich 2020, p. 413)",
                        result.nq
                    ),
                    "La línea media del informe es ese ángulo. El θ de cada fibra se integra \
                     sobre su meridiano."
                        .to_string(),
                )
            } else {
                (
                    format!(
                        "con nq = {:.1} la línea media sigue siendo la del β2 medio. A la salida, \
                         el cubo usa {hub_deg:.1}° y la tapa {shroud_deg:.1}° para dejar el mismo \
                         cu·r (Gülich 2020, p. 413).{}{}",
                        result.nq,
                        band("El cubo", hub_deg),
                        band("La tapa", shroud_deg),
                    ),
                    "Esos ángulos son el metal de cada fibra. La curva del informe es la línea \
                     media; el θ de cada fibra se integra sobre su meridiano."
                        .to_string(),
                )
            }
        } else if options.beta2_rad.is_some() {
            (
                format!(
                    "con nq = {:.1}, β2 fijado en {hub_deg:.1}°: cubo y tapa salen con ese ángulo \
                     (Gülich 2020, p. 413)",
                    result.nq
                ),
                "Sin β2 fijado, cada fibra busca el ángulo que iguala el cu·r. Su θ se \
                 integra sobre el meridiano."
                    .to_string(),
            )
        } else {
            (
                format!(
                    "con nq = {:.1} el álabe cilíndrico (2D) de la geometría es una simplificación: \
                     por encima de nq ≈ 40..60 β2B debería variar a lo ancho, y una fibra no \
                     alcanza el cu·r medio entre 1° y 89° (Gülich 2020, p. 413)",
                    result.nq
                ),
                "Usa la línea media del informe solo como punto de partida. El θ de cada \
                 fibra se integra sobre su meridiano."
                    .to_string(),
            )
        };
        diagnostics.push(Diagnostic::info("HM-DES-024", message).with_hint(hint));
    }

    if let Some(message) = de_haller_warning(result.de_haller()) {
        diagnostics.push(Diagnostic::warning("HM-DES-014", message).with_hint(
            "Reduce la deceleración: revisa β2, el diámetro de entrada o el coeficiente de caudal.",
        ));
    }

    let loading_limit = (1.0 + BLADE_LOADING_MARGIN) * blade_loading_allowable(result.nq);
    if !result.selection.uses_blade_fibers() && result.blade_loading > loading_limit {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-036",
                format!(
                    "carga del álabe ξeff = {:.2} por encima de {:.2}, la admisible ξal = {:.2} \
                     más un {:.0} % (Gülich 2020, ec. 7.1.10–7.1.11): el álabe es corto para \
                     su número",
                    result.blade_loading,
                    loading_limit,
                    blade_loading_allowable(result.nq),
                    100.0 * BLADE_LOADING_MARGIN
                ),
            )
            .with_hint(
                "Sube Z o alarga el álabe; Gülich recomienda quedar un 10 % por debajo de ξal \
                 (p. 415).",
            ),
        );
    }

    if result.selection.blade_count > BLADE_COUNT_MAX_RECOMMENDED {
        diagnostics.push(
            Diagnostic::info(
                "HM-DES-034",
                format!(
                    "Z = {}: Gülich no recomienda 8 o más álabes por la estabilidad de la curva \
                     Q-H (p. 408)",
                    result.selection.blade_count
                ),
            )
            // Un Z del archivo también llega aquí: `design` lo guarda como `manual`.
            .with_hint(match (options.blade_count.is_some(), result.casing.is_some()) {
                (true, _) => "Z viene fijado. Con 5..7 álabes mira si β2 queda en 15..45°.",
                (false, true) => {
                    "Con 5..7 álabes β2 se sale de 15..45°; revisa φ o el ojo: ψ sale del D2 de \
                     la carcasa."
                }
                (false, false) => "Con 5..7 álabes β2 se sale de 15..45°; revisa ψ, φ o el ojo.",
            }),
        );
    }

    if let Some(losses) = &result.impeller_losses
        && losses.shock.is_none()
    {
        diagnostics.push(
            Diagnostic::info(
                "HM-DES-049",
                format!(
                    "w1q/w1m = {:.2}: el golpe a la entrada no se calcula, porque la ec. (T3.8.9) \
                     de Gülich solo vale por encima de 0,65",
                    losses.throat_ratio
                ),
            )
            .with_hint("La deceleración a la entrada es fuerte: revisa β1B y la incidencia."),
        );
    }

    let bow = result.selection.blade_bow_deg;
    if bow != (0.0, 0.0)
        && !beta_profile_range(result.beta1b, result.selection.beta2_deg.to_radians(), bow).2
    {
        diagnostics.push(
            Diagnostic::info(
                "HM-DES-050",
                format!(
                    "β no es monótona entre r1 y r2 con `beta_bow1_deg` = {} y \
                     `beta_bow2_deg` = {}: sube y luego baja, o al revés",
                    bow.0, bow.1
                ),
            )
            .with_hint("Baja la desviación o vuelve a la recta."),
        );
    }

    let two_tongues = options.volute_channels.unwrap_or(1) == 2;
    if options.volute_wrap_deg.is_some() != two_tongues {
        diagnostics.push(
            Diagnostic::info(
                "HM-DES-038",
                if two_tongues {
                    "volute_channels = 2 sin `volute_wrap_deg`: el empuje radial se calcula con \
                     voluta simple"
                } else {
                    "`volute_wrap_deg` sin `volute_channels = 2`: el empuje radial se calcula con \
                     voluta doble, pero las lenguas y la selección de Z son de voluta simple"
                },
            )
            .with_hint("Una voluta doble lleva dos lenguas y su ángulo de envolvente (90..180°)."),
        );
    }

    if options.blade_count.is_some_and(|z| z.is_multiple_of(2))
        && options.volute_channels.is_some_and(|z| z.is_multiple_of(2))
    {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-037",
                format!(
                    "Z = {} y {} lenguas de voluta, ambos pares: Gülich evita un Z par con un \
                     zLe par (p. 491) por las pulsaciones de presión",
                    result.selection.blade_count,
                    options.volute_channels.unwrap_or(1)
                ),
            )
            .with_hint("Usa un Z impar, o deja que el motor lo elija."),
        );
    }

    if !(4..=12).contains(&result.selection.blade_count) {
        diagnostics.push(Diagnostic::warning(
            "HM-DES-005",
            format!(
                "Z = {} fuera del rango preliminar 4..12",
                result.selection.blade_count
            ),
        ));
    }

    let flow_deg = (result.selection.cm0 / result.u1.si).atan().to_degrees();
    let (flow_low, flow_high) = INLET_FLOW_ANGLE_RANGE_DEG;
    if flow_deg.is_finite() && !(flow_low..=flow_high).contains(&flow_deg) {
        diagnostics.push(
            Diagnostic::info(
                "HM-DES-052",
                format!(
                    "ángulo de flujo a la entrada β1' = atan(cm0/u1) = {flow_deg:.1}°, fuera de \
                     {flow_low:.0}..{flow_high:.0}°. Esa banda es la recomendación de aspiración \
                     del manual público; no es una ecuación de Gülich"
                ),
            )
            .with_hint("No redimensiona el ojo. Para moverlo fija c0, cm0, J o nss."),
        );
    }

    if let Some(asked) = options.meridional_ratio
        && options.phi.is_some()
        && (result.cm_ratio - asked).abs() > 1.0e-3 * asked.abs().max(1.0e-9)
    {
        diagnostics.push(
            Diagnostic::info(
                "HM-DES-053",
                format!(
                    "cm2/cm1 = {asked:.3} no se aplicó (salió {:.3}): φ está fijado y manda",
                    result.cm_ratio
                ),
            )
            .with_hint("`recalc --reselect` suelta φ y `cm_ratio` vuelve a fijar b2."),
        );
    }

    if let Some(nss) = options.suction_specific_speed
        && options.eye_diameter.is_none()
        && (options.c0.is_some() || options.cm0.is_some() || options.j.is_some())
    {
        let implied = npsh_for_suction_speed(input.n.si * 60.0, input.q.si, nss);
        let got = result.npshr_design.si;
        if (got - implied).abs() > 1.0e-3 * implied.abs().max(1.0e-9) {
            diagnostics.push(
                Diagnostic::info(
                    "HM-DES-054",
                    format!(
                        "nss = {nss:.0} no dimensiona el ojo: el NPSH3 salió {got:.2} m y el de \
                         ese nss es {implied:.2} m. c0, cm0 o J mandan"
                    ),
                )
                .with_hint("`recalc --reselect` suelta el ojo y nss lo dimensiona."),
            );
        }
    }

    // HM-DES-056: aviso explícito cuando el bloqueo bruto de álabes es alto (> 25 %)
    // o alcanza la saturación BLADE_BLOCKAGE_LIMIT (60 %).
    {
        let mut metal_max = 0.0_f64;
        let mut where_label = "entrada (D1)";
        for (e, d, beta, label) in [
            (
                result.inlet_mean.thickness,
                2.0 * result.inlet_mean.radius,
                result.inlet_mean.beta_b,
                "entrada media",
            ),
            (
                result.inlet_shroud.thickness,
                result.d1.si,
                result.beta1b,
                "entrada tapa (D1)",
            ),
            (
                result.outlet_mean.thickness,
                result.d2.si,
                result.selection.beta2_deg.to_radians(),
                "salida (D2)",
            ),
        ] {
            let m = blockage_metal_fraction(
                result.blockage_mode,
                result.selection.blade_count,
                e,
                d,
                beta,
            );
            if m > metal_max {
                metal_max = m;
                where_label = label;
            }
        }
        if metal_max >= BLADE_BLOCKAGE_LIMIT {
            diagnostics.push(
                Diagnostic::warning(
                    "HM-DES-056",
                    format!(
                        "bloqueo de álabe saturado en {where_label}: {:.1} % ≥ tope {:.0} % \
                         (τ acotado a {:.2})",
                        metal_max * 100.0,
                        BLADE_BLOCKAGE_LIMIT * 100.0,
                        1.0 / (1.0 - BLADE_BLOCKAGE_LIMIT)
                    ),
                )
                .with_hint("Reduce el espesor de álabe, Z o aumenta el diámetro/ángulo en ese borde."),
            );
        } else if metal_max > 0.25 {
            diagnostics.push(
                Diagnostic::warning(
                    "HM-DES-056",
                    format!(
                        "bloqueo de álabe elevado en {where_label}: {:.1} % > 25 % \
                         (pérdidas de entrada/salida y riesgo de cavitación)",
                        metal_max * 100.0
                    ),
                )
                .with_hint("Revisa el espesor del álabe, el diámetro de entrada o Z."),
            );
        }
    }

    match &input.npsha {
        Some(npsha) => npsh_diagnostics(&mut diagnostics, npsha.si, result, input),
        None => diagnostics.push(
            Diagnostic::warning(
                "HM-DES-012",
                "NPSHa no indicado; no se evaluó el margen de cavitación",
            )
            .with_hint("Indica el NPSH disponible de la instalación (--npsha en design, npsha en [operating])."),
        ),
    }

    if result.cu2.si <= 0.0 {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-008",
                "la componente tangencial cu2 no es positiva; revisa β2 y el caudal",
            )
            .with_hint("El triángulo de velocidades no cierra para este punto de diseño."),
        );
    }

    diagnostics
}

/// Peor margen `NPSHa − NPSHA necesario` entre dos fracciones del caudal de
/// diseño.
///
/// Devuelve el margen en metros, el caudal en m3/h y el NPSHA necesario.
fn worst_npsh_margin(
    npsha: f64,
    result: &DesignResult,
    q_design: f64,
    from: f64,
    to: f64,
) -> (f64, f64, f64) {
    const STEPS: usize = 100;
    (0..=STEPS)
        .map(|index| from + (to - from) * index as f64 / STEPS as f64)
        .map(|ratio| {
            let npsh3 = result.npshr_design.si * npshr_ratio(result, ratio);
            let shockless = result.shockless_flow.si / q_design;
            let required = required_npsha(npsh3, result.u1.si, ratio, shockless);
            (npsha - required, q_design * ratio * 3600.0, required)
        })
        .fold((f64::INFINITY, 0.0, 0.0), |worst, candidate| {
            if candidate.0 < worst.0 {
                candidate
            } else {
                worst
            }
        })
}

fn npsh_diagnostics(
    diagnostics: &mut Diagnostics,
    npsha: f64,
    result: &DesignResult,
    input: &DesignInput,
) {
    let q_design = input.q.si;
    let (por_low, por_high) = PREFERRED_OPERATING_REGION;

    if result.u1.si > 50.0 {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-015",
                format!(
                    "u1 = {:.1} m/s supera 50 m/s: la tabla 6.2 de Gülich pide experiencia o \
                     datos de cavidad; solo se aplicó el margen mínimo",
                    result.u1.si
                ),
            )
            .with_hint("Contrasta el NPSHA con datos del rodete o de una bomba semejante."),
        );
    }

    let (margin, flow, required) = worst_npsh_margin(npsha, result, q_design, por_low, por_high);
    if margin < 0.0 {
        diagnostics.push(
            Diagnostic::error(
                "HM-DES-007",
                format!(
                    "NPSHa = {npsha:.2} m no llega al necesario {required:.2} m a Q = {flow:.0} m3/h \
                     dentro de la región preferente ({por_low}..{por_high} Qd; Gülich 2020, tabla 6.2)"
                ),
            )
            .with_hint("Aumenta el NPSHa o reduce la velocidad de giro."),
        );
        return;
    }
    diagnostics.push(Diagnostic::info(
        "HM-DES-006",
        format!(
            "NPSHa supera el necesario (Gülich 2020, tabla 6.2) en al menos {margin:.2} m \
             en la región preferente ({por_low}..{por_high} Qd)"
        ),
    ));

    let (low, high) = CURVE_RANGE;
    let below = worst_npsh_margin(npsha, result, q_design, low, por_low);
    let above = worst_npsh_margin(npsha, result, q_design, por_high, high);
    let (margin, flow, required) = if below.0 <= above.0 { below } else { above };
    if margin < 0.0 {
        diagnostics.push(
            Diagnostic::warning(
                "HM-DES-011",
                format!(
                    "fuera de la región preferente el NPSHa no llega al necesario {required:.2} m \
                     a Q = {flow:.0} m3/h"
                ),
            )
            .with_hint("Evita operar ahí o confirma el NPSHr con el fabricante."),
        );
    }
}

/// Rechaza selecciones fuera de su dominio físico.
fn validate_selection(
    selection: &DesignSelection,
    k3: f64,
    volute_width_factor: f64,
    k_eff: f64,
) -> Result<(), DesignError> {
    let checks: [(&str, f64, bool, &str); 12] = [
        ("psi", selection.psi, selection.psi > 0.0, "mayor que 0"),
        ("phi", selection.phi, selection.phi > 0.0, "mayor que 0"),
        (
            "beta2",
            selection.beta2_deg,
            selection.beta2_deg > 0.0 && selection.beta2_deg < 90.0,
            "entre 0 y 90 deg",
        ),
        (
            "blade_count",
            f64::from(selection.blade_count),
            selection.blade_count >= 1,
            "al menos 1",
        ),
        ("c0", selection.c0, selection.c0 > 0.0, "mayor que 0 m/s"),
        ("cm0", selection.cm0, selection.cm0 > 0.0, "mayor que 0 m/s"),
        ("A", selection.a, selection.a > 0.0, "mayor que 0"),
        ("J", selection.j, selection.j > 0.0, "mayor que 0"),
        (
            "margin",
            selection.margin,
            selection.margin >= 1.0,
            "al menos 1 (P_max no puede ser menor que P_eje)",
        ),
        (
            "k3",
            k3,
            k3 > 1.0,
            "mayor que 1 (la voluta empieza fuera del rodete)",
        ),
        (
            "volute_c",
            volute_width_factor,
            volute_width_factor > 0.0,
            "mayor que 0",
        ),
        (
            "k_eff",
            k_eff,
            k_eff >= 1.0,
            "al menos 1 (la sección no puede ser menor que el área de paso)",
        ),
    ];

    for (name, value, valid, requirement) in checks {
        if !value.is_finite() || !valid {
            return Err(DesignError::Input(format!(
                "`{name}` = {value} no es válido; debe ser {requirement}"
            )));
        }
    }
    Ok(())
}

/// Valida las tres entradas de duty, antes de estimar ηm.
pub fn validate_duty(q: &Quantity, h: &Quantity, n: &Quantity) -> Result<(), FieldError> {
    validate_duty_dimensions(q, h, n)?;
    validate_duty_positivity(q, h, n)
}

fn validate_duty_dimensions(q: &Quantity, h: &Quantity, n: &Quantity) -> Result<(), FieldError> {
    require_dimension("Q", q, "m3/s")?;
    require_dimension("H", h, "m")?;
    require_dimension("n", n, "1/s")?;
    Ok(())
}

fn validate_duty_positivity(q: &Quantity, h: &Quantity, n: &Quantity) -> Result<(), FieldError> {
    require_positive("Q", q.si)?;
    require_positive("H", h.si)?;
    require_positive("n", n.si)?;
    Ok(())
}

fn validate_input(input: &DesignInput) -> Result<(), FieldError> {
    // Mismo orden que la validación original: dimensiones de duty, rho,
    // NPSHa, positividad de duty y rho, y ηm.
    validate_duty_dimensions(&input.q, &input.h, &input.n)?;
    require_dimension("rho", &input.rho, "kg/m3")?;

    if let Some(npsha) = &input.npsha {
        require_dimension("NPSHa", npsha, "m")?;
        if !npsha.si.is_finite() {
            return Err(FieldError {
                name: "NPSHa",
                message: "NPSHa no es finito".to_string(),
            });
        }
    }

    validate_duty_positivity(&input.q, &input.h, &input.n)?;
    require_positive("rho", input.rho.si)?;

    if !input.eta_m.is_finite() || input.eta_m <= 0.0 || input.eta_m >= 1.0 {
        return Err(FieldError {
            name: "eta_m",
            message: "la eficiencia mecánica debe ser mayor que 0 y menor que 1".to_string(),
        });
    }

    Ok(())
}

fn require_dimension(
    name: &'static str,
    quantity: &Quantity,
    unit_text: &str,
) -> Result<(), FieldError> {
    let expected = parse_unit(unit_text).map_err(|error| FieldError {
        name,
        message: error.to_string(),
    })?;
    if quantity.dim() != expected.dim {
        return Err(FieldError {
            name,
            message: format!("{name} debe tener dimensiones de {unit_text}"),
        });
    }
    Ok(())
}

fn require_positive(name: &'static str, value: f64) -> Result<(), FieldError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(FieldError {
            name,
            message: format!("{name} debe ser finito y positivo"),
        });
    }
    Ok(())
}

fn unit(text: &str) -> Result<Unit, DesignError> {
    Ok(parse_unit(text)?)
}

fn quantity(value: f64, unit: Unit) -> Quantity {
    Quantity::from_si(value, unit)
}

fn with_unit(quantity: Quantity, unit: &Unit) -> Quantity {
    Quantity::from_si(quantity.si, unit.clone())
}

fn evaluate(
    registry: &Registry,
    id: &str,
    pairs: &[(&str, Quantity)],
) -> Result<Quantity, DesignError> {
    let inputs: BTreeMap<String, Quantity> = pairs
        .iter()
        .map(|(name, value)| ((*name).to_string(), value.clone()))
        .collect();
    Ok(registry.evaluate(id, &inputs)?)
}
