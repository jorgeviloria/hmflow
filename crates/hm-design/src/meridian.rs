//! Corte meridional del rodete: tapas delantera y trasera y los dos bordes.
//!
//! En la edición por paredes, cada tapa es una Bézier de grado 4 con 5 puntos
//! (Gülich 2020, §7.2.2.1,
//! pp. 416-418, fig. 7.4, con el borde de ataque en el ojo). Ejes en mm: `z`
//! axial en el sentido del flujo, 0 en el borde de ataque, como mide Gülich
//! zE; `r` radial. Cada punto es `[z, r]`. Como la planta, es lo único que
//! leen el visor y la exportación.
//!
//! - P0 y P4, los extremos, los fija el 1D.
//! - P1 sale de P0 y P3 llega a P4 con un ángulo y una longitud propios (los
//!   brazos). El ángulo va desde +z hacia +r, en grados: 0° es axial, 90°
//!   radial; en P4 es el sentido de avance de la curva. No dependen de P2.
//! - P2 se mueve libre dentro del rectángulo que forman P0 y P4, para que la
//!   curva no se salga de él.
//!
//! En el diseño del motor los brazos son axial a la entrada y radial a la
//! salida y P2 está en la esquina: P1 y P3 quedan sobre las rectas a P2 y la
//! curvatura es nula en los extremos. Si se inclina un brazo ya no lo es.
//! El modo de línea central usa las Bézier automáticas como referencia y
//! reconstruye las paredes con desplazamientos del centro y áreas editables.

use hm_geometry::{Bezier, Curve, Point};

use crate::plan::{PlanCurve, csv_of, fingerprint_of};
use crate::{DesignError, DesignResult};

/// RDs = (0,6 a 0,8)·b1: el centro del intervalo. Gülich, ec. (7.2), p. 416.
pub const RDS_RATIO: f64 = 0.7;

/// zE = a·b1·nq^x para rodetes en voladizo (OHH). Gülich, ec. (7.2), p. 416,
/// y T7.8.9, p. 526.
pub const ZE_A: f64 = 0.75;
pub const ZE_X: f64 = -0.05;

/// Factor mínimo `z_e / r_ds` en rodetes radiales (`!tilted`) para que una
/// Bézier cuártica con curvatura nula en extremos alcance `min_radius ≈ 0.71·z_e`
/// dentro de la banda Gülich `0.65–0.80·b1` (ec. 7.2) sin aplastar el codo delantero.
pub const ZE_MIN_RDS_FACTOR: f64 = 1.24;

/// Límites del ángulo de un brazo, en grados: sin volver hacia atrás ni hacia
/// el eje.
pub const ANGLE_RANGE: (f64, f64) = (-90.0, 90.0);

/// Ángulo de inicio y final del diseño del motor, en grados (εDs = εTs = 0,
/// p. 417): axial a la entrada, radial a la salida.
pub const AUTO_START_ANGLE: f64 = 0.0;
pub const AUTO_END_ANGLE: f64 = 90.0;

/// Dónde puede estar un extremo del borde de ataque sobre su curva, como
/// fracción de su longitud desde la entrada: 0 es el plano de entrada.
pub const EDGE_FRACTION_RANGE: (f64, f64) = (0.0, 0.9);

/// Fracción automática mínima del borde de ataque en la tapa delantera para
/// rodetes radiales (evita que la nariz nazca al ras del filo libre `z = 0`
/// de la tapa, mejorando incidencia/cavitación y solidez CAD/fundición).
pub const AUTO_EDGE_SHROUD_MIN: f64 = 0.05;
/// Fracción automática máxima del borde de ataque en la tapa delantera para
/// rodetes radiales de bajo `nq` (transición de entrada al codo según Gülich
/// §7.2.2.1, evitando que el álabe cuelgue en el tramo axial muerto).
pub const AUTO_EDGE_SHROUD_MAX: f64 = 0.075;
/// Rango de `nq` en el que `auto_edge_shroud` transiciona suavemente desde
/// `AUTO_EDGE_SHROUD_MAX` (radial puro) hasta `AUTO_EDGE_SHROUD_MIN`.
pub const AUTO_EDGE_SHROUD_NQ_RANGE: (f64, f64) = (14.0, 40.0);

#[must_use]
pub fn auto_edge_shroud(nq: f64, tilted: bool) -> f64 {
    if tilted || !nq.is_finite() {
        return 0.0;
    }
    if nq >= AUTO_EDGE_SHROUD_NQ_RANGE.1 {
        return AUTO_EDGE_SHROUD_MIN;
    }
    let span = AUTO_EDGE_SHROUD_NQ_RANGE.1 - AUTO_EDGE_SHROUD_NQ_RANGE.0;
    let t = ((AUTO_EDGE_SHROUD_NQ_RANGE.1 - nq) / span).clamp(0.0, 1.0);
    AUTO_EDGE_SHROUD_MIN + (AUTO_EDGE_SHROUD_MAX - AUTO_EDGE_SHROUD_MIN) * t * t * (3.0 - 2.0 * t)
}

/// Longitud mínima de un brazo al arrastrarlo, en mm.
pub const MIN_ARM: f64 = 0.1;

/// Fracciones de la búsqueda de las longitudes del motor, sobre la distancia de
/// cada extremo a la esquina.
const SEARCH_FRACTIONS: (f64, f64) = (0.02, 0.98);

/// Cota de tolerancia para estar dentro del rectángulo de P2, en mm.
const RANGE_TOLERANCE: f64 = 1e-9;

/// Muestras de cada tapa.
const CURVE_POINTS: usize = 121;
/// Muestras para medir el radio mínimo, y para buscarlo, más rápido.
const RADIUS_SAMPLES: usize = 400;
const SEARCH_SAMPLES: usize = 120;

const MM: f64 = 1000.0;

/// Una de las dos tapas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wall {
    Shroud,
    Hub,
}

impl Wall {
    pub const ALL: [Self; 2] = [Self::Shroud, Self::Hub];

    /// Su nombre en el corte y en el CSV.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Shroud => "Tapa delantera",
            Self::Hub => "Tapa trasera",
        }
    }

    /// Su tabla en `[meridian]`.
    #[must_use]
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Shroud => "shroud",
            Self::Hub => "hub",
        }
    }
}

/// Lo editado de una tapa, en mm; `None` es lo del motor.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WallEdit {
    /// P2, `[z, r]`, dentro del rectángulo de los extremos.
    pub p2: Option<[f64; 2]>,
    /// Ángulo del brazo de inicio (P0→P1), en grados dentro de
    /// [`ANGLE_RANGE`].
    pub start_angle: Option<f64>,
    /// Longitud del brazo de inicio, en mm, mayor que 0.
    pub start_length: Option<f64>,
    /// Ángulo del brazo final (P3→P4), en grados dentro de [`ANGLE_RANGE`].
    pub end_angle: Option<f64>,
    /// Longitud del brazo final, en mm, mayor que 0.
    pub end_length: Option<f64>,
}

/// Lo editado del borde de ataque, una Bézier de 5 puntos de la tapa (P0) al
/// cubo (P4). Se mide en el marco de la cuerda, no en coordenadas del corte: el
/// eje es la cuerda de P0 a P4 y la normal, perpendicular a ella, positiva hacia
/// aguas arriba (en un borde radial, hacia −z). Así la curva sigue a los
/// extremos cuando se arrastran. Todo `None` es el borde automático: la Bézier
/// ajustada al borde que sigue el canal (cada línea de corriente corta el borde
/// a una fracción de pared interpolada entre la del cubo y la de la tapa).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EdgeEdit {
    /// P2 a lo largo de la cuerda, de 0 (en P0) a 1 (en P4). `None` es el del ajuste al borde que sigue el canal.
    pub p2_along: Option<f64>,
    /// P2 separado de la cuerda, en mm, con signo. `None` es 0.
    pub p2_offset: Option<f64>,
    /// Ángulo del brazo de inicio (P0→P1) con la cuerda, en grados dentro de
    /// [`ANGLE_RANGE`]; positivo gira hacia aguas arriba. `None` es el del
    /// ajuste al borde que sigue el canal.
    pub start_angle: Option<f64>,
    /// Longitud del brazo de inicio, en mm, mayor que 0. `None` es la del
    /// ajuste al borde que sigue el canal.
    pub start_length: Option<f64>,
    /// Ángulo del brazo final (P4→P3) con la cuerda vista desde P4, igual;
    /// `None` es el del ajuste al borde que sigue el canal.
    pub end_angle: Option<f64>,
    pub end_length: Option<f64>,
}

impl EdgeEdit {
    /// Sin nada editado: el borde automático, perpendicular a las dos paredes.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Nombre de la curva del recorte del cubo.
pub const CUT_NAME: &str = "Corte del cubo";

/// Cómo termina el recorte del cubo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CutMode {
    /// La cara del recorte baja hasta el eje: cubo cerrado.
    #[default]
    Closed,
    /// Agujero pasante para el eje, con avellanado y chaflán opcionales.
    Through,
}

/// El recorte del cubo editado. Es geometría mecánica: no entra en nada
/// hidráulico.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HubCutEdit {
    /// z de la cara del recorte, en mm. `None`: sin recorte.
    pub z: Option<f64>,
    pub mode: CutMode,
    /// Diámetro del agujero del eje, en mm (solo pasante).
    pub shaft_diameter: Option<f64>,
    /// Diámetro y profundidad del avellanado, en mm (solo pasante).
    pub counterbore_diameter: Option<f64>,
    pub counterbore_depth: Option<f64>,
    /// Chaflán a 45° del agujero, en mm (solo pasante).
    pub chamfer: Option<f64>,
}

impl HubCutEdit {
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.z.is_some()
    }
}

/// La forma del borde de ataque mientras no se edite su Bézier.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EdgeMode {
    /// Sigue el canal: cada línea de corriente lo corta en una fracción de
    /// pared interpolada entre la del cubo y la de la tapa.
    #[default]
    Channel,
    /// La recta entre sus dos extremos.
    Line,
}

/// Cómo se conserva la posición relativa de los extremos del borde de ataque.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EdgeExtent {
    /// Tapa y cubo se pueden posicionar por separado.
    #[default]
    Independent,
    /// Al mover un extremo, se conserva Δz = z_tapa − z_cubo.
    DeltaZ,
    /// Al mover un extremo, se conserva Δr = r_tapa − r_cubo.
    DeltaR,
}

impl EdgeExtent {
    pub const ALL: [Self; 3] = [Self::Independent, Self::DeltaZ, Self::DeltaR];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Independent => "Independiente",
            Self::DeltaZ => "Δz constante",
            Self::DeltaR => "Δr constante",
        }
    }

    #[must_use]
    pub const fn help(self) -> &'static str {
        match self {
            Self::Independent => "Los extremos en tapa y cubo se editan por separado.",
            Self::DeltaZ => {
                "Al mover un extremo, conserva Δz = z_tapa − z_cubo. Δz = 0 sitúa ambos en la misma coordenada axial."
            }
            Self::DeltaR => {
                "Al mover un extremo, conserva Δr = r_tapa − r_cubo. Δr = 0 sitúa ambos en el mismo radio."
            }
        }
    }

    const fn axis(self) -> Option<usize> {
        match self {
            Self::Independent => None,
            Self::DeltaZ => Some(0),
            Self::DeltaR => Some(1),
        }
    }
}

/// Desplazamiento de la línea central y factores del área bruta del canal.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CenterlineEdit {
    /// Desplazamiento [z, r] en mm a mitad del recorrido de referencia.
    pub offset: [f64; 2],
    /// Factores del área automática al 25, 50 y 75 % del recorrido.
    pub area_factors: [Option<f64>; 3],
}

/// Lo editado del corte.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MeridianEdits {
    /// Diámetro del cubo en el plano de entrada, dH, en mm: de 0 (el cubo
    /// arranca en el eje) a menos que d1. `None` es el que da el área del 1D.
    pub hub_diameter: Option<f64>,
    /// Longitud axial del rodete hasta la salida de la tapa delantera, zE, en mm (> 0).
    /// `None` usa `auto_z_e`.
    pub axial_length: Option<f64>,
    /// Posición del borde de ataque sobre la tapa delantera y sobre el cubo,
    /// como fracción de la longitud de cada curva desde el plano de entrada,
    /// dentro de [`EDGE_FRACTION_RANGE`]. En la tapa, `None` es 0 (el ojo); en
    /// el cubo, `None` es la fracción que iguala el momento estático S de las
    /// dos paredes (criterio S).
    pub edge_shroud: Option<f64>,
    pub edge_hub: Option<f64>,
    /// Relación entre los extremos del borde de ataque.
    pub edge_extent: EdgeExtent,
    /// Diferencia fija `tapa − cubo` sobre la coordenada elegida, en mm.
    /// Vacío: la diferencia de los extremos actuales.
    pub edge_extent_delta: Option<f64>,
    /// La forma automática del borde de ataque: la de los valores de `edge`
    /// que no se escriben.
    pub edge_mode: EdgeMode,
    /// El borde de ataque como Bézier de 5 puntos, de la tapa al cubo.
    pub edge: EdgeEdit,
    pub shroud: WallEdit,
    pub hub: WallEdit,
    pub centerline: Option<CenterlineEdit>,
    /// Recorte mecánico del cubo, sin efecto en el perfil hidráulico.
    pub hub_cut: HubCutEdit,
}

impl MeridianEdits {
    #[must_use]
    pub fn wall(&self, wall: Wall) -> &WallEdit {
        match wall {
            Wall::Shroud => &self.shroud,
            Wall::Hub => &self.hub,
        }
    }

    pub fn wall_mut(&mut self, wall: Wall) -> &mut WallEdit {
        match wall {
            Wall::Shroud => &mut self.shroud,
            Wall::Hub => &mut self.hub,
        }
    }
}

/// La forma usada de una tapa.
#[derive(Debug, Clone, PartialEq)]
pub struct WallShape {
    /// Los 5 puntos de la Bézier, de P0 a P4.
    pub points: [[f64; 2]; 5],
    /// Brazos usados: ángulos en grados y longitudes en mm.
    pub start_angle: f64,
    pub start_length: f64,
    pub end_angle: f64,
    pub end_length: f64,
    /// Longitudes del diseño del motor: las de la curva más suave. Los
    /// ángulos del motor son [`AUTO_START_ANGLE`] y [`AUTO_END_ANGLE`].
    pub auto_start_length: f64,
    pub auto_end_length: f64,
    /// Rectángulo de P2: esquinas `[z, r]` mínima y máxima, las de P0 y P4.
    pub p2_range: ([f64; 2], [f64; 2]),
    /// Radio de curvatura mínimo a lo largo de la tapa.
    pub min_radius: f64,
    /// Dónde está ese radio mínimo, o sea la curvatura máxima: `[z, r]`.
    pub max_curvature_at: [f64; 2],
}

/// El borde de ataque como Bézier de 5 puntos, con lo aplicado (en mm y grados).
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeShape {
    /// Los 5 puntos de la Bézier, de P0 (en la tapa) a P4 (en el cubo).
    pub points: [[f64; 2]; 5],
    /// Longitud de la cuerda de P0 a P4. Con 0 no hay marco: no se edita.
    pub chord: f64,
    /// P2 en el marco de la cuerda: a lo largo (0 a 1) y separado (mm).
    pub p2_along: f64,
    pub p2_offset: f64,
    pub start_angle: f64,
    pub start_length: f64,
    pub end_angle: f64,
    pub end_length: f64,
    /// Los valores automáticos: los del ajuste al borde que sigue el canal.
    pub auto: EdgeFit,
}

/// Los seis valores de la Bézier del borde en el marco de su cuerda (mm y
/// grados): lo que sale de ajustarla al borde que sigue el canal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeFit {
    pub p2_along: f64,
    pub p2_offset: f64,
    pub start_angle: f64,
    pub start_length: f64,
    pub end_angle: f64,
    pub end_length: f64,
}

/// El recorte del cubo usado: la cara en `z`, hasta `hub_radius` (el radio de
/// la tapa trasera en esa z), y el contorno `[z, r]` hacia el interior.
#[derive(Debug, Clone, PartialEq)]
pub struct HubCutShape {
    pub z: f64,
    pub hub_radius: f64,
    pub mode: CutMode,
    /// Radio del agujero del eje; 0 si el cubo es cerrado.
    pub shaft_radius: f64,
    pub points: Vec<[f64; 2]>,
}

/// Por qué el borde de ataque automático no iguala los momentos estáticos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeClamp {
    /// Con la fracción 0 el cubo ya tiene menos momento estático que la tapa.
    AtInlet,
    /// Igualarlos pide pasar del límite de [`EDGE_FRACTION_RANGE`].
    AtLimit,
}

