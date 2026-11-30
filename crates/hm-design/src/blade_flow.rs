//! Paso entre álabes: flujo potencial incompresible S1 en coordenadas conformes `(m, t)`.
//!
//! Fase 5:
//! - Dominio extendido periódicamente aguas arriba (`~0,4·pitch`) y aguas abajo (`~0,4·pitch`)
//!   con condición de entrada física (`c1u` / incidencia real) y condición de Kutta en el borde
//!   de salida (`w_SS(TE) = w_PS(TE)`), conservando `rows`/`areas`/`openings`/`radii` sobre el
//!   tramo del álabe.
//! - Métricas derivadas (`BladeFlowMetrics`): perfiles `w_SS(m)` y `w_PS(m)`, deceleración en
//!   succión `w_SS,máx / w_2`, carga local `(w_SS - w_PS) / w_av`, detección de flujo invertido
//!   en cara de presión (`w_PS ≤ 0`) y caída mínima de presión estática `Δp_min` en el primer
//!   20 % de la cuerda (indicador de cavitación incipiente).

use std::f64::consts::TAU;

use crate::geometry::{Fiber, ImpellerGeometry, developed_chord};
use crate::meridian::{ChannelStation, MeridionalModel};
use crate::{DesignInput, DesignResult};

const ROWS: usize = 49;
const COLS: usize = 17;
/// Semiancho de banda para la matriz simétrica periódica: conecta `(r+1, COLS-2)` con `(r, 0)`.
const BAND_WIDTH: usize = 2 * COLS;

/// Métricas derivadas del flujo 2D entre álabes (para diagnóstico y UI).
#[derive(Debug, Clone, PartialEq)]
pub struct BladeFlowMetrics {
    /// Velocidad relativa en cara de succión `w_SS(m)` (`col = 0`) sobre las filas del álabe, m/s.
    pub w_ss: Vec<f64>,
    /// Velocidad relativa en cara de presión `w_PS(m)` (`col = COLS - 1`) sobre las filas del álabe, m/s.
    pub w_ps: Vec<f64>,
    /// Carga local adimensional `(w_SS - w_PS) / w_av` a lo largo del álabe.
    pub local_loading: Vec<f64>,
    /// Razón de deceleración en cara de succión `w_SS,máx / w_2` (objetivo `< 1,5..1,6`).
    pub suction_deceleration_ratio: f64,
    /// Razón de deceleración media `w_2 / w_1` (de Haller 2D).
    pub de_haller_2d: f64,
    /// Velocidad meridional mínima en la cara de presión (`≤ 0` indica flujo invertido/remolino en PS), m/s.
    pub min_ps_meridional_speed: f64,
    /// `true` si se detecta flujo invertido en la cara de presión (`w_m,PS ≤ 0`).
    pub reverse_flow_ps: bool,
    /// Caída mínima de presión estática `Δp_min` (respecto a la media de entrada) en el primer
    /// 20 % de la cuerda, Pa (negativa indica succión / riesgo de cavitación incipiente).
    pub min_inlet_static_pressure_pa: f64,
    /// Velocidad tangencial absoluta `c2u` a la salida que satisface la condición de Kutta, m/s.
    pub kutta_c2u_m_s: f64,
    /// Carga residual adimensional `|w_SS - w_PS| / w_av` en el borde de salida (Kutta → ≈ 0).
    pub kutta_te_loading: f64,
    /// `true` si se usaron extensiones periódicas aguas arriba/abajo con condición de Kutta.
    pub periodic_extended: bool,
    /// Etiqueta del dominio (`"Paso nominal (periódico + Kutta)"` o `"Paso nominal"`).
    pub domain_label: &'static str,
}

pub struct BladePassage {
    /// Filas de ataque a salida del álabe, columnas de cara de succión (`0`) a cara de presión (`COLS - 1`).
    pub rows: Vec<[FlowPoint; COLS]>,
    /// Malla completa incluyendo extensiones periódicas aguas arriba y aguas abajo (si aplica).
    pub extended_rows: Vec<[FlowPoint; COLS]>,
    /// Rango inclusivo `(r_le, r_te)` de las filas del álabe dentro de `extended_rows`.
    pub blade_row_range: (usize, usize),
    /// Área hidráulica aproximada, normal al álabe, en m². No es la
    /// garganta geométrica del metal mecanizado.
    pub areas: Vec<f64>,
    /// Apertura normal entre álabes, en m, del mismo dominio nominal.
    pub openings: Vec<f64>,
    /// Radio de cada fila, en m. Acompaña a `openings`.
    pub radii: Vec<f64>,
    /// Métricas derivadas de succión, presión, deceleración, cavitación y Kutta.
    pub metrics: BladeFlowMetrics,
}

#[derive(Clone, Copy)]
pub struct FlowPoint {
    /// Coordenadas conformes: m = ∫ dM/r, t = θ en radianes.
    pub m: f64,
    pub t: f64,
    /// Componentes de la velocidad relativa, en m/s. t crece hacia atrás.
    pub meridional: f64,
    pub tangential: f64,
    pub absolute_speed: f64,
    /// Componente absoluta en el sentido de giro, m/s.
    pub absolute_circumferential: f64,
    /// Variaciones con respecto a la media del ataque, en Pa.
    pub static_pressure_rise: f64,
    pub total_pressure_rise: f64,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum BladeFlowError {
    #[error("El flujo 2D está disponible para los rodetes con cálculo hidráulico.")]
    ManualRotor,
    #[error(
        "El flujo 2D se calcula en secciones interiores. Elige una fibra entre el cubo y la tapa."
    )]
    Wall,
    #[error("La sección no tiene un desarrollo meridional válido para el flujo 2D.")]
    InvalidSection,
    #[error("El espesor cierra el paso entre álabes en esta sección.")]
    ClosedPassage,
    #[error("No se pudo resolver el flujo 2D en esta sección.")]
    InvalidSolution,
}

#[derive(Clone, Copy)]
struct Station {
    m: f64,
    theta: f64,
    radius: f64,
    height: f64,
    angular_thickness: f64,
    sin_beta: f64,
}

impl Station {
    fn coords(self, fraction: f64, pitch: f64) -> [f64; 2] {
        [
            self.m,
            self.theta + self.angular_thickness * 0.5 + fraction * (pitch - self.angular_thickness),
        ]
    }

    fn interpolate(self, next: Self, m: f64) -> Self {
        let fraction = (m - self.m) / (next.m - self.m);
        let lerp = |a, b| a + fraction * (b - a);
        Self {
            m,
            theta: lerp(self.theta, next.theta),
            radius: lerp(self.radius, next.radius),
            height: lerp(self.height, next.height),
            angular_thickness: lerp(self.angular_thickness, next.angular_thickness),
            sin_beta: lerp(self.sin_beta, next.sin_beta),
        }
    }
}

