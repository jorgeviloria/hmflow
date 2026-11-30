//! Geometría neutra para el CAD: álabe y salida de la voluta.
//!
//! Son datos (puntos y cotas en SI), no sólidos: el sólido lo genera el
//! kernel de la Parte 2 a partir de ellos. Nada de esto se guarda en el
//! `.hmf`; se recalcula desde el diseño.

use std::collections::BTreeMap;

use hm_formula::Registry;
use hm_units::{Quantity, Unit, parse_unit};

use crate::meridian::{ChannelStation, MeridionalModel, meridional_model};
use crate::{DesignError, DesignInput, DesignResult};

/// Incidencia del álabe a la entrada, en grados: centro del intervalo
/// 0..4° de Gülich 2020, p. 411, para rodetes sin exigencia especial de
/// cavitación.
pub const DEFAULT_INCIDENCE_DEG: f64 = 2.0;

/// Rango de L/R1 en que vale la ec. (1.44): el de la fig. 1.20 de Gülich.
pub const DIFFUSER_LENGTH_RANGE: (f64, f64) = (1.0, 50.0);

/// Número de tramos de la línea media del álabe.
pub const BLADE_STEPS: usize = 20;

/// Número de tramos de la línea media cuando β(r) lleva desviación o un tramo
/// plano: la curva ya no es una recta y 20 tramos se quedan cortos para
/// integrar θ.
pub const BLADE_STEPS_SHAPED: usize = 200;

/// Tramos de la línea media. Con la recta de siempre bastan [`BLADE_STEPS`];
/// con desviación, con un tramo plano o con la abscisa conforme (β deja de
/// ser lineal en r) hacen falta [`BLADE_STEPS_SHAPED`].
#[must_use]
pub fn blade_step_count(bow_deg: (f64, f64), hold: (f64, f64), abscissa: BladeAbscissa) -> usize {
    if bow_deg == (0.0, 0.0) && hold == (0.0, 0.0) && abscissa != BladeAbscissa::Conformal {
        BLADE_STEPS
    } else {
        BLADE_STEPS_SHAPED
    }
}

/// β mínimo de la línea media con desviación, en grados. Por debajo, θ =
/// ∫dr/(r·tan β) se dispara y el álabe da vueltas: es una decisión de hmflow,
/// no un valor de Gülich, y solo vale cuando hay desviación.
pub const BLADE_BETA_MIN_DEG: f64 = 5.0;

/// Diámetros nominales DN de tubería (ISO 6708), en mm. El DN se toma como
/// diámetro interior aproximado de la tubuladura de descarga.
pub const NOMINAL_DIAMETERS_MM: [f64; 19] = [
    25.0, 32.0, 40.0, 50.0, 65.0, 80.0, 100.0, 125.0, 150.0, 200.0, 250.0, 300.0, 350.0, 400.0,
    450.0, 500.0, 600.0, 700.0, 800.0,
];

/// Un punto de la línea media de un álabe cilíndrico (2D).
#[derive(Debug, Clone, PartialEq)]
pub struct BladePoint {
    /// Radio, m.
    pub r: f64,
    /// Ángulo del álabe con la dirección periférica, rad.
    pub beta: f64,
    /// Ángulo de envolvimiento acumulado desde la entrada, rad.
    pub theta: f64,
    /// Anchura meridional del canal, m.
    pub width: f64,
    /// Espesor normal a la línea media, m. En la línea que solo integra θ
    /// queda en 0: el metal lo pone [`assign_blade_thickness`].
    pub thickness: f64,
}

/// Fibra del álabe sobre la que se integra el plano conforme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fiber {
    /// Tapa trasera.
    Hub,
    /// Un cuarto del caudal acumulado desde el cubo.
    Quarter,
    /// Línea que divide en dos el caudal del canal.
    Mean,
    /// Tres cuartos del caudal acumulado desde el cubo.
    ThreeQuarter,
    /// Tapa delantera.
    Shroud,
}

impl Fiber {
    /// Orden de las secciones desde el cubo hasta la tapa.
    pub const SECTIONS: [Self; 5] = [
        Self::Hub,
        Self::Quarter,
        Self::Mean,
        Self::ThreeQuarter,
        Self::Shroud,
    ];

    /// Índice dentro de las cinco secciones.
    #[must_use]
    pub const fn section_index(self) -> usize {
        match self {
            Self::Hub => 0,
            Self::Quarter => 1,
            Self::Mean => 2,
            Self::ThreeQuarter => 3,
            Self::Shroud => 4,
        }
    }

    /// Posición geométrica (z, r) en mm, por fracción de la cuerda transversal.
    /// Para las líneas de diseño 3D se usa el reparto de caudal meridional.
    #[must_use]
    pub fn point_in(self, station: &ChannelStation) -> [f64; 2] {
        match self {
            Self::Hub => station.hub_point,
            Self::Mean => [station.z, station.r],
            Self::Shroud => station.shroud_point,
            Self::Quarter | Self::ThreeQuarter => {
                let fraction = self.section_index() as f64 / 4.0;
                std::array::from_fn(|i| {
                    station.hub_point[i]
                        + (station.shroud_point[i] - station.hub_point[i]) * fraction
                })
            }
        }
    }

    /// Nombre en el informe.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Hub => "hub",
            Self::Quarter => "span_25",
            Self::Mean => "mean",
            Self::ThreeQuarter => "span_75",
            Self::Shroud => "shroud",
        }
    }
}

/// Posición del ataque y envolvimiento de una sección de álabe, en grados.
/// Un campo vacío se resuelve automáticamente.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BladeSectionAngles {
    pub leading_deg: Option<f64>,
    pub wrap_deg: Option<f64>,
}

/// Abscisa sobre la que se reparte β del borde de ataque al de salida.
///
/// No mueve los extremos ni cambia la definición de θ, que se integra con el
/// β local. Cambia dónde caen la desviación cúbica de [`beta_profile`] y el
/// tramo plano de [`beta_hold_fraction`]. Es una decisión de hmflow: el libro
/// no elige la abscisa. Sin dato, el álabe cilíndrico usa el radio y las
/// fibras (nq > 40) el arco meridional, que es lo de siempre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BladeAbscissa {
    /// Radio. En el álabe cilíndrico es la abscisa de siempre; en una fibra
    /// no radial, la r de cada estación.
    Radius,
    /// Arco meridional. En el álabe cilíndrico coincide con el radio, porque
    /// no hay z; en las fibras es la abscisa de siempre.
    Arc,
    /// Ordenada conforme m = ∫ dM/r. En el álabe cilíndrico es
    /// ln(r/r1)/ln(r2/r1).
    Conformal,
}

