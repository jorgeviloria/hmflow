//! Malla procedural preliminar de la bomba.
//!
//! Sustituye al B-rep de SolidCore en la Fase 1: revolución del rodete, álabes
//! barridos y voluta de sección rectangular. Se genera en milímetros a partir
//! del resultado auditado y de la geometría neutra de `hm-design`.

use std::f32::consts::TAU;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use hm_design::DesignResult;
use hm_design::geometry::Geometry;

const CASING: [f32; 4] = [0.34, 0.42, 0.47, 1.0];
const CASING_DARK: [f32; 4] = [0.22, 0.28, 0.32, 1.0];
const COPPER: [f32; 4] = [0.88, 0.55, 0.30, 1.0];
const COPPER_DARK: [f32; 4] = [0.36, 0.21, 0.12, 1.0];
const STEEL: [f32; 4] = [0.60, 0.66, 0.72, 1.0];
const BASE: [f32; 4] = [0.16, 0.20, 0.24, 1.0];

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

pub(crate) struct PumpMesh {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub center: Vec3,
    pub radius: f32,
}

pub(crate) fn pump(result: &DesignResult, geometry: &Geometry) -> PumpMesh {
    let mut builder = Builder::default();

    let r2 = (result.d2.si * 500.0).max(8.0) as f32;
    let b2 = (result.b2.si * 1000.0).clamp(5.0, 80.0) as f32;
    let hub_r = (r2 * 0.18).max(5.0);
    let base_r = ((result.volute.base_radius.si * 1000.0) as f32).max(r2 * 1.05);
    let width = ((result.volute.width.si * 1000.0) as f32).clamp(b2 * 1.1, b2 * 3.0);
    let outer_max = result.model_volute.as_ref().map_or(base_r * 1.35, |model| {
        (model.outer_radius.si * 1000.0) as f32
    });
    let center_z = outer_max + 42.0;

    let x_front = width * 0.5;
    let x_back = -width * 0.5;

    impeller(&mut builder, result, geometry, r2, b2, hub_r, center_z);
    volute(
        &mut builder,
        result,
        base_r,
        outer_max,
        center_z,
        x_front,
        x_back,
    );
    builder.disc_xy(
        Vec3::new(0.0, 0.0, 0.35),
        outer_max * 1.24,
        [0.02, 0.025, 0.03, 0.34],
    );
    base(&mut builder, outer_max, center_z);

    builder.finish()
}

fn impeller(
    builder: &mut Builder,
    result: &DesignResult,
    geometry: &Geometry,
    r2: f32,
    b2: f32,
    hub_r: f32,
    center_z: f32,
) {
    let z = Vec3::new(0.0, 0.0, center_z);
    let back = -b2 * 0.5;

    // Disco trasero del rodete.
    builder.disc_x(z, back - 4.0, r2 * 1.01, 4.0, COPPER_DARK);
    // Cubo y eje.
    builder.lathe(
        &[
            (back - 2.0, 0.0),
            (back - 2.0, hub_r),
            (b2 * 2.4, hub_r),
            (b2 * 2.4, hub_r * 0.62),
            (back - 10.0, hub_r * 0.62),
            (back - 10.0, 0.0),
        ],
        40,
        COPPER,
        z,
    );
    // Eje hasta el acoplamiento.
    builder.lathe(
        &[
            (-b2 * 3.4, hub_r * 0.42),
            (-b2 * 3.4, hub_r * 0.55),
            (b2 * 2.0, hub_r * 0.55),
            (b2 * 2.0, 0.0),
        ],
        32,
        STEEL,
        z,
    );
    builder.disc_x(
        Vec3::new(-b2 * 3.4, 0.0, center_z),
        -b2 * 3.4 - 8.0,
        hub_r * 0.95,
        8.0,
        STEEL,
    );

    // Anillo delantero del rodete: deja ver los álabes.
    builder.annulus_x(z, b2 * 0.5 - 3.0, r2 * 0.74, r2 * 1.01, 3.0, COPPER);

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
}