/// Lo que dio el criterio S para el borde de ataque.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeAuto {
    /// La fracción del cubo salió del criterio S; `false` si estaba escrita.
    pub hub_auto: bool,
    /// Momento estático S = ∫ r ds, en mm², de la tapa delantera y del cubo,
    /// desde los extremos del borde usados hasta la salida.
    pub s_shroud: f64,
    pub s_hub: f64,
    /// `Some` si el criterio se quedó en un límite sin igualar los momentos.
    pub clamp: Option<EdgeClamp>,
}

/// Las cotas con que se construyó el corte, en mm.
#[derive(Debug, Clone, PartialEq)]
pub struct MeridianParams {
    /// Diámetro del cubo en el plano de entrada, dH: el editado o, si no, el que
    /// da el área del 1D con el borde radial, π·(d1² − d1i²)/4 = π·d1·b1.
    pub d1i: f64,
    /// El d1i del 1D, π·(d1² − d1i²)/4 = π·d1·b1: referencia de b1g, z_e y r_ds.
    pub auto_d1i: f64,
    /// Anchura del canal en la entrada del 1D, (d1 − d1i)/2: el b1 de Gülich.
    pub inlet_width: f64,
    /// Dónde está el borde de ataque sobre la tapa delantera y sobre el cubo,
    /// como fracción de la longitud de cada curva.
    pub edge_shroud: f64,
    /// Fracción automática calculada para la tapa delantera según `nq` y `tilted`.
    pub auto_edge_shroud: f64,
    pub edge_hub: f64,
    /// El criterio S del borde de ataque: si la fracción del cubo fue
    /// automática, los dos S y el límite alcanzado, si lo hubo.
    pub edge_auto: EdgeAuto,
    /// Los dos extremos del borde de ataque, `[z, r]`: el de la tapa y el del
    /// cubo.
    pub edge_points: [[f64; 2]; 2],
    /// La forma automática del borde de ataque.
    pub edge_mode: EdgeMode,
    /// Relación aplicada entre los extremos del borde de ataque.
    pub edge_extent: EdgeExtent,
    /// Diferencia aplicada `tapa − cubo` en mm, o `None` si son independientes.
    pub edge_extent_delta: Option<f64>,
    /// La Bézier del borde de ataque con lo aplicado.
    pub edge: EdgeShape,
    /// Inclinación resultante del borde con la radial, en grados: positiva si
    /// el cubo queda aguas abajo de la tapa.
    pub edge_angle: f64,
    /// Longitud del borde de ataque, de la tapa al cubo, medida sobre la curva.
    pub edge_length: f64,
    /// Área de entrada sobre la superficie real del borde, 2π·∫r ds a lo largo
    /// de la curva (π·(r_tapa + r_cubo)·longitud si es recta). Con el borde
    /// radial y el dH del 1D es la del 1D.
    pub edge_area: f64,
    /// Del borde de ataque al plano de salida de la tapa delantera, zE, en mm.
    pub z_e: f64,
    /// Longitud axial automática calculada por el motor (`(ZE_A·b1·nq^ZE_X).max(ZE_MIN_RDS_FACTOR·r_ds)`), en mm.
    pub auto_z_e: f64,
    /// Radio de la tapa delantera que recomienda Gülich, 0,7·b1 (ec. 7.2), de
    /// referencia: `auto_z_e` reserva al menos `ZE_MIN_RDS_FACTOR·r_ds` para alojar la banda 0,6–0,8·b1.
    pub r_ds: f64,
    pub shroud: WallShape,
    pub hub: WallShape,
    /// En este modo las Bézier de las paredes son la referencia automática.
    /// Las paredes efectivas y sus secciones emparejadas están en las curvas.
    pub centerline: Option<CenterlineEdit>,
    /// El recorte del cubo; `None` sin recorte.
    pub hub_cut: Option<HubCutShape>,
}

impl MeridianParams {
    #[must_use]
    pub fn wall(&self, wall: Wall) -> &WallShape {
        match wall {
            Wall::Shroud => &self.shroud,
            Wall::Hub => &self.hub,
        }
    }
}

/// El corte meridional completo.
#[derive(Debug, Clone, PartialEq)]
pub struct MeridionalModel {
    pub curves: Vec<PlanCurve>,
    pub params: MeridianParams,
}

/// Un punto de control movible: P1, P2 o P3 de una tapa, el extremo del borde
/// de ataque sobre ella, P1, P2 o P3 del propio borde o el punto del recorte
/// del cubo ([`CUT_CONTROL`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlPoint {
    pub wall: Wall,
    /// 1, 2 o 3 para P1, P2 y P3; 0 para el extremo del borde de ataque; 5, 6
    /// y 7 para P1, P2 y P3 de la Bézier del borde (con la tapa delantera, que
    /// no cuenta); 8 con la tapa trasera es el recorte del cubo.
    pub index: usize,
}

/// El punto de control reservado del recorte del cubo: solo se mueve en z y
/// no es una `Handle` de las tapas ni del borde.
pub const CUT_CONTROL: ControlPoint = ControlPoint {
    wall: Wall::Hub,
    index: 8,
};

/// Punto central de la distribución de áreas.
pub const CENTERLINE_CONTROL: ControlPoint = ControlPoint {
    wall: Wall::Shroud,
    index: 9,
};

/// Lo que se escribe al mover un punto de control.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Moved {
    /// P2 en `[z, r]`, dentro del rectángulo de los extremos.
    Point([f64; 2]),
    /// P1 o P3: ángulo en grados y longitud en mm del brazo.
    Arm { angle: f64, length: f64 },
    /// El extremo del borde de ataque: fracción de la longitud de la curva
    /// desde el plano de entrada, dentro de [`EDGE_FRACTION_RANGE`].
    Fraction(f64),
    /// Ambos extremos al mover uno con una diferencia axial o radial fija.
    EdgeExtent {
        shroud_fraction: f64,
        hub_fraction: f64,
        delta: f64,
    },
    /// P2 del borde de ataque en el marco de la cuerda: a lo largo (0 a 1) y
    /// separado de ella (mm, con signo).
    EdgePoint { along: f64, offset: f64 },
}

/// Un punto de control y, si es de un brazo, el brazo que lo une a su extremo.
#[derive(Debug, Clone, PartialEq)]
pub struct Handle {
    pub control: ControlPoint,
    pub at: [f64; 2],
    /// Del extremo al punto: de P0 a P1 y de P4 a P3. P2 no tiene.
    pub line: Option<([f64; 2], [f64; 2])>,
}

/// Extremos y tangentes de la descarga del canal. Coordenadas en mm y
/// ángulos medidos desde el eje axial.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeridianOutlet {
    pub hub: [f64; 2],
    pub shroud: [f64; 2],
    pub hub_angle_deg: f64,
    pub shroud_angle_deg: f64,
}

impl MeridianOutlet {
    #[must_use]
    pub fn width(self) -> f64 {
        (self.hub[0] - self.shroud[0]).hypot(self.shroud[1] - self.hub[1])
    }

    /// Inclinación del borde desde la axial que une tapa con cubo.
    #[must_use]
    pub fn edge_angle_deg(self) -> f64 {
        (self.shroud[1] - self.hub[1])
            .atan2(self.hub[0] - self.shroud[0])
            .to_degrees()
    }
}

impl MeridionalModel {
    #[must_use]
    pub fn outlet(&self) -> MeridianOutlet {
        MeridianOutlet {
            hub: self.params.hub.points[4],
            shroud: self.params.shroud.points[4],
            hub_angle_deg: self.params.hub.end_angle,
            shroud_angle_deg: self.params.shroud.end_angle,
        }
    }

    /// El punto arrastrable del recorte, `[z, hub_radius]`.
    #[must_use]
    pub fn cut_handle(&self) -> Option<[f64; 2]> {
        self.params
            .hub_cut
            .as_ref()
            .map(|cut| [cut.z, cut.hub_radius])
    }

    /// La curva con ese nombre.
    #[must_use]
    pub fn curve(&self, name: &str) -> Option<&PlanCurve> {
        self.curves.iter().find(|curve| curve.name == name)
    }

    /// La misma huella que la planta, sobre estas curvas.
    #[must_use]
    pub fn fingerprint(&self) -> u64 {
        fingerprint_of(&self.curves)
    }

    /// La huella en 16 dígitos hexadecimales.
    #[must_use]
    pub fn fingerprint_text(&self) -> String {
        format!("{:016x}", self.fingerprint())
    }

    /// Estaciones desde el ataque hasta la descarga. El punto medio de cada
    /// sección está en la línea media y la distancia entre paredes es la
    /// anchura b. El área geométrica es A = 2π·r·b (Gülich, p. 417).
    #[must_use]
    pub fn channel(&self) -> Vec<ChannelStation> {
        // Solo el canal a partir del borde de ataque: las curvas siguen aguas
        // arriba de él.
        let mut stations = self.channel_from(self.params.edge_shroud, self.params.edge_hub);
        // Con el borde curvo, la primera estación es el borde mismo: su área es
        // la de la superficie, 2π·∫r ds sobre la curva, no la de la cuerda. Con
        // el borde recto son la misma y no se toca.
        let curved = self
            .curve("Borde de ataque")
            .is_some_and(|edge| edge.points.len() > 2);
        if let (true, Some(first)) = (curved, stations.first_mut()) {
            first.area = self.params.edge_area;
        }
        stations
    }