/// Resuelve un paso con la geometría vigente y el caudal interno de diseño,
/// usando extensiones periódicas aguas arriba/abajo (`0,4·pitch`) y condición de Kutta.
pub fn blade_passage(
    input: &DesignInput,
    design: &DesignResult,
    impeller: &ImpellerGeometry,
    meridian: Option<&MeridionalModel>,
    fiber: Option<Fiber>,
) -> Result<BladePassage, BladeFlowError> {
    blade_passage_with_rows(input, design, impeller, meridian, fiber, ROWS)
}

/// Resuelve el paso 2D S1 directamente sobre el span `span_index` de `impeller.spans`
/// (soporta cualquier número arbitrario de spans `2..=9`, incluyendo pares como `4, 6, 8`).
pub fn blade_passage_for_span(
    input: &DesignInput,
    design: &DesignResult,
    impeller: &ImpellerGeometry,
    span_index: usize,
) -> Result<BladePassage, BladeFlowError> {
    let section = impeller
        .spans
        .get(span_index)
        .ok_or(BladeFlowError::InvalidSection)?;
    let center = section.span_fraction;
    if center <= 1.0e-6 || center >= 1.0 - 1.0e-6 {
        return Err(BladeFlowError::Wall);
    }
    let flow_model = impeller
        .blade_meridional_flow()
        .ok_or(BladeFlowError::InvalidSection)?;
    if flow_model.stations.len() != section.points.len() {
        return Err(BladeFlowError::InvalidSection);
    }
    let blades = f64::from(design.selection.blade_count);
    let pitch = TAU / blades;
    let total_flow = design.qth.si / blades;
    if !pitch.is_finite() || !total_flow.is_finite() || total_flow <= 0.0 {
        return Err(BladeFlowError::InvalidSection);
    }
    let lower = impeller
        .spans
        .iter()
        .map(|s| s.span_fraction)
        .filter(|&s| s > 0.0 && s < center)
        .reduce(f64::max)
        .map_or(0.0, |s| 0.5 * (s + center));
    let upper = impeller
        .spans
        .iter()
        .map(|s| s.span_fraction)
        .filter(|&s| s < 1.0 && s > center)
        .reduce(f64::min)
        .map_or(1.0, |s| 0.5 * (s + center));
    let span_band = (upper - lower).max(1.0e-4);
    let edges = design.selection.blade_edges;
    let lengths = developed_chord(section.points.iter().map(|p| [p.z, p.r, p.theta]));
    let chord = lengths.last().copied().unwrap_or_default();
    let end = section
        .points
        .last()
        .ok_or(BladeFlowError::InvalidSection)?
        .thickness;
    let r_in = section.points[0].r;
    let cm_in = flow_model.stations[0].meridional_velocity_at(center);
    let c1u = design
        .pre_swirl
        .map_or(0.0, |ps| ps.c1u_at(r_in, cm_in));
    let stations: Vec<Station> = section
        .points
        .iter()
        .zip(&flow_model.stations)
        .zip(lengths)
        .map(|((p, s), distance)| {
            let [ps, ss] = edges.offsets_with_tip(distance, chord, center, [p.thickness, end]);
            let scale = p.r * p.beta.sin();
            let theta = p.theta - (ps + ss) * 0.5 / scale;
            let angular_thickness = (ps - ss) / scale;
            Station {
                m: p.m,
                theta,
                radius: p.r,
                height: s.band_area_m2(lower, upper) / (TAU * p.r),
                angular_thickness,
                sin_beta: p.beta.sin(),
            }
        })
        .collect();
    solve_periodic(
        &stations,
        pitch,
        total_flow * span_band,
        TAU * input.n.si,
        input.rho.si,
        ROWS,
        c1u,
    )
}

fn blade_passage_with_rows(
    input: &DesignInput,
    design: &DesignResult,
    impeller: &ImpellerGeometry,
    meridian: Option<&MeridionalModel>,
    fiber: Option<Fiber>,
    row_count: usize,
) -> Result<BladePassage, BladeFlowError> {
    let blades = f64::from(design.selection.blade_count);
    let pitch = TAU / blades;
    let flow = design.qth.si / blades;
    let edges = design.selection.blade_edges;
    let offsets = |radius: f64, beta: f64, theta, thickness, distance, chord, span| {
        let [ps, ss] = edges.offsets_with_tip(distance, chord, span, thickness);
        let scale = radius * beta.sin();
        (theta - (ps + ss) * 0.5 / scale, (ps - ss) / scale)
    };
    if !pitch.is_finite() || !flow.is_finite() || flow <= 0.0 {
        return Err(BladeFlowError::InvalidSection);
    }
    let (stations, flow, c1u) = match fiber {
        None if impeller.fibers.is_empty() => {
            let points = &impeller.blade;
            let Some(first) = points.first() else {
                return Err(BladeFlowError::InvalidSection);
            };
            let end = points.last().expect("hay puntos").thickness;
            let channel = meridian.map(MeridionalModel::channel).unwrap_or_default();
            let lengths = developed_chord(points.iter().map(|p| [0.0, p.r, p.theta]));
            let chord = lengths.last().copied().unwrap_or_default();
            let c1u = design
                .pre_swirl
                .map_or(0.0, |ps| ps.c1u_at(first.r, design.selection.cm0));
            (
                points
                    .iter()
                    .zip(lengths)
                    .map(|(p, distance)| {
                        let (theta, angular_thickness) = offsets(
                            p.r,
                            p.beta,
                            p.theta,
                            [p.thickness, end],
                            distance,
                            chord,
                            0.5,
                        );
                        Station {
                            m: (p.r / first.r).ln(),
                            theta,
                            radius: p.r,
                            height: height_at_radius(&channel, p.r * 1000.0).unwrap_or(p.width),
                            angular_thickness,
                            sin_beta: p.beta.sin(),
                        }
                    })
                    .collect::<Vec<_>>(),
                flow,
                c1u,
            )
        }
        Some(Fiber::Hub | Fiber::Shroud) => return Err(BladeFlowError::Wall),
        Some(fiber) => {
            let section = impeller
                .fibers
                .iter()
                .find(|s| s.fiber == fiber)
                .ok_or(BladeFlowError::InvalidSection)?;
            let flow_model = impeller
                .blade_meridional_flow()
                .ok_or(BladeFlowError::InvalidSection)?;
            if flow_model.stations.len() != section.points.len() {
                return Err(BladeFlowError::InvalidSection);
            }
            let center = fiber.section_index() as f64 * 0.25;
            let neighbors = impeller
                .fibers
                .iter()
                .map(|s| s.fiber.section_index() as f64 * 0.25)
                .filter(|s| *s > 0.0 && *s < 1.0);
            let lower = neighbors
                .clone()
                .filter(|s| *s < center)
                .reduce(f64::max)
                .map_or(0.0, |s| (s + center) * 0.5);
            let upper = neighbors
                .filter(|s| *s > center)
                .reduce(f64::min)
                .map_or(1.0, |s| (s + center) * 0.5);
            let span = upper - lower;
            let lengths = developed_chord(section.points.iter().map(|p| [p.z, p.r, p.theta]));
            let chord = lengths.last().copied().unwrap_or_default();
            let end = section
                .points
                .last()
                .ok_or(BladeFlowError::InvalidSection)?
                .thickness;
            let r_in = section.points[0].r;
            let cm_in = flow_model.stations[0].meridional_velocity_at(center);
            let c1u = design
                .pre_swirl
                .map_or(0.0, |ps| ps.c1u_at(r_in, cm_in));
            (
                section
                    .points
                    .iter()
                    .zip(&flow_model.stations)
                    .zip(lengths)
                    .map(|((p, s), distance)| {
                        let (theta, angular_thickness) = offsets(
                            p.r,
                            p.beta,
                            p.theta,
                            [p.thickness, end],
                            distance,
                            chord,
                            center,
                        );
                        Station {
                            m: p.m,
                            theta,
                            radius: p.r,
                            height: s.band_area_m2(lower, upper) / (TAU * p.r),
                            angular_thickness,
                            sin_beta: p.beta.sin(),
                        }
                    })
                    .collect(),
                flow * span,
                c1u,
            )
        }
        None => return Err(BladeFlowError::InvalidSection),
    };
    solve_periodic(
        &stations,
        pitch,
        flow,
        TAU * input.n.si,
        input.rho.si,
        row_count,
        c1u,
    )
}