fn volute(
    builder: &mut Builder,
    result: &DesignResult,
    base_r: f32,
    outer_max: f32,
    center_z: f32,
    x_front: f32,
    x_back: f32,
) {
    let z = Vec3::new(0.0, 0.0, center_z);
    let sections = result.model_volute.as_ref().map(|model| &model.sections);

    // Pared exterior, interior y caras de la voluta, de 8° a 360°.
    let start = 0.0_f32;
    let steps = 96;
    let radius = |phi: f32| -> (f32, f32) {
        let diameter = match sections {
            Some(sections) if !sections.is_empty() => {
                let position = phi / TAU * 8.0;
                let index = (position.floor() as usize).min(7);
                let f = position - index as f32;
                let a = sections[index].diameter.si as f32 * 1000.0;
                let b = sections[index + 1].diameter.si as f32 * 1000.0;
                a + (b - a) * f
            }
            _ => base_r * 0.34 * (phi / TAU),
        };
        (base_r, base_r + diameter * 0.5)
    };

    let mut rings = Vec::new();
    for index in 0..=steps {
        let phi = start + (TAU - start) * index as f32 / steps as f32;
        let (inner, outer) = radius(phi);
        let radial = Vec3::new(0.0, phi.sin(), phi.cos());
        let a = z + radial * inner;
        let b = z + radial * outer;
        rings.push((a, b));
    }

    for pair in rings.windows(2) {
        let (a0, b0) = pair[0];
        let (a1, b1) = pair[1];
        if (b0 - a0).length() < 0.5 || (b1 - a1).length() < 0.5 {
            continue;
        }
        // Pared exterior.
        builder.quad(
            b0 + Vec3::X * x_front,
            b1 + Vec3::X * x_front,
            b1 + Vec3::X * x_back,
            b0 + Vec3::X * x_back,
            CASING,
        );
        // Pared interior.
        builder.quad(
            a0 + Vec3::X * x_back,
            a1 + Vec3::X * x_back,
            a1 + Vec3::X * x_front,
            a0 + Vec3::X * x_front,
            CASING_DARK,
        );
        // Cara delantera.
        builder.quad(
            a0 + Vec3::X * x_front,
            a1 + Vec3::X * x_front,
            b1 + Vec3::X * x_front,
            b0 + Vec3::X * x_front,
            CASING,
        );
        // Cara trasera.
        builder.quad(
            b0 + Vec3::X * x_back,
            b1 + Vec3::X * x_back,
            a1 + Vec3::X * x_back,
            a0 + Vec3::X * x_back,
            CASING_DARK,
        );
    }
    if let Some((a, b)) = rings.last() {
        builder.quad(
            *a + Vec3::X * x_front,
            *b + Vec3::X * x_front,
            *b + Vec3::X * x_back,
            *a + Vec3::X * x_back,
            CASING_DARK,
        );
    }

    // Fondo de la carcasa.
    builder.disc_x(
        Vec3::new(0.0, 0.0, center_z),
        x_back - 5.0,
        outer_max * 0.98,
        5.0,
        CASING_DARK,
    );
    // Descarga superior con brida.
    let throat = sections
        .and_then(|sections| sections.last())
        .map_or(base_r * 0.35, |section| section.diameter.si as f32 * 500.0);
    let nozzle_r = (throat * 1.02).max(8.0);
    let nozzle_z = center_z + base_r + throat * 0.5;
    let nozzle_len = (outer_max * 0.78).max(60.0);
    builder.cylinder(
        Vec3::new(0.0, 0.0, nozzle_z - 8.0),
        Vec3::new(0.0, 0.0, nozzle_z + nozzle_len),
        nozzle_r,
        48,
        CASING,
    );
    builder.cylinder(
        Vec3::new(0.0, 0.0, nozzle_z + nozzle_len - 7.0),
        Vec3::new(0.0, 0.0, nozzle_z + nozzle_len + 7.0),
        nozzle_r * 1.32,
        48,
        CASING_DARK,
    );

    // Aspiración frontal con brida.
    let eye = (result.d0.si * 500.0).max(hub_r_floor(result)) as f32;
    let wall = (eye * 0.22).clamp(4.0, 16.0);
    let suction_len = (outer_max * 0.38).max(46.0);
    builder.lathe(
        &[
            (x_front - 1.0, eye),
            (x_front - 1.0, eye + wall),
            (x_front - 1.0 + suction_len, eye + wall),
            (x_front - 1.0 + suction_len, eye),
            (x_front - 1.0, eye),
        ],
        48,
        CASING,
        Vec3::new(0.0, 0.0, center_z),
    );
    builder.lathe(
        &[
            (x_front - 1.0 + suction_len - 8.0, eye * 0.98),
            (x_front - 1.0 + suction_len - 8.0, (eye + wall) * 1.3),
            (x_front - 1.0 + suction_len + 8.0, (eye + wall) * 1.3),
            (x_front - 1.0 + suction_len + 8.0, eye * 0.98),
            (x_front - 1.0 + suction_len - 8.0, eye * 0.98),
        ],
        48,
        CASING_DARK,
        Vec3::new(0.0, 0.0, center_z),
    );
}

