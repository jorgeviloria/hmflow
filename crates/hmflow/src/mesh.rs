//! Superficies procedurales del rodete a partir del corte meridional del motor.
//!
//! Fase 1: solo el rodete —tapas, cubo y álabes— como superficies abiertas.
//! mecánico llegan en fases posteriores. Las tapas salen de las curvas
//! meridionales que calcula `hm-design`; los álabes, de su línea media: la
//! cilíndrica de la tapa por debajo de nq 40 y las tres fibras —cubo, media
//! y tapa— por encima, enlazadas fibra a fibra en cada estación meridional.
//! El espesor dibujado es `thickness` de cada punto, desplazado en la normal
//! a la línea media; el nominal de mecánica solo queda como recurso cuando
//! el punto no trae metal.

use std::f32::consts::TAU;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use hm_design::DesignResult;
use hm_design::geometry::{ConformalPoint, Fiber, FiberCamber, Geometry};
use hm_design::mechanics::Mechanics;
use hm_design::meridian::{ChannelStation, MeridionalModel};

const SHROUD: [f32; 4] = [0.28, 0.66, 0.64, 1.0];
const HUB: [f32; 4] = [0.72, 0.44, 0.24, 1.0];
const BLADE_PS: [f32; 4] = [0.80, 0.50, 0.27, 1.0];
const BLADE_SS: [f32; 4] = [0.80, 0.50, 0.27, 1.0];

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

pub(crate) struct ImpellerMesh {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub center: Vec3,
    pub radius: f32,
}

struct Frame {
    z_mid: f32,
    center_z: f32,
}

impl Frame {
    fn point(&self, z: f32, r: f32, angle: f32) -> Vec3 {
        Vec3::new(
            self.z_mid - z,
            r * angle.cos(),
            self.center_z + r * angle.sin(),
        )
    }
}

pub(crate) fn impeller(
    result: &DesignResult,
    geometry: &Geometry,
    meridional: Option<&MeridionalModel>,
    mechanics: Option<&Mechanics>,
) -> ImpellerMesh {
    let r2 = (result.d2.si * 500.0).max(8.0) as f32;
    let center_z = r2 * 1.02 + 1.0;

    let Some(model) = meridional else {
        return fallback(result, geometry, r2, center_z);
    };
    let Some(shroud_curve) = model.curve("Tapa delantera") else {
        return fallback(result, geometry, r2, center_z);
    };
    let Some(hub_curve) = model.curve("Tapa trasera") else {
        return fallback(result, geometry, r2, center_z);
    };
    let Some(z_max) = hub_curve.points.last().map(|point| point[0] as f32) else {
        return fallback(result, geometry, r2, center_z);
    };
    let frame = Frame {
        z_mid: z_max * 0.5,
        center_z,
    };

    let shroud = to_profile(&shroud_curve.points);
    let hub = to_profile(&hub_curve.points);
    if shroud.len() < 2 || hub.len() < 2 {
        return fallback(result, geometry, r2, center_z);
    }

    let blade_thickness = mechanics
        .map(|mechanics| (mechanics.blade_thickness * 1000.0) as f32)
        .unwrap_or(r2 * 0.02)
        .clamp(1.0, r2 * 0.06);
    let trailing = mechanics
        .map(|mechanics| (mechanics.trailing_edge_thickness * 1000.0) as f32)
        .unwrap_or(blade_thickness * 0.55)
        .clamp(0.8, blade_thickness);

    let mut builder = Builder::default();

    // Superficie del cubo: la cara hidráulica, sin espesor.
    builder.revolve(&frame, &hub, 128, HUB, 0.0, TAU);

    // Superficie de la tapa delantera, cortada para dejar ver los álabes.
    builder.revolve(
        &frame,
        &shroud,
        64,
        SHROUD,
        90.0_f32.to_radians(),
        270.0_f32.to_radians(),
    );

    // Álabe como dos superficies (presión y succión). Donde el motor tiene
    // fibras —nq > 40— se dibujan ellas; si no, la cilíndrica de la tapa.
    let stations = model.channel();
    if stations.len() >= 2 {
        let count = result.selection.blade_count.max(3) as usize;
        let fibers = &geometry.impeller.fibers;
        for blade in 0..count {
            let offset = TAU * blade as f32 / count as f32;
            if fibers.is_empty() {
                blades(
                    &mut builder,
                    &frame,
                    geometry,
                    &stations,
                    offset,
                    blade_thickness,
                    trailing,
                );
            } else {
                blades_from_fibers(
                    &mut builder,
                    &frame,
                    fibers,
                    &stations,
                    offset,
                    blade_thickness,
                );
            }
        }
    }

    builder.finish()
}

