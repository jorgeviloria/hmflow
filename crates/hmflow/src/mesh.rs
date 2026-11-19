//! Malla procedural del rodete a partir del corte meridional del motor.
//!
//! Fase 1: solo el rodete —tapas, cubo y álabes—. La voluta y el conjunto
//! mecánico llegan en fases posteriores. Las tapas salen de las curvas
//! meridionales que calcula `hm-design`; los álabes, de su línea media.

use std::f32::consts::TAU;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use hm_design::DesignResult;
use hm_design::geometry::Geometry;
use hm_design::mechanics::Mechanics;
use hm_design::meridian::{ChannelStation, MeridionalModel};

const COPPER: [f32; 4] = [0.88, 0.55, 0.30, 1.0];
const COPPER_DARK: [f32; 4] = [0.42, 0.24, 0.14, 1.0];
const COPPER_EDGE: [f32; 4] = [0.68, 0.38, 0.19, 1.0];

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

    let shroud_thickness = mechanics
        .map(|mechanics| (mechanics.shroud_thickness * 1000.0) as f32)
        .unwrap_or(r2 * 0.035)
        .clamp(1.5, r2 * 0.08);
    let blade_thickness = mechanics
        .map(|mechanics| (mechanics.blade_thickness * 1000.0) as f32)
        .unwrap_or(r2 * 0.02)
        .clamp(1.0, r2 * 0.06);
    let trailing = mechanics
        .map(|mechanics| (mechanics.trailing_edge_thickness * 1000.0) as f32)
        .unwrap_or(blade_thickness * 0.55)
        .clamp(0.8, blade_thickness);

    let mut builder = Builder::default();

    // Tapa trasera completa: la cara hidráulica y su espesor hacia atrás.
    let hub_inner = hub.clone();
    let hub_outer = offset_z(&hub, shroud_thickness);
    builder.band(
        &frame,
        &hub_inner,
        &hub_outer,
        0.0,
        TAU,
        96,
        COPPER_DARK,
        COPPER_EDGE,
        false,
    );

    // Tapa delantera cortada: deja ver los álabes en el sector que mira a cámara.
    let shroud_inner = shroud.clone();
    let shroud_outer = offset_z(&shroud, -shroud_thickness);
    builder.band(
        &frame,
        &shroud_inner,
        &shroud_outer,
        90.0_f32.to_radians(),
        270.0_f32.to_radians(),
        56,
        COPPER,
        COPPER_EDGE,
        true,
    );

    // Cubo central y nariz.
    let r_hub = ((model.params.d1i * 0.5) as f32).max(5.0);
    let nose = (blade_thickness * 2.2).max(4.0);
    builder.revolve(
        &frame,
        &[
            (-nose, 0.0),
            (-nose * 0.8, r_hub * 0.38),
            (0.0, r_hub),
            (z_max, r_hub),
            (z_max, 0.0),
        ],
        56,
        COPPER_DARK,
        0.0,
        TAU,
    );

    // Álabe barrido entre las dos tapas.
    let stations = model.channel();
    if stations.len() >= 2 {
        let count = result.selection.blade_count.max(3) as usize;
        for blade in 0..count {
            let offset = TAU * blade as f32 / count as f32;
            blades(
                &mut builder,
                &frame,
                geometry,
                &stations,
                offset,
                blade_thickness,
                trailing,
            );
        }
    }

    // Sombra de contacto bajo el rodete.
    builder.disc_xy(
        Vec3::new(0.0, 0.0, 0.25),
        r2 * 1.06,
        [0.02, 0.025, 0.03, 0.24],
    );

    builder.finish()
}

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
        let tangent = Vec3::new(0.0, -angle.sin(), angle.cos());
        let fraction = index as f32 / (count - 1).max(1) as f32;
        let thickness = lead_thickness + (trail_thickness - lead_thickness) * fraction;
        let half = tangent * (thickness * 0.5);
        let shroud_center = frame.point(shroud[0], shroud[1], angle);
        let hub_center = frame.point(hub[0], hub[1], angle);
        rings.push([
            shroud_center + half,
            hub_center + half,
            hub_center - half,
            shroud_center - half,
        ]);
    }
    for pair in rings.windows(2) {
        let [a0, b0, c0, d0] = pair[0];
        let [a1, b1, c1, d1] = pair[1];
        builder.quad(a0, a1, d1, d0, COPPER);
        builder.quad(b0, b1, a1, a0, COPPER_EDGE);
        builder.quad(c0, c1, b1, b0, COPPER_DARK);
        builder.quad(d0, d1, c1, c0, COPPER_EDGE);
    }
    if let (Some(first), Some(last)) = (rings.first(), rings.last()) {
        builder.quad(first[0], first[1], first[2], first[3], COPPER);
        builder.quad(last[0], last[1], last[2], last[3], COPPER);
    }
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

fn offset_z(points: &[(f32, f32)], delta: f32) -> Vec<(f32, f32)> {
    points.iter().map(|(z, r)| (z + delta, *r)).collect()
}

