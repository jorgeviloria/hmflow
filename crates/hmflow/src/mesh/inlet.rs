//! Medición geométrica real de la garganta de entrada `a1q` sobre las caras
//! construidas del álabe (análogo a [`super::outlet::measure`]).

use glam::Vec3;
use hm_design::geometry::Fiber;

use super::Frame;

#[derive(Clone, Copy, Debug)]
pub(crate) struct InletSection {
    #[allow(dead_code)]
    pub(crate) fiber: Fiber,
    #[allow(dead_code)]
    pub(crate) segment: [Vec3; 2],
    #[allow(dead_code)]
    pub(crate) pitch_mm: f32,
}

impl InletSection {
    #[allow(dead_code)]
    pub(crate) fn gap_mm(self) -> f32 {
        self.segment[0].distance(self.segment[1])
    }
}

/// Mide la garganta geométrica mínima de entrada `a1q` en una fibra entre el
/// borde de ataque del álabe `0` y la cara enfrentada del álabe vecino (`±pitch`).
#[allow(dead_code)]
pub(super) fn measure(
    fiber: Fiber,
    frame: &Frame,
    pitch: f32,
    pressure: &[Vec3],
    suction: &[Vec3],
) -> Option<InletSection> {
    if pressure.len() < 2 || suction.len() < 2 || !(pitch.is_finite() && pitch > 0.0) {
        return None;
    }
    let axis_z = frame.center_z;
    let rot = |p: Vec3, angle: f32| {
        let (s, c) = angle.sin_cos();
        let z = p.z - axis_z;
        Vec3::new(p.x, p.y * c - z * s, axis_z + p.y * s + z * c)
    };
    let le_ps = pressure[0];
    let le_ss = suction[0];
    let le_mid = (le_ps + le_ss) * 0.5;
    let pitch_mm = le_mid.y.hypot(le_mid.z - axis_z) * pitch;

    let limit_ps = ((pressure.len() * 2) / 3).max(2).min(pressure.len());
    let limit_ss = ((suction.len() * 2) / 3).max(2).min(suction.len());

    let best_to = |pt: Vec3, poly: &[Vec3], angle: f32| -> Option<[Vec3; 2]> {
        poly.windows(2)
            .map(|pair| {
                let a = rot(pair[0], angle);
                let b = rot(pair[1], angle);
                [pt, closest_point_on_segment(pt, a, b)]
            })
            .min_by(|u, v| u[0].distance_squared(u[1]).total_cmp(&v[0].distance_squared(v[1])))
    };

    let candidates = [
        best_to(le_ss, &pressure[..limit_ps], pitch),
        best_to(le_ps, &suction[..limit_ss], pitch),
        best_to(le_ps, &suction[..limit_ss], -pitch),
        best_to(le_ss, &pressure[..limit_ps], -pitch),
    ];
    let segment = candidates
        .into_iter()
        .flatten()
        .min_by(|u, v| u[0].distance_squared(u[1]).total_cmp(&v[0].distance_squared(v[1])))?;

    Some(InletSection {
        fiber,
        segment,
        pitch_mm,
    })
}

fn closest_point_on_segment(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 <= 1.0e-12 {
        return a;
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    a + ab * t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{Frame, SPAN_POINTS};
    use hm_design::geometry::geometry_with_meridian;
    use hm_design::meridian::meridional_model;
    use hm_design::{BladeShape, DesignInput, DesignOptions, MeanLineSetup, design_with_options};
    use hm_units::parse_quantity;

    #[test]
    fn inlet_measure_computes_physical_3d_throat_opening() {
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
                mean_line: Some(MeanLineSetup::default()),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let model = meridional_model(&result).unwrap();
        let geom = geometry_with_meridian(&input, &result, &model).unwrap();
        let mesh = crate::mesh::impeller(&result, &geom, Some(&model), None).unwrap();
        let cad = mesh.cad_metal.as_ref().or(mesh.metal.as_ref()).expect("metal 3D");
        let stations = cad.pressure.len() / cad.span;
        assert_eq!(cad.span, SPAN_POINTS);
        let mid_row = cad.span / 2;
        let p_mid: Vec<Vec3> = (0..stations)
            .map(|st| cad.pressure[st * cad.span + mid_row])
            .collect();
        let s_mid: Vec<Vec3> = (0..stations)
            .map(|st| cad.suction[st * cad.span + mid_row])
            .collect();
        let frame: &Frame = &cad.frame;
        let pitch = std::f32::consts::TAU / result.selection.blade_count as f32;
        let sec = measure(Fiber::Mean, frame, pitch, &p_mid, &s_mid).expect("garganta de entrada");
        assert!(
            sec.gap_mm() > 1.0 && sec.gap_mm() < sec.pitch_mm,
            "a1q={:.2} mm vs paso={:.2} mm",
            sec.gap_mm(),
            sec.pitch_mm
        );
    }
}