/// Punto de una fibra en el plano conforme (t, m).
///
/// m = ∫ dM/r y t = θ. dM = √(Δr² + Δz²) es el arco meridional. En ese plano
/// tan β = dm/dt: un tramo de β constante es una recta.
#[derive(Debug, Clone, PartialEq)]
pub struct ConformalPoint {
    /// Radio, m.
    pub r: f64,
    /// Cota axial, m. El meridiano mide z desde el plano de entrada.
    pub z: f64,
    /// Arco meridional desde el borde de ataque, m.
    pub arc: f64,
    /// Ordenada conforme m = ∫ dM/r.
    pub m: f64,
    /// Ángulo del álabe con la dirección periférica, rad.
    pub beta: f64,
    /// Abscisa conforme t, rad: posición angular en el rodete.
    pub theta: f64,
    /// Espesor normal a la línea media, m. [`conformal_camber`] lo deja en 0:
    /// el metal lo pone [`assign_fiber_thickness`].
    pub thickness: f64,
}

/// Línea media de una fibra, integrada en su meridiano.
#[derive(Debug, Clone, PartialEq)]
pub struct FiberCamber {
    pub fiber: Fiber,
    pub points: Vec<ConformalPoint>,
    /// Diferencia angular entre ataque y salida, rad.
    pub wrap_angle: f64,
    /// Z·Δθ/(2π): cuántos pasos angulares cubre la fibra.
    pub overlap: f64,
    /// Longitud de la línea media en el espacio, m: ∫ √(dM² + (r dθ)²).
    pub length: f64,
}

/// Geometría del rodete.
#[derive(Debug, Clone)]
pub struct ImpellerGeometry {
    /// Ángulo del álabe a la entrada, rad.
    pub beta1b: f64,
    /// Envolvimiento de la línea radial, rad: θ de salida menos θ de entrada
    /// de [`Self::blade`]. Con fibras no es el de cubo, media ni tapa.
    pub wrap_angle: f64,
    /// Línea media de la entrada (r1) a la salida (r2).
    pub blade: Vec<BladePoint>,
    /// Fibras en el plano conforme. Vacío en la forma 2D: ahí el diseño es el
    /// álabe cilíndrico de [`Self::blade`].
    pub fibers: Vec<FiberCamber>,
    /// Spans completos (2..=9 en 3D) con curvatura conforme `κ_tm`, detección
    /// de inflexiones y avisos del motor de líneas medias.
    pub spans: Vec<crate::meanline::SpanCamber>,
    /// Curva plana 2D (`Free2d`, `CircularArc2d`, `LogSpiral2d`) cuando aplica.
    pub plan_curve_2d: Option<crate::meanline::PlanCurve2d>,
    /// Proyección axial del álabe 2D sobre las líneas de corriente reales del
    /// meridiano (`θ(r(s))` cubriendo `[r_min, r_max]`).
    pub projected_2d_spans: Vec<crate::meanline::SpanCamber>,
    /// Flujo por área efectiva, como referencia para la forma 3D.
    pub meridional_flow: Option<crate::meridional_flow::MeridionalFlow>,
    /// Flujo potencial que define las fibras de la forma 3D y sus triángulos.
    pub potential_meridional_flow:
        Option<Result<crate::meridional_flow::MeridionalFlow, DesignError>>,
}

impl ImpellerGeometry {
    /// Flujo que se usó para construir las fibras y se debe usar para tender la malla.
    pub fn blade_meridional_flow(&self) -> Option<&crate::meridional_flow::MeridionalFlow> {
        self.potential_meridional_flow
            .as_ref()
            .and_then(|potential| potential.as_ref().ok())
            .or(self.meridional_flow.as_ref())
    }

    /// Ángulo de envolvimiento efectivo del álabe, en radianes:
    /// en 3D corresponde al span medio; en 2D coincide con `wrap_angle` (referencia radial).
    #[must_use]
    pub fn effective_wrap_angle(&self) -> f64 {
        if !self.spans.is_empty() {
            self.spans[self.spans.len() / 2].wrap_angle
        } else if let Some(mean) = self.fibers.iter().find(|f| f.fiber == Fiber::Mean) {
            mean.wrap_angle
        } else {
            self.wrap_angle
        }
    }

    /// Intervalo `[min, max]` de ángulo de envolvimiento entre cubo y tapa, en radianes.
    #[must_use]
    pub fn effective_wrap_range(&self) -> [f64; 2] {
        if !self.spans.is_empty() {
            let lo = self
                .spans
                .iter()
                .map(|s| s.wrap_angle)
                .fold(f64::INFINITY, f64::min);
            let hi = self
                .spans
                .iter()
                .map(|s| s.wrap_angle)
                .fold(f64::NEG_INFINITY, f64::max);
            [lo, hi]
        } else if !self.fibers.is_empty() {
            let lo = self
                .fibers
                .iter()
                .map(|f| f.wrap_angle)
                .fold(f64::INFINITY, f64::min);
            let hi = self
                .fibers
                .iter()
                .map(|f| f.wrap_angle)
                .fold(f64::NEG_INFINITY, f64::max);
            [lo, hi]
        } else {
            [self.wrap_angle, self.wrap_angle]
        }
    }
}

/// Salida de la voluta: lengua y difusor hasta la tubuladura.
#[derive(Debug, Clone)]
pub struct VoluteOutlet {
    /// Radio de la lengua, m (el radio base de la voluta, R3).
    pub cutwater_radius: f64,
    /// Radio mínimo de la lengua según Gülich, tabla 10.2, m.
    pub cutwater_min_radius: f64,
    /// Tubuladura y difusor del modelo. `None` con carcasa, que tiene los suyos.
    pub model: Option<ModelOutlet>,
}

/// Geometría completa.
#[derive(Debug, Clone)]
pub struct Geometry {
    pub impeller: ImpellerGeometry,
    pub outlet: VoluteOutlet,
}

fn evaluate(registry: &Registry, id: &str, pairs: &[(&str, Quantity)]) -> Result<f64, DesignError> {
    let inputs: BTreeMap<String, Quantity> = pairs
        .iter()
        .map(|(name, value)| ((*name).to_string(), value.clone()))
        .collect();
    Ok(registry.evaluate(id, &inputs)?.si)
}

/// Radio mínimo del plano conforme, m. Por debajo, dm = dM/r no está definido.
const CONFORMAL_MIN_RADIUS: f64 = 1.0e-4;

/// Ángulo de envolvimiento de una línea media dada por pares (r, β),
/// integrando θ = ∫ dr/(r tan β) por trapecios, como el método punto a punto
/// de Srinivasan 2017 (tabla D1.A3).
pub fn wrap_angle(points: &[(f64, f64)]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            let (r0, b0) = pair[0];
            let (r1, b1) = pair[1];
            let g0 = 1.0 / (r0 * b0.tan());
            let g1 = 1.0 / (r1 * b1.tan());
            0.5 * (g0 + g1) * (r1 - r0)
        })
        .sum()
}

/// Longitud de la línea media del álabe, m: suma de los tramos
/// `√(Δr² + (r̄·Δθ)²)` con r̄ el radio medio de cada tramo.
pub fn blade_length(points: &[BladePoint]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            let radial = pair[1].r - pair[0].r;
            let mean_radius = 0.5 * (pair[0].r + pair[1].r);
            radial.hypot(mean_radius * (pair[1].theta - pair[0].theta))
        })
        .sum()
}

