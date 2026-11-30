//! Flujo meridional incompresible por área efectiva y por función de corriente.

use std::f64::consts::PI;

use crate::geometry::{BLADE_BETA_MIN_DEG, Fiber};
use crate::meridian::BladeMeridian;
use crate::{BLADE_BLOCKAGE_LIMIT, DesignError, DesignResult, Registry, SpanShared};

#[path = "meridional_potential.rs"]
mod potential;

const CELLS: usize = 64;
const POTENTIAL_CELLS: usize = 32;
const MM_PER_M: f64 = 1000.0;
const MAX_BLOCKAGE_ITERS: usize = 3;
const STREAMLINE_SHIFT_TOL_MM: f64 = 0.05;

/// Componentes del triángulo de velocidades en m/s y ángulos en radianes.
#[derive(Debug, Clone, Copy)]
pub struct VelocityTriangle {
    pub radius_m: f64,
    pub cm: f64,
    pub cu: f64,
    pub u: f64,
    pub beta_flow: f64,
    /// Ángulo de diseño del metal, obtenido con la velocidad meridional local,
    /// la prerrotación y el bloqueo iterado en esta fibra.
    pub beta_blade: f64,
    pub thickness_m: f64,
    /// Relación entre área geométrica y libre en esta posición.
    pub tau: f64,
    pub slip: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
pub struct SectionTriangles {
    pub inlet: VelocityTriangle,
    pub outlet: VelocityTriangle,
}

#[derive(Debug, Clone)]
pub struct FlowStation {
    /// Área de revolución libre de metal, en m².
    pub effective_area_m2: f64,
    /// Velocidad normal media en el área libre, en m/s.
    pub cm: f64,
    cumulative_area: Vec<f64>,
    cumulative_geometric_area: Vec<f64>,
    /// Función de corriente normalizada por el caudal interno.
    streamfunction: Option<Vec<f64>>,
    /// Velocidad meridional bruta (sin bloqueo) en el centro de cada celda, m/s,
    /// evaluada desde |∇ψ|/(2π·r) sobre el dominio potencial extendido.
    gross_meridional_speed: Option<Vec<f64>>,
}

impl FlowStation {
    /// Posición geométrica que corresponde a una fracción de caudal.
    fn span_at(&self, flow_fraction: f64) -> f64 {
        if flow_fraction <= 0.0 || flow_fraction >= 1.0 {
            return flow_fraction.clamp(0.0, 1.0);
        }
        let (values, target) = self.streamfunction.as_ref().map_or(
            (
                &self.cumulative_area,
                flow_fraction * self.effective_area_m2,
            ),
            |values| (values, flow_fraction),
        );
        let i = values.partition_point(|&value| value < target);
        let low = values[i - 1];
        let high = values[i];
        ((i - 1) as f64 + (target - low) / (high - low)) / (values.len() - 1) as f64
    }

    /// Área geométrica, en m², de la franja entre dos líneas de corriente.
    pub fn band_area_m2(&self, lower: f64, upper: f64) -> f64 {
        let area_at = |fraction| sample(&self.cumulative_geometric_area, self.span_at(fraction));
        area_at(upper) - area_at(lower)
    }

    /// Velocidad normal local a lo largo de la sección, en m/s.
    pub fn normal_velocity_at(&self, flow_fraction: f64) -> f64 {
        self.streamfunction.as_ref().map_or(self.cm, |psi| {
            self.local_conditions(self.span_at(flow_fraction), psi).0
        })
    }

    /// Velocidad meridional a lo largo de la línea de corriente (con bloqueo), en m/s.
    pub fn meridional_velocity_at(&self, flow_fraction: f64) -> f64 {
        let span = self.span_at(flow_fraction);
        if let (Some(psi), Some(gross)) = (
            self.streamfunction.as_ref(),
            self.gross_meridional_speed.as_ref(),
        ) {
            let (_, tau) = self.local_conditions(span, psi);
            return tau * sample_cells(gross, span);
        }
        self.normal_velocity_at(flow_fraction)
    }

    fn gross_meridional_at(&self, span: f64) -> Option<f64> {
        self.gross_meridional_speed
            .as_ref()
            .map(|gross| sample_cells(gross, span))
    }

    fn local_conditions(&self, span: f64, psi: &[f64]) -> (f64, f64) {
        let cells = self.cumulative_area.len() - 1;
        let position = (span * cells as f64 - 0.5).clamp(0.0, (cells - 1) as f64);
        let low = (position as usize).min(cells - 2);
        let weight = position - low as f64;
        let (cm0, tau0) = self.cell_conditions(low, psi[low + 1] - psi[low]);
        let (cm1, tau1) = self.cell_conditions(low + 1, psi[low + 2] - psi[low + 1]);
        (cm0 + weight * (cm1 - cm0), tau0 + weight * (tau1 - tau0))
    }

    fn cell_conditions(&self, i: usize, flow_fraction: f64) -> (f64, f64) {
        let free = self.cumulative_area[i + 1] - self.cumulative_area[i];
        let gross = self.cumulative_geometric_area[i + 1] - self.cumulative_geometric_area[i];
        (
            flow_fraction * self.cm * self.effective_area_m2 / free,
            gross / free,
        )
    }
}

fn sample_cells(values: &[f64], span: f64) -> f64 {
    let cells = values.len();
    if cells == 1 {
        return values[0];
    }
    let position = (span * cells as f64 - 0.5).clamp(0.0, (cells - 1) as f64);
    let low = (position as usize).min(cells - 2);
    let weight = position - low as f64;
    values[low] + weight * (values[low + 1] - values[low])
}

fn sample(values: &[f64], span: f64) -> f64 {
    let position = span * (values.len() - 1) as f64;
    let i = (position as usize).min(values.len() - 2);
    values[i] + (position - i as f64) * (values[i + 1] - values[i])
}

/// Velocidad meridional bruta (sin bloqueo) a lo largo de una línea de
/// corriente del dominio potencial extendido, desde aguas arriba del ataque
/// hasta aguas abajo de la descarga.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamlineProfile {
    /// Fracción de caudal Qth de la línea: 0 es el cubo y 1 la tapa.
    pub flow_fraction: f64,
    /// Arco meridional, en mm. 0 en el borde de ataque; negativo aguas arriba.
    pub s_mm: Vec<f64>,
    /// Velocidad meridional bruta |∇ψ|·Qth/(2π r), en m/s.
    pub cm: Vec<f64>,
    /// Cp = 1 − (cm / v_ref)², con v_ref = Qth / área bruta del ataque.
    pub cp: Vec<f64>,
    /// Índice del borde de ataque dentro de los vectores.
    pub leading_index: usize,
    /// Índice de la última estación del álabe (borde de salida).
    pub trailing_index: usize,
}

#[derive(Debug, Clone)]
pub struct MeridionalFlow {
    pub stations: Vec<FlowStation>,
    triangles: [Option<SectionTriangles>; 5],
    /// Perfiles de velocidad por línea de corriente. Vacío en el cálculo por
    /// área efectiva, que no resuelve el campo fuera del álabe.
    pub profiles: Vec<StreamlineProfile>,
}

const PROFILE_FRACTIONS: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