    /// Coordenadas de la superficie media del álabe sobre el canal.
    #[must_use]
    pub fn blade_meridian(&self) -> BladeMeridian<'_> {
        let edge = self
            .curve("Borde de ataque")
            .map_or(&[][..], |line| line.points.as_slice());
        let front = self
            .curve("Tapa delantera")
            .map_or(&[][..], |line| line.points.as_slice());
        let rear = self
            .curve("Tapa trasera")
            .map_or(&[][..], |line| line.points.as_slice());
        let upstream_shroud = cut_until(front, self.params.edge_shroud);
        let upstream_hub = cut_until(rear, self.params.edge_hub);
        let outlet_tangents = [end_tangent(rear), end_tangent(front)];
        BladeMeridian {
            stations: self.channel(),
            edge,
            edge_lengths: cumulative(edge),
            upstream_shroud,
            upstream_hub,
            outlet_tangents,
        }
    }

    /// Lo mismo que [`Self::channel`] pero a partir de esas fracciones de la
    /// longitud de la tapa delantera y del cubo. Con (0, 0) es el canal entero,
    /// desde el plano de entrada, donde arrancan las dos curvas.
    /// En edición por paredes se emparejan fracciones iguales de arco. En
    /// edición por línea central se usan las secciones de la ley de áreas.
    #[must_use]
    pub fn channel_from(&self, shroud: f64, hub: f64) -> Vec<ChannelStation> {
        let (Some(front), Some(rear)) = (self.curve("Tapa delantera"), self.curve("Tapa trasera"))
        else {
            return Vec::new();
        };
        if self.params.centerline.is_some() {
            // Tras un ataque desplazado, el punto inicial de cada pared se
            // toma en su fracción de arco y se empareja hasta la descarga.
            let sections =
                paired_wall_from(&front.points, shroud).zip(paired_wall_from(&rear.points, hub));
            return channel_stations(sections);
        }
        let front = cut_from(&front.points, shroud);
        let rear = cut_from(&rear.points, hub);
        quasi_orthogonal_stations(&front, &rear)
    }

    /// Los seis puntos de control movibles: P1, P2 y P3 de cada tapa.
    #[must_use]
    pub fn handles(&self) -> Vec<Handle> {
        if self.params.centerline.is_some() {
            return Vec::new();
        }
        let mut handles = Vec::with_capacity(6);
        for wall in Wall::ALL {
            let points = self.params.wall(wall).points;
            for index in 1..=3 {
                let line = match index {
                    1 => Some((points[0], points[1])),
                    3 => Some((points[4], points[3])),
                    _ => None,
                };
                handles.push(Handle {
                    control: ControlPoint { wall, index },
                    at: points[index],
                    line,
                });
            }
        }
        handles
    }

    #[must_use]
    pub fn centerline_handle(&self) -> Option<Handle> {
        self.params.centerline?;
        let middle = (CURVE_POINTS - 1) / 2;
        let shroud = self.curve(Wall::Shroud.name())?.points.get(middle)?;
        let hub = self.curve(Wall::Hub.name())?.points.get(middle)?;
        Some(Handle {
            control: CENTERLINE_CONTROL,
            at: std::array::from_fn(|axis| (shroud[axis] + hub[axis]) / 2.0),
            line: None,
        })
    }

    /// Los puntos movibles del borde de ataque: sus dos extremos, sobre la tapa
    /// y sobre el cubo, y P1, P2 y P3 de su Bézier (P1 y P3 con el brazo que los
    /// une a su extremo). Sin cuerda (extremos juntos) no hay marco y no hay
    /// puntos interiores.
    #[must_use]
    pub fn edge_handles(&self) -> Vec<Handle> {
        let ends = self.params.edge_points;
        let mut handles: Vec<Handle> = Wall::ALL
            .iter()
            .zip(ends)
            .map(|(wall, at)| Handle {
                control: ControlPoint {
                    wall: *wall,
                    index: 0,
                },
                at,
                line: None,
            })
            .collect();
        let edge = &self.params.edge;
        if edge.chord >= RANGE_TOLERANCE {
            for (index, point) in [(5, 1), (6, 2), (7, 3)] {
                let arm = match index {
                    5 => Some((edge.points[0], edge.points[1])),
                    7 => Some((edge.points[4], edge.points[3])),
                    _ => None,
                };
                handles.push(Handle {
                    control: ControlPoint {
                        wall: Wall::Shroud,
                        index,
                    },
                    at: edge.points[point],
                    line: arm,
                });
            }
        }
        handles
    }

    /// Dónde está un punto de control, sea de una Bézier o del borde.
    #[must_use]
    pub fn control_position(&self, control: ControlPoint) -> Option<[f64; 2]> {
        if control == CUT_CONTROL {
            return self.cut_handle();
        }
        self.handles()
            .into_iter()
            .chain(self.edge_handles())
            .chain(self.centerline_handle())
            .find(|handle| handle.control == control)
            .map(|handle| handle.at)
    }

    /// Lo que se escribe si el punto de control se lleva a `pointer`: P2 va
    /// donde esté el puntero, recortado a su rectángulo; P1 y P3, al ángulo y
    /// la distancia del puntero a su extremo, recortados a [`ANGLE_RANGE`] y
    /// [`MIN_ARM`].
    #[must_use]
    pub fn moved(&self, control: ControlPoint, pointer: [f64; 2]) -> Moved {
        if control == CENTERLINE_CONTROL
            && let (Some(edit), Some(handle)) = (self.params.centerline, self.centerline_handle())
        {
            return Moved::Point(std::array::from_fn(|axis| {
                edit.offset[axis] + pointer[axis] - handle.at[axis]
            }));
        }
        let shape = self.params.wall(control.wall);
        if control.index == 0 {
            let line = self
                .curve(control.wall.name())
                .map_or(&[][..], |curve| &curve.points[..]);
            let fraction =
                arc_fraction(line, pointer).clamp(EDGE_FRACTION_RANGE.0, EDGE_FRACTION_RANGE.1);
            if let Some(axis) = self.params.edge_extent.axis() {
                return self
                    .moved_edge_extent(control.wall, fraction, axis)
                    .unwrap_or(Moved::EdgeExtent {
                        shroud_fraction: self.params.edge_shroud,
                        hub_fraction: self.params.edge_hub,
                        delta: self.params.edge_extent_delta.unwrap_or(0.0),
                    });
            }
            return Moved::Fraction(fraction);
        }
        if control.index >= 5 {
            let edge = &self.params.edge;
            let Some((u, n)) = edge_frame(edge.points[0], edge.points[4]) else {
                return Moved::EdgePoint {
                    along: 0.5,
                    offset: 0.0,
                };
            };
            let rounded = |value: f64, scale: f64| (value * scale).round() / scale;
            let relative = |origin: [f64; 2]| {
                let v = [pointer[0] - origin[0], pointer[1] - origin[1]];
                (v[0] * u[0] + v[1] * u[1], v[0] * n[0] + v[1] * n[1])
            };
            let wanted = match control.index {
                5 | 7 => {
                    // P1 se mide desde P0 a lo largo de la cuerda; P3, desde P4
                    // hacia P0.
                    let (origin, sign) = if control.index == 5 {
                        (edge.points[0], 1.0)
                    } else {
                        (edge.points[4], -1.0)
                    };
                    let (along, across) = relative(origin);
                    Moved::Arm {
                        angle: rounded(
                            across
                                .atan2(sign * along)
                                .to_degrees()
                                .clamp(ANGLE_RANGE.0, ANGLE_RANGE.1),
                            10.0,
                        ),
                        length: rounded(along.hypot(across).max(MIN_ARM), 100.0),
                    }
                }
                _ => {
                    let (along, across) = relative(edge.points[0]);
                    Moved::EdgePoint {
                        along: rounded((along / edge.chord).clamp(0.0, 1.0), 1000.0),
                        offset: rounded(across, 100.0),
                    }
                }
            };
            return self.limit_to_channel(control.index, wanted);
        }
        let (from, sign) = match control.index {
            1 => (shape.points[0], 1.0),
            3 => (shape.points[4], -1.0),
            _ => {
                let (low, high) = shape.p2_range;
                // La interfaz escribe el punto con 0,01 mm: se ajusta a esa
                // rejilla hacia dentro del rectángulo, para que el redondeo
                // del texto no lo saque (41,646 → «41,65» sería inválido).
                let inward = |axis: usize| {
                    let (lo, hi) = (
                        (low[axis] * 100.0).ceil() / 100.0,
                        (high[axis] * 100.0).floor() / 100.0,
                    );
                    let value =
                        (pointer[axis].clamp(low[axis], high[axis]) * 100.0).round() / 100.0;
                    if lo <= hi {
                        value.clamp(lo, hi)
                    } else {
                        pointer[axis].clamp(low[axis], high[axis])
                    }
                };
                return Moved::Point([inward(0), inward(1)]);
            }
        };
        // P1 está a +brazo desde P0; P3, a −brazo desde P4 (se avanza hacia P4).
        let (dz, dr) = (sign * (pointer[0] - from[0]), sign * (pointer[1] - from[1]));
        Moved::Arm {
            angle: dr
                .atan2(dz)
                .to_degrees()
                .clamp(ANGLE_RANGE.0, ANGLE_RANGE.1),
            length: dz.hypot(dr).max(MIN_ARM),
        }
    }

    fn moved_edge_extent(&self, wall: Wall, wanted: f64, axis: usize) -> Option<Moved> {
        let shroud = &self.curve(Wall::Shroud.name())?.points;
        let hub = &self.curve(Wall::Hub.name())?.points;
        let delta = self.params.edge_extent_delta?;
        let shroud_range = coordinate_range(shroud, axis)?;
        let hub_range = coordinate_range(hub, axis)?;
        let (shroud_fraction, hub_fraction) = match wall {
            Wall::Shroud => {
                let feasible = (
                    shroud_range.0.max(hub_range.0 + delta),
                    shroud_range.1.min(hub_range.1 + delta),
                );
                if feasible.0 > feasible.1 {
                    return None;
                }
                let wanted_coordinate = point_at_fraction(shroud, wanted)?[axis];
                let coordinate = wanted_coordinate.clamp(feasible.0, feasible.1);
                (
                    fraction_at_coordinate(shroud, axis, coordinate, wanted)?,
                    fraction_at_coordinate(hub, axis, coordinate - delta, self.params.edge_hub)?,
                )
            }
            Wall::Hub => {
                let feasible = (
                    hub_range.0.max(shroud_range.0 - delta),
                    hub_range.1.min(shroud_range.1 - delta),
                );
                if feasible.0 > feasible.1 {
                    return None;
                }
                let wanted_coordinate = point_at_fraction(hub, wanted)?[axis];
                let coordinate = wanted_coordinate.clamp(feasible.0, feasible.1);
                (
                    fraction_at_coordinate(
                        shroud,
                        axis,
                        coordinate + delta,
                        self.params.edge_shroud,
                    )?,
                    fraction_at_coordinate(hub, axis, coordinate, wanted)?,
                )
            }
        };
        Some(Moved::EdgeExtent {
            shroud_fraction,
            hub_fraction,
            delta,
        })
    }

    /// El contorno del canal para decidir si el borde de ataque cabe: la tapa
    /// delantera, el cubo al revés, y ambas prolongadas aguas arriba, donde el
    /// borde puede entrar (su desvío positivo va hacia allí).
    fn channel_outline(&self) -> Option<Vec<[f64; 2]>> {
        let shroud = &self.curve(Wall::Shroud.name())?.points;
        let hub = &self.curve(Wall::Hub.name())?.points;
        let (shroud_start, hub_start) = (*shroud.first()?, *hub.first()?);
        let mut outline = vec![[shroud_start[0] - UPSTREAM_EXTENSION_MM, shroud_start[1]]];
        outline.extend(shroud.iter().copied());
        outline.extend(hub.iter().rev().copied());
        outline.push([hub_start[0] - UPSTREAM_EXTENSION_MM, hub_start[1]]);
        Some(outline)
    }

    /// Si los puntos del borde de ataque, salvo sus dos extremos (que están
    /// sobre las tapas), quedan dentro del canal. Una décima de rebase se
    /// perdona: el apoyo en la curva y el redondeo de las cajas.
    #[must_use]
    pub fn edge_inside_channel(&self, points: &[[f64; 2]; 5]) -> bool {
        let Some(outline) = self.channel_outline() else {
            return true;
        };
        let Ok(samples) = sample(points) else {
            return true;
        };
        let inner = &samples[1..samples.len() - 1];
        inner.iter().all(|point| {
            point_in_polygon(&outline, *point)
                || distance_to_closed_line(&outline, *point) <= CHANNEL_TOLERANCE_MM
        })
    }

    /// El borde con `moved` aplicado al punto `index` (5, 6 o 7), si cabe en el
    /// canal. Un valor que no se puede construir no cabe.
    fn edge_fits(&self, index: usize, moved: Moved) -> bool {
        let edge = &self.params.edge;
        let mut edit = EdgeEdit {
            p2_along: Some(edge.p2_along),
            p2_offset: Some(edge.p2_offset),
            start_angle: Some(edge.start_angle),
            start_length: Some(edge.start_length),
            end_angle: Some(edge.end_angle),
            end_length: Some(edge.end_length),
        };
        match (index, moved) {
            (5, Moved::Arm { angle, length }) => {
                edit.start_angle = Some(angle);
                edit.start_length = Some(length);
            }
            (7, Moved::Arm { angle, length }) => {
                edit.end_angle = Some(angle);
                edit.end_length = Some(length);
            }
            (6, Moved::EdgePoint { along, offset }) => {
                edit.p2_along = Some(along);
                edit.p2_offset = Some(offset);
            }
            _ => return true,
        }
        // Todo está escrito en `edit`: los valores automáticos no se usan.
        edge_shape(edge.points[0], edge.points[4], &edit, &edge.auto)
            .is_ok_and(|shape| self.edge_inside_channel(&shape.points))
    }

    /// Lleva `wanted` hasta el último valor que deja el borde dentro del canal,
    /// buscándolo por bisección entre el valor actual y el pedido. Si el borde
    /// actual ya sale del canal no hay a dónde volver, y no se recorta: un
    /// archivo guardado así se puede seguir arrastrando.
    fn limit_to_channel(&self, index: usize, wanted: Moved) -> Moved {
        let edge = &self.params.edge;
        let current = match index {
            5 => Moved::Arm {
                angle: edge.start_angle,
                length: edge.start_length,
            },
            7 => Moved::Arm {
                angle: edge.end_angle,
                length: edge.end_length,
            },
            _ => Moved::EdgePoint {
                along: edge.p2_along,
                offset: edge.p2_offset,
            },
        };
        if self.edge_fits(index, wanted) || !self.edge_fits(index, current) {
            return wanted;
        }
        let (mut inside, mut outside) = (0.0, 1.0);
        for _ in 0..24 {
            let middle = 0.5 * (inside + outside);
            if self.edge_fits(index, blend(current, wanted, middle)) {
                inside = middle;
            } else {
                outside = middle;
            }
        }
        let limited = rounded_move(blend(current, wanted, inside));
        if self.edge_fits(index, limited) {
            limited
        } else {
            current
        }
    }

    /// El ángulo del brazo de P1 (`index` 5) o de P3 (7), con la cuerda y en
    /// grados con una décima, con que sale perpendicular a su pared, hacia el
    /// canal. `None` para otro punto, o sin cuerda.
    #[must_use]
    pub fn perpendicular_angle(&self, index: usize) -> Option<f64> {
        let edge = &self.params.edge;
        let (wall, end, other, sign) = match index {
            5 => (Wall::Shroud, edge.points[0], edge.points[4], 1.0),
            7 => (Wall::Hub, edge.points[4], edge.points[0], -1.0),
            _ => return None,
        };
        perpendicular_arm_angle(&self.curve(wall.name())?.points, end, other, sign)
    }

    /// Avisos del corte: el borde de ataque automático que se queda en un
    /// límite sin igualar los momentos estáticos (`HM-DES-051`, informativo).
    #[must_use]
    pub fn diagnostics(&self) -> Vec<hm_core::Diagnostic> {
        let auto = &self.params.edge_auto;
        let Some(clamp) = auto.clamp else {
            return Vec::new();
        };
        let hint = match clamp {
            EdgeClamp::AtInlet => format!(
                "Con el borde del cubo en el plano de entrada, S cubo = {:.0} mm² ya queda por debajo de S tapa = {:.0} mm². Mueve el borde de la tapa aguas abajo o abre el cubo.",
                auto.s_hub, auto.s_shroud
            ),
            EdgeClamp::AtLimit => format!(
                "Igualar S pide pasar del {:.0} % del cubo: S cubo = {:.0} mm² frente a S tapa = {:.0} mm². Acerca el borde de la tapa al ojo o cierra el cubo.",
                EDGE_FRACTION_RANGE.1 * 100.0,
                auto.s_hub,
                auto.s_shroud
            ),
        };
        vec![
            hm_core::Diagnostic::info(
                "HM-DES-051",
                "El borde de ataque automático no iguala el momento estático de cubo y tapa: se queda en el límite.",
            )
            .with_hint(hint),
        ]
    }

    /// CSV para exportar, con columnas `z_mm,r_mm`.
    #[must_use]
    pub fn to_csv(&self) -> String {
        csv_of(&self.curves, "meridiano", ["z_mm", "r_mm"])
    }
}

/// Corte meridional del diseño del motor.
pub fn meridional_model(result: &DesignResult) -> Result<MeridionalModel, DesignError> {
    meridional_model_with(result, &MeridianEdits::default())
}