/// Desarrollo acumulado a partir de posiciones `[z, r, θ]` en una fibra.
pub fn developed_chord(points: impl IntoIterator<Item = [f64; 3]>) -> Vec<f64> {
    let mut previous: Option<[f64; 3]> = None;
    let mut length = 0.0;
    points
        .into_iter()
        .map(|point| {
            if let Some([z, r, theta]) = previous {
                let meridian = (point[0] - z).hypot(point[1] - r);
                let tangent = 0.5 * (point[1] + r) * (point[2] - theta);
                length += meridian.hypot(tangent);
            }
            previous = Some(point);
            length
        })
        .collect()
}

/// Arco meridional y ordenada conforme m = ∫ dM/r acumulados desde el borde
/// de ataque, una pareja por estación. Los dos empiezan en 0 y crecen con
/// dM = √(Δr² + Δz²) y el trapecio de 1/r. Hace falta r > 0.
fn meridional_ordinates(meridional: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut ordinates = Vec::with_capacity(meridional.len());
    if meridional.is_empty() {
        return ordinates;
    }
    ordinates.push((0.0, 0.0));
    for pair in meridional.windows(2) {
        let (r0, z0) = pair[0];
        let (r1, z1) = pair[1];
        let step = (r1 - r0).hypot(z1 - z0);
        let (arc, m) = ordinates[ordinates.len() - 1];
        ordinates.push((arc + step, m + 0.5 * (1.0 / r0 + 1.0 / r1) * step));
    }
    ordinates
}

/// Fracción 0..1 de `abscissa` en cada estación meridional. `ordinates` es el
/// arco y la m acumulados de [`meridional_ordinates`]. Una abscisa que no
/// crece deja todas las fracciones en 0, como [`wrap_angle`].
fn abscissa_fractions(
    meridional: &[(f64, f64)],
    ordinates: &[(f64, f64)],
    abscissa: BladeAbscissa,
) -> Vec<f64> {
    let Some((first, _)) = meridional.first() else {
        return Vec::new();
    };
    let Some((last, _)) = meridional.last() else {
        return Vec::new();
    };
    let fraction = |value: f64, total: f64| if total > 0.0 { value / total } else { 0.0 };
    match abscissa {
        BladeAbscissa::Radius => {
            let span = last - first;
            meridional
                .iter()
                .map(|(r, _)| fraction(r - first, span))
                .collect()
        }
        BladeAbscissa::Arc => {
            let total = ordinates.last().map_or(0.0, |(arc, _)| *arc);
            ordinates
                .iter()
                .map(|(arc, _)| fraction(*arc, total))
                .collect()
        }
        BladeAbscissa::Conformal => {
            let total = ordinates.last().map_or(0.0, |(_, m)| *m);
            ordinates.iter().map(|(_, m)| fraction(*m, total)).collect()
        }
    }
}

/// Línea media en el plano conforme (t, m).
///
/// `meridional` son puntos (r, z) en metros, del borde de ataque al de salida.
/// `betas` es el ángulo del metal en cada uno, en radianes y desde la
/// tangente. Hacen falta al menos dos puntos, los dos vectores del mismo
/// largo, r por encima de [`CONFORMAL_MIN_RADIUS`] y β en (0, π/2).
///
/// dθ = dM / (r tan β), con dM = √(Δr² + Δz²), integrado por el mismo trapecio
/// que [`wrap_angle`]. En una fibra radial (z constante y r creciente) θ
/// coincide estación por estación con esa integral, porque dM = Δr. m = ∫ dM/r
/// es la ordenada; con β constante en un tramo, Δm/Δθ = tan β.
pub fn conformal_camber(meridional: &[(f64, f64)], betas: &[f64]) -> Option<Vec<ConformalPoint>> {
    if meridional.len() < 2 || meridional.len() != betas.len() {
        return None;
    }
    let open = 0.0..std::f64::consts::FRAC_PI_2;
    if meridional
        .iter()
        .any(|(r, z)| !r.is_finite() || !z.is_finite() || *r <= CONFORMAL_MIN_RADIUS)
        || betas.iter().any(|beta| !open.contains(beta))
    {
        return None;
    }

    let mut points = Vec::with_capacity(meridional.len());
    points.push(ConformalPoint {
        r: meridional[0].0,
        z: meridional[0].1,
        arc: 0.0,
        m: 0.0,
        beta: betas[0],
        theta: 0.0,
        thickness: 0.0,
    });
    let ordinates = meridional_ordinates(meridional);
    for index in 1..meridional.len() {
        let previous = &points[index - 1];
        let (r, z) = meridional[index];
        let arc_step = ordinates[index].0 - ordinates[index - 1].0;
        let theta_step = 0.5
            * (1.0 / (previous.r * previous.beta.tan()) + 1.0 / (r * betas[index].tan()))
            * arc_step;
        let theta = previous.theta + theta_step;
        points.push(ConformalPoint {
            r,
            z,
            arc: ordinates[index].0,
            m: ordinates[index].1,
            beta: betas[index],
            theta,
            thickness: 0.0,
        });
    }
    Some(points)
}

/// Longitud de una fibra conforme, m: ∫ √(dM² + (r̄·Δθ)²). En una fibra
/// radial coincide con [`blade_length`].
pub fn conformal_length(points: &[ConformalPoint]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            let meridional = (pair[1].r - pair[0].r).hypot(pair[1].z - pair[0].z);
            let mean_radius = 0.5 * (pair[0].r + pair[1].r);
            meridional.hypot(mean_radius * (pair[1].theta - pair[0].theta))
        })
        .sum()
}

/// Espesor normal a la línea media, m, a la fracción `fraction` de la cuerda.
///
/// La cuerda es el desarrollo de la línea media, de 0 en el ataque a 1 en la
/// salida. No es la abscisa de β ([`BladeAbscissa`]): el espesor se reparte
/// por el desarrollo, no por r, el arco o m.
///
/// Raíz entre los dos bordes: el metal se mantiene cerca del de ataque hasta
/// media cuerda y cae en cuña hacia el de salida. No es una página de Gülich:
/// la tabla 14.3 fija el nominal y el borde de salida en la mitad del metal;
/// cómo se reparte por el medio es decisión del motor, como el arco de β. La
/// raíz es la ley más simple que deja el filo de salida afilado y el ataque
/// macizo; una Bézier por fibra queda para después. Fuera de 0..1 la fracción
/// se recorta, así que el espesor se queda entre los dos extremos.
#[must_use]
pub fn chord_thickness(leading: f64, trailing: f64, fraction: f64) -> f64 {
    let chord = fraction.clamp(0.0, 1.0);
    trailing + (leading - trailing) * (1.0 - chord).sqrt()
}

