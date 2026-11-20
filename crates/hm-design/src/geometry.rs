//! Geometría neutra para el CAD: álabe y salida de la voluta.
//!
//! Son datos (puntos y cotas en SI), no sólidos: el sólido lo genera el
//! kernel de la Parte 2 a partir de ellos. Nada de esto se guarda en el
//! `.hmf`; se recalcula desde el diseño.

use std::collections::BTreeMap;

use hm_formula::Registry;
use hm_units::{Quantity, Unit, parse_unit};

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
/// con desviación o con un tramo plano hacen falta [`BLADE_STEPS_SHAPED`].
#[must_use]
pub fn blade_step_count(bow_deg: (f64, f64), hold: (f64, f64)) -> usize {
    if bow_deg == (0.0, 0.0) && hold == (0.0, 0.0) {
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
    /// Línea media del canal: el punto medio entre tapa y cubo.
    Mean,
    /// Tapa delantera.
    Shroud,
}

impl Fiber {
    /// Nombre en el informe: `hub`, `mean` o `shroud`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Hub => "hub",
            Self::Mean => "mean",
            Self::Shroud => "shroud",
        }
    }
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
    /// Abscisa conforme t, rad: el envolvimiento desde el borde de ataque.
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
    /// θ en el borde de salida, rad.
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
    /// Ángulo de envolvimiento total, rad.
    pub wrap_angle: f64,
    /// Línea media de la entrada (r1) a la salida (r2).
    pub blade: Vec<BladePoint>,
    /// Fibras en el plano conforme. Vacío con nq ≤ 40: ahí el diseño es el
    /// álabe cilíndrico de [`Self::blade`].
    pub fibers: Vec<FiberCamber>,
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
    for index in 1..meridional.len() {
        let (r0, z0, arc0, m0, beta0, theta0) = {
            let previous = &points[index - 1];
            (
                previous.r,
                previous.z,
                previous.arc,
                previous.m,
                previous.beta,
                previous.theta,
            )
        };
        let (r, z) = meridional[index];
        let arc_step = (r - r0).hypot(z - z0);
        let mean_inverse_radius = 0.5 * (1.0 / r0 + 1.0 / r);
        let theta_step =
            0.5 * (1.0 / (r0 * beta0.tan()) + 1.0 / (r * betas[index].tan())) * arc_step;
        points.push(ConformalPoint {
            r,
            z,
            arc: arc0 + arc_step,
            m: m0 + mean_inverse_radius * arc_step,
            beta: betas[index],
            theta: theta0 + theta_step,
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
/// salida. No es la abscisa de β: esa sigue siendo r en el álabe cilíndrico y
/// el arco meridional en una fibra, y elegir m conforme, arco o r queda fuera.
///
/// Lineal entre los dos bordes. No es una página de Gülich: la tabla 14.3 fija
/// el nominal y el borde de salida en la mitad del metal; cómo se reparte por
/// el medio es decisión del motor, como el arco de β. Una Bézier queda para
/// después. Fuera de 0..1 la fracción se recorta, así que el espesor se queda
/// entre los dos extremos.
#[must_use]
pub fn chord_thickness(leading: f64, trailing: f64, fraction: f64) -> f64 {
    let chord = fraction.clamp(0.0, 1.0);
    leading + (trailing - leading) * chord
}

/// Pone [`chord_thickness`] en cada punto. La fracción es el desarrollo
/// acumulado partido por la longitud de la línea, el mismo tramo que
/// [`blade_length`].
fn assign_blade_thickness(points: &mut [BladePoint], leading: f64, trailing: f64) {
    let total = blade_length(points);
    let mut covered = 0.0;
    for index in 0..points.len() {
        if index > 0 {
            let radial = points[index].r - points[index - 1].r;
            let mean_radius = 0.5 * (points[index].r + points[index - 1].r);
            covered += radial.hypot(mean_radius * (points[index].theta - points[index - 1].theta));
        }
        let fraction = if total > 0.0 { covered / total } else { 0.0 };
        points[index].thickness = chord_thickness(leading, trailing, fraction);
    }
}

/// Como [`assign_blade_thickness`], con el desarrollo de [`conformal_length`].
fn assign_fiber_thickness(points: &mut [ConformalPoint], leading: f64, trailing: f64) {
    let total = conformal_length(points);
    let mut covered = 0.0;
    for index in 0..points.len() {
        if index > 0 {
            let meridional = (points[index].r - points[index - 1].r)
                .hypot(points[index].z - points[index - 1].z);
            let mean_radius = 0.5 * (points[index].r + points[index - 1].r);
            covered +=
                meridional.hypot(mean_radius * (points[index].theta - points[index - 1].theta));
        }
        let fraction = if total > 0.0 { covered / total } else { 0.0 };
        points[index].thickness = chord_thickness(leading, trailing, fraction);
    }
}

/// β a la fracción `fraction` (0 a 1) de r, en rad: la recta de `beta1` a
/// `beta2` más una desviación cúbica. La desviación es la Bézier con puntos de
/// control (0, 0), (1/3, d1), (2/3, d2) y (1, 0), con `bow_deg` = (d1, d2) en
/// grados. Como los controles en r están equiespaciados, r es lineal en el
/// parámetro y se evalúa directamente en la fracción. Sin desviación es la
/// recta de siempre. Un tramo plano en los bordes no entra aquí: se aplica
/// antes, con [`beta_hold_fraction`], para no torcer estas manijas.
pub fn beta_profile(beta1: f64, beta2: f64, bow_deg: (f64, f64), fraction: f64) -> f64 {
    let f = fraction;
    let (d1, d2) = (bow_deg.0.to_radians(), bow_deg.1.to_radians());
    let bow = 3.0 * (1.0 - f) * (1.0 - f) * f * d1 + 3.0 * (1.0 - f) * f * f * d2;
    beta1 + (beta2 - beta1) * f + bow
}

/// Fracción de la curva de β cuando hay un tramo plano en cada borde.
///
/// `hold` = (ataque, salida) es la fracción de la abscisa que ya usa el álabe
/// (r en el cilíndrico, arco meridional en una fibra) en la que β se queda en
/// el ángulo de ese borde. (0, 0) devuelve `fraction` y la curva no se mueve.
/// En el tramo del medio el arco cúbico sigue igual: el plano no se finge
/// moviendo las manijas. La unión puede tener un quiebro de β. No es una
/// página de Gülich. La abscisa misma (m conforme, arco o r) no se elige aquí.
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
    camber_line_shaped(radii, betas, cms, qth, (0.0, 0.0), (0.0, 0.0), steps)
}

/// Como [`camber_line`], con la desviación cúbica de β de [`beta_profile`]
/// (`bow_deg` en grados) y el tramo plano de [`beta_hold_fraction`]. Los
/// extremos y las anchuras no cambian. `hold` = (0, 0) es la curva de antes.
pub fn camber_line_shaped(
    (r1, r2): (f64, f64),
    (beta1, beta2): (f64, f64),
    (cm1, cm2): (f64, f64),
    qth: f64,
    bow_deg: (f64, f64),
    hold: (f64, f64),
    steps: usize,
) -> Vec<BladePoint> {
    let steps = steps.max(1);
    let mut points: Vec<BladePoint> = Vec::with_capacity(steps + 1);
    for index in 0..=steps {
        let fraction = index as f64 / steps as f64;
        let r = r1 + (r2 - r1) * fraction;
        let beta = beta_profile(beta1, beta2, bow_deg, beta_hold_fraction(fraction, hold));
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

/// Fibras de cubo, media y tapa. El cubo se omite si llega al eje: ahí el
/// plano conforme no está definido. La media es la del canal, el punto medio
/// entre las dos tapas, no la fibra que parte el área del ojo. Cada fibra
/// lleva su desviación de β: la suya o, sin ella, la de la media.
fn fiber_cambers(result: &DesignResult) -> Result<Vec<FiberCamber>, DesignError> {
    let channel = crate::meridian::meridional_model(result)?.channel();
    if channel.len() < 2 {
        return Err(DesignError::Input(
            "el meridiano no deja una fibra entre los dos bordes".to_string(),
        ));
    }
    let blades = f64::from(result.selection.blade_count);
    let spans = [
        (
            Fiber::Hub,
            result.inlet_hub.beta_b,
            result.outlet_hub.beta_b,
            result.inlet_hub.thickness,
            result.outlet_hub.thickness,
        ),
        (
            Fiber::Mean,
            result.inlet_mean.beta_b,
            result.outlet_mean.beta_b,
            result.inlet_mean.thickness,
            result.outlet_mean.thickness,
        ),
        (
            Fiber::Shroud,
            result.inlet_shroud.beta_b,
            result.outlet_shroud.beta_b,
            result.inlet_shroud.thickness,
            result.outlet_shroud.thickness,
        ),
    ];
    let mut fibers = Vec::with_capacity(spans.len());
    for (fiber, beta1, beta2, leading, trailing) in spans {
        let meridional: Vec<(f64, f64)> = channel
            .iter()
            .map(|station| {
                let [z_mm, r_mm] = match fiber {
                    Fiber::Hub => station.hub_point,
                    Fiber::Mean => [station.z, station.r],
                    Fiber::Shroud => station.shroud_point,
                };
                (r_mm / 1000.0, z_mm / 1000.0)
            })
            .collect();
        if meridional.iter().any(|(r, _)| *r <= CONFORMAL_MIN_RADIUS) {
            if fiber == Fiber::Hub {
                continue;
            }
            return Err(DesignError::Input(format!(
                "la fibra {} pasa por el eje y el plano conforme no está definido",
                fiber.name()
            )));
        }
        let mut arc = vec![0.0];
        for pair in meridional.windows(2) {
            let last = arc[arc.len() - 1];
            arc.push(last + (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1));
        }
        let total = arc[arc.len() - 1];
        if total <= 0.0 {
            return Err(DesignError::Input(format!(
                "la fibra {} no tiene desarrollo meridional",
                fiber.name()
            )));
        }
        let bow = match fiber {
            Fiber::Hub => result.selection.blade_bow_hub_deg,
            Fiber::Mean => result.selection.blade_bow_deg,
            Fiber::Shroud => result.selection.blade_bow_shroud_deg,
        };
        // El mismo tramo plano en las tres fibras. La abscisa sigue siendo el
        // arco meridional: elegir m conforme o r es otro hueco.
        let hold = result.selection.blade_hold;
        let betas: Vec<f64> = arc
            .iter()
            .map(|length| beta_profile(beta1, beta2, bow, beta_hold_fraction(length / total, hold)))
            .collect();
        let Some(mut points) = conformal_camber(&meridional, &betas) else {
            return Err(DesignError::Input(format!(
                "la fibra {} no admite el plano conforme: hace falta r > 0 y β entre 0° y 90°",
                fiber.name()
            )));
        };
        // e(0) es el metal que ya entró en τ a la entrada; e(1), el del borde
        // de salida. La cuerda es el desarrollo, no el arco con el que se
        // reparte β.
        assign_fiber_thickness(&mut points, leading, trailing);
        let wrap_angle = points.last().map_or(0.0, |point| point.theta);
        fibers.push(FiberCamber {
            fiber,
            length: conformal_length(&points),
            overlap: blades * wrap_angle / (2.0 * std::f64::consts::PI),
            wrap_angle,
            points,
        });
    }
    Ok(fibers)
}

/// Geometría del rodete y de la salida de la voluta de un diseño.
pub fn geometry(input: &DesignInput, result: &DesignResult) -> Result<Geometry, DesignError> {
    let registry = Registry::all();

    let beta1b = result.beta1b;
    let bow = result.selection.blade_bow_deg;
    let hold = result.selection.blade_hold;
    let mut blade = camber_line_shaped(
        (result.d1.si / 2.0, result.d2.si / 2.0),
        (beta1b, result.selection.beta2_deg.to_radians()),
        (result.selection.cm0, result.cm2.si),
        result.qth.si,
        bow,
        hold,
        blade_step_count(bow, hold),
    );
    // El álabe cilíndrico es una sola sección, la de la tapa: su β1 es el del
    // álabe 2D. Por encima de nq 40 esa línea no es el diseño; las tres fibras
    // llevan cada una su metal. La abscisa de β no se elige aquí.
    assign_blade_thickness(
        &mut blade,
        result.inlet_shroud.thickness,
        result.outlet_shroud.thickness,
    );
    let wrap = blade.last().map_or(0.0, |point| point.theta);
    // Por encima de nq 40 el álabe no es cilíndrico: cada fibra integra θ sobre
    // su curva del meridiano. Por debajo manda la línea de arriba.
    let fibers = if result.nq > crate::CYLINDRICAL_BLADE_MAX_NQ {
        fiber_cambers(result)?
    } else {
        Vec::new()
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