/// Corte meridional con lo editado.
///
/// Diseño del motor: P2 en la esquina de las tangentes extremas, axial a la
/// entrada y radial a la salida (εDs = εTs = 0, p. 417), y las longitudes de
/// los brazos que hacen cada tapa lo más suave posible (mayor radio mínimo).
/// Gülich pide RDs = 0,6 a 0,8·b1 (p. 416), pero con zE de la ec. (7.2) un
/// giro de 90° de ese radio a menudo no cabe; la p. 417 admite radios
/// menores en bombas pequeñas. Es elección de hmflow.
///
/// Errores: el área de entrada no cabe en el ojo, un ángulo fuera de ±90° o
/// una longitud no positiva, un P2 que no es finito o que sale del rectángulo
/// de los extremos, tapas que se cruzan o un cubo que toca el eje.
pub fn meridional_model_with(
    result: &DesignResult,
    edits: &MeridianEdits,
) -> Result<MeridionalModel, DesignError> {
    let d1 = result.d1.si * MM;
    let b1 = result.b1.si * MM;
    let r1 = d1 / 2.0;
    // Sin radio de cubo escrito los dos extremos coinciden y el dibujo sigue
    // a D2, también si alguien cambia el diámetro sobre el resultado. Con
    // radios distintos el borde deja de ser un cilindro: la tapa queda en el
    // radio que cerró el triángulo y el cubo en el suyo.
    let tilted = (result.outlet_hub.radius - result.outlet_shroud.radius).abs() > 1.0e-12;
    let r_shroud = if tilted {
        result.outlet_shroud.radius * MM
    } else {
        result.d2.si * MM / 2.0
    };
    let r_hub = if tilted {
        result.outlet_hub.radius * MM
    } else {
        r_shroud
    };
    let b2 = result.b2.si * MM;

    let hub_squared = d1 * d1 - 4.0 * d1 * b1;
    if !hub_squared.is_finite() || hub_squared <= 0.0 {
        return Err(DesignError::Input(format!(
            "el área de entrada π·d1·b1 no cabe en el ojo: b1 = {b1:.2} mm es al menos d1/4 = {:.2} mm",
            d1 / 4.0
        )));
    }
    // En diseños 1D automáticos (`choose_inlet` excluye el cubo), `auto_d1i`
    // coincide con `2 * result.inlet_hub.radius` (el diámetro mecánico del cubo).
    let auto_d1i = hub_squared.sqrt();
    let inlet_width = (d1 - auto_d1i) / 2.0;
    // El perfil es el de las fórmulas: sin dH escrito, el del 1D. Llevar el
    // cubo al eje es geometría mecánica y se hace encima, con los segmentos.
    let d1i = edits.hub_diameter.unwrap_or(auto_d1i);
    if !(d1i.is_finite() && d1i >= 0.0 && d1i < d1) {
        return Err(DesignError::Input(format!(
            "meridiano: el diámetro del cubo dH vale {d1i} mm y tiene que estar entre 0 y d1 = {d1:.2} mm"
        )));
    }
    let fraction = |value: Option<f64>, what: &str| {
        let value = value.unwrap_or(0.0);
        if value.is_finite() && (EDGE_FRACTION_RANGE.0..=EDGE_FRACTION_RANGE.1).contains(&value) {
            Ok(value)
        } else {
            Err(DesignError::Input(format!(
                "meridiano: la posición del borde de ataque {what} vale {value} y tiene que estar entre {} y {}",
                EDGE_FRACTION_RANGE.0, EDGE_FRACTION_RANGE.1
            )))
        }
    };
    let auto_shroud_edge = auto_edge_shroud(result.nq, tilted);
    let edge_shroud = match edits.edge_shroud {
        Some(value) => fraction(Some(value), "sobre la tapa delantera")?,
        None => auto_shroud_edge,
    };
    let written_hub = edits
        .edge_hub
        .map(|value| fraction(Some(value), "sobre el cubo"))
        .transpose()?;
    if edits
        .edge_extent_delta
        .is_some_and(|delta| !delta.is_finite())
    {
        return Err(DesignError::Input(
            "meridiano: la diferencia del borde de ataque tiene que ser finita".to_string(),
        ));
    }
    if edits.edge_extent == EdgeExtent::Independent && edits.edge_extent_delta.is_some() {
        return Err(DesignError::Input(
            "meridiano: la diferencia del borde de ataque solo se usa con Δz o Δr constantes"
                .to_string(),
        ));
    }
    let r_ds = RDS_RATIO * inlet_width;
    let base_z_e = ZE_A * inlet_width * result.nq.powf(ZE_X);
    let auto_z_e = if tilted {
        base_z_e
    } else {
        base_z_e.max(ZE_MIN_RDS_FACTOR * r_ds)
    };
    let z_e = edits.axial_length.unwrap_or(auto_z_e);
    if !(z_e.is_finite() && z_e > 0.0) {
        return Err(DesignError::Input(format!(
            "meridiano: la longitud axial zE vale {z_e} mm y tiene que ser mayor que 0"
        )));
    }

    let shroud_ends = ([0.0, r1], [z_e, r_shroud]);
    let delta_r = r_shroud - r_hub;
    if delta_r > b2 {
        return Err(DesignError::Input(format!(
            "meridiano: b2 = {b2:.1} mm no llega al borde oblicuo, que salta {delta_r:.1} mm en r"
        )));
    }
    // b2 es el ancho sobre el borde: la proyección axial que queda tras el
    // salto radial. En el radial coincide con b2.
    let dz = (b2 * b2 - delta_r * delta_r).sqrt();
    let hub_ends = ([0.0, d1i / 2.0], [z_e + dz, r_hub]);
    let shroud_corner = [z_e, r1];
    let hub_corner = [z_e + dz, d1i / 2.0];
    // Con el borde de salida oblicuo, la línea de corriente llega inclinada:
    // 90° es radial y 90° − εs la inclinación semiaxial de Gülich ec. (7.12).
    let auto_end = if tilted {
        90.0 - crate::semi_axial_outlet_angle_deg(result.nq)
    } else {
        AUTO_END_ANGLE
    };

    let automatic = WallEdit::default();
    let (shroud_edit, hub_edit) = if edits.centerline.is_some() {
        (&automatic, &automatic)
    } else {
        (&edits.shroud, &edits.hub)
    };
    let shroud_fractions = smoothest_fractions(shroud_ends, shroud_corner)?;
    let shroud = wall_shape_with_fractions(
        Wall::Shroud,
        shroud_ends,
        shroud_corner,
        auto_end,
        shroud_edit,
        shroud_fractions,
    )?;
    // El acoplamiento Hub↔Shroud optimiza sobre la tapa delantera automática
    // (sin editar) para preservar la independencia de ediciones manuales de tapa.
    let auto_shroud_pts = arm_points(
        shroud_ends,
        shroud_corner,
        (
            AUTO_START_ANGLE,
            shroud_fractions.0 * distance_2d(shroud_ends.0, shroud_corner),
        ),
        (
            auto_end,
            shroud_fractions.1 * distance_2d(shroud_ends.1, shroud_corner),
        ),
    );
    let auto_front_coarse = sample_count(&auto_shroud_pts, COUPLED_SAMPLES)?;
    let hub_fractions = coupled_hub_fractions(&auto_front_coarse, hub_ends, hub_corner, auto_end)?;
    let hub = wall_shape_with_fractions(
        Wall::Hub,
        hub_ends,
        hub_corner,
        auto_end,
        hub_edit,
        hub_fractions,
    )?;

    let front = sample(&shroud.points)?;
    let rear = sample(&hub.points)?;
    let (front, rear) = if let Some(edit) = edits.centerline {
        centerline_walls(&front, &rear, edit)?
    } else {
        (front, rear)
    };
    // Con dH = 0 el cubo va sobre el eje: se admite hasta el redondeo.
    if rear.iter().any(|point| point[1] < -RANGE_TOLERANCE) {
        return Err(DesignError::Input(
            "meridiano: la tapa trasera cruza el eje".to_string(),
        ));
    }
    if crosses(&front, &rear) {
        return Err(DesignError::Input(
            "meridiano: las tapas delantera y trasera se cruzan".to_string(),
        ));
    }

    // El borde de ataque se apoya sobre las dos curvas, que siguen aguas arriba.
    let on_curve = |line: &[[f64; 2]], fraction: f64| {
        let lengths = cumulative(line);
        at_length(line, &lengths, fraction * lengths[lengths.len() - 1])
    };
    // Borde de ataque: la tapa en su fracción (0 es el ojo) y el cubo donde su
    // momento estático iguala al de la tapa, salvo que esté escrito.
    let (initial_hub, initial_edge_auto) =
        edge_hub_fraction(&front, &rear, edge_shroud, written_hub);
    let shroud_point = on_curve(&front, edge_shroud);
    let initial_hub_point = on_curve(&rear, initial_hub);
    let edge_extent_delta = if let Some(axis) = edits.edge_extent.axis() {
        let delta = edits
            .edge_extent_delta
            .unwrap_or(shroud_point[axis] - initial_hub_point[axis]);
        let hub_fraction = if edits.edge_extent_delta.is_some() {
            let target = shroud_point[axis] - delta;
            fraction_at_coordinate(&rear, axis, target, initial_hub).ok_or_else(|| {
                DesignError::Input(format!(
                    "meridiano: no se puede mantener Δ{} = {delta:.2} mm entre tapa y cubo dentro de la curva",
                    if axis == 0 { "z" } else { "r" }
                ))
            })?
        } else {
            initial_hub
        };
        Some((hub_fraction, delta))
    } else {
        None
    };
    let edge_hub = edge_extent_delta.map_or(initial_hub, |(hub, _)| hub);
    let edge_auto = if edge_extent_delta.is_some() {
        edge_hub_fraction(&front, &rear, edge_shroud, Some(edge_hub)).1
    } else {
        initial_edge_auto
    };
    let edge_points = [shroud_point, on_curve(&rear, edge_hub)];
    let (shroud_edge, hub_edge) = (edge_points[0], edge_points[1]);
    // Sin nada escrito, la Bézier es el ajuste al borde que sigue el canal.
    let automatic = match edits.edge_mode {
        EdgeMode::Channel => channel_edge(&front, &rear, edge_shroud, edge_hub, CURVE_POINTS),
        EdgeMode::Line => (0..CURVE_POINTS)
            .map(|k| {
                let t = k as f64 / (CURVE_POINTS - 1) as f64;
                [
                    shroud_edge[0] + t * (hub_edge[0] - shroud_edge[0]),
                    shroud_edge[1] + t * (hub_edge[1] - shroud_edge[1]),
                ]
            })
            .collect(),
    };
    let fit = fit_edge(shroud_edge, hub_edge, &automatic);
    let edge = edge_shape(shroud_edge, hub_edge, &edits.edge, &fit)?;
    let edge_angle = (hub_edge[0] - shroud_edge[0])
        .atan2(shroud_edge[1] - hub_edge[1])
        .to_degrees();
    // Sin cuerda (extremos coincidentes): los dos puntos. Si no, la Bézier de 5
    // puntos muestreada, editada o automática.
    let edge_line = if edge.chord < RANGE_TOLERANCE {
        edge_points.to_vec()
    } else {
        sample(&edge.points)?
    };
    let edge_length = cumulative(&edge_line)[edge_line.len() - 1];
    let edge_area = edge_line
        .windows(2)
        .map(|pair| {
            std::f64::consts::PI
                * (pair[0][1] + pair[1][1])
                * (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1])
        })
        .sum();

    // El recorte es mecánico: se calcula aparte y no vuelve a lo hidráulico.
    let hub_cut = hub_cut_shape(&rear, edge_points[1][0], &edits.hub_cut)?;

    let mut curves = vec![
        PlanCurve {
            name: Wall::Shroud.name().to_string(),
            points: front,
        },
        PlanCurve {
            name: Wall::Hub.name().to_string(),
            points: rear,
        },
        PlanCurve {
            name: "Borde de ataque".to_string(),
            points: edge_line,
        },
        PlanCurve {
            name: "Borde de salida".to_string(),
            points: vec![hub_ends.1, shroud_ends.1],
        },
    ];
    if let Some(cut) = &hub_cut {
        curves.push(PlanCurve {
            name: CUT_NAME.to_string(),
            points: cut.points.clone(),
        });
    }
    Ok(MeridionalModel {
        curves,
        params: MeridianParams {
            d1i,
            auto_d1i,
            inlet_width,
            edge_shroud,
            auto_edge_shroud: auto_shroud_edge,
            edge_hub,
            edge_auto,
            edge_points,
            edge_mode: edits.edge_mode,
            edge_extent: edits.edge_extent,
            edge_extent_delta: edge_extent_delta.map(|(_, delta)| delta),
            edge,
            edge_angle,
            edge_length,
            edge_area,
            z_e,
            auto_z_e,
            r_ds,
            shroud,
            hub,
            centerline: edits.centerline,
            hub_cut,
        },
    })
}

type MeridianWalls = (Vec<[f64; 2]>, Vec<[f64; 2]>);

/// La referencia empareja las paredes automáticas por fracción de arco.
/// Conserva la dirección transversal de cada sección. La ley escala su
/// área de revolución y las paredes se reconstruyen alrededor del centro.
fn centerline_walls(
    front: &[[f64; 2]],
    rear: &[[f64; 2]],
    edit: CenterlineEdit,
) -> Result<MeridianWalls, DesignError> {
    let error = |message: &str| DesignError::Input(format!("meridiano: {message}"));
    if !edit.offset.iter().all(|value| value.is_finite()) {
        return Err(error(
            "el desplazamiento de la línea central debe ser finito",
        ));
    }
    let [first, middle, last] = edit.area_factors.map(|value| value.unwrap_or(1.0));
    let factors = [1.0, first, middle, last, 1.0];
    if !factors
        .iter()
        .all(|value| value.is_finite() && *value > 0.0)
    {
        return Err(error(
            "los factores de la ley de áreas deben ser positivos y finitos",
        ));
    }

    let rear_lengths = cumulative(rear);
    let hub_s = quasi_orthogonal_hub_lengths(front, rear);
    let mut shroud = Vec::with_capacity(CURVE_POINTS);
    let mut hub = Vec::with_capacity(CURVE_POINTS);
    for k in 0..CURVE_POINTS {
        if k == 0 || k == CURVE_POINTS - 1 {
            let endpoint = if k == 0 { 0 } else { front.len() - 1 };
            shroud.push(front[endpoint]);
            hub.push(rear[endpoint]);
            continue;
        }
        let t = k as f64 / (CURVE_POINTS - 1) as f64;
        let a = front[k];
        let b = at_length(rear, &rear_lengths, hub_s[k]);
        let base_r = (a[1] + b[1]) / 2.0;
        // El desplazamiento y sus dos primeras derivadas se anulan en los
        // extremos. Lo mismo ocurre con el ajuste relativo de las áreas.
        let weight = (4.0 * t * (1.0 - t)).powi(3);
        let center = [
            (a[0] + b[0]) / 2.0 + weight * edit.offset[0],
            base_r + weight * edit.offset[1],
        ];
        let interval = (t * 4.0) as usize;
        let u = t * 4.0 - interval as f64;
        let blend = u.powi(3) * (10.0 + u * (-15.0 + 6.0 * u));
        let factor = factors[interval] * (1.0 - blend) + factors[interval + 1] * blend;
        let scale = factor * base_r / center[1];
        if !scale.is_finite() || scale <= 0.0 {
            return Err(error(
                "la ley de áreas requiere una línea central con radio positivo",
            ));
        }
        shroud.push(std::array::from_fn(|i| {
            center[i] + scale * (a[i] - b[i]) / 2.0
        }));
        hub.push(std::array::from_fn(|i| {
            center[i] - scale * (a[i] - b[i]) / 2.0
        }));
    }
    if shroud.iter().chain(&hub).flatten().any(|x| !x.is_finite()) {
        return Err(error(
            "la línea central y la ley de áreas generan cotas fuera de rango",
        ));
    }
    for (a, b) in shroud.windows(2).zip(hub.windows(2)) {
        let section = [a[1][0] - b[1][0], a[1][1] - b[1][1]];
        let previous = [a[0][0] - b[0][0], a[0][1] - b[0][1]];
        if [a, b].iter().any(|wall| {
            let dz = wall[1][0] - wall[0][0];
            let dr = wall[1][1] - wall[0][1];
            [previous, section]
                .iter()
                .any(|v| dz * v[1] - dr * v[0] <= 0.0)
        }) {
            return Err(error("la línea central y la ley de áreas pliegan el canal"));
        }
    }
    if [&shroud, &hub]
        .iter()
        .any(|wall| (0..wall.len() - 3).any(|i| crosses(&wall[i..=i + 1], &wall[i + 2..])))
    {
        return Err(error("una pared del canal se cruza consigo misma"));
    }
    Ok((shroud, hub))
}

/// El contorno del recorte del cubo sobre la tapa trasera `rear`. `None` sin
/// recorte. No toca el perfil hidráulico.
fn hub_cut_shape(
    rear: &[[f64; 2]],
    edge_hub_z: f64,
    edit: &HubCutEdit,
) -> Result<Option<HubCutShape>, DesignError> {
    let Some(zc) = edit.z else {
        return Ok(None);
    };
    let z_end = rear[rear.len() - 1][0];
    if !(zc.is_finite() && zc >= 0.0 && zc <= z_end) {
        return Err(DesignError::Input(format!(
            "recorte del cubo: z vale {zc} mm y tiene que estar entre 0 y {z_end:.2} mm, el final del cubo"
        )));
    }
    if zc > edge_hub_z {
        return Err(DesignError::Input(format!(
            "recorte del cubo: z = {zc} mm pasa del borde de ataque: el z máximo ahora es {edge_hub_z:.2} mm (el borde de ataque sobre el cubo); si es muy pequeño, mueve antes «Borde en cubo» aguas abajo"
        )));
    }
    let rc = rear
        .windows(2)
        .find(|pair| pair[0][0] <= zc && zc <= pair[1][0])
        .map_or(rear[0][1], |pair| {
            let span = pair[1][0] - pair[0][0];
            if span > 0.0 {
                pair[0][1] + (zc - pair[0][0]) / span * (pair[1][1] - pair[0][1])
            } else {
                pair[0][1]
            }
        });

    if edit.mode == CutMode::Closed {
        return Ok(Some(HubCutShape {
            z: zc,
            hub_radius: rc,
            mode: CutMode::Closed,
            shaft_radius: 0.0,
            points: vec![[zc, rc], [zc, 0.0]],
        }));
    }

    let Some(shaft_diameter) = edit.shaft_diameter else {
        return Err(DesignError::Input(
            "recorte del cubo: el recorte pasante necesita el diámetro del eje, y no hay"
                .to_string(),
        ));
    };
    let rs = shaft_diameter / 2.0;
    if !(rs.is_finite() && rs > 0.0 && rs < rc) {
        return Err(DesignError::Input(format!(
            "recorte del cubo: el diámetro del eje vale {shaft_diameter} mm y su radio tiene que estar entre 0 y el radio del cubo en z = {zc} mm, {rc:.2} mm"
        )));
    }
    let mut points = vec![[zc, rc]];
    // z y radio hasta donde llega el fondo del avellanado (o la cara).
    let (z0, widest) = if let Some(diameter) = edit.counterbore_diameter {
        let rb = diameter / 2.0;
        if !(rb.is_finite() && rb > rs && rb < rc) {
            return Err(DesignError::Input(format!(
                "recorte del cubo: el diámetro del avellanado vale {diameter} mm y su radio tiene que estar entre el del eje, {rs:.2} mm, y el del cubo, {rc:.2} mm"
            )));
        }
        let depth = edit.counterbore_depth.unwrap_or(0.0);
        if !(depth.is_finite() && depth > 0.0) {
            return Err(DesignError::Input(format!(
                "recorte del cubo: la profundidad del avellanado vale {depth} mm y tiene que ser positiva (diámetro {diameter} mm)"
            )));
        }
        if zc + depth > z_end {
            return Err(DesignError::Input(format!(
                "recorte del cubo: la cara en z = {zc} mm más el avellanado de {depth} mm pasa del final del cubo, z = {z_end:.2} mm"
            )));
        }
        points.extend([[zc, rb], [zc + depth, rb]]);
        (zc + depth, rb)
    } else {
        (zc, rc)
    };
    match edit.chamfer {
        Some(chamfer) => {
            if !(chamfer.is_finite() && chamfer > 0.0 && chamfer <= widest - rs) {
                return Err(DesignError::Input(format!(
                    "recorte del cubo: el chaflán vale {chamfer} mm y tiene que ser positivo y no mayor que {:.2} mm, la diferencia entre el radio {widest:.2} mm y el del eje {rs:.2} mm",
                    widest - rs
                )));
            }
            if z0 + chamfer > z_end {
                return Err(DesignError::Input(format!(
                    "recorte del cubo: el chaflán de {chamfer} mm desde z = {z0} mm pasa del final del cubo, z = {z_end:.2} mm"
                )));
            }
            points.extend([[z0, rs + chamfer], [z0 + chamfer, rs]]);
        }
        None => points.push([z0, rs]),
    }
    points.push([z_end, rs]);
    Ok(Some(HubCutShape {
        z: zc,
        hub_radius: rc,
        mode: CutMode::Through,
        shaft_radius: rs,
        points,
    }))
}

/// Cuánto se prolongan las tapas aguas arriba para decidir si el borde de
/// ataque queda dentro del canal, en mm.
const UPSTREAM_EXTENSION_MM: f64 = 1000.0;

/// Lo que un punto del borde puede quedar fuera de una pared sin contar como
/// salida, en mm.
const CHANNEL_TOLERANCE_MM: f64 = 0.05;

/// Si `point` está dentro del polígono cerrado `outline` (regla par-impar).
fn point_in_polygon(outline: &[[f64; 2]], point: [f64; 2]) -> bool {
    let mut inside = false;
    let mut previous = outline[outline.len() - 1];
    for &current in outline {
        let crosses = (current[1] > point[1]) != (previous[1] > point[1]);
        if crosses {
            let z = previous[0]
                + (point[1] - previous[1]) * (current[0] - previous[0])
                    / (current[1] - previous[1]);
            if point[0] < z {
                inside = !inside;
            }
        }
        previous = current;
    }
    inside
}

/// Distancia de `point` a la poligonal cerrada `outline`.
fn distance_to_closed_line(outline: &[[f64; 2]], point: [f64; 2]) -> f64 {
    let mut previous = outline[outline.len() - 1];
    let mut best = f64::INFINITY;
    for &current in outline {
        best = best.min(distance_to_segment(previous, current, point));
        previous = current;
    }
    best
}