/// Espesor de cuerpo efectivo en la cuerda relativa `fraction ∈ [0, 1]`, en metros.
///
/// Resuelve la doble reducción en el borde de salida: cuando `blade_edges.trailing`
/// lleva limado (`FiledSuction` / `FiledPressure`), el cuerpo mantiene el espesor
/// `leading` (`e_body`) hasta el TE para que el perfilado aplique `end_fraction`
/// exactamente una sola vez (`end_fraction · e_body`, nunca `0.25 · e_nom`).
#[must_use]
pub fn body_thickness_at(
    selection: &crate::DesignSelection,
    leading: f64,
    trailing: f64,
    fraction: f64,
) -> f64 {
    let trailing_body = if selection.blade_edges.trailing.shape.filed() {
        leading
    } else {
        trailing
    };
    if let Some(law) = selection.thickness_law {
        law.eval(leading, trailing_body, fraction)
    } else if selection.blade_edges.trailing.shape.filed() {
        leading
    } else {
        chord_thickness(leading, trailing, fraction)
    }
}

/// Espesor de cuerpo y su derivada `(e(s), de/ds)` en `fraction ∈ [0, 1]`.
#[must_use]
pub fn body_thickness_with_deriv(
    selection: &crate::DesignSelection,
    leading: f64,
    trailing: f64,
    fraction: f64,
) -> (f64, f64) {
    let trailing_body = if selection.blade_edges.trailing.shape.filed() {
        leading
    } else {
        trailing
    };
    if let Some(law) = selection.thickness_law {
        law.eval_with_deriv(leading, trailing_body, fraction)
    } else if selection.blade_edges.trailing.shape.filed() {
        (leading, 0.0)
    } else {
        let s = fraction.clamp(0.0, 1.0);
        let e = chord_thickness(leading, trailing, s);
        let dedx = if s < 1.0 - 1.0e-12 {
            -0.5 * (leading - trailing) / (1.0 - s).sqrt()
        } else {
            f64::NEG_INFINITY
        };
        (e, dedx)
    }
}

/// Normal analítica unitaria para aplicar el espesor sobre la superficie media en
/// coordenadas cartesianas `(x, y, z)` con `x = r cos θ`, `y = r sin θ` y `z` axial.
///
/// - `meridian_unit = [dz/dM, dr/dM]` es la tangente meridional unitaria local.
/// - `beta` es el ángulo analítico del álabe respecto a la dirección periférica.
/// - `span_tangent_xyz` es `∂P/∂s` (de cubo a tapa) para `PerpendicularToSurface`.
#[must_use]
pub fn analytic_thickness_normal(
    direction: crate::ThicknessDirection,
    theta: f64,
    beta: f64,
    meridian_unit: [f64; 2],
    span_tangent_xyz: Option<[f64; 3]>,
) -> [f64; 3] {
    let (sin_t, cos_t) = theta.sin_cos();
    let (sin_b, cos_b) = beta.sin_cos();
    let e_m = [
        cos_t * meridian_unit[1],
        sin_t * meridian_unit[1],
        meridian_unit[0],
    ];
    let e_theta = [-sin_t, cos_t, 0.0];
    // Normal analítica en el plano tangente de la superficie de corriente S1:
    // t = sin(β)·e_m + cos(β)·e_theta => n_s1 = cos(β)·e_m - sin(β)·e_theta.
    let n_s1 = [
        cos_b * e_m[0] - sin_b * e_theta[0],
        cos_b * e_m[1] - sin_b * e_theta[1],
        cos_b * e_m[2] - sin_b * e_theta[2],
    ];
    let normalize = |v: [f64; 3]| -> Option<[f64; 3]> {
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        (len.is_finite() && len > 1.0e-12).then_some([v[0] / len, v[1] / len, v[2] / len])
    };
    let n_s1 = normalize(n_s1).unwrap_or([-e_theta[0], -e_theta[1], -e_theta[2]]);
    match direction {
        crate::ThicknessDirection::PerpendicularToMeanLine => n_s1,
        crate::ThicknessDirection::Tangential => {
            let dot = n_s1[0] * e_theta[0] + n_s1[1] * e_theta[1] + n_s1[2] * e_theta[2];
            let sign = if dot >= 0.0 { 1.0 } else { -1.0 };
            [sign * e_theta[0], sign * e_theta[1], sign * e_theta[2]]
        }
        crate::ThicknessDirection::PerpendicularToSurface => {
            let Some(v_s) = span_tangent_xyz else {
                return n_s1;
            };
            let t_chord = [
                sin_b * e_m[0] + cos_b * e_theta[0],
                sin_b * e_m[1] + cos_b * e_theta[1],
                sin_b * e_m[2] + cos_b * e_theta[2],
            ];
            let cross = [
                v_s[1] * t_chord[2] - v_s[2] * t_chord[1],
                v_s[2] * t_chord[0] - v_s[0] * t_chord[2],
                v_s[0] * t_chord[1] - v_s[1] * t_chord[0],
            ];
            let Some(mut n3) = normalize(cross) else {
                return n_s1;
            };
            let dot = n3[0] * n_s1[0] + n3[1] * n_s1[1] + n3[2] * n_s1[2];
            if dot < 0.0 {
                n3 = [-n3[0], -n3[1], -n3[2]];
            }
            n3
        }
    }
}

/// Pone la ley de espesor de cuerpo en cada punto 2D.
fn assign_blade_thickness(
    points: &mut [BladePoint],
    selection: &crate::DesignSelection,
    leading: f64,
    trailing: f64,
) {
    let total = blade_length(points);
    for index in 0..points.len() {
        let covered = blade_length(&points[..=index]);
        let fraction = if total > 0.0 { covered / total } else { 0.0 };
        points[index].thickness = body_thickness_at(selection, leading, trailing, fraction);
    }
}

/// Como [`assign_blade_thickness`], con el desarrollo de [`conformal_length`].
fn assign_fiber_thickness(
    points: &mut [ConformalPoint],
    selection: &crate::DesignSelection,
    leading: f64,
    trailing: f64,
) {
    let total = conformal_length(points);
    for index in 0..points.len() {
        let covered = conformal_length(&points[..=index]);
        let fraction = if total > 0.0 { covered / total } else { 0.0 };
        points[index].thickness = body_thickness_at(selection, leading, trailing, fraction);
    }
}

/// β a la fracción `fraction` (0 a 1) de la abscisa de [`BladeAbscissa`], en
/// rad: la recta de `beta1` a `beta2` más una desviación cúbica. La desviación
/// es la Bézier con puntos de control (0, 0), (1/3, d1), (2/3, d2) y (1, 0),
/// con `bow_deg` = (d1, d2) en grados. Los controles están equiespaciados en
/// la abscisa, así que la fracción se evalúa directamente. Sin desviación es
/// la recta de siempre. Un tramo plano en los bordes no entra aquí: se aplica
/// antes, con [`beta_hold_fraction`], para no torcer estas manijas.
pub fn beta_profile(beta1: f64, beta2: f64, bow_deg: (f64, f64), fraction: f64) -> f64 {
    let f = fraction;
    let (d1, d2) = (bow_deg.0.to_radians(), bow_deg.1.to_radians());
    let bow = 3.0 * (1.0 - f) * (1.0 - f) * f * d1 + 3.0 * (1.0 - f) * f * f * d2;
    beta1 + (beta2 - beta1) * f + bow
}