fn streamline_profiles(
    grid: &crate::meridian::ExtendedMeridianGrid,
    solved: &potential::PotentialSolution,
    cells: usize,
    flow: f64,
    v_ref: f64,
) -> Vec<StreamlineProfile> {
    let stride = cells + 1;
    let elements = grid.total_stations - 1;
    let factor = |station: usize, cell: usize| {
        let before = (station > 0).then(|| solved.cell_cm_factor[(station - 1) * cells + cell]);
        let after = (station < elements).then(|| solved.cell_cm_factor[station * cells + cell]);
        match (before, after) {
            (Some(a), Some(b)) => 0.5 * (a + b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => 0.0,
        }
    };
    PROFILE_FRACTIONS
        .iter()
        .map(|&fraction| {
            let mut s_mm = Vec::with_capacity(grid.total_stations);
            let mut cm = Vec::with_capacity(grid.total_stations);
            let mut previous: Option<[f64; 2]> = None;
            let mut arc = 0.0;
            for station in 0..grid.total_stations {
                let psi = &solved.psi[station * stride..(station + 1) * stride];
                let position = if fraction <= 0.0 {
                    0.0
                } else if fraction >= 1.0 {
                    cells as f64
                } else {
                    let i = psi.partition_point(|&v| v < fraction).clamp(1, cells);
                    (i - 1) as f64 + (fraction - psi[i - 1]) / (psi[i] - psi[i - 1])
                };
                let low = (position as usize).min(cells - 1);
                let w = position - low as f64;
                let a = grid.point(station, low);
                let b = grid.point(station, low + 1);
                let point = [a[0] + w * (b[0] - a[0]), a[1] + w * (b[1] - a[1])];
                if let Some(p) = previous {
                    arc += (point[0] - p[0]).hypot(point[1] - p[1]);
                }
                previous = Some(point);
                s_mm.push(arc);
                let centre = (position - 0.5).clamp(0.0, (cells - 1) as f64);
                let c_low = (centre as usize).min(cells.saturating_sub(2));
                let cw = centre - c_low as f64;
                let f0 = factor(station, c_low);
                let f1 = factor(station, (c_low + 1).min(cells - 1));
                cm.push(flow * (f0 + cw * (f1 - f0)));
            }
            let leading_index = grid.upstream_stations;
            let origin = s_mm[leading_index];
            s_mm.iter_mut().for_each(|s| *s -= origin);
            let cp = cm.iter().map(|v| 1.0 - (v / v_ref).powi(2)).collect();
            StreamlineProfile {
                flow_fraction: fraction,
                s_mm,
                cm,
                cp,
                leading_index,
                trailing_index: leading_index + grid.blade_stations - 1,
            }
        })
        .collect()
}

impl MeridionalFlow {
    pub fn triangles(&self, fiber: Fiber) -> Option<SectionTriangles> {
        self.triangles[fiber.section_index()]
    }

    /// Triángulos de entrada y salida en una fracción arbitraria de caudal `s ∈ [0, 1]`.
    ///
    /// Exacto en las cinco secciones base (0, 25 %, 50 %, 75 %, 100 %) e interpolado
    /// linealmente entre las dos secciones adyacentes disponibles para cualquier otro `span_count`.
    #[must_use]
    pub fn triangles_at(&self, flow_fraction: f64) -> Option<SectionTriangles> {
        let f = flow_fraction.clamp(0.0, 1.0);
        let scaled = f * 4.0;
        let lo = (scaled.floor() as usize).min(4);
        let hi = (scaled.ceil() as usize).min(4);
        let t = scaled - lo as f64;
        match (self.triangles[lo], self.triangles[hi]) {
            (Some(a), Some(b)) if lo != hi => Some(SectionTriangles {
                inlet: lerp_triangle(a.inlet, b.inlet, t),
                outlet: lerp_triangle(a.outlet, b.outlet, t),
            }),
            (Some(a), _) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => {
                // Respaldo al vecino más cercano disponible (p. ej. cubo en el eje).
                (0..5)
                    .filter_map(|i| self.triangles[i].map(|tri| ((i as f64 * 0.25 - f).abs(), tri)))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, tri)| tri)
            }
        }
    }

    /// Punto meridional [z, r] en mm, a la fracción de caudal indicada.
    pub fn point(
        &self,
        meridian: &BladeMeridian<'_>,
        station: usize,
        flow_fraction: f64,
    ) -> [f64; 2] {
        meridian.point(station, self.stations[station].span_at(flow_fraction))
    }
}

fn lerp_triangle(a: VelocityTriangle, b: VelocityTriangle, t: f64) -> VelocityTriangle {
    let l = |x: f64, y: f64| x + t * (y - x);
    let cm = l(a.cm, b.cm);
    let cu = l(a.cu, b.cu);
    let u = l(a.u, b.u);
    VelocityTriangle {
        radius_m: l(a.radius_m, b.radius_m),
        cm,
        cu,
        u,
        beta_flow: cm.atan2(u - cu),
        beta_blade: l(a.beta_blade, b.beta_blade),
        thickness_m: l(a.thickness_m, b.thickness_m),
        tau: l(a.tau, b.tau),
        slip: match (a.slip, b.slip) {
            (Some(sa), Some(sb)) => Some(l(sa, sb)),
            (Some(sa), None) => Some(sa),
            (None, Some(sb)) => Some(sb),
            (None, None) => None,
        },
    }
}

/// Calcula el flujo sobre las mismas secciones que se usan para generar el metal.
pub fn meridional_flow(
    result: &DesignResult,
    meridian: &BladeMeridian<'_>,
) -> Result<MeridionalFlow, DesignError> {
    solve(result, meridian, CELLS)
}

/// Resuelve el flujo potencial con la misma porosidad del cálculo por área efectiva.
pub(crate) fn potential_meridional_flow(
    result: &DesignResult,
    meridian: &BladeMeridian<'_>,
    reference: &MeridionalFlow,
) -> Result<MeridionalFlow, DesignError> {
    potential_flow(result, meridian, reference, POTENTIAL_CELLS)
}