fn distance_to_segment(a: [f64; 2], b: [f64; 2], point: [f64; 2]) -> f64 {
    let (dz, dr) = (b[0] - a[0], b[1] - a[1]);
    let squared = dz * dz + dr * dr;
    let t = if squared > 0.0 {
        (((point[0] - a[0]) * dz + (point[1] - a[1]) * dr) / squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (point[0] - a[0] - t * dz).hypot(point[1] - a[1] - t * dr)
}

/// La tangente unitaria de una poligonal donde pasa `at`, en el sentido en que
/// se recorre.
fn wall_tangent(line: &[[f64; 2]], at: [f64; 2]) -> Option<[f64; 2]> {
    let (index, _) = line
        .windows(2)
        .enumerate()
        .map(|(index, pair)| (index, distance_to_segment(pair[0], pair[1], at)))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    let (dz, dr) = (
        line[index + 1][0] - line[index][0],
        line[index + 1][1] - line[index][1],
    );
    let length = dz.hypot(dr);
    (length > 0.0).then(|| [dz / length, dr / length])
}

/// El borde de ataque que sigue el canal, de la tapa (primer punto) al cubo:
/// cada línea de corriente, a una fracción `phi` del cubo (0) a la tapa (1) de
/// la línea que une los puntos de las dos paredes a igual fracción de su
/// longitud, corta el borde donde esa fracción de pared va linealmente de la del
/// cubo (`hub`) a la de la tapa (`shroud`). Es la forma «canal» de la edición
/// del borde de las bombas de turbopump: con las dos fracciones iguales es la
/// recta que une los dos puntos y, si no, se curva con el canal. Con `count`
/// puntos.
fn channel_edge(
    front: &[[f64; 2]],
    rear: &[[f64; 2]],
    shroud: f64,
    hub: f64,
    count: usize,
) -> Vec<[f64; 2]> {
    let (front_lengths, rear_lengths) = (cumulative(front), cumulative(rear));
    let (front_total, rear_total) = (
        front_lengths[front_lengths.len() - 1],
        rear_lengths[rear_lengths.len() - 1],
    );
    (0..count)
        .map(|k| {
            // De la tapa (phi = 1) al cubo (phi = 0).
            let phi = 1.0 - k as f64 / (count - 1) as f64;
            let along = hub + phi * (shroud - hub);
            let on_hub = at_length(rear, &rear_lengths, along * rear_total);
            let on_shroud = at_length(front, &front_lengths, along * front_total);
            [
                on_hub[0] + phi * (on_shroud[0] - on_hub[0]),
                on_hub[1] + phi * (on_shroud[1] - on_hub[1]),
            ]
        })
        .collect()
}

/// Los seis valores de la Bézier de 5 puntos de `from` a `to` (P0 y P4) que más
/// se acerca por mínimos cuadrados a los puntos `samples` (con la longitud de
/// cuerda como parámetro), en el marco de la cuerda. Sin cuerda, o si el
/// sistema es singular, los brazos de un cuarto de la cuerda sobre ella.
fn fit_edge(from: [f64; 2], to: [f64; 2], samples: &[[f64; 2]]) -> EdgeFit {
    let chord = (to[0] - from[0]).hypot(to[1] - from[1]);
    let straight = EdgeFit {
        p2_along: 0.5,
        p2_offset: 0.0,
        start_angle: 0.0,
        start_length: (chord / 4.0).max(MIN_ARM),
        end_angle: 0.0,
        end_length: (chord / 4.0).max(MIN_ARM),
    };
    let Some((u, n)) = edge_frame(from, to) else {
        return straight;
    };
    let lengths = cumulative(samples);
    let total = lengths[lengths.len() - 1];
    if total <= 0.0 {
        return straight;
    }
    // Ecuaciones normales de P1, P2 y P3 con P0 y P4 fijos.
    let mut a = [[0.0; 4]; 3];
    let mut rhs = [[0.0; 2]; 3];
    for (point, length) in samples.iter().zip(&lengths) {
        let t = length / total;
        let s = 1.0 - t;
        let basis = [
            s.powi(4),
            4.0 * s.powi(3) * t,
            6.0 * s * s * t * t,
            4.0 * s * t.powi(3),
            t.powi(4),
        ];
        let residual = [
            point[0] - basis[0] * from[0] - basis[4] * to[0],
            point[1] - basis[0] * from[1] - basis[4] * to[1],
        ];
        for j in 0..3 {
            for k in 0..3 {
                a[j][k] += basis[j + 1] * basis[k + 1];
            }
            rhs[j][0] += basis[j + 1] * residual[0];
            rhs[j][1] += basis[j + 1] * residual[1];
        }
    }
    let Some(controls) = solve_normal_equations(a, rhs) else {
        return straight;
    };
    let along =
        |p: [f64; 2], origin: [f64; 2]| (p[0] - origin[0]) * u[0] + (p[1] - origin[1]) * u[1];
    let across =
        |p: [f64; 2], origin: [f64; 2]| (p[0] - origin[0]) * n[0] + (p[1] - origin[1]) * n[1];
    let (p1, p2, p3) = (controls[0], controls[1], controls[2]);
    let arm = |p: [f64; 2], origin: [f64; 2], direction: f64| {
        let (x, y) = (direction * along(p, origin), across(p, origin));
        (
            y.atan2(x).to_degrees().clamp(ANGLE_RANGE.0, ANGLE_RANGE.1),
            x.hypot(y).max(MIN_ARM),
        )
    };
    let (start_angle, start_length) = arm(p1, from, 1.0);
    let (end_angle, end_length) = arm(p3, to, -1.0);
    EdgeFit {
        p2_along: (along(p2, from) / chord).clamp(0.0, 1.0),
        p2_offset: across(p2, from),
        start_angle,
        start_length,
        end_angle,
        end_length,
    }
}

/// Resuelve A·x = b para tres incógnitas con dos columnas de segundo miembro
/// (z y r), por eliminación gaussiana con pivote. `None` si es singular.
fn solve_normal_equations(a: [[f64; 4]; 3], rhs: [[f64; 2]; 3]) -> Option<[[f64; 2]; 3]> {
    let mut m = [[0.0; 5]; 3];
    for j in 0..3 {
        m[j][..3].copy_from_slice(&a[j][..3]);
        m[j][3] = rhs[j][0];
        m[j][4] = rhs[j][1];
    }
    for col in 0..3 {
        let pivot = (col..3).max_by(|&x, &y| m[x][col].abs().total_cmp(&m[y][col].abs()))?;
        if m[pivot][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, pivot);
        for row in 0..3 {
            if row != col {
                let factor = m[row][col] / m[col][col];
                let pivot_row = m[col];
                for (value, base) in m[row].iter_mut().zip(pivot_row).skip(col) {
                    *value -= factor * base;
                }
            }
        }
    }
    Some([
        [m[0][3] / m[0][0], m[0][4] / m[0][0]],
        [m[1][3] / m[1][1], m[1][4] / m[1][1]],
        [m[2][3] / m[2][2], m[2][4] / m[2][2]],
    ])
}

/// El ángulo del brazo del borde de ataque en el extremo `end` de la pared
/// `wall_line`, con la cuerda hacia `other` y en grados con una décima, con que
/// sale perpendicular a la pared, hacia el canal. `sign` es 1 si el extremo es
/// el de la tapa (inicio del borde) y −1 si es el del cubo. `None` sin cuerda o
/// sin tangente.
fn perpendicular_arm_angle(
    wall_line: &[[f64; 2]],
    end: [f64; 2],
    other: [f64; 2],
    sign: f64,
) -> Option<f64> {
    let (u, n) = if sign > 0.0 {
        edge_frame(end, other)?
    } else {
        edge_frame(other, end)?
    };
    let tangent = wall_tangent(wall_line, end)?;
    // De las dos perpendiculares, la que va hacia el otro extremo del borde.
    let mut direction = [-tangent[1], tangent[0]];
    if sign * (direction[0] * u[0] + direction[1] * u[1]) < 0.0 {
        direction = [-direction[0], -direction[1]];
    }
    let along = direction[0] * u[0] + direction[1] * u[1];
    let across = direction[0] * n[0] + direction[1] * n[1];
    let angle = across
        .atan2(sign * along)
        .to_degrees()
        .clamp(ANGLE_RANGE.0, ANGLE_RANGE.1);
    Some((angle * 10.0).round() / 10.0)
}

/// La mezcla de dos valores de un mismo punto del borde: `current` con `0`,
/// `wanted` con `1`. Otro tipo de movimiento no se mezcla.
fn blend(current: Moved, wanted: Moved, s: f64) -> Moved {
    let mix = |a: f64, b: f64| a + (b - a) * s;
    match (current, wanted) {
        (
            Moved::Arm {
                angle: a0,
                length: l0,
            },
            Moved::Arm {
                angle: a1,
                length: l1,
            },
        ) => Moved::Arm {
            angle: mix(a0, a1),
            length: mix(l0, l1),
        },
        (
            Moved::EdgePoint {
                along: a0,
                offset: o0,
            },
            Moved::EdgePoint {
                along: a1,
                offset: o1,
            },
        ) => Moved::EdgePoint {
            along: mix(a0, a1),
            offset: mix(o0, o1),
        },
        _ => wanted,
    }
}

/// Con la rejilla de las cajas: décimas de grado, centésimas de mm y milésimas
/// de cuerda.
fn rounded_move(moved: Moved) -> Moved {
    let round = |value: f64, scale: f64| (value * scale).round() / scale;
    match moved {
        Moved::Arm { angle, length } => Moved::Arm {
            angle: round(angle, 10.0),
            length: round(length, 100.0),
        },
        Moved::EdgePoint { along, offset } => Moved::EdgePoint {
            along: round(along, 1000.0),
            offset: round(offset, 100.0),
        },
        other => other,
    }
}

/// Los ejes del marco de la cuerda de `from` a `to`: el unitario de la cuerda
/// y la normal, (Δr, −Δz)/|cuerda|, que en un borde radial apunta a −z (aguas
/// arriba). `None` si los extremos coinciden.
fn edge_frame(from: [f64; 2], to: [f64; 2]) -> Option<([f64; 2], [f64; 2])> {
    let (dz, dr) = (to[0] - from[0], to[1] - from[1]);
    let chord = dz.hypot(dr);
    (chord >= RANGE_TOLERANCE).then(|| ([dz / chord, dr / chord], [dr / chord, -dz / chord]))
}

/// Los 5 puntos del borde de ataque con lo editado, validado como las tapas.
fn edge_shape(
    from: [f64; 2],
    to: [f64; 2],
    edit: &EdgeEdit,
    auto: &EdgeFit,
) -> Result<EdgeShape, DesignError> {
    let chord = (to[0] - from[0]).hypot(to[1] - from[1]);
    let number = |value: Option<f64>, auto: f64, what: &str, range: (f64, f64)| {
        let value = value.unwrap_or(auto);
        if value.is_finite() && (range.0..=range.1).contains(&value) {
            Ok(value)
        } else {
            Err(DesignError::Input(format!(
                "meridiano: {what} del borde de ataque vale {value} y tiene que estar entre {} y {}",
                range.0, range.1
            )))
        }
    };
    let p2_along = number(
        edit.p2_along,
        auto.p2_along,
        "la posición de P2",
        (0.0, 1.0),
    )?;
    let p2_offset = number(
        edit.p2_offset,
        auto.p2_offset,
        "el desvío de P2 (mm)",
        (-1.0e6, 1.0e6),
    )?;
    let start_angle = number(
        edit.start_angle,
        auto.start_angle,
        "el ángulo de inicio (grados)",
        ANGLE_RANGE,
    )?;
    let end_angle = number(
        edit.end_angle,
        auto.end_angle,
        "el ángulo final (grados)",
        ANGLE_RANGE,
    )?;
    let positive = |value: Option<f64>, auto: f64, what: &str| {
        let value = value.unwrap_or(auto);
        if value.is_finite() && value > 0.0 || (chord < RANGE_TOLERANCE && value == 0.0) {
            Ok(value)
        } else {
            Err(DesignError::Input(format!(
                "meridiano: {what} del borde de ataque vale {value} y tiene que ser mayor que 0 mm"
            )))
        }
    };
    let start_length = positive(
        edit.start_length,
        auto.start_length,
        "la longitud de inicio",
    )?;
    let end_length = positive(edit.end_length, auto.end_length, "la longitud final")?;
    let points = match edge_frame(from, to) {
        None => [from; 5],
        Some((u, n)) => {
            let arm = |origin: [f64; 2], angle: f64, length: f64, direction: f64| {
                let (sin, cos) = angle.to_radians().sin_cos();
                [
                    origin[0] + length * (direction * cos * u[0] + sin * n[0]),
                    origin[1] + length * (direction * cos * u[1] + sin * n[1]),
                ]
            };
            [
                from,
                arm(from, start_angle, start_length, 1.0),
                [
                    from[0] + p2_along * (to[0] - from[0]) + p2_offset * n[0],
                    from[1] + p2_along * (to[1] - from[1]) + p2_offset * n[1],
                ],
                arm(to, end_angle, end_length, -1.0),
                to,
            ]
        }
    };
    Ok(EdgeShape {
        points,
        chord,
        p2_along,
        p2_offset,
        start_angle,
        start_length,
        end_angle,
        end_length,
        auto: *auto,
    })
}

/// Los 5 puntos con P1 a `p1` de P0 hacia P2 y P3 a `p3` de P4 hacia P2: solo
/// para buscar las longitudes más suaves con P2 en la esquina.
fn fraction_points(ends: ([f64; 2], [f64; 2]), p2: [f64; 2], p1: f64, p3: f64) -> [[f64; 2]; 5] {
    let (p0, p4) = ends;
    let toward = |from: [f64; 2], fraction: f64| {
        [
            from[0] + (p2[0] - from[0]) * fraction,
            from[1] + (p2[1] - from[1]) * fraction,
        ]
    };
    [p0, toward(p0, p1), p2, toward(p4, p3), p4]
}

/// Los 5 puntos con los brazos: P1 sale de P0 y P3 llega a P4 con su ángulo
/// (grados, desde +z hacia +r) y su longitud.
fn arm_points(
    ends: ([f64; 2], [f64; 2]),
    p2: [f64; 2],
    start: (f64, f64),
    end: (f64, f64),
) -> [[f64; 2]; 5] {
    let (p0, p4) = ends;
    let (start_angle, start_length) = (start.0.to_radians(), start.1);
    let (end_angle, end_length) = (end.0.to_radians(), end.1);
    [
        p0,
        [
            p0[0] + start_length * start_angle.cos(),
            p0[1] + start_length * start_angle.sin(),
        ],
        p2,
        [
            p4[0] - end_length * end_angle.cos(),
            p4[1] - end_length * end_angle.sin(),
        ],
        p4,
    ]
}

fn bezier(points: &[[f64; 2]; 5]) -> Result<Bezier, DesignError> {
    Bezier::new(points.iter().map(|p| Point::new(p[0], p[1])).collect()).map_err(geometry_failed)
}

fn sample(points: &[[f64; 2]; 5]) -> Result<Vec<[f64; 2]>, DesignError> {
    sample_count(points, CURVE_POINTS)
}

fn sample_count(points: &[[f64; 2]; 5], count: usize) -> Result<Vec<[f64; 2]>, DesignError> {
    let curve = bezier(points)?;
    let mut sampled: Vec<[f64; 2]> = curve
        .sample(count)
        .map_err(geometry_failed)?
        .into_iter()
        .map(|point| [point.x, point.y])
        .collect();
    // Los extremos, los del 1D sin redondeo.
    sampled[0] = points[0];
    sampled[count - 1] = points[4];
    Ok(sampled)
}

/// Radio de curvatura mínimo a lo largo de toda la curva y el punto donde
/// está. Una curva sin curvatura (recta) da infinito en P0.
fn min_radius(points: &[[f64; 2]; 5]) -> Result<(f64, [f64; 2]), DesignError> {
    let (radius, t) = min_radius_with_t(points, RADIUS_SAMPLES)?;
    let at = bezier(points)?.point_at(t).map_err(geometry_failed)?;
    Ok((radius, [at.x, at.y]))
}

impl WallShape {
    /// Curvatura con signo de la tapa frente a la fracción de su longitud
    /// desarrollada (M/Mmax), como `[fracción, κ en 1/mm]`. Muestrea la Bézier
    /// completa, con `samples` + 1 puntos.
    pub fn curvature_profile(&self, samples: usize) -> Result<Vec<[f64; 2]>, DesignError> {
        let curve = bezier(&self.points)?;
        let samples = samples.max(2);
        let mut length = 0.0;
        let mut previous: Option<[f64; 2]> = None;
        let mut rows = Vec::with_capacity(samples + 1);
        for index in 0..=samples {
            let t = index as f64 / samples as f64;
            let at = curve.point_at(t).map_err(geometry_failed)?;
            if let Some(last) = previous {
                length += (at.x - last[0]).hypot(at.y - last[1]);
            }
            previous = Some([at.x, at.y]);
            let curvature = curve.curvature_at(t).map_err(geometry_failed)?;
            rows.push([length, curvature]);
        }
        if length > 0.0 {
            for row in &mut rows {
                row[0] /= length;
            }
        }
        Ok(rows)
    }
}

fn min_radius_sampled(points: &[[f64; 2]; 5], samples: usize) -> Result<f64, DesignError> {
    Ok(min_radius_with_t(points, samples)?.0)
}

fn min_radius_with_t(points: &[[f64; 2]; 5], samples: usize) -> Result<(f64, f64), DesignError> {
    let curve = bezier(points)?;
    let mut radius = f64::INFINITY;
    let mut at = 0.0;
    // Con los brazos inclinados la curvatura de los extremos no es nula: cuenta.
    for index in 0..=samples {
        let t = index as f64 / samples as f64;
        let curvature = curve.curvature_at(t).map_err(geometry_failed)?.abs();
        if curvature > 0.0 && 1.0 / curvature < radius {
            radius = 1.0 / curvature;
            at = t;
        }
    }
    Ok((radius, at))
}

/// Las fracciones de P1 y P3 que hacen la curva más suave: las que dan el
/// mayor radio de curvatura mínimo. Con P1 y P3 pegados a la esquina la curva
/// se dobla en punta; pegados a los extremos, la velocidad se anula allí y la
/// curvatura se dispara. Búsqueda por coordenadas con pasos que se achican.
fn smoothest_fractions(
    ends: ([f64; 2], [f64; 2]),
    corner: [f64; 2],
) -> Result<(f64, f64), DesignError> {
    let radius = |p1: f64, p3: f64| {
        min_radius_sampled(&fraction_points(ends, corner, p1, p3), SEARCH_SAMPLES)
    };
    let (low, high) = SEARCH_FRACTIONS;
    let mut best = (0.5, 0.5);
    let mut best_radius = radius(best.0, best.1)?;
    for step in [0.2, 0.1, 0.05, 0.02, 0.01, 0.005] {
        loop {
            let mut improved = false;
            for (d1, d3) in [(step, 0.0), (-step, 0.0), (0.0, step), (0.0, -step)] {
                let candidate = (
                    (best.0 + d1).clamp(low, high),
                    (best.1 + d3).clamp(low, high),
                );
                let value = radius(candidate.0, candidate.1)?;
                if value > best_radius + 1e-9 {
                    best = candidate;
                    best_radius = value;
                    improved = true;
                }
            }
            if !improved {
                break;
            }
        }
    }
    Ok(best)
}

const COUPLED_SAMPLES: usize = 33;

fn distance_2d(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Optimiza las fracciones de brazo del cubo acoplado frente a la tapa delantera
/// automática para lograr una progresión suave de área A(m) = 2π·r·b sin perder
/// el radio de curvatura mínimo del cubo.
fn coupled_hub_fractions(
    auto_front_coarse: &[[f64; 2]],
    ends: ([f64; 2], [f64; 2]),
    corner: [f64; 2],
    auto_end_angle: f64,
) -> Result<(f64, f64), DesignError> {
    let base = smoothest_fractions(ends, corner)?;
    let d0 = distance_2d(ends.0, corner);
    let d4 = distance_2d(ends.1, corner);
    let base_pts = arm_points(
        ends,
        corner,
        (AUTO_START_ANGLE, base.0 * d0),
        (auto_end_angle, base.1 * d4),
    );
    let base_min_radius = min_radius_sampled(&base_pts, SEARCH_SAMPLES)?;
    if !base_min_radius.is_finite() || base_min_radius <= 0.0 {
        return Ok(base);
    }

    let area_cost = |p1: f64, p3: f64| -> Result<f64, DesignError> {
        let pts = arm_points(
            ends,
            corner,
            (AUTO_START_ANGLE, p1 * d0),
            (auto_end_angle, p3 * d4),
        );
        let r_min = min_radius_sampled(&pts, SEARCH_SAMPLES)?;
        if !r_min.is_finite() || r_min < 0.85 * base_min_radius {
            return Ok(f64::INFINITY);
        }
        let cand_rear = sample_count(&pts, COUPLED_SAMPLES)?;
        if cand_rear.iter().any(|point| point[1] < -RANGE_TOLERANCE)
            || crosses(auto_front_coarse, &cand_rear)
        {
            return Ok(f64::INFINITY);
        }
        let stations = quasi_orthogonal_stations(auto_front_coarse, &cand_rear);
        if stations.len() < 3 {
            return Ok(f64::INFINITY);
        }
        let m_max = stations[stations.len() - 1].m;
        if m_max <= 0.0 {
            return Ok(f64::INFINITY);
        }
        let a0 = stations[0].area;
        let a1 = stations[stations.len() - 1].area;
        let a_scale = a0.max(a1).max(1.0);
        let sign = (a1 - a0).signum();
        let mut sq_sum = 0.0;
        let mut max_area = 0.0_f64;
        for st in &stations {
            let lin = a0 + (st.m / m_max) * (a1 - a0);
            let err = (st.area - lin).abs() / a_scale;
            sq_sum += err * err;
            max_area = max_area.max(err);
        }
        let rms_area = (sq_sum / stations.len() as f64).sqrt();

        let b0 = stations[0].width;
        let b1 = stations[stations.len() - 1].width;
        let b_scale = b0.max(b1).max(1.0);
        let narrows = b0 > b1;

        let mut area_rev = 0.0;
        let mut max_area_jump = 0.0_f64;
        let mut width_inc = 0.0;
        let mut max_width_inc = 0.0_f64;
        for pair in stations.windows(2) {
            let da = pair[1].area - pair[0].area;
            if pair[0].area > 0.0 {
                max_area_jump = max_area_jump.max(da.abs() / pair[0].area);
            }
            let wrong_dir = if sign != 0.0 {
                (-sign * da / a_scale).max(0.0)
            } else {
                (da.abs() / a_scale - 0.01).max(0.0)
            };
            area_rev += wrong_dir;
            if narrows && pair[1].width > pair[0].width {
                let inc = (pair[1].width - pair[0].width) / b_scale;
                width_inc += inc;
                max_width_inc = max_width_inc.max(inc);
            }
        }
        let curv_pen = (1.0 - (r_min / base_min_radius).min(1.0)).powi(2);
        Ok(rms_area
            + 0.5 * max_area
            + 8.0 * area_rev
            + 6.0 * width_inc
            + 12.0 * max_width_inc
            + 4.0 * (max_area_jump - 0.025).max(0.0)
            + 0.05 * curv_pen)
    };

    let (low, high) = SEARCH_FRACTIONS;
    let mut best = base;
    let mut best_cost = area_cost(best.0, best.1)?;
    if !best_cost.is_finite() {
        return Ok(base);
    }
    for step in [0.2, 0.1, 0.05, 0.02, 0.01, 0.005] {
        loop {
            let mut improved = false;
            for (d1, d3) in [(step, 0.0), (-step, 0.0), (0.0, step), (0.0, -step)] {
                let candidate = (
                    (best.0 + d1).clamp(low, high),
                    (best.1 + d3).clamp(low, high),
                );
                let value = area_cost(candidate.0, candidate.1)?;
                if value + 1e-9 < best_cost {
                    best = candidate;
                    best_cost = value;
                    improved = true;
                }
            }
            if !improved {
                break;
            }
        }
    }
    Ok(best)
}

fn wall_shape_with_fractions(
    wall: Wall,
    ends: ([f64; 2], [f64; 2]),
    corner: [f64; 2],
    auto_end_angle: f64,
    edit: &WallEdit,
    fractions: (f64, f64),
) -> Result<WallShape, DesignError> {
    let name = wall.name().to_lowercase();
    let (fraction_1, fraction_3) = fractions;
    let distance = distance_2d;
    let auto_start_length = fraction_1 * distance(ends.0, corner);
    let auto_end_length = fraction_3 * distance(ends.1, corner);

    let low = [ends.0[0].min(ends.1[0]), ends.0[1].min(ends.1[1])];
    let high = [ends.0[0].max(ends.1[0]), ends.0[1].max(ends.1[1])];
    let p2 = edit.p2.unwrap_or(corner);
    if !(p2[0].is_finite() && p2[1].is_finite()) {
        return Err(DesignError::Input(format!(
            "meridiano: P2 de la {name} no es un punto"
        )));
    }
    let inside = (0..2).all(|axis| {
        p2[axis] >= low[axis] - RANGE_TOLERANCE && p2[axis] <= high[axis] + RANGE_TOLERANCE
    });
    if !inside {
        return Err(DesignError::Input(format!(
            "meridiano: P2 de la {name} (z = {:.2}, r = {:.2} mm) queda fuera del rectángulo de los extremos: z entre {:.2} y {:.2} mm, r entre {:.2} y {:.2} mm",
            p2[0], p2[1], low[0], high[0], low[1], high[1]
        )));
    }

    let angle = |value: Option<f64>, auto: f64, what: &str| {
        let value = value.unwrap_or(auto);
        if value.is_finite() && (ANGLE_RANGE.0..=ANGLE_RANGE.1).contains(&value) {
            Ok(value)
        } else {
            Err(DesignError::Input(format!(
                "meridiano: {what} de la {name} vale {value} y tiene que estar entre {} y {} grados",
                ANGLE_RANGE.0, ANGLE_RANGE.1
            )))
        }
    };
    let length = |value: Option<f64>, auto: f64, what: &str| {
        let value = value.unwrap_or(auto);
        if value.is_finite() && value > 0.0 {
            Ok(value)
        } else {
            Err(DesignError::Input(format!(
                "meridiano: {what} de la {name} vale {value} y tiene que ser mayor que 0 mm"
            )))
        }
    };
    let start_angle = angle(edit.start_angle, AUTO_START_ANGLE, "ángulo de inicio")?;
    let end_angle = angle(edit.end_angle, auto_end_angle, "ángulo final")?;
    let start_length = length(edit.start_length, auto_start_length, "longitud de inicio")?;
    let end_length = length(edit.end_length, auto_end_length, "longitud final")?;

    let points = arm_points(
        ends,
        p2,
        (start_angle, start_length),
        (end_angle, end_length),
    );
    let (min_radius, max_curvature_at) = min_radius(&points)?;
    Ok(WallShape {
        points,
        start_angle,
        start_length,
        end_angle,
        end_length,
        auto_start_length,
        auto_end_length,
        p2_range: (low, high),
        min_radius,
        max_curvature_at,
    })
}

/// Dos polilíneas se cortan en algún par de segmentos.
fn crosses(first: &[[f64; 2]], second: &[[f64; 2]]) -> bool {
    let side = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    first.windows(2).any(|p| {
        second.windows(2).any(|q| {
            let (d1, d2) = (side(p[0], p[1], q[0]), side(p[0], p[1], q[1]));
            let (d3, d4) = (side(q[0], q[1], p[0]), side(q[0], q[1], p[1]));
            d1 * d2 < 0.0 && d3 * d4 < 0.0
        })
    })
}

/// Correspondencia meridional común a todas las secciones del álabe 3D.
pub struct BladeMeridian<'a> {
    pub stations: Vec<ChannelStation>,
    edge: &'a [[f64; 2]],
    edge_lengths: Vec<f64>,
    upstream_shroud: Vec<[f64; 2]>,
    upstream_hub: Vec<[f64; 2]>,
    outlet_tangents: [[f64; 2]; 2],
}

/// Malla meridional extendida aguas arriba del ataque y aguas abajo de la
/// descarga para resolver el flujo potencial sin singularidades de esquina.
pub(crate) struct ExtendedMeridianGrid {
    pub total_stations: usize,
    pub upstream_stations: usize,
    pub blade_stations: usize,
    pub cells: usize,
    points: Vec<[f64; 2]>,
}

impl ExtendedMeridianGrid {
    #[must_use]
    pub(crate) fn point(&self, station: usize, span: usize) -> [f64; 2] {
        self.points[station * (self.cells + 1) + span]
    }
}

impl BladeMeridian<'_> {
    /// Malla extendida aguas arriba del borde de ataque (hasta una entrada
    /// axial perpendicular a las paredes) y aguas abajo de la descarga
    /// siguiendo las tangentes de salida. En descargas oblicuas o con
    /// componente axial, prolonga más allá para alejar la frontera de Neumann
    /// del borde de salida.
    #[must_use]
    pub(crate) fn extended_potential_grid(&self, cells: usize) -> ExtendedMeridianGrid {
        const UPSTREAM_STATIONS: usize = 16;
        const RADIAL_DOWNSTREAM_STATIONS: usize = 6;
        const MIXED_DOWNSTREAM_STATIONS: usize = 12;

        let blade_stations = self.stations.len();
        let stride = cells + 1;
        let blade_points: Vec<[f64; 2]> = (0..blade_stations)
            .flat_map(|station| {
                (0..=cells).map(move |span| self.point(station, span as f64 / cells as f64))
            })
            .collect();

        let upstream =
            self.build_upstream_points(cells, UPSTREAM_STATIONS, &blade_points[..stride]);
        let upstream_stations = upstream.len() / stride;

        let exit_slice = &blade_points[(blade_stations - 1) * stride..];
        let downstream_count = if self.has_radial_outlet() {
            RADIAL_DOWNSTREAM_STATIONS
        } else {
            MIXED_DOWNSTREAM_STATIONS
        };
        let downstream = self.build_downstream_points(cells, downstream_count, exit_slice);
        let downstream_stations = downstream.len() / stride;

        let mut points = Vec::with_capacity(upstream.len() + blade_points.len() + downstream.len());
        points.extend(upstream);
        points.extend(blade_points);
        points.extend(downstream);

        ExtendedMeridianGrid {
            total_stations: upstream_stations + blade_stations + downstream_stations,
            upstream_stations,
            blade_stations,
            cells,
            points,
        }
    }

    fn build_upstream_points(
        &self,
        cells: usize,
        count: usize,
        le_points: &[[f64; 2]],
    ) -> Vec<[f64; 2]> {
        if count == 0 || self.upstream_shroud.is_empty() || self.upstream_hub.is_empty() {
            return Vec::new();
        }
        let shroud_in = self.upstream_shroud[0];
        let hub_in = self.upstream_hub[0];
        let eye_span = (shroud_in[1] - hub_in[1]).abs();
        if eye_span <= 1.0e-3 {
            return Vec::new();
        }
        let le_hub = self.stations[0].hub_point;
        let le_shroud = self.stations[0].shroud_point;
        let mut max_excursion = 0.0_f64;
        let mut min_le_z = le_hub[0].min(le_shroud[0]);
        for (j, &p) in le_points.iter().enumerate() {
            let f = j as f64 / cells as f64;
            let chord_z = le_hub[0] + f * (le_shroud[0] - le_hub[0]);
            max_excursion = max_excursion.max((chord_z - p[0]).abs());
            min_le_z = min_le_z.min(p[0]);
        }
        let z_inlet = shroud_in[0].min(hub_in[0]);
        let base_ext = (0.7 * eye_span).max(2.5 * max_excursion + 0.35 * eye_span);

        for scale in [1.0, 2.0, 4.0] {
            let ext = base_ext * scale;
            let z_start = z_inlet.min(min_le_z) - ext;
            let mut full_shroud = Vec::with_capacity(self.upstream_shroud.len() + 1);
            full_shroud.push([z_start, shroud_in[1]]);
            full_shroud.extend_from_slice(&self.upstream_shroud);
            let mut full_hub = Vec::with_capacity(self.upstream_hub.len() + 1);
            full_hub.push([z_start, hub_in[1]]);
            full_hub.extend_from_slice(&self.upstream_hub);
            let shroud_lens = cumulative(&full_shroud);
            let hub_lens = cumulative(&full_hub);
            let shroud_total = *shroud_lens.last().unwrap_or(&0.0);
            let hub_total = *hub_lens.last().unwrap_or(&0.0);
            if shroud_total <= 1.0e-6 || hub_total <= 1.0e-6 {
                return Vec::new();
            }

            let stride = cells + 1;
            let mut candidate = Vec::with_capacity(count * stride);
            for k in 0..count {
                let u = k as f64 / count as f64;
                let h = at_length(&full_hub, &hub_lens, u * hub_total);
                let s = at_length(&full_shroud, &shroud_lens, u * shroud_total);
                for (j, &le_p) in le_points.iter().enumerate() {
                    let f = j as f64 / cells as f64;
                    let straight = [h[0] + f * (s[0] - h[0]), h[1] + f * (s[1] - h[1])];
                    let le_chord = [
                        le_hub[0] + f * (le_shroud[0] - le_hub[0]),
                        le_hub[1] + f * (le_shroud[1] - le_hub[1]),
                    ];
                    candidate.push([
                        straight[0] + u * (le_p[0] - le_chord[0]),
                        straight[1] + u * (le_p[1] - le_chord[1]),
                    ]);
                }
            }
            if quads_valid(&candidate, Some(le_points), cells) {
                return candidate;
            }
        }
        Vec::new()
    }

    fn has_radial_outlet(&self) -> bool {
        let Some(exit) = self.stations.last() else {
            return true;
        };
        let delta_r = (exit.shroud_point[1] - exit.hub_point[1]).abs();
        delta_r <= 0.15 * exit.width
    }

    fn build_downstream_points(
        &self,
        cells: usize,
        count: usize,
        exit_points: &[[f64; 2]],
    ) -> Vec<[f64; 2]> {
        if count == 0 || self.stations.is_empty() {
            return Vec::new();
        }
        let exit = &self.stations[self.stations.len() - 1];
        let delta_r = (exit.shroud_point[1] - exit.hub_point[1]).abs();
        let base_len = if self.has_radial_outlet() {
            0.25 * exit.width
        } else {
            (0.75 * exit.width).max(1.25 * delta_r)
        };
        if !base_len.is_finite() || base_len <= 1.0e-3 {
            return Vec::new();
        }
        let [t_hub, t_shroud] = self.outlet_tangents;
        let h_end = exit.hub_point;
        let s_end = exit.shroud_point;

        for scale in [1.0, 0.5, 0.25, 0.125] {
            let len = base_len * scale;
            let stride = cells + 1;
            let mut candidate = Vec::with_capacity(count * stride);
            for k in 1..=count {
                let d = len * (k as f64 / count as f64);
                let h = [h_end[0] + d * t_hub[0], h_end[1] + d * t_hub[1]];
                let s = [s_end[0] + d * t_shroud[0], s_end[1] + d * t_shroud[1]];
                for j in 0..=cells {
                    let f = j as f64 / cells as f64;
                    candidate.push([h[0] + f * (s[0] - h[0]), h[1] + f * (s[1] - h[1])]);
                }
            }
            let mut check = Vec::with_capacity(stride + candidate.len());
            check.extend_from_slice(exit_points);
            check.extend_from_slice(&candidate);
            if quads_valid(&check, None, cells) {
                return candidate;
            }
        }
        Vec::new()
    }
    /// Comprueba que la transición del ataque al interior conserva el orden
    /// transversal. Evalúa las esquinas de cada celda sobre el meridiano.
    pub(crate) fn validate_transition(&self) -> Result<(), DesignError> {
        const SPANS: usize = 16;
        let section = |station| {
            std::array::from_fn::<_, { SPANS + 1 }, _>(|span| {
                self.point(station, span as f64 / SPANS as f64)
            })
        };
        let determinant = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        };
        let mut previous = section(0);
        for station in 1..self.stations.len() {
            let next = section(station);
            for span in 0..SPANS {
                let corners = [
                    previous[span],
                    next[span],
                    next[span + 1],
                    previous[span + 1],
                ];
                if (0..4).any(|i| {
                    determinant(corners[i], corners[(i + 1) % 4], corners[(i + 2) % 4])
                        < -RANGE_TOLERANCE
                }) {
                    return Err(DesignError::Input(
                        "meridiano: las secciones del álabe se pliegan entre el ataque y la salida"
                            .into(),
                    ));
                }
            }
            previous = next;
        }
        Ok(())
    }

    /// Punto [z, r] en mm. La fracción transversal se mide desde el cubo.
    /// En el ataque se mide por longitud de arco y la desviación respecto
    /// de la cuerda se atenúa hacia la descarga con una transición cúbica.
    #[must_use]
    pub fn point(&self, station: usize, fraction: f64) -> [f64; 2] {
        let chord = |station: &ChannelStation| {
            std::array::from_fn(|i| {
                station.hub_point[i] + fraction * (station.shroud_point[i] - station.hub_point[i])
            })
        };
        let current = &self.stations[station];
        let straight = chord(current);
        if self.edge.len() <= 2 || fraction <= 0.0 || fraction >= 1.0 {
            return straight;
        }
        let edge_length = self.edge_lengths[self.edge_lengths.len() - 1];
        let attack = at_length(
            self.edge,
            &self.edge_lengths,
            (1.0 - fraction) * edge_length,
        );
        let t = current.m / self.stations[self.stations.len() - 1].m;
        let weight = (1.0 - t).powi(2) * (1.0 + 2.0 * t);
        let inlet = chord(&self.stations[0]);
        std::array::from_fn(|i| straight[i] + weight * (attack[i] - inlet[i]))
    }

    /// Área de revolución del ataque entre dos fracciones desde el cubo, mm².
    #[must_use]
    pub fn leading_area(&self, from: f64, to: f64) -> f64 {
        let length = self.edge_lengths.last().copied().unwrap_or_default();
        let start = (1.0 - to) * length;
        let end = (1.0 - from) * length;
        self.edge
            .windows(2)
            .zip(self.edge_lengths.windows(2))
            .map(|(points, lengths)| {
                let lo = lengths[0].max(start);
                let hi = lengths[1].min(end);
                if hi <= lo {
                    return 0.0;
                }
                let radius = |s| {
                    points[0][1]
                        + (points[1][1] - points[0][1]) * (s - lengths[0])
                            / (lengths[1] - lengths[0])
                };
                std::f64::consts::PI * (radius(lo) + radius(hi)) * (hi - lo)
            })
            .sum()
    }
}