/// Fracción de la curva de β cuando hay un tramo plano en cada borde.
///
/// `hold` = (ataque, salida) es la fracción de la abscisa de
/// [`BladeAbscissa`] en la que β se queda en el ángulo de ese borde. (0, 0)
/// devuelve `fraction` y la curva no se mueve. En el tramo del medio el arco
/// cúbico sigue igual: el plano no se finge moviendo las manijas. La unión
/// puede tener un quiebro de β. No es una página de Gülich.
///
/// Si los dos tramos no dejan hueco (`hold.0 + hold.1` ≥ 1), devuelve
/// `fraction`. El diseño ya rechaza ese caso.
pub fn beta_hold_fraction(fraction: f64, hold: (f64, f64)) -> f64 {
    let (lead, trail) = hold;
    if lead == 0.0 && trail == 0.0 {
        return fraction;
    }
    let span = 1.0 - lead - trail;
    if span <= 0.0 {
        return fraction;
    }
    if fraction <= lead {
        0.0
    } else if fraction >= 1.0 - trail {
        1.0
    } else {
        (fraction - lead) / span
    }
}

/// Línea media de un álabe cilíndrico de r1 a r2 con β lineal en r y la
/// anchura meridional b = Qth/(2π r cm) con cm lineal de cm1 a cm2.
///
/// Con cm1 = cm0 y cm2 la del triángulo de salida, b vale B1 en r1 y B2 en
/// r2, como `design.b1` y `design.b2`.
pub fn camber_line(
    radii: (f64, f64),
    betas: (f64, f64),
    cms: (f64, f64),
    qth: f64,
    steps: usize,
) -> Vec<BladePoint> {
    camber_line_shaped(
        radii,
        betas,
        cms,
        qth,
        (0.0, 0.0),
        (0.0, 0.0),
        BladeAbscissa::Radius,
        steps,
    )
}

/// Como [`camber_line`], con la desviación cúbica de β de [`beta_profile`]
/// (`bow_deg` en grados), el tramo plano de [`beta_hold_fraction`] y la
/// abscisa de [`BladeAbscissa`]. Los extremos y las anchuras no cambian.
/// `hold` = (0, 0) y `abscissa` = [`BladeAbscissa::Radius`] son la curva de
/// antes.
///
/// En el álabe cilíndrico el arco meridional es el radio, así que `Arc` y
/// `Radius` dan la misma línea; `Conformal` reparte β por ln(r/r1). Los
/// puntos se siguen muestreando equiespaciados en r: cambia el β de cada uno,
/// no dónde caen.
#[allow(
    clippy::too_many_arguments,
    reason = "los tres pares de extremos y la forma de la curva β, sin estado"
)]
pub fn camber_line_shaped(
    (r1, r2): (f64, f64),
    (beta1, beta2): (f64, f64),
    (cm1, cm2): (f64, f64),
    qth: f64,
    bow_deg: (f64, f64),
    hold: (f64, f64),
    abscissa: BladeAbscissa,
    steps: usize,
) -> Vec<BladePoint> {
    let steps = steps.max(1);
    let mut points: Vec<BladePoint> = Vec::with_capacity(steps + 1);
    for index in 0..=steps {
        let fraction = index as f64 / steps as f64;
        let r = r1 + (r2 - r1) * fraction;
        let abscissa_fraction = match abscissa {
            BladeAbscissa::Radius | BladeAbscissa::Arc => fraction,
            BladeAbscissa::Conformal => (r / r1).ln() / (r2 / r1).ln(),
        };
        let beta = beta_profile(
            beta1,
            beta2,
            bow_deg,
            beta_hold_fraction(abscissa_fraction, hold),
        );
        let cm = cm1 + (cm2 - cm1) * fraction;
        let theta = match points.last() {
            Some(previous) => {
                previous.theta + wrap_angle(&[(previous.r, previous.beta), (r, beta)])
            }
            None => 0.0,
        };
        points.push(BladePoint {
            r,
            beta,
            theta,
            width: qth / (2.0 * std::f64::consts::PI * r * cm),
            thickness: 0.0,
        });
    }
    points
}