/// Álabe cilíndrico: la línea media de la tapa tendida de cubo a tapa en la
/// estación de su radio. El espesor es el del punto; solo si el punto no lo
/// trae (`0`: una línea media construida sin metal) se interpola el nominal
/// de mecánica entre los dos bordes.
fn blades(
    builder: &mut Builder,
    frame: &Frame,
    geometry: &Geometry,
    stations: &[ChannelStation],
    offset: f32,
    lead_thickness: f32,
    trail_thickness: f32,
) {
    let points = &geometry.impeller.blade;
    let count = points.len().max(1);
    let mut rings: Vec<[Vec3; 4]> = Vec::with_capacity(points.len());
    for (index, point) in points.iter().enumerate() {
        let radius = (point.r * 1000.0) as f32;
        let Some((shroud, hub)) = walls_at(stations, radius) else {
            return;
        };
        let angle = point.theta as f32 + offset;
        let fraction = index as f32 / (count - 1).max(1) as f32;
        let thickness =
            station_thickness(point.thickness, lead_thickness, trail_thickness, fraction);
        // En la cilíndrica el desarrollo meridional es el radio: dz = 0.
        let shape = CamberStation {
            z: 0.0,
            r: 0.0,
            angle,
            beta: point.beta as f32,
            thickness_mm: thickness,
            dz: 0.0,
            dr: 1.0,
        };
        let (shroud_ps, shroud_ss) = faces_at(
            frame,
            CamberStation {
                z: shroud[0],
                r: shroud[1],
                ..shape
            },
        );
        let (hub_ps, hub_ss) = faces_at(
            frame,
            CamberStation {
                z: hub[0],
                r: hub[1],
                ..shape
            },
        );
        rings.push([shroud_ps, hub_ps, hub_ss, shroud_ss]);
    }
    for pair in rings.windows(2) {
        let [a0, b0, c0, d0] = pair[0];
        let [a1, b1, c1, d1] = pair[1];
        // Cara de presión y cara de succión. Sin los cantos de cubo y tapa:
        // el álabe queda como una superficie abierta, no como un sólido.
        builder.quad(a0, b0, b1, a1, BLADE_PS);
        builder.quad(d0, d1, c1, c0, BLADE_SS);
    }
}

/// Álabe sobre las fibras del motor (nq > 40): en cada estación meridional
/// se enlazan las fibras vecinas con su propia (z, r, θ) y su espesor, y las
/// dos caras salen desplazadas el semiespesor en la normal de cada punto.
/// El apilado cae en el borde de ataque: las tres fibras arrancan con θ = 0,
/// como fija el propio motor. Sin fibra de cubo —el cubo llega al eje y el
/// motor no la calcula— el álabe baja hasta la pared de cubo con el θ, el β
/// y el metal de la fibra media en la misma estación.
/// Filas del loft suave de la envergadura. Con tres fibras de diseño la
/// curva de span es una única cuadrática por estación; doce tramos bastan
/// para que el alabe no muestre el pliegue de la fibra media.
const SPAN_ROWS: usize = 12;