/// Una estación del canal sobre la línea media, en mm y mm².
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelStation {
    /// Longitud desarrollada de la línea media desde el borde de ataque.
    pub m: f64,
    /// Posición axial de la línea media.
    pub z: f64,
    /// Los dos puntos emparejados de la estación, `[z, r]`: el de la tapa
    /// delantera y el de la trasera. La línea media es su punto medio.
    pub shroud_point: [f64; 2],
    pub hub_point: [f64; 2],
    /// Radio de la línea media.
    pub r: f64,
    /// Anchura del canal, de tapa a tapa.
    pub width: f64,
    /// Área de paso, 2π·r·b. En la primera estación de un borde de ataque
    /// curvo es el área de entrada sobre la curva, y la anchura sigue siendo la
    /// de la cuerda.
    pub area: f64,
}

impl ChannelStation {
    /// Velocidad meridional, m/s, con el caudal que pasa por el rodete en
    /// m³/s (Qth, con las fugas). Sin bloqueo de álabes.
    #[must_use]
    pub fn cm(&self, flow_m3s: f64) -> f64 {
        flow_m3s / (self.area * 1e-6)
    }
}

fn paired_wall_from(line: &[[f64; 2]], fraction: f64) -> impl Iterator<Item = [f64; 2]> + '_ {
    let lengths = cumulative(line);
    let last = line.len() - 1;
    let target = fraction.clamp(0.0, 1.0) * lengths[last];
    let i = lengths.partition_point(|length| *length < target).max(1);
    let start = (i - 1) as f64 + (target - lengths[i - 1]) / (lengths[i] - lengths[i - 1]);
    (0..line.len()).map(move |k| {
        if k == last {
            return line[last];
        }
        let position = start + (last as f64 - start) * (k as f64 / last as f64);
        let i = (position as usize).min(last - 1);
        std::array::from_fn(|axis| {
            line[i][axis] + (position - i as f64) * (line[i + 1][axis] - line[i][axis])
        })
    })
}