/// Fibras sobre las líneas de corriente del canal. El cubo se omite si llega
/// al eje, donde el plano conforme no está definido. La fibra media divide
/// el caudal interno en dos. Cada fibra lleva su desviación de β y usa el
/// triángulo local de ataque para calcular β₁.
fn fiber_cambers(
    result: &DesignResult,
    blade_meridian: &crate::meridian::BladeMeridian<'_>,
    flow: &crate::meridional_flow::MeridionalFlow,
) -> Result<Vec<FiberCamber>, DesignError> {
    let blades = f64::from(result.selection.blade_count);
    let selection = &result.selection;
    let angles = selection.blade_sections.unwrap_or_default();
    let default_fibers = [Fiber::Hub, Fiber::Mean, Fiber::Shroud];
    let sections: &[Fiber] = if selection.blade_sections.is_some() {
        &Fiber::SECTIONS
    } else {
        &default_fibers
    };
    let anchors = [
        (
            selection.blade_bow_hub_deg,
            "beta_bow1_hub_deg",
            "beta_bow2_hub_deg",
        ),
        (selection.blade_bow_deg, "beta_bow1_deg", "beta_bow2_deg"),
        (
            selection.blade_bow_shroud_deg,
            "beta_bow1_shroud_deg",
            "beta_bow2_shroud_deg",
        ),
    ];
    struct FiberPlan {
        fiber: Fiber,
        angles: BladeSectionAngles,
        meridional: Vec<(f64, f64)>,
        ordinates: Vec<(f64, f64)>,
        factors: Vec<f64>,
        base: Vec<f64>,
        bow_term: Vec<f64>,
        leading: f64,
        trailing: f64,
        bow: (f64, f64),
        first: &'static str,
        second: &'static str,
    }
    let mut plans: Vec<FiberPlan> = Vec::with_capacity(sections.len());
    for &fiber in sections {
        let index = fiber.section_index();
        let section = angles[index];
        if section.leading_deg.is_some_and(|angle| !angle.is_finite())
            || section
                .wrap_deg
                .is_some_and(|angle| !angle.is_finite() || angle <= 0.0)
        {
            return Err(DesignError::Input(format!(
                "la sección {} requiere ángulos finitos y un envolvimiento positivo",
                fiber.name()
            )));
        }
        let meridional: Vec<(f64, f64)> = (0..blade_meridian.stations.len())
            .map(|station| {
                let [z_mm, r_mm] = flow.point(blade_meridian, station, index as f64 / 4.0);
                (r_mm / 1000.0, z_mm / 1000.0)
            })
            .collect();
        if meridional.iter().any(|(r, _)| *r <= CONFORMAL_MIN_RADIUS) {
            if fiber == Fiber::Hub && section == BladeSectionAngles::default() {
                continue;
            }
            return Err(DesignError::Input(format!(
                "la fibra {} pasa por el eje y el plano conforme no está definido",
                fiber.name()
            )));
        }
        let triangles = flow.triangles(fiber).ok_or_else(|| {
            DesignError::Input(format!("falta el triángulo de la fibra {}", fiber.name()))
        })?;
        let (bow_a, first, second) = anchors[index / 2];
        let (bow_b, _, _) = anchors[index.div_ceil(2)];
        let lerp = |a, b| a + (b - a) * (index % 2) as f64 * 0.5;
        let beta1 = triangles.inlet.beta_blade;
        let beta2 = triangles.outlet.beta_blade;
        for (edge, beta) in [("ataque", beta1), ("salida", beta2)] {
            if !(BLADE_BETA_MIN_DEG.to_radians()..std::f64::consts::FRAC_PI_2).contains(&beta) {
                return Err(DesignError::Input(format!(
                    "el β de {edge} de la fibra {} es {:.1}°. Debe estar entre {BLADE_BETA_MIN_DEG}° y 90°",
                    fiber.name(),
                    beta.to_degrees()
                )));
            }
        }
        let leading = triangles.inlet.thickness_m;
        let trailing = triangles.outlet.thickness_m;
        let bow = (lerp(bow_a.0, bow_b.0), lerp(bow_a.1, bow_b.1));
        let ordinates = meridional_ordinates(&meridional);
        let total = ordinates.last().map_or(0.0, |(arc, _)| *arc);
        if total <= 0.0 {
            return Err(DesignError::Input(format!(
                "la fibra {} no tiene desarrollo meridional",
                fiber.name()
            )));
        }
        // El mismo tramo plano y la misma abscisa en todas las fibras.
        let hold = result.selection.blade_hold;
        let fractions = abscissa_fractions(&meridional, &ordinates, result.selection.beta_abscissa);
        // La curva sin desviación sostiene el envoltorio común; la
        // desviación de las manijas se suma encima y arrastra su envoltorio.
        let base: Vec<f64> = fractions
            .iter()
            .map(|fraction| {
                beta_profile(
                    beta1,
                    beta2,
                    (0.0, 0.0),
                    beta_hold_fraction(*fraction, hold),
                )
            })
            .collect();
        let bow_term: Vec<f64> = fractions
            .iter()
            .map(|fraction| {
                let held = beta_hold_fraction(*fraction, hold);
                beta_profile(beta1, beta2, bow, held) - beta_profile(beta1, beta2, (0.0, 0.0), held)
            })
            .collect();
        // La compensación arranca y termina con valor y pendiente cero
        // en los límites del tramo activo, incluso cuando hay un tramo plano.
        let factors: Vec<f64> = fractions
            .iter()
            .map(|fraction| wrap_bump_shape(beta_hold_fraction(*fraction, hold)))
            .collect();
        plans.push(FiberPlan {
            fiber,
            angles: section,
            meridional,
            ordinates,
            factors,
            base,
            bow_term,
            leading,
            trailing,
            bow,
            first,
            second,
        });
    }
    // Envoltorio común con la media como línea de diseño: cubo y tapa se
    // ajustan a su envoltura natural; la media queda intacta. Sin fibra
    // media (no ocurre hoy) no hay a quién alinearse y cada fibra envuelve
    // lo suyo.
    let target = (plans.len() > 1)
        .then(|| {
            plans
                .iter()
                .find(|plan| plan.fiber == Fiber::Mean)
                .map(|plan| {
                    let bowed: Vec<f64> = plan
                        .base
                        .iter()
                        .zip(&plan.bow_term)
                        .map(|(base, bow)| base + bow)
                        .collect();
                    fiber_wrap(&plan.meridional, &plan.ordinates, &bowed)
                })
        })
        .flatten();
    let mut fibers = Vec::with_capacity(plans.len());
    for plan in plans {
        let FiberPlan {
            fiber,
            angles,
            meridional,
            ordinates,
            factors,
            base,
            bow_term,
            leading,
            trailing,
            bow,
            first,
            second,
        } = plan;
        // En automático se ajusta la curva base antes de sumar el bow.
        // Un objetivo escrito se aplica a la curva completa.
        let manual_target = angles.wrap_deg.map(f64::to_radians);
        let wrap_target = manual_target.or(target.filter(|_| fiber != Fiber::Mean));
        let bump = if let Some(wrap) = wrap_target {
            let complete: Vec<f64>;
            let basis = if manual_target.is_some() {
                complete = base
                    .iter()
                    .zip(&bow_term)
                    .map(|(beta, bow)| beta + bow)
                    .collect();
                &complete
            } else {
                &base
            };
            wrap_bump(&meridional, &ordinates, basis, &factors, wrap, manual_target.is_none()).ok_or_else(|| {
                DesignError::Input(format!(
                    "la fibra {} no alcanza el envolvimiento de {:.1}° con β en ({BLADE_BETA_MIN_DEG}°, 90°)",
                    fiber.name(),
                    wrap.to_degrees()
                ))
            })?
        } else {
            0.0
        };
        let betas: Vec<f64> = base
            .iter()
            .zip(&factors)
            .zip(&bow_term)
            .map(|((beta, factor), bow)| beta + bump * factor + bow)
            .collect();
        // El tope de (5°, 90°) se comprueba sobre la curva final de la fibra,
        // con el β1 de nacimiento y el bunto común ya puestos.
        let (min, max) = betas.iter().fold((f64::MAX, f64::MIN), |acc, beta| {
            (acc.0.min(*beta), acc.1.max(*beta))
        });
        if min < BLADE_BETA_MIN_DEG.to_radians() || max >= std::f64::consts::FRAC_PI_2 {
            let range = format!("va de {:.1}° a {:.1}°", min.to_degrees(), max.to_degrees());
            return Err(DesignError::Input(if bow == (0.0, 0.0) {
                format!(
                    "el β de la fibra {} sale de ({BLADE_BETA_MIN_DEG}°, 90°) con el β de \
                     nacimiento y el envoltorio común: {range}; revise el ojo o el meridiano",
                    fiber.name()
                )
            } else {
                format!(
                    "`{first}` = {} y `{second}` = {} sacan β de la {} de \
                     ({BLADE_BETA_MIN_DEG}°, 90°): {range}",
                    bow.0,
                    bow.1,
                    fiber.name()
                )
            }));
        }
        let Some(mut points) = conformal_camber(&meridional, &betas) else {
            return Err(DesignError::Input(format!(
                "la fibra {} no admite el plano conforme: hace falta r > 0 y β entre 0° y 90°",
                fiber.name()
            )));
        };
        // e(0) es el metal que ya entró en τ a la entrada; e(1), el del borde
        // de salida. La cuerda es el desarrollo, no el arco con el que se
        // reparte β.
        assign_fiber_thickness(&mut points, selection, leading, trailing);
        let wrap_angle = points.last().map_or(0.0, |point| point.theta);
        let length = conformal_length(&points);
        if let Some(angle) = angles.leading_deg {
            let phase = angle % 360.0;
            let offset = ((phase + 180.0).rem_euclid(360.0) - 180.0).to_radians();
            for point in &mut points {
                point.theta += offset;
            }
        }
        fibers.push(FiberCamber {
            fiber,
            length,
            overlap: blades * wrap_angle / (2.0 * std::f64::consts::PI),
            wrap_angle,
            points,
        });
    }
    Ok(fibers)
}