fn fallback(result: &DesignResult, geometry: &Geometry, r2: f32, center_z: f32) -> ImpellerMesh {
    let mut builder = Builder::default();
    let b2 = (result.b2.si * 1000.0).clamp(5.0, 80.0) as f32;
    let hub_r = (r2 * 0.18).max(5.0);
    let z = Vec3::new(0.0, 0.0, center_z);
    let back = -b2 * 0.5;
    builder.disc_x(z, back - 4.0, r2 * 1.01, 4.0, COPPER_DARK);
    builder.lathe(
        &[
            (back - 2.0, 0.0),
            (back - 2.0, hub_r),
            (b2 * 0.70, hub_r),
            (b2 * 0.95, hub_r * 0.78),
            (b2 * 1.16, hub_r * 0.42),
            (b2 * 1.24, 0.0),
        ],
        48,
        COPPER,
        z,
    );
    let count = result.selection.blade_count.max(3) as usize;
    let thickness = (r2 * 0.018).clamp(1.2, 4.5);
    let points = &geometry.impeller.blade;
    for blade in 0..count {
        let offset = TAU * blade as f32 / count as f32;
        let mut rings = Vec::with_capacity(points.len());
        for point in points {
            let angle = point.theta as f32 + offset;
            let radial = Vec3::new(0.0, angle.cos(), angle.sin());
            let tangent = Vec3::new(0.0, -angle.sin(), angle.cos());
            let center = Vec3::new(0.0, 0.0, center_z) + radial * point.r as f32 * 1000.0;
            let half = tangent * (thickness * 0.5);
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
            builder.quad(a0, a1, b1, b0, COPPER);
            builder.quad(b0, b1, c1, c0, COPPER_DARK);
            builder.quad(c0, c1, d1, d0, COPPER_DARK);
            builder.quad(d0, d1, a1, a0, COPPER);
        }
    }
    builder.disc_xy(
        Vec3::new(0.0, 0.0, 0.25),
        r2 * 1.06,
        [0.02, 0.025, 0.03, 0.24],
    );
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
    fn band(
        &mut self,
        frame: &Frame,
        inner: &[(f32, f32)],
        outer: &[(f32, f32)],
        start: f32,
        end: f32,
        segments: usize,
        inner_color: [f32; 4],
        edge_color: [f32; 4],
        caps: bool,
    ) {
        if inner.len() < 2 || inner.len() != outer.len() {
            return;
        }
        let step = (end - start) / segments as f32;
        for segment in 0..segments {
            let a0 = start + step * segment as f32;
            let a1 = a0 + step;
            for index in 0..inner.len() - 1 {
                let (zi0, ri0) = inner[index];
                let (zi1, ri1) = inner[index + 1];
                let (zo0, ro0) = outer[index];
                let (zo1, ro1) = outer[index + 1];
                self.quad(
                    frame.point(zi0, ri0, a0),
                    frame.point(zi1, ri1, a0),
                    frame.point(zi1, ri1, a1),
                    frame.point(zi0, ri0, a1),
                    inner_color,
                );
                self.quad(
                    frame.point(zo0, ro0, a1),
                    frame.point(zo1, ro1, a1),
                    frame.point(zo1, ro1, a0),
                    frame.point(zo0, ro0, a0),
                    COPPER_EDGE,
                );
                if index == 0 {
                    self.quad(
                        frame.point(zi0, ri0, a0),
                        frame.point(zi0, ri0, a1),
                        frame.point(zo0, ro0, a1),
                        frame.point(zo0, ro0, a0),
                        edge_color,
                    );
                }
                if index + 1 == inner.len() - 1 {
                    self.quad(
                        frame.point(zi1, ri1, a0),
                        frame.point(zo1, ro1, a0),
                        frame.point(zo1, ro1, a1),
                        frame.point(zi1, ri1, a1),
                        edge_color,
                    );
                }
                if caps && (segment == 0 || segment + 1 == segments) {
                    let angle = if segment == 0 { a0 } else { a1 };
                    self.quad(
                        frame.point(zi0, ri0, angle),
                        frame.point(zi1, ri1, angle),
                        frame.point(zo1, ro1, angle),
                        frame.point(zo0, ro0, angle),
                        edge_color,
                    );
                }
            }
        }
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

    fn disc_x(&mut self, center: Vec3, x: f32, radius: f32, thickness: f32, color: [f32; 4]) {
        self.lathe(
            &[
                (x, 0.0),
                (x, radius),
                (x + thickness, radius),
                (x + thickness, 0.0),
            ],
            64,
            color,
            center,
        );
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

    fn disc_xy(&mut self, center: Vec3, radius: f32, color: [f32; 4]) {
        let segments = 64;
        for index in 0..segments {
            let a0 = TAU * index as f32 / segments as f32;
            let a1 = TAU * (index + 1) as f32 / segments as f32;
            let p0 = center + Vec3::new(radius * a0.cos(), radius * a0.sin(), 0.0);
            let p1 = center + Vec3::new(radius * a1.cos(), radius * a1.sin(), 0.0);
            self.tri(center, p0, p1, color);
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
    }
}