/// Estaciones transversales cuasi-ortogonales entre `front` y `rear`: cada
/// punto de `front` se empareja con su compañero sobre `rear` buscando que la
/// cuerda `p_s - p_h` sea perpendicular a la tangente media `(t_s + t_h)`.
fn quasi_orthogonal_stations(front: &[[f64; 2]], rear: &[[f64; 2]]) -> Vec<ChannelStation> {
    if front.is_empty() || rear.is_empty() {
        return Vec::new();
    }
    let rear_len = cumulative(rear);
    let hub_s = quasi_orthogonal_hub_lengths(front, rear);
    channel_stations(
        front
            .iter()
            .zip(hub_s)
            .map(|(&point, s)| (point, at_length(rear, &rear_len, s))),
    )
}

fn polyline_tangents(line: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = line.len();
    if n < 2 {
        return vec![[1.0, 0.0]; n];
    }
    (0..n)
        .map(|i| {
            let a = line[i.saturating_sub(1)];
            let b = line[(i + 1).min(n - 1)];
            let (dz, dr) = (b[0] - a[0], b[1] - a[1]);
            let len = dz.hypot(dr);
            if len > 1e-12 {
                [dz / len, dr / len]
            } else {
                [1.0, 0.0]
            }
        })
        .collect()
}

fn tangent_at_length(tangents: &[[f64; 2]], lengths: &[f64], s: f64) -> [f64; 2] {
    if tangents.is_empty() {
        return [1.0, 0.0];
    }
    let last = tangents.len() - 1;
    if s <= 0.0 || last == 0 {
        return tangents[0];
    }
    if s >= lengths[last] {
        return tangents[last];
    }
    let idx = lengths.partition_point(|l| *l < s).max(1).min(last);
    let span = lengths[idx] - lengths[idx - 1];
    let t = if span > 1e-12 {
        (s - lengths[idx - 1]) / span
    } else {
        0.0
    };
    let tz = tangents[idx - 1][0] + t * (tangents[idx][0] - tangents[idx - 1][0]);
    let tr = tangents[idx - 1][1] + t * (tangents[idx][1] - tangents[idx - 1][1]);
    let len = tz.hypot(tr);
    if len > 1e-12 {
        [tz / len, tr / len]
    } else {
        tangents[idx]
    }
}

fn quasi_orthogonal_hub_lengths(front: &[[f64; 2]], rear: &[[f64; 2]]) -> Vec<f64> {
    let n = front.len();
    let m = rear.len();
    if n < 2 || m < 2 {
        return vec![0.0; n];
    }
    let front_len = cumulative(front);
    let rear_len = cumulative(rear);
    let l_f = front_len[n - 1];
    let l_r = rear_len[m - 1];
    if l_f <= 0.0 || l_r <= 0.0 {
        return vec![0.0; n];
    }
    let t_s = polyline_tangents(front);
    let t_h = polyline_tangents(rear);
    let dot = |a: [f64; 2], b: [f64; 2]| a[0] * b[0] + a[1] * b[1];
    let add = |a: [f64; 2], b: [f64; 2]| [a[0] + b[0], a[1] + b[1]];
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];

    let mut s_pure = Vec::with_capacity(n);
    s_pure.push(0.0);
    for i in 1..(n - 1) {
        let u = front_len[i] / l_f;
        let g_pure = |s: f64| {
            let p_h = at_length(rear, &rear_len, s);
            let th = tangent_at_length(&t_h, &rear_len, s);
            dot(sub(front[i], p_h), add(t_s[i], th))
        };
        const SUBS: usize = 24;
        let target_guess = u * l_r;
        let mut best_bracket: Option<(f64, f64, f64, f64)> = None;
        let mut prev_s = 0.0;
        let mut prev_g = g_pure(0.0);
        for k in 1..=SUBS {
            let curr_s = (k as f64 / SUBS as f64) * l_r;
            let curr_g = g_pure(curr_s);
            if prev_g == 0.0 || curr_g == 0.0 || (prev_g * curr_g) <= 0.0 {
                let mid = 0.5 * (prev_s + curr_s);
                let dist = (mid - target_guess).abs();
                if best_bracket.is_none_or(|b: (f64, f64, f64, f64)| dist < b.0) {
                    best_bracket = Some((dist, prev_s, curr_s, prev_g));
                }
            }
            prev_s = curr_s;
            prev_g = curr_g;
        }
        let s_val = if let Some((_, mut lo, mut hi, g_lo)) = best_bracket {
            let mut f_lo = g_lo;
            for _ in 0..28 {
                let mid = 0.5 * (lo + hi);
                let f_mid = g_pure(mid);
                if (f_lo <= 0.0 && f_mid <= 0.0) || (f_lo >= 0.0 && f_mid >= 0.0) {
                    lo = mid;
                    f_lo = f_mid;
                } else {
                    hi = mid;
                }
            }
            0.5 * (lo + hi)
        } else if g_pure(0.0) <= 0.0 {
            0.0
        } else {
            l_r
        };
        s_pure.push(s_val);
    }
    s_pure.push(l_r);

    let ds_min = 0.05 * (l_r / (n - 1) as f64);
    let det = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let is_valid = |candidate: &[f64]| {
        if candidate.windows(2).any(|w| w[1] - w[0] < ds_min) {
            return false;
        }
        let mut h_prev = at_length(rear, &rear_len, candidate[0]);
        for i in 1..n {
            let h_curr = at_length(rear, &rear_len, candidate[i]);
            let corners = [h_prev, h_curr, front[i], front[i - 1]];
            if (0..4).any(|k| {
                det(corners[k], corners[(k + 1) % 4], corners[(k + 2) % 4]) < -RANGE_TOLERANCE
            }) {
                return false;
            }
            h_prev = h_curr;
        }
        true
    };

    let endpoint_skew = |p_s: [f64; 2], p_h: [f64; 2], ts: [f64; 2], th: [f64; 2]| -> f64 {
        let c = sub(p_s, p_h);
        let clen = c[0].hypot(c[1]);
        let t = add(ts, th);
        let tlen = t[0].hypot(t[1]);
        if clen > 1.0e-12 && tlen > 1.0e-12 {
            (dot(c, t) / (clen * tlen)).abs()
        } else {
            0.0
        }
    };
    let skew_0 = endpoint_skew(front[0], rear[0], t_s[0], t_h[0]);
    let skew_1 = endpoint_skew(front[n - 1], rear[m - 1], t_s[n - 1], t_h[m - 1]);

    let no_step_jump = |candidate: &[f64]| {
        (1..n).all(|i| {
            let du = ((front_len[i] - front_len[i - 1]) / l_f).max(1.0e-9);
            let ds = (candidate[i] - candidate[i - 1]) / l_r;
            ds <= 4.5 * du
        })
    };
    if skew_0 < 0.12 && skew_1 < 0.12 && is_valid(&s_pure) && no_step_jump(&s_pure) {
        return s_pure;
    }
    if n <= 2 {
        return vec![0.0, l_r];
    }

    // Transición elíptica suave (screened-Poisson 1D) para bordes inclinados u oblicuos.
    const SCREENED_LAMBDA: f64 = 40.0;
    let smooth = |x: f64, lo: f64, hi: f64| {
        let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let m_sys = n - 2;
    let mut sub_d = Vec::with_capacity(m_sys);
    let mut diag = Vec::with_capacity(m_sys);
    let mut sup_d = Vec::with_capacity(m_sys);
    let mut rhs = Vec::with_capacity(m_sys);
    for i in 1..(n - 1) {
        let du_prev = ((front_len[i] - front_len[i - 1]) / l_f).max(1.0e-9);
        let du_next = ((front_len[i + 1] - front_len[i]) / l_f).max(1.0e-9);
        let du_mid = 0.5 * (du_prev + du_next);
        let u = front_len[i] / l_f;
        let w_in = if skew_0 >= 0.12 {
            smooth(u, 0.35, 0.80)
        } else {
            1.0
        };
        let w_out = if skew_1 >= 0.12 {
            smooth(1.0 - u, 0.10, 0.40)
        } else {
            1.0
        };
        let s_margin = (s_pure[i] / l_r).min((l_r - s_pure[i]) / l_r);
        let w_s = smooth(s_margin, 0.01, 0.11);
        let w_i = w_in * w_out * w_s;
        let lambda = SCREENED_LAMBDA * w_i * du_mid;
        sub_d.push(-1.0 / du_prev);
        diag.push(1.0 / du_prev + 1.0 / du_next + lambda);
        sup_d.push(-1.0 / du_next);
        rhs.push(lambda * s_pure[i] + if i == n - 2 { l_r / du_next } else { 0.0 });
    }
    for k in 1..m_sys {
        let factor = sub_d[k] / diag[k - 1];
        diag[k] -= factor * sup_d[k - 1];
        rhs[k] -= factor * rhs[k - 1];
    }
    let mut solved = vec![0.0; n];
    solved[0] = 0.0;
    solved[n - 1] = l_r;
    solved[n - 2] = rhs[m_sys - 1] / diag[m_sys - 1];
    for k in (0..(m_sys - 1)).rev() {
        let i = k + 1;
        solved[i] = (rhs[k] - sup_d[k] * solved[i + 1]) / diag[k];
    }
    if is_valid(&solved) {
        return solved;
    }

    for alpha in [0.1, 0.25, 0.5, 0.75, 1.0] {
        let blended: Vec<f64> = (0..n)
            .map(|i| {
                let u = front_len[i] / l_f;
                (1.0 - alpha) * s_pure[i] + alpha * (u * l_r)
            })
            .collect();
        if is_valid(&blended) {
            return blended;
        }
    }
    let mut clamped: Vec<f64> = (0..n).map(|i| (front_len[i] / l_f) * l_r).collect();
    clamped[0] = 0.0;
    clamped[n - 1] = l_r;
    for i in 1..(n - 1) {
        let max_allowed = l_r - ((n - 1 - i) as f64) * ds_min;
        clamped[i] = clamped[i].max(clamped[i - 1] + ds_min).min(max_allowed);
    }
    clamped
}