/// Shape of the wrap bump, on the abscissa fraction 0..1: zero at both
/// edges and one at mid-chord — the interior of β moves, the edge angles
/// stay. It is the tool Gülich's step 7 implies when commercial programs
/// "set an average wrap angle by moving the inner points of the mean lines".
#[must_use]
pub fn wrap_bump_shape(fraction: f64) -> f64 {
    let q = 4.0 * fraction * (1.0 - fraction);
    q * q
}

/// Envoltura de la línea media de una fibra, rad: el mismo trapecio de
/// [`conformal_camber`] sin montar los puntos.
fn fiber_wrap(meridional: &[(f64, f64)], ordinates: &[(f64, f64)], betas: &[f64]) -> f64 {
    (1..meridional.len()).fold(0.0, |sum, index| {
        let arc_step = ordinates[index].0 - ordinates[index - 1].0;
        let previous = 1.0 / (meridional[index - 1].0 * betas[index - 1].tan());
        let next = 1.0 / (meridional[index].0 * betas[index].tan());
        sum + 0.5 * arc_step * (previous + next)
    })
}

/// The bump `a` that gives the fiber the common wrap `target`, rad, keeping
/// β within (5°, 90°) at every station: the wrap decreases with `a`, so the
/// bracket is the intersection of the per-station limits. The automatic wrap
/// can take the nearest attainable value. Manual wrap must reach the target.
fn wrap_bump(
    meridional: &[(f64, f64)],
    ordinates: &[(f64, f64)],
    base: &[f64],
    factors: &[f64],
    target: f64,
    best_effort: bool,
) -> Option<f64> {
    let betas_at = |a: f64| -> Vec<f64> {
        base.iter()
            .zip(factors)
            .map(|(beta, factor)| beta + a * factor)
            .collect()
    };
    let beta_min = BLADE_BETA_MIN_DEG.to_radians() + 1e-12;
    let beta_max = std::f64::consts::FRAC_PI_2 - 1e-9;
    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
    for (beta, factor) in base.iter().zip(factors) {
        if *factor < 1e-9 {
            continue;
        }
        lo = lo.max((beta_min - beta) / factor);
        hi = hi.min((beta_max - beta) / factor);
    }
    if !lo.is_finite() || !hi.is_finite() || lo >= hi {
        return None;
    }
    // β1 y β2 están en las puntas (bulto 0): el bracket los deja fuera.
    let excess = |a: f64| fiber_wrap(meridional, ordinates, &betas_at(a)) - target;
    let at_lo = excess(lo);
    let at_hi = excess(hi);
    if at_lo <= 0.0 {
        return (at_lo == 0.0 || best_effort).then_some(lo);
    }
    if at_hi >= 0.0 {
        return (at_hi == 0.0 || best_effort).then_some(hi);
    }
    hm_math::bisect(excess, lo, hi, 1e-12, 300).ok()
}

/// Geometría del rodete y de la salida de la voluta de un diseño.
pub fn geometry(input: &DesignInput, result: &DesignResult) -> Result<Geometry, DesignError> {
    geometry_impl(input, result, None)
}

/// Geometría cuyas fibras del álabe siguen el meridiano efectivo del proyecto.
pub fn geometry_with_meridian(
    input: &DesignInput,
    result: &DesignResult,
    meridian: &MeridionalModel,
) -> Result<Geometry, DesignError> {
    geometry_impl(input, result, Some(meridian))
}