fn equivalent_height(station: &ChannelStation) -> f64 {
    station.area / (TAU * station.r) * 0.001
}

/// El álabe cilíndrico atraviesa el canal por radio, igual que en la vista 3D.
fn height_at_radius(channel: &[ChannelStation], radius_mm: f64) -> Option<f64> {
    if radius_mm <= channel.first()?.r {
        return channel.first().map(equivalent_height);
    }
    for pair in channel.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if radius_mm <= b.r && b.r > a.r {
            let fraction = ((radius_mm - a.r) / (b.r - a.r)).clamp(0.0, 1.0);
            return Some(
                equivalent_height(a) + fraction * (equivalent_height(b) - equivalent_height(a)),
            );
        }
    }
    channel.last().map(equivalent_height)
}

fn fraction(col: usize) -> f64 {
    col as f64 / (COLS - 1) as f64
}

struct Triangle {
    nodes: [(usize, usize); 3],
    gradient: [[f64; 2]; 3],
    area: f64,
}

#[derive(Clone, Copy)]
enum NodeKind {
    Dirichlet(f64),
    Free(usize),
    Periodic { master: usize, offset: f64 },
}

fn validate_and_resample(
    stations: &[Station],
    pitch: f64,
    row_count: usize,
) -> Result<Vec<Station>, BladeFlowError> {
    if stations.len() < 2
        || row_count < 2
        || stations.windows(2).any(|w| w[1].m <= w[0].m)
        || stations.iter().any(|s| {
            ![s.m, s.theta, s.radius, s.height, s.angular_thickness]
                .iter()
                .all(|x| x.is_finite())
                || s.height <= 0.0
                || s.radius <= 0.0
        })
    {
        return Err(BladeFlowError::InvalidSection);
    }
    if stations.iter().any(|s| pitch - s.angular_thickness <= 1e-6) {
        return Err(BladeFlowError::ClosedPassage);
    }
    let length = stations[stations.len() - 1].m - stations[0].m;
    Ok((0..row_count)
        .map(|row| {
            let m = stations[0].m + length * row as f64 / (row_count - 1) as f64;
            let upper = stations
                .partition_point(|s| s.m < m)
                .clamp(1, stations.len() - 1);
            stations[upper - 1].interpolate(stations[upper], m)
        })
        .collect())
}