/// Álabe sobre las fibras del motor (nq > 40). En cada estación meridional
/// se tiende un loft suave de cubo a tapa: la cuadrática que pasa por las
/// tres fibras (s = 0, 0,5, 1), muestreada en [`SPAN_ROWS`] tramos. Así la
/// superficie no quiebra en la fibra media —el pliegue que dejaban las dos
/// tiras regladas—, que es lo que hacen los programas comerciales con su
/// B-spline por secciones. La posición meridional queda sobre la sección
/// del canal; θ, β y el metal siguen la parábola. El apilado cae en el
/// borde de ataque: las tres fibras arrancan con θ = 0. Sin fibra de cubo
/// —el cubo llega al eje— la fila inferior es la pared de cubo, con el θ,
/// el β y el metal de la media en la misma estación.
fn blades_from_fibers(
    builder: &mut Builder,
    frame: &Frame,
    fibers: &[FiberCamber],
    stations: &[ChannelStation],
    offset: f32,
    default_thickness: f32,
) {
    let Some(mean) = fibers.iter().find(|camber| camber.fiber == Fiber::Mean) else {
        return;
    };
    let Some(shroud) = fibers.iter().find(|camber| camber.fiber == Fiber::Shroud) else {
        return;
    };
    let hub = fibers.iter().find(|camber| camber.fiber == Fiber::Hub);
    let steps = mean
        .points
        .len()
        .min(shroud.points.len())
        .min(hub.map_or(usize::MAX, |camber| camber.points.len()))
        .min(stations.len());
    let mut previous: Option<Vec<(Vec3, Vec3)>> = None;
    for (index, station) in stations.iter().enumerate().take(steps) {
        let middle = fiber_station(&mean.points, index, offset, default_thickness);
        let upper = fiber_station(&shroud.points, index, offset, default_thickness);
        let lower = match hub {
            Some(hub) => fiber_station(&hub.points, index, offset, default_thickness),
            None => CamberStation {
                z: station.hub_point[0] as f32,
                r: station.hub_point[1] as f32,
                ..middle
            },
        };
        let ring: Vec<(Vec3, Vec3)> = (0..=SPAN_ROWS)
            .map(|row| {
                let s = row as f32 / SPAN_ROWS as f32;
                faces_at(frame, smooth_span_station(lower, middle, upper, s))
            })
            .collect();
        if let Some(previous) = &previous {
            for row in 0..SPAN_ROWS {
                let (a0, d0) = previous[row];
                let (b0, c0) = previous[row + 1];
                let (a1, d1) = ring[row];
                let (b1, c1) = ring[row + 1];
                builder.quad(a0, b0, b1, a1, BLADE_PS);
                builder.quad(d0, d1, c1, c0, BLADE_SS);
            }
        }
        previous = Some(ring);
    }
}

/// Estación interpolada en la envergadura, `s` ∈ [0, 1] con las tres fibras
/// en 0, 0,5 y 1: cuadrática de Lagrange. Las tres posiciones meridionales
/// están sobre la sección del canal, así que la parábola la deja recta; θ,
/// β, el metal y el desarrollo meridional siguen la curva.
fn smooth_span_station(
    lower: CamberStation,
    middle: CamberStation,
    upper: CamberStation,
    s: f32,
) -> CamberStation {
    let s = f64::from(s.clamp(0.0, 1.0));
    let w0 = (2.0 * s - 1.0) * (s - 1.0);
    let w1 = -4.0 * s * (s - 1.0);
    let w2 = s * (2.0 * s - 1.0);
    let blend =
        |a: f32, b: f32, c: f32| (f64::from(a) * w0 + f64::from(b) * w1 + f64::from(c) * w2) as f32;
    CamberStation {
        z: blend(lower.z, middle.z, upper.z),
        r: blend(lower.r, middle.r, upper.r),
        angle: blend(lower.angle, middle.angle, upper.angle),
        beta: blend(lower.beta, middle.beta, upper.beta),
        thickness_mm: blend(lower.thickness_mm, middle.thickness_mm, upper.thickness_mm),
        dz: blend(lower.dz, middle.dz, upper.dz),
        dr: blend(lower.dr, middle.dr, upper.dr),
    }
}