fn geometry_impl(
    input: &DesignInput,
    result: &DesignResult,
    meridian: Option<&MeridionalModel>,
) -> Result<Geometry, DesignError> {
    let registry = Registry::all();

    let beta1b = result.beta1b;
    let bow = result.selection.blade_bow_deg;
    let hold = result.selection.blade_hold;
    let abscissa = result.selection.beta_abscissa;
    let shape = result.selection.blade_shape;
    let use_modern_2d_blade =
        shape.is_fixed() || (shape == crate::BladeShape::Free2d && result.selection.mean_line.is_some());
    // El perfil del borde es una ley de espesor de la malla: no cambia el
    // muestreo con el que se integra θ.
    let (mut blade, mut plan_curve_2d) = if use_modern_2d_blade {
        let r1 = result.d1.si / 2.0;
        let r2 = result.d2.si / 2.0;
        let curve = crate::meanline::build_2d_plan_curve(result, r1, r2)?;
        let pts = crate::meanline::sample_2d_blade_points(
            &curve,
            (r1, r2),
            (result.selection.cm0, result.cm2.si),
            result.qth.si,
            BLADE_STEPS_SHAPED,
        )
        .ok_or_else(|| DesignError::Input("la curva 2D no cubre de r1 a r2".to_string()))?;
        (pts, Some(curve))
    } else {
        (
            camber_line_shaped(
                (result.d1.si / 2.0, result.d2.si / 2.0),
                (beta1b, result.selection.beta2_deg.to_radians()),
                (result.selection.cm0, result.cm2.si),
                result.qth.si,
                bow,
                hold,
                abscissa,
                blade_step_count(bow, hold, abscissa),
            ),
            None,
        )
    };
    // El álabe cilíndrico es una sola sección, la de la tapa: su β1 es el del
    // álabe 2D. La forma 3D usa el metal propio de cada fibra.
    assign_blade_thickness(
        &mut blade,
        &result.selection,
        result.inlet_shroud.thickness,
        result.outlet_shroud.thickness,
    );
    let wrap = blade.last().map_or(0.0, |point| point.theta);
    // La forma 3D integra θ por separado sobre cada fibra del meridiano.
    let mut spans = Vec::new();
    let mut projected_2d_spans = Vec::new();
    let (fibers, meridional_flow, potential_meridional_flow) =
        if result.selection.uses_blade_fibers() {
            let default;
            let model = match meridian {
                Some(model) => model,
                None => {
                    default = meridional_model(result)?;
                    &default
                }
            };
            let blade_meridian = model.blade_meridian();
            if blade_meridian.stations.len() < 2 {
                return Err(DesignError::Input(
                    "el meridiano no deja una fibra entre los dos bordes".to_string(),
                ));
            }
            blade_meridian.validate_transition()?;
            let flow = crate::meridional_flow::meridional_flow(result, &blade_meridian)?;
            let use_modern_3d =
                shape == crate::BladeShape::Ruled3d || result.selection.mean_line.is_some();
            let build_3d = |active_flow: &crate::meridional_flow::MeridionalFlow| -> Result<
                (Vec<FiberCamber>, Vec<crate::meanline::SpanCamber>),
                DesignError,
            > {
                if use_modern_3d {
                    let setup = result.selection.mean_line.clone().unwrap_or_default();
                    let built_spans =
                        crate::meanline::build_3d_spans(result, &blade_meridian, active_flow, &setup)?;
                    let fibers = built_spans
                        .iter()
                        .filter_map(|span| {
                            span.fiber.map(|fiber| FiberCamber {
                                fiber,
                                points: span.points.clone(),
                                wrap_angle: span.wrap_angle,
                                overlap: span.overlap,
                                length: span.length,
                            })
                        })
                        .collect();
                    Ok((fibers, built_spans))
                } else {
                    let fibers = fiber_cambers(result, &blade_meridian, active_flow)?;
                    let built_spans = fibers
                        .iter()
                        .map(|f| crate::meanline::SpanCamber {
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
                        .collect();
                    Ok((fibers, built_spans))
                }
            };
            let potential =
                crate::meridional_flow::potential_meridional_flow(result, &blade_meridian, &flow)
                    .and_then(|potential| {
                        let (fibers, built_spans) = build_3d(&potential)?;
                        Ok((potential, fibers, built_spans))
                    });
            let (potential, fibers, built_spans) = match potential {
                Ok((potential, fibers, built_spans)) => (Ok(potential), fibers, built_spans),
                Err(error) => {
                    let (fibers, built_spans) = build_3d(&flow)?;
                    (Err(error), fibers, built_spans)
                }
            };
            spans = built_spans;
            (fibers, Some(flow), Some(potential))
        } else {
            // Proyección 2D real sobre el meridiano (`Free2d`, `CircularArc2d`, `LogSpiral2d`).
            let strict_2d = shape.is_fixed() || result.selection.mean_line.is_some();
            let model_opt = match meridian {
                Some(model) => Some(model.clone()),
                None => meridional_model(result).ok(),
            };
            if let Some(model) = model_opt {
                let blade_meridian = model.blade_meridian();
                if blade_meridian.stations.len() >= 2 {
                    if let Ok(flow) =
                        crate::meridional_flow::meridional_flow(result, &blade_meridian)
                    {
                        match crate::meanline::project_2d_blade_on_meridian(
                            result,
                            &blade_meridian,
                            &flow,
                        ) {
                            Ok((curve, proj_spans)) => {
                                plan_curve_2d = Some(curve);
                                projected_2d_spans = proj_spans;
                            }
                            Err(err) if strict_2d => return Err(err),
                            Err(_) => {}
                        }
                    }
                }
            }
            (Vec::new(), None, None)
        };

    // Con carcasa no hay voluta del modelo: ni se calcula ni puede parar el diseño.
    let model = result
        .model_volute
        .as_ref()
        .map(|model| model_outlet(&registry, model.throat_diameter.si / 2.0))
        .transpose()?;

    let k3 = result.volute.base_radius.si / (result.d2.si / 2.0);
    let cutwater_min_ratio = cutwater_min_ratio(&registry, input, result.nq)?;

    Ok(Geometry {
        impeller: ImpellerGeometry {
            beta1b,
            wrap_angle: wrap,
            blade,
            fibers,
            spans,
            plan_curve_2d,
            projected_2d_spans,
            meridional_flow,
            potential_meridional_flow,
        },
        outlet: VoluteOutlet {
            cutwater_radius: k3 * result.d2.si / 2.0,
            cutwater_min_radius: cutwater_min_ratio * result.d2.si / 2.0,
            model,
        },
    })
}

/// Tubuladura y difusor de la voluta del modelo.
#[derive(Debug, Clone)]
pub struct ModelOutlet {
    /// Diámetro nominal de la tubuladura, m.
    pub nominal_diameter: f64,
    /// Relación de áreas del difusor, salida/garganta.
    pub area_ratio: f64,
    /// Longitud mínima del difusor para no superar el semiángulo admisible, m.
    pub min_length: f64,
    /// Semiángulo con esa longitud, rad.
    pub half_angle: f64,
}

fn model_outlet(registry: &Registry, throat_radius: f64) -> Result<ModelOutlet, DesignError> {
    let m = parse_unit("m")?;
    let nominal = NOMINAL_DIAMETERS_MM
        .iter()
        .map(|mm| mm / 1000.0)
        .find(|diameter| *diameter >= 2.0 * throat_radius)
        .ok_or_else(|| {
            DesignError::Input(format!(
                "la garganta de {:.0} mm supera la mayor tubuladura DN tabulada",
                2000.0 * throat_radius
            ))
        })?;
    let outlet_radius = nominal / 2.0;
    let (min_length, half_angle) = if outlet_radius <= throat_radius {
        (0.0, 0.0)
    } else {
        let rise = outlet_radius - throat_radius;
        let allowable = |length: f64| -> f64 {
            evaluate(
                registry,
                "design.diffuser_allowable_angle",
                &[
                    ("R1", Quantity::from_si(throat_radius, m.clone())),
                    ("L", Quantity::from_si(length, m.clone())),
                ],
            )
            .unwrap_or(f64::NAN)
        };
        // Semiángulo real menos admisible, dentro del rango de la fig. 1.20
        // (L/R1 = 1..50): decrece con L.
        let excess = |length: f64| (rise / length).atan() - allowable(length);
        let (shortest, longest) = (
            DIFFUSER_LENGTH_RANGE.0 * throat_radius,
            DIFFUSER_LENGTH_RANGE.1 * throat_radius,
        );
        let length = if excess(shortest) <= 0.0 {
            shortest
        } else if excess(longest) > 0.0 {
            return Err(DesignError::Input(format!(
                "el difusor de {:.0} a {:.0} mm necesita L/R1 > {}, fuera de la fig. 1.20 de Gülich",
                2000.0 * throat_radius,
                2000.0 * outlet_radius,
                DIFFUSER_LENGTH_RANGE.1
            )));
        } else {
            hm_math::bisect(excess, shortest, longest, 1e-12, 300)
                .map_err(|error| DesignError::Input(format!("longitud del difusor: {error}")))?
        };
        let angle = (rise / length).atan();
        if !angle.is_finite() || angle > allowable(length) + 1e-6 {
            return Err(DesignError::Input(
                "la longitud del difusor no converge".to_string(),
            ));
        }
        (length, angle)
    };

    Ok(ModelOutlet {
        nominal_diameter: nominal,
        area_ratio: (outlet_radius / throat_radius).powi(2),
        min_length,
        half_angle,
    })
}

/// dz/d2 mínimo de la lengua según Gülich 2020, tabla 10.2.
pub(crate) fn cutwater_min_ratio(
    registry: &Registry,
    input: &DesignInput,
    nq: f64,
) -> Result<f64, DesignError> {
    evaluate(
        registry,
        "design.cutwater_ratio",
        &[
            ("nq", Quantity::from_si(nq, Unit::dimensionless())),
            ("rho", input.rho.clone()),
            ("H", input.h.clone()),
            ("rho_ref", Quantity::from_si(1000.0, parse_unit("kg/m3")?)),
            ("H_ref", Quantity::from_si(1000.0, parse_unit("m")?)),
        ],
    )
}