/// Solucionador FEM S1 con extensiones periódicas aguas arriba (`0,4·pitch`) y aguas abajo
/// (`0,4·pitch`), flujo de entrada con `c1u` y condición de Kutta exacta en el TE.
fn solve_periodic(
    stations: &[Station],
    pitch: f64,
    flow: f64,
    omega: f64,
    density: f64,
    row_count: usize,
    c1u: f64,
) -> Result<BladePassage, BladeFlowError> {
    let blade_rows = validate_and_resample(stations, pitch, row_count)?;
    let ext_len = (0.4 * pitch).min(0.8 * (blade_rows[row_count - 1].m - blade_rows[0].m));
    let pre_rows = ((row_count / 4).clamp(8, 24)).max(4);
    let post_rows = pre_rows;
    let total_rows = pre_rows + row_count + post_rows;
    let r_le = pre_rows;
    let r_te = pre_rows + row_count - 1;

    // Construir estaciones extendidas (malla C¹ continua en m, θ y r; espesor nulo fuera del álabe).
    let mut rows = Vec::with_capacity(total_rows);
    let first = blade_rows[0];
    let second = blade_rows[1];
    let dm0 = (second.m - first.m).max(1.0e-9);
    let slope_in = (second.theta - first.theta) / dm0;
    let dlnr_dm_in = ((second.radius / first.radius).ln() / dm0).clamp(0.0, 1.0);
    for i in 0..pre_rows {
        let frac = i as f64 / pre_rows as f64;
        let dm = -(1.0 - frac) * ext_len;
        let radius = (first.radius * (dlnr_dm_in * dm).exp()).max(first.radius * 0.35);
        rows.push(Station {
            m: first.m + dm,
            theta: first.theta + slope_in * dm,
            radius,
            height: first.height,
            angular_thickness: 0.0,
            sin_beta: first.sin_beta,
        });
    }
    rows.extend_from_slice(&blade_rows);
    let prev_last = blade_rows[row_count - 2];
    let last = blade_rows[row_count - 1];
    let dm1 = (last.m - prev_last.m).max(1.0e-9);
    let slope_out = (last.theta - prev_last.theta) / dm1;
    let dlnr_dm_out = ((last.radius / prev_last.radius).ln() / dm1).clamp(0.0, 1.0);
    for i in 1..=post_rows {
        let frac = i as f64 / post_rows as f64;
        let dm = frac * ext_len;
        let radius = last.radius * (dlnr_dm_out * dm).exp();
        rows.push(Station {
            m: last.m + dm,
            theta: last.theta + slope_out * dm,
            radius,
            height: last.height,
            angular_thickness: 0.0,
            sin_beta: last.sin_beta,
        });
    }

    // Numeración de incógnitas:
    // - En las filas del álabe (`r_le..=r_te`): col 0 es Dirichlet 0, col COLS-1 es Dirichlet Q.
    // - En las filas periódicas (`< r_le` o `> r_te`): col 0..COLS-1 son libres, y col COLS-1
    //   es esclava periódica de `(row, 0)` con desplazamiento `+Q`.
    let mut node_map = vec![[NodeKind::Dirichlet(0.0); COLS]; total_rows];
    let mut next_dof = 0usize;
    for row in 0..total_rows {
        if row >= r_le && row <= r_te {
            node_map[row][0] = NodeKind::Dirichlet(0.0);
            for col in 1..(COLS - 1) {
                node_map[row][col] = NodeKind::Free(next_dof);
                next_dof += 1;
            }
            node_map[row][COLS - 1] = NodeKind::Dirichlet(flow);
        } else {
            let master = next_dof;
            for col in 0..(COLS - 1) {
                node_map[row][col] = NodeKind::Free(next_dof);
                next_dof += 1;
            }
            node_map[row][COLS - 1] = NodeKind::Periodic {
                master,
                offset: flow,
            };
        }
    }

    let dof_info = |row: usize, col: usize| -> (Option<usize>, f64) {
        match node_map[row][col] {
            NodeKind::Dirichlet(val) => (None, val),
            NodeKind::Free(id) => (Some(id), 0.0),
            NodeKind::Periodic { master, offset } => (Some(master), offset),
        }
    };

    let mut triangles = Vec::with_capacity(2 * (total_rows - 1) * (COLS - 1));
    let mut matrix = vec![[0.0; BAND_WIDTH]; next_dof];
    let mut rhs_0 = vec![0.0; next_dof];
    let mut rhs_1 = vec![0.0; next_dof];

    for row in 0..(total_rows - 1) {
        let [a, b] = [rows[row], rows[row + 1]];
        let source = omega * (b.radius.powi(2) - a.radius.powi(2)) / (b.m - a.m);
        for col in 0..(COLS - 1) {
            let quad = [
                (row, col),
                (row + 1, col),
                (row + 1, col + 1),
                (row, col + 1),
            ];
            for corners in [[0, 1, 3], [1, 2, 3]] {
                let nodes = corners.map(|index| quad[index]);
                let [p, q, r] = nodes.map(|(i, j)| rows[i].coords(fraction(j), pitch));
                let twice_area = (q[0] - p[0]) * (r[1] - p[1]) - (r[0] - p[0]) * (q[1] - p[1]);
                if !twice_area.is_finite() || twice_area <= 0.0 {
                    return Err(BladeFlowError::InvalidSection);
                }
                let area = twice_area * 0.5;
                let gradient = [[q, r], [r, p], [p, q]]
                    .map(|[a, b]| [(a[1] - b[1]) / twice_area, (b[0] - a[0]) / twice_area]);
                let height = nodes.iter().map(|&(i, _)| rows[i].height).sum::<f64>() / 3.0;
                for (i, &(ri, ci)) in nodes.iter().enumerate() {
                    let (Some(dof_i), _) = dof_info(ri, ci) else {
                        continue;
                    };
                    rhs_0[dof_i] += area * source / 3.0;
                    for (j, &(rj, cj)) in nodes.iter().enumerate() {
                        let stiffness = area / height
                            * (gradient[i][0] * gradient[j][0] + gradient[i][1] * gradient[j][1]);
                        let (dof_j, offset_j) = dof_info(rj, cj);
                        if offset_j != 0.0 {
                            rhs_0[dof_i] -= stiffness * offset_j;
                        }
                        if let Some(other) = dof_j
                            && other <= dof_i
                        {
                            let dist = dof_i - other;
                            debug_assert!(dist < BAND_WIDTH);
                            matrix[dof_i][dist] += stiffness;
                        }
                    }
                }
                triangles.push(Triangle {
                    nodes,
                    gradient,
                    area,
                });
            }
        }
    }

    // Condición natural (Neumann) en frontera de entrada (row = 0):
    //   (1/b) ∂ψ/∂n = -(1/b) ∂ψ/∂m = r_in · (u_in - c1u_in)
    // Conservando r·c1u = cte desde el LE hasta la entrada del dominio extendido.
    let r_in = rows[0].radius;
    let c1u_in = if r_in > 1.0e-5 {
        c1u * (first.radius / r_in)
    } else {
        c1u
    };
    let g_in = r_in * (omega * r_in - c1u_in);
    for col in 0..(COLS - 1) {
        let t0 = rows[0].coords(fraction(col), pitch)[1];
        let t1 = rows[0].coords(fraction(col + 1), pitch)[1];
        let dt = (t1 - t0).abs();
        if let (Some(d0), _) = dof_info(0, col) {
            rhs_0[d0] += 0.5 * dt * g_in;
        }
        if let (Some(d1), _) = dof_info(0, col + 1) {
            rhs_0[d1] += 0.5 * dt * g_in;
        }
    }

    // Condición natural (Neumann) en frontera de salida (row = total_rows - 1):
    //   (1/b) ∂ψ/∂n = +(1/b) ∂ψ/∂m = -r_out · (u_out - c2u_out)
    // Descompuesta linealmente en rhs_0 (-r_out·u_out) + c2u_te · rhs_1 (+r_te, pues r_out·c2u_out = r_te·c2u_te).
    let last_idx = total_rows - 1;
    let r_out = rows[last_idx].radius;
    let g_out_0 = -r_out * (omega * r_out);
    let g_out_1 = last.radius; // r_out · c2u_out = r_te · c2u_te (vórtice libre aguas abajo)
    for col in 0..(COLS - 1) {
        let t0 = rows[last_idx].coords(fraction(col), pitch)[1];
        let t1 = rows[last_idx].coords(fraction(col + 1), pitch)[1];
        let dt = (t1 - t0).abs();
        if let (Some(d0), _) = dof_info(last_idx, col) {
            rhs_0[d0] += 0.5 * dt * g_out_0;
            rhs_1[d0] += 0.5 * dt * g_out_1;
        }
        if let (Some(d1), _) = dof_info(last_idx, col + 1) {
            rhs_0[d1] += 0.5 * dt * g_out_0;
            rhs_1[d1] += 0.5 * dt * g_out_1;
        }
    }

    // Factorizar Cholesky una sola vez y resolver ψ_0 (con offset = flow) y ψ_1 (homogéneo).
    let factor = factor_banded::<BAND_WIDTH>(matrix).ok_or(BladeFlowError::InvalidSolution)?;
    let sol_0 = backsub_banded::<BAND_WIDTH>(&factor, rhs_0);
    let sol_1 = backsub_banded::<BAND_WIDTH>(&factor, rhs_1);

    let eval_psi = |sol: &[f64], include_offset: bool, row: usize, col: usize| -> f64 {
        let (dof, off) = dof_info(row, col);
        let base = dof.map_or(0.0, |id| sol[id]);
        if include_offset { base + off } else { base }
    };

    // Promediar gradientes para ψ_0 y ψ_1 en los nodos.
    let avg_grad = |sol: &[f64], include_offset: bool| -> Vec<[[f64; 3]; COLS]> {
        let mut averaged = vec![[[0.0; 3]; COLS]; total_rows];
        for triangle in &triangles {
            let mut grad = [0.0; 2];
            for (&(row, col), derivative) in triangle.nodes.iter().zip(triangle.gradient) {
                let psi = eval_psi(sol, include_offset, row, col);
                grad[0] += psi * derivative[0];
                grad[1] += psi * derivative[1];
            }
            for &(row, col) in &triangle.nodes {
                averaged[row][col][0] += triangle.area * grad[0];
                averaged[row][col][1] += triangle.area * grad[1];
                averaged[row][col][2] += triangle.area;
            }
        }
        averaged
    };

    let grad_0 = avg_grad(&sol_0, true);
    let grad_1 = avg_grad(&sol_1, false);

    // Determinar c2u_Kutta imponiendo w_SS = w_PS en el borde de salida (condición de Kutta:
    // igualdad de velocidad/presión estática en ambas caras en el TE, sin salto artificial).
    let kutta_row = r_te.saturating_sub(1).max(r_le);
    let wall_tangent = |col: usize| -> [f64; 2] {
        let p0 = rows[kutta_row.saturating_sub(1)].coords(fraction(col), pitch);
        let p1 = rows[r_te].coords(fraction(col), pitch);
        let dm = p1[0] - p0[0];
        let dt = p1[1] - p0[1];
        let len = dm.hypot(dt).max(1.0e-12);
        [dm / len, dt / len]
    };
    let wall_speed_pair = |row: usize, col: usize, tangent: [f64; 2]| -> (f64, f64) {
        let s = rows[row];
        let [dm0, dt0, area] = grad_0[row][col];
        let [dm1, dt1, _] = grad_1[row][col];
        let scale = (area * s.radius * s.height).max(1.0e-15);
        let w0 = (dt0 / scale) * tangent[0] + (-dm0 / scale) * tangent[1];
        let w1 = (dt1 / scale) * tangent[0] + (-dm1 / scale) * tangent[1];
        (w0, w1)
    };
    let tan_ss = wall_tangent(0);
    let tan_ps = wall_tangent(COLS - 1);
    let (w_ss0, w_ss1) = wall_speed_pair(kutta_row, 0, tan_ss);
    let (w_ps0, w_ps1) = wall_speed_pair(kutta_row, COLS - 1, tan_ps);
    let denom = w_ss1 - w_ps1;
    let kutta_c2u = if denom.abs() > 1.0e-10 {
        -(w_ss0 - w_ps0) / denom
    } else {
        0.0
    };

    // Combinar campo final: grad = grad_0 + kutta_c2u * grad_1.
    let mut extended: Vec<[FlowPoint; COLS]> = rows
        .iter()
        .enumerate()
        .map(|(row_idx, &s)| {
            std::array::from_fn(|col| {
                let [m, t] = s.coords(fraction(col), pitch);
                let [dm0, dt0, area] = grad_0[row_idx][col];
                let [dm1, dt1, _] = grad_1[row_idx][col];
                let dm = dm0 + kutta_c2u * dm1;
                let dt = dt0 + kutta_c2u * dt1;
                let scale = area * s.radius * s.height;
                let (meridional, tangential) = (dt / scale, -dm / scale);
                let u = omega * s.radius;
                let absolute_speed = meridional.hypot(tangential - u);
                let static_pressure_rise =
                    0.5 * density * (u * u - meridional * meridional - tangential * tangential);
                FlowPoint {
                    m,
                    t,
                    meridional,
                    tangential,
                    absolute_speed,
                    absolute_circumferential: u - tangential,
                    static_pressure_rise,
                    total_pressure_rise: static_pressure_rise
                        + 0.5 * density * absolute_speed.powi(2),
                }
            })
        })
        .collect();

    if extended
        .iter()
        .flatten()
        .any(|p| !p.total_pressure_rise.is_finite() || !p.absolute_speed.is_finite())
    {
        return Err(BladeFlowError::InvalidSolution);
    }

    // Referenciar presiones respecto a la media en el plano de ataque del álabe (r_le).
    let inlet_mean = |value: fn(&FlowPoint) -> f64| {
        extended[r_le]
            .windows(2)
            .map(|pair| (value(&pair[0]) + value(&pair[1])) * 0.5)
            .sum::<f64>()
            / (COLS - 1) as f64
    };
    let (static_inlet, total_inlet) = (
        inlet_mean(|p| p.static_pressure_rise),
        inlet_mean(|p| p.total_pressure_rise),
    );
    for point in extended.iter_mut().flatten() {
        point.static_pressure_rise -= static_inlet;
        point.total_pressure_rise -= total_inlet;
    }

    let blade_solution: Vec<[FlowPoint; COLS]> = extended[r_le..=r_te].to_vec();
    let openings: Vec<f64> = blade_rows
        .iter()
        .map(|station| (pitch - station.angular_thickness) * station.radius * station.sin_beta)
        .collect();
    let areas = blade_rows
        .iter()
        .zip(&openings)
        .map(|(station, opening)| opening * station.height)
        .collect();
    let radii = blade_rows.iter().map(|station| station.radius).collect();
    let metrics = compute_metrics(&blade_solution, kutta_c2u, true);

    Ok(BladePassage {
        rows: blade_solution,
        extended_rows: extended,
        blade_row_range: (r_le, r_te),
        areas,
        openings,
        radii,
        metrics,
    })
}