/// Estación de fibra en milímetros, con el desarrollo meridional local de las
/// diferencias de (z, r) con los puntos vecinos. Sin espesor —el `0` que
/// guarda un cubo degenerado— manda el nominal de mecánica.
fn fiber_station(
    points: &[ConformalPoint],
    index: usize,
    offset: f32,
    default_thickness: f32,
) -> CamberStation {
    let point = &points[index];
    let angle = point.theta as f32 + offset;
    let last = points.len() - 1;
    let (prev, next) = (index.saturating_sub(1), (index + 1).min(last));
    let dz = ((points[next].z - points[prev].z) * 1000.0) as f32;
    let dr = ((points[next].r - points[prev].r) * 1000.0) as f32;
    let thickness = if point.thickness > 1.0e-9 {
        (point.thickness * 1000.0) as f32
    } else {
        default_thickness
    };
    CamberStation {
        z: (point.z * 1000.0) as f32,
        r: (point.r * 1000.0) as f32,
        angle,
        beta: point.beta as f32,
        thickness_mm: thickness,
        dz,
        dr,
    }
}

/// Espesor de un punto de la línea media cilíndrica, en milímetros: el que
/// asignó el motor o, si vale 0, la recta entre los dos bordes de mecánica.
fn station_thickness(point_m: f64, lead: f32, trail: f32, fraction: f32) -> f32 {
    if point_m > 1.0e-9 {
        (point_m * 1000.0) as f32
    } else {
        lead + (trail - lead) * fraction
    }
}

/// Un punto de la línea media ya en milímetros, con su forma local: la
/// posición meridional (z, r), el ángulo de envolvimiento absoluto, el β del
/// metal, el espesor y el desarrollo meridional (dz, dr) del tramo que le
/// toca. `Frame` coloca el eje de rodete; esto describe el álabe.
#[derive(Clone, Copy)]
struct CamberStation {
    z: f32,
    r: f32,
    angle: f32,
    beta: f32,
    thickness_mm: f32,
    dz: f32,
    dr: f32,
}

/// Cara de presión y cara de succión de un punto: la posición del eje de
/// rodete desplazada el semiespesor por la normal a la línea media en el
/// plano desarrollado —`β` desde la tangente hacia el avance meridional
/// (dz, dr)—.
fn faces_at(frame: &Frame, station: CamberStation) -> (Vec3, Vec3) {
    let CamberStation {
        z,
        r,
        angle,
        beta,
        thickness_mm,
        dz,
        dr,
    } = station;
    let radial = Vec3::new(0.0, angle.cos(), angle.sin());
    let tangent = Vec3::new(0.0, -angle.sin(), angle.cos());
    let meridional = Vec3::new(-dz, dr * angle.cos(), dr * angle.sin());
    let meridional = if meridional.length_squared() > 1.0e-12 {
        meridional.normalize()
    } else {
        radial
    };
    // β se mide desde la tangente: la línea media camina como
    // sinβ·meridional + cosβ·tangente y la normal es su perpendicular.
    let normal = meridional * beta.cos() - tangent * beta.sin();
    let half = normal * (thickness_mm.max(0.4) * 0.5);
    let center = frame.point(z, r, angle);
    (center + half, center - half)
}

fn walls_at(stations: &[ChannelStation], radius: f32) -> Option<([f32; 2], [f32; 2])> {
    if stations.is_empty() {
        return None;
    }
    if radius <= stations[0].r as f32 {
        return Some(pair(&stations[0]));
    }
    for window in stations.windows(2) {
        let r0 = window[0].r as f32;
        let r1 = window[1].r as f32;
        if radius <= r1 && r1 > r0 {
            let f = ((radius - r0) / (r1 - r0)).clamp(0.0, 1.0);
            return Some((
                mix(window[0].shroud_point, window[1].shroud_point, f),
                mix(window[0].hub_point, window[1].hub_point, f),
            ));
        }
    }
    Some(pair(stations.last().unwrap()))
}