fn potential_flow(
    result: &DesignResult,
    meridian: &BladeMeridian<'_>,
    reference: &MeridionalFlow,
    cells: usize,
) -> Result<MeridionalFlow, DesignError> {
    let count = meridian.stations.len();
    if count < 2 || reference.stations.len() != count {
        return Err(DesignError::Input(
            "el cálculo potencial requiere las mismas estaciones del cálculo por área efectiva"
                .into(),
        ));
    }
    let grid = meridian.extended_potential_grid(cells);
    let resample = |areas: &[f64]| {
        (0..=cells)
            .map(|i| sample(areas, i as f64 / cells as f64))
            .collect::<Vec<_>>()
    };
    let mut stations: Vec<_> = reference
        .stations
        .iter()
        .map(|station| FlowStation {
            effective_area_m2: station.effective_area_m2,
            cm: station.cm,
            cumulative_area: resample(&station.cumulative_area),
            cumulative_geometric_area: resample(&station.cumulative_geometric_area),
            streamfunction: None,
            gross_meridional_speed: None,
        })
        .collect();

    let flow = result.qth.si;
    let length = meridian.stations.last().map_or(0.0, |station| station.m);
    let blades = result.selection.blade_count;
    let inlet_thick = [
        result.inlet_hub.thickness,
        result.inlet_mean.thickness,
        result.inlet_shroud.thickness,
    ];
    let outlet_thick = [
        result.outlet_hub.thickness,
        result.outlet_mean.thickness,
        result.outlet_shroud.thickness,
    ];
    let mut previous_spans: Option<Vec<[f64; 3]>> = None;
    let mut triangles = [None; 5];
    let mut profiles = Vec::new();

    for iter in 0..MAX_BLOCKAGE_ITERS {
        let open_fraction = |ext_station: usize, i: usize| {
            if ext_station < grid.upstream_stations
                || ext_station >= grid.upstream_stations + grid.blade_stations
            {
                return 1.0;
            }
            let blade_s = ext_station - grid.upstream_stations;
            let section = &stations[blade_s];
            let gross =
                section.cumulative_geometric_area[i + 1] - section.cumulative_geometric_area[i];
            if gross <= 0.0 {
                return 1.0;
            }
            ((section.cumulative_area[i + 1] - section.cumulative_area[i]) / gross)
                .clamp(1.0 - BLADE_BLOCKAGE_LIMIT, 1.0)
        };
        let solved = potential::solve(
            grid.total_stations,
            cells,
            |s, i| grid.point(s, i),
            open_fraction,
        )?;
        let stride = cells + 1;
        let elem_count = grid.total_stations - 1;
        for (blade_s, station) in stations.iter_mut().enumerate() {
            let ext_s = grid.upstream_stations + blade_s;
            station.streamfunction =
                Some(solved.psi[ext_s * stride..(ext_s + 1) * stride].to_vec());
            // Promedio centrado de los elementos adyacentes a la estación para
            // recuperar cm_bruto = Qth·|∇ψ|/(2π·r) con precisión O(h²) en LE,
            // interior y TE sin sesgo unilateral.
            let mut gross_cm = Vec::with_capacity(cells);
            for i in 0..cells {
                let before = (ext_s > 0).then(|| solved.cell_cm_factor[(ext_s - 1) * cells + i]);
                let after = (ext_s < elem_count).then(|| solved.cell_cm_factor[ext_s * cells + i]);
                let factor = match (before, after) {
                    (Some(a), Some(b)) => 0.5 * (a + b),
                    (Some(a), None) => a,
                    (None, Some(b)) => b,
                    (None, None) => 0.0,
                };
                gross_cm.push(flow * factor);
            }
            station.gross_meridional_speed = Some(gross_cm);
        }
        let inlet_area = reference
            .stations
            .first()
            .and_then(|s| s.cumulative_geometric_area.last().copied())
            .filter(|a| *a > 0.0);
        if let Some(area) = inlet_area {
            profiles = streamline_profiles(&grid, &solved, cells, flow, flow / area);
        }
        triangles = section_triangles(result, meridian, &stations)?;

        if result.blockage_mode == crate::BlockageMode::None || iter + 1 == MAX_BLOCKAGE_ITERS {
            break;
        }
        let current_spans: Vec<[f64; 3]> = stations
            .iter()
            .map(|s| [s.span_at(0.25), s.span_at(0.5), s.span_at(0.75)])
            .collect();
        if let Some(prev) = &previous_spans {
            let max_shift = prev
                .iter()
                .zip(&current_spans)
                .enumerate()
                .flat_map(|(s, (a, b))| {
                    (0..3).map(move |k| {
                        let p0 = meridian.point(s, a[k]);
                        let p1 = meridian.point(s, b[k]);
                        (p1[0] - p0[0]).hypot(p1[1] - p0[1])
                    })
                })
                .fold(0.0_f64, f64::max);
            if max_shift < STREAMLINE_SHIFT_TOL_MM {
                break;
            }
        }
        previous_spans = Some(current_spans);

        // Actualiza la porosidad de cada celda con los ángulos reales β1B(s), β2B(s)
        // obtenidos de los triángulos potenciales sobre las líneas de corriente.
        let beta1_by_fiber = fiber_angle_table(&triangles, true);
        let beta2_by_fiber = fiber_angle_table(&triangles, false);
        for (blade_s, station) in stations.iter_mut().enumerate() {
            let progress = if length > 0.0 {
                meridian.stations[blade_s].m / length
            } else {
                0.0
            };
            let psi = station.streamfunction.as_ref().expect("psi");
            let mut open = 0.0;
            station.cumulative_area[0] = 0.0;
            for i in 0..cells {
                let p0 = meridian.point(blade_s, i as f64 / cells as f64);
                let p1 = meridian.point(blade_s, (i + 1) as f64 / cells as f64);
                let r_m = 0.5 * (p0[1] + p1[1]) / MM_PER_M;
                let flow_mid = (0.5 * (psi[i] + psi[i + 1])).clamp(0.0, 1.0);
                let t1 = span_value(inlet_thick, flow_mid);
                let t2 = span_value(outlet_thick, flow_mid);
                let thickness = t1 + progress * (t2 - t1);
                let b1 = sample_five(&beta1_by_fiber, flow_mid);
                let b2 = sample_five(&beta2_by_fiber, flow_mid);
                let beta = b1 + progress * (b2 - b1);
                let tau = crate::blockage_factor(
                    result.blockage_mode,
                    blades,
                    thickness,
                    2.0 * r_m,
                    beta,
                );
                let gross =
                    station.cumulative_geometric_area[i + 1] - station.cumulative_geometric_area[i];
                open += gross / tau;
                station.cumulative_area[i + 1] = open;
            }
            station.effective_area_m2 = open;
            station.cm = flow / open;
        }
    }

    Ok(MeridionalFlow {
        stations,
        triangles,
        profiles,
    })
}

fn fiber_angle_table(triangles: &[Option<SectionTriangles>; 5], inlet: bool) -> [f64; 5] {
    let mut out = [0.0; 5];
    let mut known = Vec::new();
    for (i, item) in triangles.iter().enumerate() {
        if let Some(pair) = item {
            let beta = if inlet {
                pair.inlet.beta_blade
            } else {
                pair.outlet.beta_blade
            };
            known.push((i, beta));
            out[i] = beta;
        }
    }
    if known.is_empty() {
        return out;
    }
    for (i, slot) in out.iter_mut().enumerate() {
        if triangles[i].is_none() {
            let nearest = known
                .iter()
                .min_by_key(|(idx, _)| idx.abs_diff(i))
                .map_or(0.0, |(_, b)| *b);
            *slot = nearest;
        }
    }
    out
}

fn sample_five(values: &[f64; 5], fraction: f64) -> f64 {
    let scaled = fraction.clamp(0.0, 1.0) * 4.0;
    let i = (scaled as usize).min(3);
    values[i] + (scaled - i as f64) * (values[i + 1] - values[i])
}

/// Interpola el metal nominal de cubo, media y tapa a través de la sección.
fn span_value([hub, mean, shroud]: [f64; 3], span: f64) -> f64 {
    if span <= 0.5 {
        hub + 2.0 * span * (mean - hub)
    } else {
        mean + (2.0 * span - 1.0) * (shroud - mean)
    }
}