fn channel_stations(sections: impl Iterator<Item = ([f64; 2], [f64; 2])>) -> Vec<ChannelStation> {
    let mut stations: Vec<ChannelStation> = Vec::with_capacity(sections.size_hint().0);
    for (shroud_point, hub_point) in sections {
        let z = (shroud_point[0] + hub_point[0]) / 2.0;
        let r = (shroud_point[1] + hub_point[1]) / 2.0;
        let width = (shroud_point[0] - hub_point[0]).hypot(shroud_point[1] - hub_point[1]);
        let m = stations
            .last()
            .map_or(0.0, |last| last.m + (z - last.z).hypot(r - last.r));
        stations.push(ChannelStation {
            m,
            z,
            r,
            shroud_point,
            hub_point,
            width,
            area: 2.0 * std::f64::consts::PI * r * width,
        });
    }
    stations
}

/// Momento estático S = ∫ r ds de la polilínea `line` (puntos `[z, r]`) desde
/// la fracción `from_fraction` de su longitud hasta el final, en mm²: la suma
/// de ½(r_i + r_{i+1})·|Δs|, con el primer tramo cortado por interpolación.
///
/// Es el momento estático de la línea de corriente proyectada en el plano
/// meridional que usa Pfleiderer en su fórmula del factor de deslizamiento
/// (Pfleiderer, *Kreiselpumpen für Flüssigkeiten und Gase*, 5.ª ed., Springer
/// 1961). Gülich, *Centrifugal Pumps*, 4.ª ed. 2020, §3.3, p. 90 la menciona y
/// la lista como [B.1] (p. 1255), pero no escribe la ecuación.
fn static_moment(line: &[[f64; 2]], from_fraction: f64) -> f64 {
    let lengths = cumulative(line);
    let start = from_fraction * lengths[lengths.len() - 1];
    let mut points = vec![at_length(line, &lengths, start)];
    for (point, length) in line.iter().zip(&lengths) {
        if *length > start {
            points.push(*point);
        }
    }
    points
        .windows(2)
        .map(|pair| {
            0.5 * (pair[0][1] + pair[1][1])
                * (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1])
        })
        .sum()
}

/// La fracción del borde de ataque sobre el cubo. Escrita, manda. Si no, es la
/// que hace el momento estático del cubo igual al de la tapa desde su fracción.
/// Igualar S en las dos paredes, para repartir por igual la transmisión de
/// energía del álabe, es el criterio de colocación del borde que eligió hmflow
/// (spec 2026-11-08); la literatura citada en [`static_moment`] da el momento
/// estático, no este criterio. S del cubo decrece con la fracción: bisección en
/// [`EDGE_FRACTION_RANGE`]. En un límite, se queda ahí y lo anota.
fn edge_hub_fraction(
    front: &[[f64; 2]],
    rear: &[[f64; 2]],
    edge_shroud: f64,
    written: Option<f64>,
) -> (f64, EdgeAuto) {
    let s_shroud = static_moment(front, edge_shroud);
    if let Some(fraction) = written {
        let auto = EdgeAuto {
            hub_auto: false,
            s_shroud,
            s_hub: static_moment(rear, fraction),
            clamp: None,
        };
        return (fraction, auto);
    }
    let (low, high) = EDGE_FRACTION_RANGE;
    let (fraction, clamp) = if static_moment(rear, low) <= s_shroud {
        (low, Some(EdgeClamp::AtInlet))
    } else if static_moment(rear, high) > s_shroud {
        (high, Some(EdgeClamp::AtLimit))
    } else {
        let (mut lo, mut hi) = (low, high);
        while hi - lo > 1e-9 {
            let mid = 0.5 * (lo + hi);
            if static_moment(rear, mid) > s_shroud {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        (0.5 * (lo + hi), None)
    };
    let auto = EdgeAuto {
        hub_auto: true,
        s_shroud,
        s_hub: static_moment(rear, fraction),
        clamp,
    };
    (fraction, auto)
}

/// Longitud acumulada de una polilínea en cada punto.
fn cumulative(line: &[[f64; 2]]) -> Vec<f64> {
    let mut lengths = vec![0.0];
    for pair in line.windows(2) {
        let last = lengths[lengths.len() - 1];
        lengths.push(last + (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]));
    }
    lengths
}

/// La fracción de la longitud de la polilínea a la que cae el punto de ella
/// más cercano a `target`.
fn arc_fraction(line: &[[f64; 2]], target: [f64; 2]) -> f64 {
    if line.len() < 2 {
        return 0.0;
    }
    let lengths = cumulative(line);
    let total = lengths[lengths.len() - 1];
    let mut best = (f64::INFINITY, 0.0);
    for (index, pair) in line.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let span = dx * dx + dy * dy;
        let t = if span > 0.0 {
            (((target[0] - a[0]) * dx + (target[1] - a[1]) * dy) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let distance = (a[0] + t * dx - target[0]).hypot(a[1] + t * dy - target[1]);
        if distance < best.0 {
            best = (distance, lengths[index] + t * span.sqrt());
        }
    }
    if total > 0.0 { best.1 / total } else { 0.0 }
}

/// La polilínea desde la fracción `fraction` de su longitud: el punto exacto
/// de partida y los vértices que le siguen.
fn cut_from(line: &[[f64; 2]], fraction: f64) -> Vec<[f64; 2]> {
    let lengths = cumulative(line);
    let start = fraction * lengths[lengths.len() - 1];
    let mut cut = vec![at_length(line, &lengths, start)];
    for (point, length) in line.iter().zip(&lengths) {
        if *length > start {
            cut.push(*point);
        }
    }
    cut
}

/// La polilínea desde el inicio hasta la fracción `fraction` de su longitud.
fn cut_until(line: &[[f64; 2]], fraction: f64) -> Vec<[f64; 2]> {
    if line.is_empty() {
        return Vec::new();
    }
    let lengths = cumulative(line);
    let end = fraction.clamp(0.0, 1.0) * lengths[lengths.len() - 1];
    let mut cut = Vec::new();
    for (&point, &length) in line.iter().zip(&lengths) {
        if length < end - 1.0e-12 {
            cut.push(point);
        }
    }
    let tip = at_length(line, &lengths, end);
    if cut
        .last()
        .is_none_or(|last| (last[0] - tip[0]).hypot(last[1] - tip[1]) > 1.0e-12)
    {
        cut.push(tip);
    }
    cut
}

/// Tangente unitaria de salida de una pared meridional.
fn end_tangent(line: &[[f64; 2]]) -> [f64; 2] {
    let Some(&last) = line.last() else {
        return [0.0, 1.0];
    };
    for &prev in line.iter().rev().skip(1) {
        let dz = last[0] - prev[0];
        let dr = last[1] - prev[1];
        let len = dz.hypot(dr);
        if len > 1.0e-9 {
            return [dz / len, dr / len];
        }
    }
    [0.0, 1.0]
}

/// Comprueba que todos los cuadriláteros de una franja de estaciones tienen
/// jacobiano positivo y radio positivo en sus puntos interiores de Gauss.
fn quads_valid(points: &[[f64; 2]], next_boundary: Option<&[[f64; 2]]>, cells: usize) -> bool {
    let stride = cells + 1;
    let stations = points.len() / stride;
    if stations == 0 {
        return false;
    }
    let gauss = [0.211_324_865_405_187_13, 0.788_675_134_594_812_9];
    let check_pair = |prev: &[[f64; 2]], next: &[[f64; 2]]| -> bool {
        for i in 0..cells {
            let corners = [prev[i], next[i], next[i + 1], prev[i + 1]];
            for a in gauss {
                for b in gauss {
                    let shape = [(1.0 - a) * (1.0 - b), a * (1.0 - b), a * b, (1.0 - a) * b];
                    let da = [b - 1.0, 1.0 - b, b, -b];
                    let db = [a - 1.0, -a, a, 1.0 - a];
                    let radius: f64 = corners.iter().zip(shape).map(|(p, w)| p[1] * w).sum();
                    let za: f64 = corners.iter().zip(da).map(|(p, w)| p[0] * w).sum();
                    let zb: f64 = corners.iter().zip(db).map(|(p, w)| p[0] * w).sum();
                    let ra: f64 = corners.iter().zip(da).map(|(p, w)| p[1] * w).sum();
                    let rb: f64 = corners.iter().zip(db).map(|(p, w)| p[1] * w).sum();
                    let det = za * rb - zb * ra;
                    if !det.is_finite() || det <= 1.0e-9 || !radius.is_finite() || radius <= 0.0 {
                        return false;
                    }
                }
            }
        }
        true
    };
    for s in 1..stations {
        if !check_pair(
            &points[(s - 1) * stride..s * stride],
            &points[s * stride..(s + 1) * stride],
        ) {
            return false;
        }
    }
    if let Some(boundary) = next_boundary
        && !check_pair(&points[(stations - 1) * stride..], boundary)
    {
        return false;
    }
    true
}

/// El punto de la polilínea a esa longitud desde su inicio. En los extremos
/// devuelve el punto exacto.
fn at_length(line: &[[f64; 2]], lengths: &[f64], target: f64) -> [f64; 2] {
    if target <= 0.0 {
        return line[0];
    }
    for index in 1..line.len() {
        if lengths[index] >= target {
            let span = lengths[index] - lengths[index - 1];
            let t = if span > 0.0 {
                (target - lengths[index - 1]) / span
            } else {
                0.0
            };
            let (a, b) = (line[index - 1], line[index]);
            return [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
        }
    }
    line[line.len() - 1]
}

fn point_at_fraction(line: &[[f64; 2]], fraction: f64) -> Option<[f64; 2]> {
    if line.len() < 2 {
        return None;
    }
    let lengths = cumulative(line);
    let total = *lengths.last()?;
    (total > 0.0).then(|| {
        at_length(
            line,
            &lengths,
            fraction.clamp(EDGE_FRACTION_RANGE.0, EDGE_FRACTION_RANGE.1) * total,
        )
    })
}

/// Rango de una coordenada de la curva dentro de las posiciones admitidas
/// para el borde de ataque.
fn coordinate_range(line: &[[f64; 2]], axis: usize) -> Option<(f64, f64)> {
    if line.len() < 2 {
        return None;
    }
    let lengths = cumulative(line);
    let total = *lengths.last()?;
    if total <= 0.0 {
        return None;
    }
    let low = EDGE_FRACTION_RANGE.0 * total;
    let high = EDGE_FRACTION_RANGE.1 * total;
    let mut min = at_length(line, &lengths, low)[axis];
    let mut max = min;
    let mut include = |point: [f64; 2]| {
        min = min.min(point[axis]);
        max = max.max(point[axis]);
    };
    include(at_length(line, &lengths, high));
    for (point, length) in line.iter().zip(&lengths) {
        if *length > low && *length < high {
            include(*point);
        }
    }
    Some((min, max))
}

/// Fracción de arco donde la curva alcanza una coordenada, eligiendo la
/// intersección más cercana a `preferred_fraction` si la curva la cruza más de
/// una vez. Solo considera el intervalo permitido del borde de ataque.
fn fraction_at_coordinate(
    line: &[[f64; 2]],
    axis: usize,
    coordinate: f64,
    preferred_fraction: f64,
) -> Option<f64> {
    if line.len() < 2 || !coordinate.is_finite() {
        return None;
    }
    let lengths = cumulative(line);
    let total = *lengths.last()?;
    if total <= 0.0 {
        return None;
    }
    let allowed_low = EDGE_FRACTION_RANGE.0 * total;
    let allowed_high = EDGE_FRACTION_RANGE.1 * total;
    let tolerance = 1.0e-9;
    let mut best: Option<(f64, f64)> = None;

    for (index, pair) in line.windows(2).enumerate() {
        let segment_low = lengths[index].max(allowed_low);
        let segment_high = lengths[index + 1].min(allowed_high);
        if segment_low > segment_high {
            continue;
        }
        let segment_length = lengths[index + 1] - lengths[index];
        if segment_length <= 0.0 {
            continue;
        }
        let to_point = |distance: f64| {
            let t = (distance - lengths[index]) / segment_length;
            [
                pair[0][0] + t * (pair[1][0] - pair[0][0]),
                pair[0][1] + t * (pair[1][1] - pair[0][1]),
            ]
        };
        let a = to_point(segment_low);
        let b = to_point(segment_high);
        let (ca, cb) = (a[axis], b[axis]);
        let (fraction, found) = if (cb - ca).abs() <= tolerance {
            let found = (coordinate - ca).abs() <= tolerance;
            (
                (preferred_fraction * total).clamp(segment_low, segment_high) / total,
                found,
            )
        } else if coordinate >= ca.min(cb) - tolerance && coordinate <= ca.max(cb) + tolerance {
            let t = ((coordinate - ca) / (cb - ca)).clamp(0.0, 1.0);
            (
                (segment_low + t * (segment_high - segment_low)) / total,
                true,
            )
        } else {
            (0.0, false)
        };
        if found {
            let distance = (fraction - preferred_fraction).abs();
            if best.is_none_or(|(best_distance, _)| distance < best_distance) {
                best = Some((distance, fraction));
            }
        }
    }
    best.map(|(_, fraction)| fraction)
}

fn geometry_failed(error: hm_geometry::GeometryError) -> DesignError {
    DesignError::Input(format!("meridiano: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_moment_is_the_integral_of_r_ds_from_the_fraction() {
        // Recta horizontal a r = 10 y 10 mm de largo: S = 100; desde la mitad, 50.
        let line = [[0.0, 10.0], [4.0, 10.0], [10.0, 10.0]];
        assert!((static_moment(&line, 0.0) - 100.0).abs() < 1e-12);
        assert!((static_moment(&line, 0.5) - 50.0).abs() < 1e-12);
        // Recta inclinada de r = 0 a r = 10 en 10 mm: S = ½·10·10.
        let ramp = [[0.0, 0.0], [10.0, 10.0]];
        assert!((static_moment(&ramp, 0.0) - 0.5 * 10.0 * 10.0 * 2f64.sqrt()).abs() < 1e-9);
    }

    #[test]
    fn edge_hub_fraction_pins_to_the_inlet_when_the_hub_moment_is_already_smaller() {
        let front = [[0.0, 10.0], [10.0, 10.0]];
        let rear = [[0.0, 1.0], [10.0, 1.0]];
        let (fraction, auto) = edge_hub_fraction(&front, &rear, 0.0, None);
        assert_eq!(fraction, 0.0);
        assert_eq!(auto.clamp, Some(EdgeClamp::AtInlet));
        assert!(auto.hub_auto);
    }

    #[test]
    fn edge_hub_fraction_bisects_to_equal_moments() {
        let front = [[0.0, 10.0], [10.0, 10.0]];
        let rear = [[0.0, 20.0], [20.0, 20.0]];
        // S tapa = 100; S cubo(f) = 20·20·(1 − f) = 100 → f = 0,75.
        let (fraction, auto) = edge_hub_fraction(&front, &rear, 0.0, None);
        assert!((fraction - 0.75).abs() < 1e-6, "{fraction}");
        assert_eq!(auto.clamp, None);
        assert!((auto.s_hub - auto.s_shroud).abs() < 1e-4);
    }
}