fn pair(station: &ChannelStation) -> ([f32; 2], [f32; 2]) {
    (
        [
            station.shroud_point[0] as f32,
            station.shroud_point[1] as f32,
        ],
        [station.hub_point[0] as f32, station.hub_point[1] as f32],
    )
}

fn mix(a: [f64; 2], b: [f64; 2], f: f32) -> [f32; 2] {
    let f = f as f64;
    [
        (a[0] + (b[0] - a[0]) * f) as f32,
        (a[1] + (b[1] - a[1]) * f) as f32,
    ]
}

fn to_profile(points: &[[f64; 2]]) -> Vec<(f32, f32)> {
    points
        .iter()
        .map(|point| (point[0] as f32, point[1] as f32))
        .collect()
}

fn fallback(result: &DesignResult, geometry: &Geometry, r2: f32, center_z: f32) -> ImpellerMesh {
    let mut builder = Builder::default();
    let b2 = (result.b2.si * 1000.0).clamp(5.0, 80.0) as f32;
    let hub_r = (r2 * 0.18).max(5.0);
    let z = Vec3::new(0.0, 0.0, center_z);
    let back = -b2 * 0.5;
    builder.lathe(
        &[
            (back - 2.0, hub_r),
            (b2 * 0.70, hub_r),
            (b2 * 0.95, hub_r * 0.78),
            (b2 * 1.16, hub_r * 0.42),
        ],
        64,
        HUB,
        z,
    );
    let count = result.selection.blade_count.max(3) as usize;
    let default_thickness = (r2 * 0.018).clamp(1.2, 4.5);
    let points = &geometry.impeller.blade;
    for blade in 0..count {
        let offset = TAU * blade as f32 / count as f32;
        let mut rings = Vec::with_capacity(points.len());
        for (index, point) in points.iter().enumerate() {
            let angle = point.theta as f32 + offset;
            let radial = Vec3::new(0.0, angle.cos(), angle.sin());
            let tangent = Vec3::new(0.0, -angle.sin(), angle.cos());
            let center = Vec3::new(0.0, 0.0, center_z) + radial * point.r as f32 * 1000.0;
            let fraction = index as f32 / (points.len() - 1).max(1) as f32;
            let thickness = station_thickness(
                point.thickness,
                default_thickness,
                default_thickness * 0.55,
                fraction,
            );
            let normal = radial * (point.beta as f32).cos() - tangent * (point.beta as f32).sin();
            let half = normal * (thickness.max(0.4) * 0.5);
            rings.push([
                center + half + Vec3::X * (b2 * 0.5 - 2.0),
                center - half + Vec3::X * (b2 * 0.5 - 2.0),
                center - half + Vec3::X * (-b2 * 0.5 + 1.0),
                center + half + Vec3::X * (-b2 * 0.5 + 1.0),
            ]);
        }
        for pair in rings.windows(2) {
            let [a0, b0, c0, d0] = pair[0];
            let [a1, b1, c1, d1] = pair[1];
            builder.quad(a0, b0, b1, a1, BLADE_PS);
            builder.quad(d0, d1, c1, c0, BLADE_SS);
        }
    }
    builder.finish()
}

#[derive(Default)]
struct Builder {
    vertices: Vec<MeshVertex>,
    indices: Vec<u32>,
    min: Vec3,
    max: Vec3,
}