/// Solucionador FEM directo sobre un conducto cerrado (sin extensiones periódicas),
/// conservado para verificaciones analíticas de conducto recto con paredes fijas.
#[cfg(test)]
fn solve(
    stations: &[Station],
    pitch: f64,
    flow: f64,
    omega: f64,
    density: f64,
    row_count: usize,
) -> Result<BladePassage, BladeFlowError> {
    let rows = validate_and_resample(stations, pitch, row_count)?;
    let interior = |row: usize, col: usize| {
        if row == 0 || row == row_count - 1 || col == 0 || col == COLS - 1 {
            None
        } else {
            Some((row - 1) * (COLS - 2) + col - 1)
        }
    };

    let mut triangles = Vec::with_capacity(2 * (row_count - 1) * (COLS - 1));
    let mut matrix = vec![[0.0; COLS]; (row_count - 2) * (COLS - 2)];
    let mut rhs = vec![0.0; matrix.len()];
    let boundary = |col| fraction(col) * flow;
    for row in 0..row_count - 1 {
        let [a, b] = [rows[row], rows[row + 1]];
        let source = omega * (b.radius.powi(2) - a.radius.powi(2)) / (b.m - a.m);
        for col in 0..COLS - 1 {
            let quad = [
                (row, col),
                (row + 1, col),
                (row + 1, col + 1),
                (row, col + 1),
            ];
            for corners in [[0, 1, 3], [1, 2, 3]] {
                let nodes = corners.map(|index| quad[index]);
                let [p, q, r] = nodes.map(|(i, j)| rows[i].coords(fraction(j), pitch));
                let twice_area = (q[0] - p[0]) * (r[1] - p[1]) - (r[0] - p[0]) * (q[1] - p[1]);
                if !twice_area.is_finite() || twice_area <= 0.0 {
                    return Err(BladeFlowError::InvalidSection);
                }
                let area = twice_area * 0.5;
                let gradient = [[q, r], [r, p], [p, q]]
                    .map(|[a, b]| [(a[1] - b[1]) / twice_area, (b[0] - a[0]) / twice_area]);
                let height = nodes.iter().map(|&(i, _)| rows[i].height).sum::<f64>() / 3.0;
                for (i, &(ri, ci)) in nodes.iter().enumerate() {
                    let Some(index) = interior(ri, ci) else {
                        continue;
                    };
                    rhs[index] += area * source / 3.0;
                    for (j, &(rj, cj)) in nodes.iter().enumerate() {
                        let stiffness = area / height
                            * (gradient[i][0] * gradient[j][0] + gradient[i][1] * gradient[j][1]);
                        match interior(rj, cj) {
                            Some(other) if other <= index => {
                                matrix[index][index - other] += stiffness
                            }
                            Some(_) => {}
                            None => rhs[index] -= stiffness * boundary(cj),
                        }
                    }
                }
                triangles.push(Triangle {
                    nodes,
                    gradient,
                    area,
                });
            }
        }
    }

    let factor = factor_banded::<COLS>(matrix).ok_or(BladeFlowError::InvalidSolution)?;
    let solution = backsub_banded::<COLS>(&factor, rhs);
    let mut averaged = vec![[[0.0; 3]; COLS]; row_count];
    for triangle in triangles {
        let mut grad = [0.0; 2];
        for (&(row, col), derivative) in triangle.nodes.iter().zip(triangle.gradient) {
            let psi = interior(row, col).map_or_else(|| boundary(col), |index| solution[index]);
            grad[0] += psi * derivative[0];
            grad[1] += psi * derivative[1];
        }
        for (row, col) in triangle.nodes {
            averaged[row][col][0] += triangle.area * grad[0];
            averaged[row][col][1] += triangle.area * grad[1];
            averaged[row][col][2] += triangle.area;
        }
    }

    let mut result: Vec<[_; COLS]> = rows
        .iter()
        .zip(averaged)
        .map(|(&s, grad)| {
            std::array::from_fn(|col| {
                let [m, t] = s.coords(fraction(col), pitch);
                let [dm, dt, area] = grad[col];
                let scale = area * s.radius * s.height;
                let (meridional, tangential) = (dt / scale, -dm / scale);
                let u = omega * s.radius;
                let absolute_speed = meridional.hypot(tangential - u);
                let static_pressure_rise =
                    0.5 * density * (u * u - meridional * meridional - tangential * tangential);
                FlowPoint {
                    m,
                    t,
                    meridional,
                    tangential,
                    absolute_speed,
                    absolute_circumferential: u - tangential,
                    static_pressure_rise,
                    total_pressure_rise: static_pressure_rise
                        + 0.5 * density * absolute_speed.powi(2),
                }
            })
        })
        .collect();
    if result
        .iter()
        .flatten()
        .any(|p| !p.total_pressure_rise.is_finite() || !p.absolute_speed.is_finite())
    {
        return Err(BladeFlowError::InvalidSolution);
    }
    let inlet_mean = |value: fn(&FlowPoint) -> f64| {
        result[0]
            .windows(2)
            .map(|pair| (value(&pair[0]) + value(&pair[1])) * 0.5)
            .sum::<f64>()
            / (COLS - 1) as f64
    };
    let (static_inlet, total_inlet) = (
        inlet_mean(|p| p.static_pressure_rise),
        inlet_mean(|p| p.total_pressure_rise),
    );
    for point in result.iter_mut().flatten() {
        point.static_pressure_rise -= static_inlet;
        point.total_pressure_rise -= total_inlet;
    }
    let openings: Vec<f64> = rows
        .iter()
        .map(|station| (pitch - station.angular_thickness) * station.radius * station.sin_beta)
        .collect();
    let areas = rows
        .iter()
        .zip(&openings)
        .map(|(station, opening)| opening * station.height)
        .collect();
    let radii = rows.iter().map(|station| station.radius).collect();
    let metrics = compute_metrics(&result, 0.0, false);
    Ok(BladePassage {
        extended_rows: result.clone(),
        blade_row_range: (0, row_count - 1),
        rows: result,
        areas,
        openings,
        radii,
        metrics,
    })
}