fn solve(
    result: &DesignResult,
    meridian: &BladeMeridian<'_>,
    cells: usize,
) -> Result<MeridionalFlow, DesignError> {
    let length = meridian.stations.last().map_or(0.0, |station| station.m);
    let flow = result.qth.si;
    let omega = 2.0 * result.u2.si / result.d2.si;
    if !length.is_finite() || length <= 0.0 || flow <= 0.0 || !flow.is_finite() {
        return Err(DesignError::Input(
            "el canal del álabe no admite cálculo meridional".into(),
        ));
    }
    let blades = result.selection.blade_count;
    let incidence = result.inlet_mean.incidence;
    let inlet = [result.inlet_hub, result.inlet_mean, result.inlet_shroud];
    let outlet = [result.outlet_hub, result.outlet_mean, result.outlet_shroud];
    let inlet_thickness = |span| span_value(inlet.map(|triangle| triangle.thickness), span);
    let outlet_thickness = |span| span_value(outlet.map(|triangle| triangle.thickness), span);
    let outlet_beta = |span| span_value(outlet.map(|triangle| triangle.beta_b), span);
    let tau = |r, thickness, beta| {
        crate::blockage_factor(result.blockage_mode, blades, thickness, 2.0 * r, beta)
    };
    let beta_inlet = |cm: f64, r| cm.atan2(omega * r) + incidence;
    let mut stations = Vec::with_capacity(meridian.stations.len());
    for (index, station) in meridian.stations.iter().enumerate() {
        let progress = station.m / length;
        let section: Vec<_> = (0..=cells)
            .map(|i| meridian.point(index, i as f64 / cells as f64))
            .collect();
        let bands: Vec<_> = section
            .windows(2)
            .enumerate()
            .map(|(i, points)| {
                let r = (points[0][1] + points[1][1]) / 2.0;
                let area = if index == 0 {
                    meridian.leading_area(i as f64 / cells as f64, (i + 1) as f64 / cells as f64)
                } else {
                    let width = (points[1][0] - points[0][0]).hypot(points[1][1] - points[0][1]);
                    2.0 * PI * r * width
                };
                (r / MM_PER_M, area / MM_PER_M.powi(2))
            })
            .collect();
        let free_area = |r, area, fraction: f64, cm| {
            let span = fraction.clamp(0.0, 1.0);
            let t1 = inlet_thickness(span);
            let beta1 = beta_inlet(cm, r);
            let thickness = t1 + progress * (outlet_thickness(span) - t1);
            let beta = beta1 + progress * (outlet_beta(span) - beta1);
            area / tau(r, thickness, beta)
        };
        let geometric_area: f64 = bands.iter().map(|band| band.1).sum();
        if !geometric_area.is_finite() || geometric_area <= 0.0 {
            return Err(DesignError::Input(format!(
                "la estación meridional {} no tiene área de paso",
                index + 1
            )));
        }
        // El espesor y β se asignan a las líneas de diseño por caudal.
        // Integramos desde el cubo usando la fracción de caudal a media celda.
        let integrate = |cm, mut record: Option<&mut Vec<f64>>| {
            let mut open = 0.0;
            let scale = cm / flow;
            for &(r, area) in &bands {
                let midpoint = (open + 0.5 * free_area(r, area, open * scale, cm)) * scale;
                open += free_area(r, area, midpoint, cm);
                if let Some(values) = record.as_deref_mut() {
                    values.push(open);
                }
            }
            open
        };
        let gross_cm = flow / geometric_area;
        let cm = if result.blockage_mode == crate::BlockageMode::None {
            gross_cm
        } else {
            let mut low = gross_cm;
            let mut high = gross_cm / (1.0 - BLADE_BLOCKAGE_LIMIT);
            for _ in 0..32 {
                let cm = (low + high) / 2.0;
                if cm * integrate(cm, None) < flow {
                    low = cm;
                } else {
                    high = cm;
                }
            }
            (low + high) / 2.0
        };
        let mut cumulative_area = Vec::with_capacity(cells + 1);
        cumulative_area.push(0.0);
        let area = integrate(cm, Some(&mut cumulative_area));
        let cumulative_geometric_area = std::iter::once(0.0)
            .chain(bands.iter().scan(0.0, |sum, band| {
                *sum += band.1;
                Some(*sum)
            }))
            .collect();
        stations.push(FlowStation {
            effective_area_m2: area,
            cm: flow / area,
            cumulative_area,
            cumulative_geometric_area,
            streamfunction: None,
            gross_meridional_speed: None,
        });
    }
    let triangles = section_triangles(result, meridian, &stations)?;
    Ok(MeridionalFlow {
        stations,
        triangles,
        profiles: Vec::new(),
    })
}

/// Momento estático meridional S = ∫ r ds (en m²) a lo largo de la línea de
/// corriente de una fracción de caudal `fraction`.
fn streamline_static_moment_m2(
    meridian: &BladeMeridian<'_>,
    stations: &[FlowStation],
    fraction: f64,
) -> f64 {
    let mut moment = 0.0;
    let mut previous: Option<[f64; 2]> = None;
    for (s, station) in stations.iter().enumerate() {
        let p = meridian.point(s, station.span_at(fraction));
        if let Some(prev) = previous {
            let r_avg = 0.5 * (prev[1] + p[1]) / MM_PER_M;
            let ds = (p[0] - prev[0]).hypot(p[1] - prev[1]) / MM_PER_M;
            moment += r_avg * ds;
        }
        previous = Some(p);
    }
    moment
}

fn section_triangles(
    result: &DesignResult,
    meridian: &BladeMeridian<'_>,
    stations: &[FlowStation],
) -> Result<[Option<SectionTriangles>; 5], DesignError> {
    let omega = 2.0 * result.u2.si / result.d2.si;
    let blades = result.selection.blade_count;
    let inlet = [result.inlet_hub, result.inlet_mean, result.inlet_shroud];
    let outlet = [result.outlet_hub, result.outlet_mean, result.outlet_shroud];
    let registry = Registry::all();
    let mut triangles = [None; 5];
    let first = &stations[0];
    let last_index = stations.len() - 1;
    let last = &stations[last_index];
    let gross_cm_area_in = result.qth.si / *first.cumulative_geometric_area.last().unwrap_or(&1.0);
    let gross_cm_area_out = result.qth.si / *last.cumulative_geometric_area.last().unwrap_or(&1.0);
    let incidence_deg = result.inlet_mean.incidence.to_degrees();

    // Desmoldeo con la altura meridional real de cada borde: Δe_LE = b_LE·tan δ y Δe_TE = b_TE·tan δ.
    let (inlet_thick_arr, outlet_thick_arr) = if let Some(delta_deg) = result.draft_angle_deg
        && delta_deg > 0.0
    {
        let tan_d = delta_deg.to_radians().tan();
        let edge_len = |s_idx: usize| -> f64 {
            let st = &meridian.stations[s_idx];
            (st.shroud_point[0] - st.hub_point[0]).hypot(st.shroud_point[1] - st.hub_point[1])
                / MM_PER_M
        };
        let b_le = edge_len(0);
        let b_te = edge_len(last_index);
        let drop_le = b_le * tan_d;
        let drop_te = b_te * tan_d;
        let anchored = |hub: f64, shroud: f64, drop: f64| -> [f64; 3] {
            let (h, s) = match result.draft_anchor {
                crate::DraftAnchor::Hub => (hub, (hub - drop).max(1.0e-4)),
                crate::DraftAnchor::Shroud => (shroud + drop, shroud),
            };
            [h, 0.5 * (h + s), s]
        };
        let le = anchored(inlet[0].thickness, inlet[2].thickness, drop_le);
        // En salida conservar la proporción entre espesor efectivo de TE y cuerpo.
        let te_ratio_hub = if inlet[0].thickness > 0.0 {
            outlet[0].thickness / inlet[0].thickness
        } else {
            0.5
        };
        let te_ratio_shroud = if inlet[2].thickness > 0.0 {
            outlet[2].thickness / inlet[2].thickness
        } else {
            0.5
        };
        let te_body = anchored(inlet[0].thickness, inlet[2].thickness, drop_te);
        let te_h = te_body[0] * te_ratio_hub;
        let te_s = te_body[2] * te_ratio_shroud;
        (le, [te_h, 0.5 * (te_h + te_s), te_s])
    } else {
        (
            inlet.map(|triangle| triangle.thickness),
            outlet.map(|triangle| triangle.thickness),
        )
    };

    for fiber in Fiber::SECTIONS {
        let index = fiber.section_index();
        let fraction = index as f64 / 4.0;
        let s1 = first.span_at(fraction);
        let s2 = last.span_at(fraction);
        let r1 = meridian.point(0, s1)[1] / MM_PER_M;
        let r2 = meridian.point(last_index, s2)[1] / MM_PER_M;
        if r1 <= 0.0 || r2 <= 0.0 {
            continue;
        }
        let u1 = omega * r1;
        let u2 = omega * r2;
        let leading = span_value(inlet_thick_arr, fraction);
        let trailing = span_value(outlet_thick_arr, fraction);
        let beta2_fallback = span_value(outlet.map(|triangle| triangle.beta_b), fraction);

        // Velocidad meridional bruta en ataque: con solución potencial proviene
        // directamente de |∇ψ|/(2π·r) sobre el dominio extendido (sin singularidad
        // de esquina); con área efectiva es Qth / A_bruta de la sección.
        let cm1_gross = first.gross_meridional_at(s1).unwrap_or(gross_cm_area_in);
        let c1u = result
            .pre_swirl
            .map_or(0.0, |swirl| swirl.c1u_at(r1, cm1_gross));
        let (beta1_raw, tau1, _) = crate::leading_edge_for_span(
            &registry,
            result.shockless_ratio,
            incidence_deg,
            cm1_gross,
            u1,
            c1u,
            2.0 * r1,
            leading,
            (blades, result.blockage_mode),
        )?;
        let beta1_blade = beta1_raw.max(BLADE_BETA_MIN_DEG.to_radians());
        let cm1 = tau1 * cm1_gross;
        let beta1_flow = cm1.atan2(u1 - c1u);

        let cm2_gross = last.gross_meridional_at(s2).unwrap_or(gross_cm_area_out);
        let static_moment = streamline_static_moment_m2(meridian, stations, fraction);
        let s_star =
            (static_moment > 1.0e-12 && r2 > 1.0e-6).then_some(2.0 * static_moment / (r2 * r2));
        let shared = SpanShared {
            context: &result.slip_context,
            blade_count: blades,
            phi: cm2_gross / u2,
            u2: result.u2.si,
            cm2: cm2_gross,
            d2: result.d2.si,
            trailing,
            blockage: result.blockage_mode,
            momentum: result.euler_momentum_net,
            beta_mean: beta2_fallback,
            equalize: result.outlet_beta_auto && result.selection.uses_blade_fibers(),
        };
        let out_span = crate::outlet_span_for_section(
            &registry,
            &shared,
            (r1 / r2).clamp(0.0, 0.999),
            r2,
            r1 * c1u,
            s_star,
        )?;
        let tau2 = crate::blockage_factor(
            result.blockage_mode,
            blades,
            trailing,
            2.0 * r2,
            out_span.beta_b,
        );
        let cm2 = tau2 * cm2_gross;
        triangles[index] = Some(SectionTriangles {
            inlet: VelocityTriangle {
                radius_m: r1,
                cm: cm1,
                cu: c1u,
                u: u1,
                beta_flow: beta1_flow,
                beta_blade: beta1_blade,
                thickness_m: leading,
                tau: tau1,
                slip: None,
            },
            outlet: VelocityTriangle {
                radius_m: r2,
                cm: cm2,
                cu: out_span.cu,
                u: u2,
                beta_flow: cm2.atan2(u2 - out_span.cu),
                beta_blade: out_span.beta_b,
                thickness_m: trailing,
                tau: tau2,
                slip: Some(out_span.slip),
            },
        });
    }
    Ok(triangles)
}