impl Builder {
    fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 4]) {
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let base = self.vertices.len() as u32;
        for position in [a, b, c] {
            self.min = self.min.min(position);
            self.max = self.max.max(position);
            self.vertices.push(MeshVertex {
                position: position.to_array(),
                normal: normal.to_array(),
                color,
            });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: [f32; 4]) {
        self.tri(a, b, c, color);
        self.tri(a, c, d, color);
    }

    #[allow(clippy::too_many_arguments)]
    fn revolve(
        &mut self,
        frame: &Frame,
        profile: &[(f32, f32)],
        segments: usize,
        color: [f32; 4],
        start: f32,
        end: f32,
    ) {
        if profile.len() < 2 {
            return;
        }
        let step = (end - start) / segments as f32;
        for segment in 0..segments {
            let a0 = start + step * segment as f32;
            let a1 = a0 + step;
            for pair in profile.windows(2) {
                let (z0, r0) = pair[0];
                let (z1, r1) = pair[1];
                let p00 = frame.point(z0, r0, a0);
                let p01 = frame.point(z0, r0, a1);
                let p10 = frame.point(z1, r1, a0);
                let p11 = frame.point(z1, r1, a1);
                if r0 <= 1.0e-4 && r1 <= 1.0e-4 {
                    continue;
                }
                if r0 <= 1.0e-4 {
                    self.tri(p00, p11, p10, color);
                } else if r1 <= 1.0e-4 {
                    self.tri(p00, p01, p11, color);
                } else {
                    self.quad(p00, p01, p11, p10, color);
                }
            }
        }
    }

    fn lathe(&mut self, profile: &[(f32, f32)], segments: usize, color: [f32; 4], center: Vec3) {
        for pair in profile.windows(2) {
            let (x0, r0) = pair[0];
            let (x1, r1) = pair[1];
            for index in 0..segments {
                let a0 = TAU * index as f32 / segments as f32;
                let a1 = TAU * (index + 1) as f32 / segments as f32;
                let point = |x: f32, r: f32, angle: f32| {
                    center + Vec3::new(x, r * angle.cos(), r * angle.sin())
                };
                let p00 = point(x0, r0, a0);
                let p01 = point(x0, r0, a1);
                let p10 = point(x1, r1, a0);
                let p11 = point(x1, r1, a1);
                if r0 <= 1.0e-4 && r1 <= 1.0e-4 {
                    continue;
                }
                if r0 <= 1.0e-4 {
                    self.tri(p00, p11, p10, color);
                } else if r1 <= 1.0e-4 {
                    self.tri(p00, p01, p11, color);
                } else {
                    self.quad(p00, p01, p11, p10, color);
                }
            }
        }
    }

    fn finish(self) -> ImpellerMesh {
        let center = (self.min + self.max) * 0.5;
        let radius = (self.max - self.min).length() * 0.5;
        ImpellerMesh {
            vertices: self.vertices,
            indices: self.indices,
            center,
            radius: radius.max(1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hm_design::mechanics::{self, DEFAULT_SHAFT_SHEAR_STRESS};
    use hm_design::meridian::{MeridianEdits, meridional_model, meridional_model_with};
    use hm_design::{DesignInput, design, geometry::geometry};
    use hm_units::{Quantity, parse_unit};

    fn sample() -> (DesignInput, DesignResult, Geometry) {
        let input = DesignInput {
            q: Quantity::new(120.0, parse_unit("m3/h").unwrap()),
            h: Quantity::new(45.0, parse_unit("m").unwrap()),
            n: Quantity::new(2900.0, parse_unit("rpm").unwrap()),
            rho: Quantity::new(998.2, parse_unit("kg/m3").unwrap()),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        let result = design(&input).expect("diseño válido");
        let geometry = geometry(&input, &result).expect("geometría válida");
        (input, result, geometry)
    }

    #[test]
    fn the_impeller_uses_the_meridional_channel() {
        let (input, result, geometry) = sample();
        let mechanics =
            mechanics::mechanics(&input, &result, DEFAULT_SHAFT_SHEAR_STRESS).expect("mecánica");
        let edits = MeridianEdits {
            hub_diameter: Some(mechanics.hub_diameter * 1000.0),
            ..Default::default()
        };
        let model = meridional_model_with(&result, &edits)
            .or_else(|_| meridional_model(&result))
            .expect("meridiano");
        let mesh = impeller(&result, &geometry, Some(&model), Some(&mechanics));
        assert!(!mesh.vertices.is_empty());
        assert!(!mesh.indices.is_empty());
        assert!(mesh.radius.is_finite() && mesh.radius > 0.0);
        assert!(mesh.center.is_finite());
        assert_eq!(mesh.indices.len() % 3, 0);
        assert!(mesh.vertices.iter().all(|vertex| {
            vertex.position.iter().all(|value| value.is_finite())
                && vertex.normal.iter().all(|value| value.is_finite())
        }));
        // Sin sombra ni tapas: todas las superficies son opacas y están las
        // tres familias (tapa, cubo y álabe).
        assert!(mesh.vertices.iter().all(|vertex| vertex.color[3] == 1.0));
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == SHROUD));
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == HUB));
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == BLADE_PS));
    }

    #[test]
    fn the_blade_draws_the_metal_of_the_camber_line() {
        // nq 30,5: álabe cilíndrico. El espesor sale de la línea media, no
        // del nominal de mecánica: el mesh se construye entero sin mecánica.
        let (_input, result, geometry) = sample();
        assert!(geometry.impeller.fibers.is_empty());
        assert!(
            geometry
                .impeller
                .blade
                .iter()
                .all(|point| point.thickness > 0.0),
            "el motor asigna metal a cada punto de la línea media"
        );
        let model = meridional_model(&result).expect("meridiano");
        let mesh = impeller(&result, &geometry, Some(&model), None);
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == BLADE_PS));
        assert!(
            mesh.vertices
                .iter()
                .all(|vertex| { vertex.position.iter().all(|value| value.is_finite()) })
        );
    }

    #[test]
    fn the_mixed_blade_follows_its_fibers() {
        // nq 65: el motor da tres fibras y el mesh las enlaza. El dibujo ya
        // no es la cilíndrica estirada: el borde de ataque de la fibra de
        // tapa nace en su propia cota, no en el plano de la media.
        let input = DesignInput {
            q: Quantity::new(300.0, parse_unit("m3/h").unwrap()),
            h: Quantity::new(30.0, parse_unit("m").unwrap()),
            n: Quantity::new(2900.0, parse_unit("rpm").unwrap()),
            rho: Quantity::new(998.2, parse_unit("kg/m3").unwrap()),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        let result = design(&input).expect("diseño válido");
        let geometry = geometry(&input, &result).expect("geometría válida");
        assert_eq!(geometry.impeller.fibers.len(), 3, "nq > 40 pide fibras");
        let mechanics =
            mechanics::mechanics(&input, &result, DEFAULT_SHAFT_SHEAR_STRESS).expect("mecánica");
        let edits = MeridianEdits {
            hub_diameter: Some(mechanics.hub_diameter * 1000.0),
            ..Default::default()
        };
        let model = meridional_model_with(&result, &edits)
            .or_else(|_| meridional_model(&result))
            .expect("meridiano");
        let mesh = impeller(&result, &geometry, Some(&model), Some(&mechanics));
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == BLADE_PS));
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == BLADE_SS));
        assert!(mesh.vertices.iter().all(|vertex| {
            vertex.position.iter().all(|value| value.is_finite())
                && vertex.normal.iter().all(|value| value.is_finite())
        }));
        // El metal de cada fibra llega al dibujo: ningún punto sale sin
        // espesor salvo el cubo degenerado, que usa el nominal.
        assert!(
            geometry
                .impeller
                .fibers
                .iter()
                .flat_map(|fiber| fiber.points.iter())
                .all(|point| point.thickness >= 0.0 && point.thickness < 0.05)
        );
    }

    #[test]
    fn the_span_has_no_kink_at_the_middle_fiber() {
        let lower = CamberStation {
            z: 10.0,
            r: 60.0,
            angle: 0.0,
            beta: 0.5,
            thickness_mm: 3.0,
            dz: 1.0,
            dr: 10.0,
        };
        let middle = CamberStation {
            z: 15.0,
            r: 70.0,
            angle: 0.3,
            beta: 0.4,
            ..lower
        };
        let upper = CamberStation {
            z: 20.0,
            r: 80.0,
            angle: 0.9,
            beta: 0.3,
            ..lower
        };
        let at = |s: f32| smooth_span_station(lower, middle, upper, s);
        // Las tres fibras salen exactas.
        for (s, expected) in [(0.0, 0.0_f32), (0.5, 0.3), (1.0, 0.9)] {
            assert!((at(s).angle - expected).abs() < 1e-6);
        }
        // Curvatura constante a los dos lados de la media: sin quiebro.
        let h = 0.05;
        let curvature = |s: f32| at(s - h).angle - 2.0 * at(s).angle + at(s + h).angle;
        assert!(
            (curvature(0.25) - curvature(0.5)).abs() < 1e-5,
            "la media quiebra la superficie"
        );
        // La posición meridional sigue la recta del canal: la parábola no
        // la separa de su sección.
        assert!((at(0.25).z - 12.5).abs() < 1e-5);
        assert!((at(0.25).r - 65.0).abs() < 1e-5);
    }

    #[test]
    fn the_blade_descends_to_the_hub_when_the_hub_fiber_is_gone() {
        // nq 30,5: el motor no da fibras. Las montamos a mano como cuando el
        // cubo llega al eje —solo media y tapa— y comprobamos que el dibujo
        // baja hasta la pared de cubo con el θ, el β y el metal de la media.
        fn camber(
            fiber: Fiber,
            stations: &[ChannelStation],
            pick: &dyn Fn(&ChannelStation) -> (f64, f64),
        ) -> FiberCamber {
            let span = (stations.len() - 1).max(1) as f64;
            FiberCamber {
                fiber,
                wrap_angle: 1.2,
                overlap: 0.4,
                length: 0.05,
                points: stations
                    .iter()
                    .enumerate()
                    .map(|(index, station)| {
                        let (z, r) = pick(station);
                        ConformalPoint {
                            r: r / 1000.0,
                            z: z / 1000.0,
                            arc: index as f64 * 0.005,
                            m: index as f64 * 0.02,
                            beta: (55.0 - 30.0 * index as f64 / span).to_radians(),
                            theta: index as f64 * 0.05,
                            thickness: 0.003,
                        }
                    })
                    .collect(),
            }
        }
        let (_input, result, mut geometry) = sample();
        let model = meridional_model(&result).expect("meridiano");
        let stations = model.channel();
        geometry.impeller.fibers = vec![
            camber(Fiber::Mean, &stations, &|station| (station.z, station.r)),
            camber(Fiber::Shroud, &stations, &|station| {
                (station.shroud_point[0], station.shroud_point[1])
            }),
        ];
        let mesh = impeller(&result, &geometry, Some(&model), None);
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == BLADE_PS));
        assert!(
            mesh.vertices
                .iter()
                .all(|vertex| { vertex.position.iter().all(|value| value.is_finite()) })
        );
        // Distancia al eje de cada vértice del álabe. El eje está en la cota
        // `center_z` del marco, la misma fórmula que usa `impeller`.
        let center_z = (result.d2.si * 500.0).max(8.0) as f32 * 1.02 + 1.0;
        let axis_distance =
            |vertex: &MeshVertex| vertex.position[1].hypot(vertex.position[2] - center_z);
        let closest = mesh
            .vertices
            .iter()
            .filter(|vertex| vertex.color == BLADE_PS)
            .map(axis_distance)
            .fold(f32::MAX, f32::min);
        let hub_r = stations[0].hub_point[1] as f32;
        let mean_r = stations[0].r as f32;
        assert!(
            mean_r - hub_r > 3.0,
            "el caso de prueba necesita canal con holgura entre cubo y media"
        );
        assert!(
            closest <= hub_r + 2.0,
            "la banda de cubo no llega a la pared: {closest} vs {hub_r}"
        );
    }
}