fn hub_r_floor(result: &DesignResult) -> f64 {
    (result.d2.si * 500.0 * 0.2).max(8.0)
}

fn base(builder: &mut Builder, outer: f32, center_z: f32) {
    let half_x = outer * 0.62;
    let half_y = outer * 0.72;
    builder.block(
        Vec3::new(-half_x, -half_y, 0.0),
        Vec3::new(half_x, half_y, 14.0),
        BASE,
    );
    builder.block(
        Vec3::new(-outer * 0.18, -outer * 0.20, 14.0),
        Vec3::new(outer * 0.18, outer * 0.20, center_z - outer * 0.72),
        CASING_DARK,
    );
    for side in [-1.0_f32, 1.0] {
        builder.block(
            Vec3::new(side * half_x * 0.72 - 22.0, -outer * 0.18, 14.0),
            Vec3::new(side * half_x * 0.72 + 22.0, outer * 0.18, 52.0),
            CASING_DARK,
        );
    }
    for x in [-half_x * 0.82, half_x * 0.82] {
        for y in [-half_y * 0.72, half_y * 0.72] {
            builder.cylinder(Vec3::new(x, y, 14.0), Vec3::new(x, y, 20.0), 5.5, 16, STEEL);
        }
    }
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
            48,
            color,
            center,
        );
    }

    fn annulus_x(
        &mut self,
        center: Vec3,
        x: f32,
        inner: f32,
        outer: f32,
        thickness: f32,
        color: [f32; 4],
    ) {
        self.lathe(
            &[
                (x, inner),
                (x, outer),
                (x + thickness, outer),
                (x + thickness, inner),
                (x, inner),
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

    fn cylinder(&mut self, a: Vec3, b: Vec3, radius: f32, segments: usize, color: [f32; 4]) {
        let axis = (b - a).normalize_or_zero();
        if axis.length_squared() < 0.5 {
            return;
        }
        let u = axis.any_orthonormal_vector() * radius;
        let v = axis.cross(u).normalize_or_zero() * radius;
        for index in 0..segments {
            let a0 = TAU * index as f32 / segments as f32;
            let a1 = TAU * (index + 1) as f32 / segments as f32;
            let (s0, c0) = a0.sin_cos();
            let (s1, c1) = a1.sin_cos();
            let p00 = a + u * c0 + v * s0;
            let p01 = a + u * c1 + v * s1;
            let p10 = b + u * c0 + v * s0;
            let p11 = b + u * c1 + v * s1;
            self.quad(p00, p01, p11, p10, color);
            self.tri(a, p01, p00, color);
            self.tri(b, p10, p11, color);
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

    fn block(&mut self, min: Vec3, max: Vec3, color: [f32; 4]) {
        let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        let corners = [
            p(min.x, min.y, min.z),
            p(max.x, min.y, min.z),
            p(max.x, max.y, min.z),
            p(min.x, max.y, min.z),
            p(min.x, min.y, max.z),
            p(max.x, min.y, max.z),
            p(max.x, max.y, max.z),
            p(min.x, max.y, max.z),
        ];
        self.quad(corners[0], corners[1], corners[2], corners[3], color);
        self.quad(corners[7], corners[6], corners[5], corners[4], color);
        self.quad(corners[0], corners[4], corners[5], corners[1], color);
        self.quad(corners[1], corners[5], corners[6], corners[2], color);
        self.quad(corners[2], corners[6], corners[7], corners[3], color);
        self.quad(corners[3], corners[7], corners[4], corners[0], color);
    }

    fn finish(self) -> PumpMesh {
        let center = (self.min + self.max) * 0.5;
        let radius = (self.max - self.min).length() * 0.5;
        PumpMesh {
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
    fn the_pump_mesh_has_finite_bounds_and_triangles() {
        let (result, geometry) = sample();
        let mesh = pump(&result, &geometry);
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