fn compute_metrics(
    blade_rows: &[[FlowPoint; COLS]],
    kutta_c2u: f64,
    periodic_extended: bool,
) -> BladeFlowMetrics {
    let n = blade_rows.len();
    let mut w_ss = Vec::with_capacity(n);
    let mut w_ps = Vec::with_capacity(n);
    let mut local_loading = Vec::with_capacity(n);
    let mut w_ss_max = 0.0_f64;
    let mut min_ps_meridional_speed = f64::INFINITY;
    let mut min_inlet_static_pressure_pa = f64::INFINITY;
    let inlet_20_rows = ((n as f64 * 0.20).ceil() as usize).clamp(1, n);

    for (i, row) in blade_rows.iter().enumerate() {
        let ss = &row[0];
        let ps = &row[COLS - 1];
        let ws = ss.meridional.hypot(ss.tangential);
        let wp = ps.meridional.hypot(ps.tangential);
        let w_av = (0.5 * (ws + wp)).max(1.0e-6);
        w_ss.push(ws);
        w_ps.push(wp);
        local_loading.push((ws - wp) / w_av);
        w_ss_max = w_ss_max.max(ws);
        min_ps_meridional_speed = min_ps_meridional_speed.min(ps.meridional);
        if i < inlet_20_rows {
            for p in row {
                min_inlet_static_pressure_pa =
                    min_inlet_static_pressure_pa.min(p.static_pressure_rise);
            }
        }
    }

    let row_mean_w = |row: &[FlowPoint; COLS]| -> f64 {
        row.iter()
            .map(|p| p.meridional.hypot(p.tangential))
            .sum::<f64>()
            / COLS as f64
    };
    let w1 = blade_rows.first().map_or(1.0, row_mean_w).max(1.0e-6);
    let w2 = blade_rows.last().map_or(1.0, row_mean_w).max(1.0e-6);
    let kutta_idx = n.saturating_sub(2).min(n.saturating_sub(1));
    let kutta_te_loading = local_loading.get(kutta_idx).copied().unwrap_or(0.0).abs();

    BladeFlowMetrics {
        w_ss,
        w_ps,
        local_loading,
        suction_deceleration_ratio: w_ss_max / w2,
        de_haller_2d: w2 / w1,
        min_ps_meridional_speed,
        reverse_flow_ps: min_ps_meridional_speed <= 0.0,
        min_inlet_static_pressure_pa,
        kutta_c2u_m_s: kutta_c2u,
        kutta_te_loading,
        periodic_extended,
        domain_label: if periodic_extended {
            "Paso nominal (periódico + Kutta)"
        } else {
            "Paso nominal"
        },
    }
}

