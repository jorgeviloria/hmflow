//! Malla procedural del rodete.
//!
//! Fase 1: solo el rodete —disco, cubo y álabes—. La voluta, la carcasa y el
//! conjunto mecánico llegan en fases posteriores. Se genera en milímetros a
//! partir del resultado auditado y de la geometría neutra de `hm-design`.

use std::f32::consts::TAU;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use hm_design::DesignResult;
use hm_design::geometry::Geometry;

const COPPER: [f32; 4] = [0.88, 0.55, 0.30, 1.0];
const COPPER_DARK: [f32; 4] = [0.36, 0.21, 0.12, 1.0];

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

pub(crate) fn impeller(result: &DesignResult, geometry: &Geometry) -> ImpellerMesh {
    let mut builder = Builder::default();

    let r2 = (result.d2.si * 500.0).max(8.0) as f32;
    let b2 = (result.b2.si * 1000.0).clamp(5.0, 80.0) as f32;
    let hub_r = (r2 * 0.18).max(5.0);
    let center_z = r2 * 1.02 + 1.0;

    let z = Vec3::new(0.0, 0.0, center_z);
    let back = -b2 * 0.5;

    // Disco trasero.
    builder.disc_x(z, back - 4.0, r2 * 1.01, 4.0, COPPER_DARK);

    // Cubo con nariz cónica.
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

    // Anillo delantero del rodete: deja ver los álabes.

    // Álabe: sección rectangular barrida por la línea media (r, θ).
    let count = result.selection.blade_count.max(3) as usize;
    let thickness = (r2 * 0.018).clamp(1.2, 4.5);
    let stations = &geometry.impeller.blade;
    for blade in 0..count {
        let offset = TAU * blade as f32 / count as f32;
        let mut rings: Vec<[Vec3; 4]> = Vec::with_capacity(stations.len());
        for point in stations {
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
        if let (Some(first), Some(last)) = (rings.first(), rings.last()) {
            builder.quad(first[0], first[1], first[2], first[3], COPPER);
            builder.quad(last[0], last[1], last[2], last[3], COPPER);
        }
    }

    // Sombra de contacto bajo el rodete.
    builder.disc_xy(
        Vec3::new(0.0, 0.0, 0.25),
        r2 * 1.05,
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
    use hm_design::{DesignInput, design, geometry::geometry};
    use hm_units::{Quantity, parse_unit};

    fn sample() -> (DesignResult, Geometry) {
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
        (result, geometry)
    }

    #[test]
    fn the_impeller_mesh_has_finite_bounds_and_triangles() {
        let (result, geometry) = sample();
        let mesh = impeller(&result, &geometry);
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