#[cfg(test)]
mod tests {
    use hm_units::parse_quantity;

    use super::*;
    use crate::meridian::{EdgeEdit, MeridianEdits, meridional_model_with};
    use crate::{DesignInput, DesignOptions, ImpellerKind, design_with_options};

    fn semi_axial_input(q: &str, h: &str) -> DesignResult {
        let input = DesignInput {
            q: parse_quantity(q).unwrap(),
            h: parse_quantity(h).unwrap(),
            n: parse_quantity("2900 rpm").unwrap(),
            rho: parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        design_with_options(
            &input,
            &DesignOptions {
                impeller: Some(ImpellerKind::SemiAxial),
                ..Default::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn potential_flow_exposes_streamline_speed_profiles() {
        let result = semi_axial_input("360 m3/h", "15 m");
        let model = meridional_model_with(&result, &MeridianEdits::default()).unwrap();
        let channel = model.blade_meridian();
        let reference = meridional_flow(&result, &channel).unwrap();
        assert!(reference.profiles.is_empty());
        let potential = potential_meridional_flow(&result, &channel, &reference).unwrap();
        assert_eq!(potential.profiles.len(), PROFILE_FRACTIONS.len());
        for profile in &potential.profiles {
            let n = profile.cm.len();
            assert_eq!(profile.s_mm.len(), n);
            assert_eq!(profile.cp.len(), n);
            assert_eq!(
                profile.trailing_index - profile.leading_index + 1,
                channel.stations.len()
            );
            assert!(profile.s_mm[profile.leading_index].abs() < 1e-9);
            assert!(profile.s_mm.windows(2).all(|p| p[1] > p[0]));
            assert!(
                profile.s_mm[0] < 0.0 && profile.s_mm[n - 1] > profile.s_mm[profile.trailing_index]
            );
            assert!(profile.cm.iter().all(|v| v.is_finite() && *v > 0.0));
        }
        // La línea media del álabe conserva el orden de magnitud de cm.
        let mid = &potential.profiles[2];
        let expected = potential.stations[0].cm;
        let at_le = mid.cm[mid.leading_index];
        assert!(
            (at_le / expected - 1.0).abs() < 0.5,
            "{at_le} vs {expected}"
        );
    }

    #[test]
    fn mixed_flow_downstream_extension_is_longer_than_radial() {
        let semi = semi_axial_input("360 m3/h", "15 m");
        let semi_model = meridional_model_with(&semi, &MeridianEdits::default()).unwrap();
        let semi_channel = semi_model.blade_meridian();
        let semi_grid = semi_channel.extended_potential_grid(POTENTIAL_CELLS);
        let semi_down =
            semi_grid.total_stations - semi_grid.upstream_stations - semi_grid.blade_stations;
        assert_eq!(semi_down, 12);

        let semi_base = meridional_flow(&semi, &semi_channel).unwrap();
        let semi_pot = potential_meridional_flow(&semi, &semi_channel, &semi_base).unwrap();
        let mid = &semi_pot.profiles[2];
        let down_arc = mid.s_mm[mid.s_mm.len() - 1] - mid.s_mm[mid.trailing_index];
        let b2_mm = semi.b2.si * 1000.0;
        assert!(
            down_arc >= 0.70 * b2_mm,
            "extensión aguas abajo {down_arc:.2} mm < 0.70*b2 ({:.2} mm)",
            0.70 * b2_mm
        );
    }

    #[test]
    fn compare_mixed_flow_at_reference_and_near_nq_40() {
        for (q, h) in [
            ("360 m3/h", "15 m"),
            ("120 m3/h", "32 m"),
            ("120 m3/h", "30 m"),
        ] {
            let result = semi_axial_input(q, h);
            let model = meridional_model_with(&result, &MeridianEdits::default()).unwrap();
            let channel = model.blade_meridian();
            let reference = meridional_flow(&result, &channel).unwrap();
            let potential = potential_meridional_flow(&result, &channel, &reference).unwrap();
            let fine = potential_flow(&result, &channel, &reference, 2 * POTENTIAL_CELLS).unwrap();
            let mut max_offset: f64 = 0.0;
            let mut max_refinement: f64 = 0.0;
            for (i, station) in potential.stations.iter().enumerate() {
                let ref_area = reference.stations[i].effective_area_m2;
                assert!(
                    (station.effective_area_m2 - ref_area).abs() / ref_area < 0.05,
                    "estación {i}: área potencial {:.6} frente a referencia {:.6}",
                    station.effective_area_m2,
                    ref_area
                );
                for fraction in [0.25, 0.5, 0.75] {
                    let [z, r] = potential.point(&channel, i, fraction);
                    let [z0, r0] = reference.point(&channel, i, fraction);
                    let [zf, rf] = fine.point(&channel, i, fraction);
                    max_offset = max_offset.max((z - z0).hypot(r - r0));
                    max_refinement = max_refinement.max((z - zf).hypot(r - rf));
                }
            }
            assert!(max_offset > 0.1 && max_refinement < 0.2);
            let base = reference.triangles(Fiber::Mean).unwrap();
            let solved = potential.triangles(Fiber::Mean).unwrap();
            let delta_beta =
                |a: VelocityTriangle, b: VelocityTriangle| (b.beta_flow - a.beta_flow).to_degrees();
            println!(
                "{q}, {h}, nq {:.2}, Qth {:.6}, Cm1 {:.4} → {:.4}, Cm2 {:.4} → {:.4}, Δβ1 {:+.3}, Δβ2 {:+.3}, desplazamiento {:.4} mm, refinamiento {:.4} mm",
                result.nq,
                result.qth.si,
                base.inlet.cm,
                solved.inlet.cm,
                base.outlet.cm,
                solved.outlet.cm,
                delta_beta(base.inlet, solved.inlet),
                delta_beta(base.outlet, solved.outlet),
                max_offset,
                max_refinement,
            );
        }
    }

    #[test]
    fn streamtubes_conserve_flow_and_converge_on_a_curved_attack() {
        let result = semi_axial_input("120 m3/h", "45 m");
        let edits = MeridianEdits {
            edge_shroud: Some(0.3),
            edge_hub: Some(0.5),
            ..Default::default()
        };
        let straight = meridional_model_with(&result, &edits).unwrap();
        let curved = meridional_model_with(
            &result,
            &MeridianEdits {
                edge: EdgeEdit {
                    p2_offset: Some(-15.0),
                    ..Default::default()
                },
                ..edits
            },
        )
        .unwrap();
        let meridian = curved.blade_meridian();
        let solved = solve(&result, &meridian, CELLS).unwrap();
        let refined = solve(&result, &meridian, 2 * CELLS).unwrap();
        let potential = potential_meridional_flow(&result, &meridian, &solved).unwrap();
        let fine_potential =
            potential_flow(&result, &meridian, &refined, 2 * POTENTIAL_CELLS).unwrap();
        let last = solved.stations.len() - 1;
        for (i, (station, fine)) in solved.stations.iter().zip(&refined.stations).enumerate() {
            let area_at = |fraction| {
                let values = &station.cumulative_area;
                let position = station.span_at(fraction) * (values.len() - 1) as f64;
                let k = (position as usize).min(values.len() - 2);
                values[k] + (position - k as f64) * (values[k + 1] - values[k])
            };
            for band in 0..4 {
                let area = area_at((band + 1) as f64 / 4.0) - area_at(band as f64 / 4.0);
                assert!((station.cm * area - 0.25 * result.qth.si).abs() < 1e-10);
            }
            assert!((station.cm / fine.cm - 1.0).abs() < 1e-3);
            let [z, r] = solved.point(&meridian, i, 0.5);
            let [fine_z, fine_r] = refined.point(&meridian, i, 0.5);
            assert!((z - fine_z).hypot(r - fine_r) < 0.05);
        }
        for (i, station) in potential.stations.iter().enumerate() {
            let psi = station.streamfunction.as_ref().unwrap();
            let cumulative_flow = |fraction| sample(psi, station.span_at(fraction)) * result.qth.si;
            for band in 0..4 {
                let flow =
                    cumulative_flow((band + 1) as f64 / 4.0) - cumulative_flow(band as f64 / 4.0);
                assert!((flow - 0.25 * result.qth.si).abs() < 1e-12);
            }
            for fraction in [0.25, 0.5, 0.75] {
                let [z, r] = potential.point(&meridian, i, fraction);
                let [fine_z, fine_r] = fine_potential.point(&meridian, i, fraction);
                assert!((z - fine_z).hypot(r - fine_r) < 0.2);
            }
        }
        let potential_triangles = potential.triangles(Fiber::Mean).unwrap();
        assert!((potential_triangles.inlet.cm - solved.stations[0].cm).abs() > 0.01);
        // En ataque inclinado/curvo, `cm` es la magnitud meridional a lo largo
        // de la línea de corriente (`τ1·cm_bruto`), mayor o igual que la normal.
        assert!(
            potential_triangles.inlet.cm >= potential.stations[0].normal_velocity_at(0.5) * 0.98
        );
        assert!(
            (potential_triangles.inlet.cm - potential.stations[0].meridional_velocity_at(0.5))
                .abs()
                / potential_triangles.inlet.cm
                < 0.05
        );
        let straight = straight.blade_meridian();
        let base = meridional_flow(&result, &straight).unwrap();
        let straight_potential = potential_meridional_flow(&result, &straight, &base).unwrap();
        assert!(
            (potential_triangles.inlet.cm
                - straight_potential.triangles(Fiber::Mean).unwrap().inlet.cm)
                .abs()
                > 0.01
        );
        let triangles = solved.triangles(Fiber::Mean).unwrap();
        assert!((triangles.inlet.cm - base.stations[0].cm).abs() > 0.01);
        assert!((triangles.outlet.cm - solved.stations[last].cm).abs() < 1e-10);
        assert_eq!(
            triangles.inlet.radius_m,
            solved.point(&meridian, 0, 0.5)[1] / MM_PER_M
        );
        assert_eq!(
            triangles.outlet.radius_m,
            solved.point(&meridian, last, 0.5)[1] / MM_PER_M
        );
        assert_eq!(triangles.inlet.cu, 0.0);
        assert!(triangles.outlet.slip.unwrap() > 0.0);
    }

    #[test]
    fn curved_attack_wall_metal_stays_with_the_adjacent_stream() {
        use crate::geometry::{Fiber, geometry_with_meridian};
        use crate::{BladeShape, DesignOptions, ImpellerKind, design_with_options};

        let input = DesignInput {
            q: parse_quantity("120 m3/h").unwrap(),
            h: parse_quantity("45 m").unwrap(),
            n: parse_quantity("2900 rpm").unwrap(),
            rho: parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        let result = design_with_options(
            &input,
            &DesignOptions {
                impeller: Some(ImpellerKind::SemiAxial),
                blade_shape: BladeShape::Free3d,
                ..Default::default()
            },
        )
        .unwrap();
        let model = meridional_model_with(
            &result,
            &MeridianEdits {
                edge_shroud: Some(0.3),
                edge_hub: Some(0.5),
                edge: EdgeEdit {
                    p2_offset: Some(-15.0),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        let geometry = geometry_with_meridian(&input, &result, &model).unwrap();
        let flow = geometry
            .impeller
            .potential_meridional_flow
            .unwrap()
            .unwrap();
        let hub = flow.triangles(Fiber::Hub).unwrap().inlet;
        let mean = flow.triangles(Fiber::Mean).unwrap().inlet;
        let shroud = flow.triangles(Fiber::Shroud).unwrap().inlet;
        // Con el dominio meridional extendido aguas arriba, desaparece el
        // estancamiento artificial de la esquina: flujo y metal son físicos
        // en cubo y tapa sin recurrir al parche del ojo.
        assert!(
            hub.beta_flow.to_degrees() > 10.0,
            "β1_flow cubo {:.2}°",
            hub.beta_flow.to_degrees()
        );
        assert!(
            shroud.beta_flow.to_degrees() > 10.0,
            "β1_flow tapa {:.2}°",
            shroud.beta_flow.to_degrees()
        );
        assert!(
            hub.cm > 0.4 * mean.cm && shroud.cm > 0.4 * mean.cm,
            "cm1 cubo={:.3}, media={:.3}, tapa={:.3}",
            hub.cm,
            mean.cm,
            shroud.cm
        );
        assert!(
            hub.beta_blade > hub.beta_flow,
            "{:.2}° <= {:.2}°",
            hub.beta_blade.to_degrees(),
            hub.beta_flow.to_degrees()
        );
        assert!(shroud.beta_blade > shroud.beta_flow);
        let fibers = &geometry.impeller.fibers;
        let mut max_twist: f64 = 0.0;
        for station in 0..fibers[0].points.len() {
            let thetas = fibers.iter().map(|fiber| fiber.points[station].theta);
            let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
            for theta in thetas {
                low = low.min(theta);
                high = high.max(theta);
            }
            max_twist = max_twist.max(high - low);
        }
        assert!(
            max_twist.to_degrees() < 15.0,
            "torsión {:.2}°",
            max_twist.to_degrees()
        );
    }

    #[test]
    fn the_radial_sample_eliminates_corner_stagnation_and_keeps_low_twist() {
        use crate::geometry::{Fiber, geometry};
        use crate::{BladeShape, DesignOptions, design_with_options};

        // Bomba 120/45, la que abre la aplicación. Con el dominio extendido
        // aguas arriba el flujo potencial en cubo y tapa es suave y físico.
        let input = DesignInput {
            q: parse_quantity("120 m3/h").unwrap(),
            h: parse_quantity("45 m").unwrap(),
            n: parse_quantity("2900 rpm").unwrap(),
            rho: parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        let result = design_with_options(
            &input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                ..Default::default()
            },
        )
        .unwrap();
        let geometry = geometry(&input, &result).unwrap();
        let flow = geometry
            .impeller
            .potential_meridional_flow
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        let hub = flow.triangles(Fiber::Hub).unwrap().inlet;
        let mean = flow.triangles(Fiber::Mean).unwrap().inlet;
        let shroud = flow.triangles(Fiber::Shroud).unwrap().inlet;
        assert!(
            shroud.beta_flow.to_degrees() > 10.0,
            "flujo de la tapa estancado: {:.2}°",
            shroud.beta_flow.to_degrees()
        );
        assert!(
            hub.beta_flow.to_degrees() > 10.0,
            "flujo del cubo estancado: {:.2}°",
            hub.beta_flow.to_degrees()
        );
        assert!(
            hub.cm > 0.4 * mean.cm && shroud.cm > 0.4 * mean.cm,
            "cm1 cubo={:.3}, media={:.3}, tapa={:.3}",
            hub.cm,
            mean.cm,
            shroud.cm
        );
        for fiber in Fiber::SECTIONS {
            let inlet = flow.triangles(fiber).unwrap().inlet;
            let expected = (inlet.beta_flow + result.inlet_mean.incidence)
                .max(BLADE_BETA_MIN_DEG.to_radians());
            assert!(
                (inlet.beta_blade - expected).abs() < 1e-6,
                "{fiber:?} metal {:.2}° frente a {:.2}°",
                inlet.beta_blade.to_degrees(),
                expected.to_degrees()
            );
            assert!(inlet.tau >= 1.0);
        }
        let fibers = &geometry.impeller.fibers;
        let mut max_twist: f64 = 0.0;
        for station in 0..fibers[0].points.len() {
            let thetas = fibers.iter().map(|fiber| fiber.points[station].theta);
            let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
            for theta in thetas {
                low = low.min(theta);
                high = high.max(theta);
            }
            max_twist = max_twist.max(high - low);
        }
        assert!(
            max_twist.to_degrees() < 15.0,
            "torsión {:.2}°",
            max_twist.to_degrees()
        );
    }

    #[test]
    fn extended_domain_converges_and_eliminates_wall_stagnation() {
        use crate::{BladeShape, DesignOptions, ImpellerKind, design_with_options};

        let r1_input = DesignInput {
            q: parse_quantity("120 m3/h").unwrap(),
            h: parse_quantity("45 m").unwrap(),
            n: parse_quantity("2900 rpm").unwrap(),
            rho: parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        let r1 = design_with_options(
            &r1_input,
            &DesignOptions {
                blade_shape: BladeShape::Free3d,
                ..Default::default()
            },
        )
        .unwrap();
        let m2 = design_with_options(
            &r1_input,
            &DesignOptions {
                impeller: Some(ImpellerKind::SemiAxial),
                blade_shape: BladeShape::Free3d,
                ..Default::default()
            },
        )
        .unwrap();
        let m2_edits = MeridianEdits {
            edge_shroud: Some(0.3),
            edge_hub: Some(0.5),
            edge: EdgeEdit {
                p2_offset: Some(-15.0),
                ..Default::default()
            },
            ..Default::default()
        };

        for (label, result, edits) in [
            ("R1", &r1, MeridianEdits::default()),
            ("M2-curved", &m2, m2_edits),
        ] {
            let model = meridional_model_with(result, &edits).unwrap();
            let meridian = model.blade_meridian();
            let base = meridional_flow(result, &meridian).unwrap();
            let coarse = potential_flow(result, &meridian, &base, POTENTIAL_CELLS).unwrap();
            let fine = potential_flow(result, &meridian, &base, 2 * POTENTIAL_CELLS).unwrap();

            let hub = coarse.triangles(Fiber::Hub).unwrap().inlet;
            let mean = coarse.triangles(Fiber::Mean).unwrap().inlet;
            let shroud = coarse.triangles(Fiber::Shroud).unwrap().inlet;
            assert!(
                hub.cm > 0.4 * mean.cm && shroud.cm > 0.4 * mean.cm,
                "{label}: cm1 cubo={:.3}, media={:.3}, tapa={:.3}",
                hub.cm,
                mean.cm,
                shroud.cm
            );

            let fine_mean = fine.triangles(Fiber::Mean).unwrap().inlet;
            let rel_cm = (mean.cm - fine_mean.cm).abs() / fine_mean.cm;
            assert!(
                rel_cm < 0.01,
                "{label}: Δcm1 = {:.3}% (> 1%)",
                rel_cm * 100.0
            );
        }
    }

    #[test]
    fn semi_axial_euler_head_integral_recovers_target_within_half_percent() {
        let result = semi_axial_input("360 m3/h", "15 m");
        let r_hub = result.outlet_hub.radius;
        let r_shroud = result.outlet_shroud.radius;
        assert!(r_shroud > r_hub);
        let expected_d2m = 2.0 * (0.5 * (r_hub * r_hub + r_shroud * r_shroud)).sqrt();
        assert!((result.d2m.si - expected_d2m).abs() < 1e-12);
        let omega = 2.0 * result.u2.si / result.d2.si;
        assert!((result.u2m.si - omega * expected_d2m * 0.5).abs() < 1e-12);

        let model = meridional_model_with(&result, &MeridianEdits::default()).unwrap();
        let meridian = model.blade_meridian();
        let base = meridional_flow(&result, &meridian).unwrap();
        let potential = potential_meridional_flow(&result, &meridian, &base).unwrap();

        // Integral trapezoidal ponderada por caudal (5 fibras equiespaciadas en ψ).
        let weights = [0.125, 0.25, 0.25, 0.25, 0.125];
        let y_integrated: f64 = Fiber::SECTIONS
            .iter()
            .zip(weights)
            .map(|(&fiber, w)| {
                let t = potential.triangles(fiber).unwrap();
                w * (t.outlet.u * t.outlet.cu - t.inlet.u * t.inlet.cu)
            })
            .sum();
        let y_target = 9.806_65 * 15.0 / result.eta_h;
        let rel_err = (y_integrated - y_target).abs() / y_target;
        assert!(
            rel_err < 0.005,
            "integral de Euler {y_integrated:.3} J/kg frente a {y_target:.3} J/kg (error {:.3}%)",
            rel_err * 100.0
        );
    }

    #[test]
    fn shockless_ratio_applies_independently_to_every_meridional_fiber() {
        use crate::{BladeShape, DesignOptions, ImpellerKind, design_with_options};

        let ratio = 1.15;
        for (q, h, impeller) in [
            ("120 m3/h", "45 m", None),
            ("360 m3/h", "15 m", Some(ImpellerKind::SemiAxial)),
        ] {
            let input = DesignInput {
                q: parse_quantity(q).unwrap(),
                h: parse_quantity(h).unwrap(),
                n: parse_quantity("2900 rpm").unwrap(),
                rho: parse_quantity("998.2 kg/m3").unwrap(),
                eta_m: 0.95,
                npsha: None,
                nu: None,
            };
            let result = design_with_options(
                &input,
                &DesignOptions {
                    impeller,
                    blade_shape: BladeShape::Free3d,
                    shockless_ratio: Some(ratio),
                    ..Default::default()
                },
            )
            .unwrap();
            // 1D: cubo, media y tapa cumplen tan(β1B)/tan(β1_flow) == 1.15.
            for span in [result.inlet_hub, result.inlet_mean, result.inlet_shroud] {
                let got = span.beta_b.tan() / span.beta_f.tan();
                assert!((got - ratio).abs() < 1e-9, "1D ratio {got} != {ratio}");
            }
            // Meridional 3D: las 5 fibras cumplen la misma relación.
            let model = meridional_model_with(&result, &MeridianEdits::default()).unwrap();
            let meridian = model.blade_meridian();
            let base = meridional_flow(&result, &meridian).unwrap();
            let potential = potential_meridional_flow(&result, &meridian, &base).unwrap();
            for fiber in Fiber::SECTIONS {
                let inlet = potential.triangles(fiber).unwrap().inlet;
                let got = inlet.beta_blade.tan() / inlet.beta_flow.tan();
                assert!(
                    (got - ratio).abs() < 1e-9,
                    "{fiber:?}: tan(β1B)/tan(β1f) = {got} != {ratio}"
                );
            }
        }
    }

    #[test]
    fn pre_swirl_updates_euler_work_and_meridional_triangles() {
        use crate::{BladeShape, DesignOptions, ImpellerKind, PreSwirl, design_with_options};

        let input = DesignInput {
            q: parse_quantity("360 m3/h").unwrap(),
            h: parse_quantity("15 m").unwrap(),
            n: parse_quantity("2900 rpm").unwrap(),
            rho: parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        let run = |pre_swirl: Option<PreSwirl>| {
            design_with_options(
                &input,
                &DesignOptions {
                    impeller: Some(ImpellerKind::SemiAxial),
                    blade_shape: BladeShape::Free3d,
                    pre_swirl,
                    ..Default::default()
                },
            )
            .unwrap()
        };
        let zero = run(None);
        let positive = run(Some(PreSwirl::AngleDeg(75.0)));
        let counter = run(Some(PreSwirl::AngleDeg(105.0)));
        let fixed_speed = run(Some(PreSwirl::TangentialSpeed(2.0)));
        let free_vortex = run(Some(PreSwirl::SwirlMomentum(0.05)));

        assert!(positive.inlet_mean.cu > 0.0);
        assert!(counter.inlet_mean.cu < 0.0);
        assert!(positive.cu2.si > zero.cu2.si);
        assert!(counter.cu2.si < zero.cu2.si);
        assert!(positive.selection.beta2_deg > zero.selection.beta2_deg);
        assert!(counter.selection.beta2_deg < zero.selection.beta2_deg);
        assert!(positive.inlet_mean.beta_f > zero.inlet_mean.beta_f);
        assert!(counter.inlet_mean.beta_f < zero.inlet_mean.beta_f);

        for (label, res) in [
            ("angle+15", &positive),
            ("angle-15", &counter),
            ("speed+2", &fixed_speed),
            ("momentum+0.12", &free_vortex),
        ] {
            assert!(
                !res.diagnostics.iter().any(|d| d.code == "HM-DES-019"),
                "{label}: diagnóstico de Euler inesperado"
            );
            let model = meridional_model_with(res, &MeridianEdits::default()).unwrap();
            let meridian = model.blade_meridian();
            let base = meridional_flow(res, &meridian).unwrap();
            let potential = potential_meridional_flow(res, &meridian, &base).unwrap();
            let mean_in = potential.triangles(Fiber::Mean).unwrap().inlet;
            assert!(mean_in.cu.abs() > 0.1, "{label}: inlet.cu = {}", mean_in.cu);

            let weights = [0.125, 0.25, 0.25, 0.25, 0.125];
            let y_integrated: f64 = Fiber::SECTIONS
                .iter()
                .zip(weights)
                .map(|(&fiber, w)| {
                    let t = potential.triangles(fiber).unwrap();
                    w * (t.outlet.u * t.outlet.cu - t.inlet.u * t.inlet.cu)
                })
                .sum();
            let y_target = 9.806_65 * 15.0 / res.eta_h;
            let rel_err = (y_integrated - y_target).abs() / y_target;
            assert!(
                rel_err < 0.005,
                "{label}: error integral de Euler {:.3}%",
                rel_err * 100.0
            );
        }
    }

    #[test]
    fn pfleiderer_uses_real_meridional_static_moment() {
        use crate::{BladeShape, DesignOptions, ImpellerKind, SlipModel, design_with_options};

        let input = DesignInput {
            q: parse_quantity("360 m3/h").unwrap(),
            h: parse_quantity("15 m").unwrap(),
            n: parse_quantity("2900 rpm").unwrap(),
            rho: parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        let result = design_with_options(
            &input,
            &DesignOptions {
                impeller: Some(ImpellerKind::SemiAxial),
                blade_shape: BladeShape::Free3d,
                slip_model: SlipModel::Pfleiderer,
                ..Default::default()
            },
        )
        .unwrap();
        let model = meridional_model_with(&result, &MeridianEdits::default()).unwrap();
        let meridian = model.blade_meridian();
        let base = meridional_flow(&result, &meridian).unwrap();
        let potential = potential_meridional_flow(&result, &meridian, &base).unwrap();

        let mean = potential.triangles(Fiber::Mean).unwrap();
        let r1 = mean.inlet.radius_m;
        let r2 = mean.outlet.radius_m;
        let s_meridional = streamline_static_moment_m2(&meridian, &potential.stations, 0.5);
        let s_radial = 0.5 * (r2 * r2 - r1 * r1);
        assert!(
            s_meridional > s_radial * 1.05,
            "S meridional {s_meridional:.6} debe superar S radial {s_radial:.6}"
        );

        let a = 0.65;
        let beta2 = mean.outlet.beta_blade;
        let z = f64::from(result.selection.blade_count);
        let eps = r1 / r2;
        let gamma_radial = 1.0 / (1.0 + 2.0 * a * (1.0 + beta2.sin()) / (z * (1.0 - eps * eps)));
        let gamma_meridional = mean.outlet.slip.unwrap();
        assert!(
            gamma_meridional > gamma_radial,
            "γ meridional {gamma_meridional:.5} debe superar γ radial {gamma_radial:.5}"
        );
    }
}