/// Factorización Cholesky `L L^T` para la banda inferior de una matriz simétrica definida positiva.
fn factor_banded<const BW: usize>(mut lower: Vec<[f64; BW]>) -> Option<Vec<[f64; BW]>> {
    for row in 0..lower.len() {
        let first = row.saturating_sub(BW - 1);
        for col in first..=row {
            let mut value = lower[row][row - col];
            for k in first..col {
                value -= lower[row][row - k] * lower[col][col - k];
            }
            if row == col {
                if !value.is_finite() || value <= 0.0 {
                    return None;
                }
                lower[row][0] = value.sqrt();
            } else {
                lower[row][row - col] = value / lower[col][0];
            }
        }
    }
    Some(lower)
}

/// Sustitución directa y regresiva sobre el factor Cholesky `L` en banda.
fn backsub_banded<const BW: usize>(lower: &[[f64; BW]], mut rhs: Vec<f64>) -> Vec<f64> {
    for row in 0..lower.len() {
        let first = row.saturating_sub(BW - 1);
        for col in first..row {
            rhs[row] -= lower[row][row - col] * rhs[col];
        }
        rhs[row] /= lower[row][0];
    }
    for row in (0..lower.len()).rev() {
        for col in (row + 1)..(row + BW).min(lower.len()) {
            rhs[row] -= lower[col][col - row] * rhs[col];
        }
        rhs[row] /= lower[row][0];
    }
    rhs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_passage_sampling_convergence() {
        use crate::blade_edges::{BladeEdges, EdgeProfile, EdgeShape};
        use crate::geometry::geometry_with_meridian;
        use crate::meridian::meridional_model;
        use crate::{BladeShape, DesignOptions, ImpellerKind, design_with_options};
        use hm_units::parse_quantity;

        let input = DesignInput {
            q: parse_quantity("360 m3/h").unwrap(),
            h: parse_quantity("15 m").unwrap(),
            n: parse_quantity("2900 rpm").unwrap(),
            rho: parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        for (name, trailing) in [
            (
                "transicion_02",
                EdgeProfile {
                    shape: EdgeShape::Linear,
                    hub_length: 0.02,
                    shroud_length: 0.02,
                    ..EdgeProfile::default()
                },
            ),
            (
                "limado_asimetrico",
                EdgeProfile {
                    shape: EdgeShape::FiledSuction,
                    uniform: false,
                    hub_length: 0.08,
                    shroud_length: 0.13,
                    hub_end_fraction: 0.6,
                    shroud_end_fraction: 0.4,
                    ..EdgeProfile::default()
                },
            ),
            (
                "salida_inclinada",
                EdgeProfile {
                    meridional_cutoff: true,
                    ..EdgeProfile::default()
                },
            ),
        ] {
            let result = design_with_options(
                &input,
                &DesignOptions {
                    impeller: Some(ImpellerKind::SemiAxial),
                    blade_shape: BladeShape::Free3d,
                    blade_edges: BladeEdges {
                        trailing,
                        ..BladeEdges::default()
                    },
                    ..DesignOptions::default()
                },
            )
            .unwrap();
            let meridian = meridional_model(&result).unwrap();
            let geometry = geometry_with_meridian(&input, &result, &meridian).unwrap();
            assert_eq!(geometry.impeller.fibers.len(), 3);
            let q = result.qth.si / f64::from(result.selection.blade_count);
            let mut previous: Option<BladePassage> = None;
            for refinement in [1, 2, 4] {
                let rows = (ROWS - 1) * refinement + 1;
                let passage = blade_passage_with_rows(
                    &input,
                    &result,
                    &geometry.impeller,
                    Some(&meridian),
                    Some(Fiber::Mean),
                    rows,
                )
                .unwrap_or_else(|error| panic!("{name} {rows}: {error}"));
                assert_eq!(passage.rows.len(), rows);
                assert!(passage.metrics.periodic_extended);
                let q_error = |i| {
                    let row: &[FlowPoint; COLS] = &passage.rows[i];
                    let height = passage.areas[i] / passage.openings[i];
                    let recovered = row
                        .windows(2)
                        .map(|w| 0.5 * (w[0].meridional + w[1].meridional) * (w[1].t - w[0].t))
                        .sum::<f64>()
                        * height
                        * passage.radii[i];
                    100.0 * (recovered / q - 1.0)
                };
                let max_error = (0..rows).map(|i| q_error(i).abs()).fold(0.0, f64::max);
                let (speed_delta, pressure_delta) =
                    previous.as_ref().map_or((0.0_f64, 0.0_f64), |older| {
                        let mut speed = 0.0;
                        let mut pressure = 0.0;
                        for (a, b) in older.rows.iter().zip(passage.rows.iter().step_by(2)) {
                            for (old, new) in a.iter().zip(b) {
                                assert!((old.m - new.m).abs() < 1e-12);
                                speed += (old.absolute_speed - new.absolute_speed).powi(2);
                                pressure +=
                                    (old.total_pressure_rise - new.total_pressure_rise).powi(2);
                            }
                        }
                        let n = (older.rows.len() * COLS) as f64;
                        ((speed / n).sqrt(), (pressure / n).sqrt())
                    });
                assert!(max_error.is_finite());
                assert!(speed_delta.is_finite() && pressure_delta.is_finite());
                previous = Some(passage);
            }
        }
    }

    #[test]
    fn a_variable_height_recovers_velocity_and_bernoulli_pressure() {
        let inlet = Station {
            m: 0.0,
            theta: 0.0,
            radius: 0.4,
            height: 0.06,
            angular_thickness: 0.03,
            sin_beta: 1.0,
        };
        let exit = Station {
            m: 0.6,
            height: 0.03,
            ..inlet
        };
        let (pitch, flow, density) = (0.7, 0.05, 998.0);
        for rows in [49, 97, 193] {
            let passage = solve(&[inlet, exit], pitch, flow, 0.0, density, rows).unwrap();
            let reference = flow / passage.areas[0];
            for (row, area) in passage.rows.iter().zip(passage.areas) {
                let speed = flow / area;
                let pressure = 0.5 * density * (reference.powi(2) - speed.powi(2));
                for point in row {
                    assert!((point.absolute_speed - speed).abs() < 1e-10);
                    assert!((point.static_pressure_rise - pressure).abs() < 1e-6);
                    assert!(point.total_pressure_rise.abs() < 1e-6);
                }
            }
        }
    }

    #[test]
    fn periodic_variable_height_duct_recovers_exact_bernoulli() {
        let inlet = Station {
            m: 0.0,
            theta: 0.0,
            radius: 0.4,
            height: 0.06,
            angular_thickness: 0.0,
            sin_beta: 1.0,
        };
        let exit = Station {
            m: 0.6,
            height: 0.03,
            ..inlet
        };
        let (pitch, flow, density) = (0.7, 0.05, 998.0);
        let passage = solve_periodic(&[inlet, exit], pitch, flow, 0.0, density, ROWS, 0.0).unwrap();
        assert!(passage.metrics.periodic_extended);
        assert!(passage.metrics.kutta_c2u_m_s.abs() < 1e-10);
        assert!(passage.metrics.kutta_te_loading < 1e-10);
        let reference = flow / passage.areas[0];
        for (row, area) in passage.rows.iter().zip(&passage.areas) {
            let speed = flow / *area;
            let pressure = 0.5 * density * (reference.powi(2) - speed.powi(2));
            for point in row {
                assert!((point.absolute_speed - speed).abs() < 1e-9);
                assert!((point.static_pressure_rise - pressure).abs() < 1e-5);
                assert!(point.total_pressure_rise.abs() < 1e-5);
            }
        }
    }

    #[test]
    fn r1_positive_incidence_shifts_stagnation_to_ps_and_enforces_kutta_at_te() {
        use crate::geometry::geometry_with_meridian;
        use crate::meridian::meridional_model;
        use crate::{BladeShape, DesignOptions, MeanLineSetup, design_with_options};
        use hm_units::parse_quantity;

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
                incidence_deg: Some(4.0),
                mean_line: Some(MeanLineSetup::default()),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let meridian = meridional_model(&result).unwrap();
        let geometry = geometry_with_meridian(&input, &result, &meridian).unwrap();
        let passage = blade_passage(
            &input,
            &result,
            &geometry.impeller,
            Some(&meridian),
            Some(Fiber::Mean),
        )
        .expect("paso periódico R1");

        // 1) Con incidencia positiva (+4°), en la entrada (primer 15 % de la cuerda) el fluido
        //    incide sobre la cara de presión (w_PS baja) y acelera sobre la de succión (w_SS > w_PS).
        let le_check_rows = (passage.rows.len() / 6).max(2);
        let avg_w_ss_le: f64 = passage.metrics.w_ss[1..le_check_rows].iter().sum::<f64>()
            / (le_check_rows - 1) as f64;
        let avg_w_ps_le: f64 = passage.metrics.w_ps[1..le_check_rows].iter().sum::<f64>()
            / (le_check_rows - 1) as f64;
        assert!(
            avg_w_ss_le > avg_w_ps_le,
            "con incidencia +4° se espera pico de velocidad en succión (w_SS={avg_w_ss_le:.2} vs w_PS={avg_w_ps_le:.2} m/s)"
        );

        // 2) Condición de Kutta en el TE: la carga adimensional en el TE tiende a cero.
        assert!(
            passage.metrics.kutta_te_loading < 0.05,
            "carga residual en TE demasiado alta: {:.4}",
            passage.metrics.kutta_te_loading
        );
        // 3) Métricas derivadas finitas y físicas.
        assert!(passage.metrics.suction_deceleration_ratio > 0.5);
        assert!(passage.metrics.min_inlet_static_pressure_pa.is_finite());
        assert!(passage.metrics.kutta_c2u_m_s > 0.0);
    }

    #[test]
    fn constant_section_reproduces_uniform_flow_and_conserves_discharge() {
        let station = Station {
            m: 0.0,
            theta: 0.0,
            radius: 0.4,
            height: 0.06,
            angular_thickness: 0.03,
            sin_beta: 1.0,
        };
        let pitch = 0.7;
        let flow = 0.05;
        let omega = 10.0;
        let slope = 1.8;
        let exit = Station {
            m: 0.6,
            theta: 0.6 * slope,
            ..station
        };
        let solution = solve(&[station, exit], pitch, flow, omega, 998.0, ROWS).unwrap();
        let opening = station.radius * (pitch - station.angular_thickness);
        let area = opening * station.height;
        assert!(
            solution
                .openings
                .iter()
                .all(|gap| (gap - opening).abs() < 1e-12)
        );
        assert!(
            solution
                .areas
                .iter()
                .all(|value| (value - area).abs() < 1e-12)
        );
        for point in solution.rows.iter().flatten() {
            assert!((point.meridional * area - flow).abs() < 1e-12);
            assert!((point.tangential - slope * point.meridional).abs() < 1e-10);
            let absolute = point
                .meridional
                .hypot(point.tangential - omega * station.radius);
            assert!((point.absolute_speed - absolute).abs() < 1e-10);
            assert!(point.static_pressure_rise.abs() < 1e-6);
            assert!(point.total_pressure_rise.abs() < 1e-6);
        }
    }

    #[test]
    fn blocked_passage_is_reported_before_solving() {
        let inlet = Station {
            m: 0.0,
            theta: 0.0,
            radius: 0.4,
            height: 0.06,
            angular_thickness: 0.5,
            sin_beta: 1.0,
        };
        let exit = Station { m: 0.6, ..inlet };
        assert!(matches!(
            solve(&[inlet, exit], 0.5, 0.05, 10.0, 998.0, ROWS),
            Err(BladeFlowError::ClosedPassage)
        ));
    }

    #[test]
    fn rotation_redistributes_flow_across_a_radial_passage() {
        let inlet = Station {
            m: 0.0,
            theta: 0.0,
            radius: 0.4,
            height: 0.06,
            angular_thickness: 0.03,
            sin_beta: 1.0,
        };
        let exit = Station {
            m: 0.4,
            radius: 0.6,
            ..inlet
        };
        let base = solve(&[inlet, exit], 0.7, 0.05, 0.0, 998.0, ROWS).unwrap();
        let rotating = solve(&[inlet, exit], 0.7, 0.05, 10.0, 998.0, ROWS).unwrap();
        let middle = ROWS / 2;
        assert!(rotating.rows[middle][0].meridional > base.rows[middle][0].meridional);
        assert!(
            rotating.rows[middle][COLS - 1].meridional < base.rows[middle][COLS - 1].meridional
        );
    }
}
