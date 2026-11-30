//! Mecanizado del canto de salida y garganta geométrica por sección.

use glam::{DVec2, Vec3};
use hm_design::geometry::Fiber;

use super::{BLADE_EDGE, BladeSample, Builder, Frame, SPAN_POINTS};

const CUT_TOL_MM: f64 = 0.0002;
const CAP_STEPS: usize = 8;

// El recorte inclinado de un proyecto anterior sigue siendo una operación
// de perfil. El cilindro exterior se aplica después, como límite de mecanizado.
pub(super) fn cutoff(
    frame: &Frame,
    stations: &[[BladeSample; SPAN_POINTS]],
    pressure: &mut [Vec3],
    suction: &mut [Vec3],
) -> Result<(), &'static str> {
    let [.., before, exit] = stations else {
        return Err("El recorte meridional requiere dos estaciones de salida.");
    };
    let origin = exit[0].zr;
    let span = exit[SPAN_POINTS - 1].zr - origin;
    let mid = SPAN_POINTS / 2;
    let forward = exit[mid].zr - before[mid].zr;
    let mut normal = DVec2::new(-span.y, span.x)
        .try_normalize()
        .ok_or("El borde meridional de salida es degenerado.")?;
    if normal.dot(forward) < 0.0 {
        normal = -normal;
    }
    let signed = |p: Vec3| {
        let zr = DVec2::new(f64::from(frame.z_mid - p.x), radius(frame, p));
        (zr - origin).dot(normal)
    };
    trim(pressure, suction, [true; SPAN_POINTS], signed)
}

pub(super) fn machine<const SPANS: usize>(
    frame: &Frame,
    pressure: &mut [Vec3],
    suction: &mut [Vec3],
    stock_at_diameter: [bool; SPANS],
) -> Result<(), &'static str> {
    trim(pressure, suction, stock_at_diameter, |p| {
        radius(frame, p) - f64::from(frame.outlet_radius)
    })
}

pub(super) fn at_diameter(frame: &Frame, radius_mm: f64) -> bool {
    (radius_mm - f64::from(frame.outlet_radius)).abs() <= CUT_TOL_MM
}

pub(super) fn radius(frame: &Frame, p: Vec3) -> f64 {
    f64::from(p.y).hypot(f64::from(p.z) - f64::from(frame.center_z))
}

fn trim<const SPANS: usize>(
    pressure: &mut [Vec3],
    suction: &mut [Vec3],
    stock_at_cut: [bool; SPANS],
    signed: impl Fn(Vec3) -> f64,
) -> Result<(), &'static str> {
    let count = pressure.len() / SPANS;
    if count < 2 {
        return Err("El mecanizado requiere dos estaciones del álabe.");
    }
    let stock_width: [f32; SPANS] = std::array::from_fn(|row| {
        (3 * count / 4..count)
            .map(|i| i * SPANS + row)
            .map(|i| pressure[i].distance(suction[i]))
            .fold(0.1, f32::max)
    });
    for face in [pressure, suction] {
        for (row, stock) in stock_at_cut.into_iter().enumerate() {
            let point = |i: usize| face[i * SPANS + row];
            let outside = (0..count).find(|&i| signed(point(i)) > CUT_TOL_MM);
            let last = point(count - 1);
            let crossing = match outside {
                Some(0) => {
                    return Err("El cilindro de salida invade el inicio de una cara del álabe.");
                }
                Some(i) => i,
                None if !stock || signed(last).abs() <= CUT_TOL_MM => continue,
                None => count,
            };
            let a = point(crossing - 1);
            let b = if crossing < count {
                point(crossing)
            } else {
                let direction = (last - point(count - 2))
                    .try_normalize()
                    .ok_or("La cara del álabe no tiene tangente para llegar al corte.")?;
                [1.0, 2.0, 4.0, 8.0, 16.0, 32.0]
                    .into_iter()
                    .map(|scale| last + direction * stock_width[row] * scale)
                    .find(|&p| signed(p) > CUT_TOL_MM)
                    .ok_or("La cara del álabe no alcanza la superficie de corte.")?
            };
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..24 {
                let f = 0.5 * (lo + hi);
                if signed(a.lerp(b, f)) <= 0.0 {
                    lo = f;
                } else {
                    hi = f;
                }
            }
            let tip = a.lerp(b, lo);
            // Redistribuye solo el tramo final. Evita una fila de triángulos
            // colapsados cuando el cilindro elimina varias estaciones.
            let start = (3 * count / 4)
                .min(crossing.saturating_sub(1))
                .min(count - 2);
            let mut tail: Vec<_> = (start..crossing).map(point).collect();
            tail.push(b);
            let end = (tail.len() - 2) as f32 + lo;
            for i in start + 1..count - 1 {
                let step = (i - start) as f32 * end / (count - start - 1) as f32;
                let index = (step as usize).min(tail.len() - 2);
                face[i * SPANS + row] = tail[index].lerp(tail[index + 1], step - index as f32);
            }
            face[(count - 1) * SPANS + row] = tip;
        }
    }
    Ok(())
}

pub(super) fn cap(builder: &mut Builder, frame: &Frame, ends: &[[Vec3; 2]]) {
    for pair in ends.windows(2) {
        let [a, b] = [cap_profile(frame, pair[0]), cap_profile(frame, pair[1])];
        for i in 0..CAP_STEPS {
            if a[i].distance_squared(a[i + 1]) > 1.0e-10 {
                builder.tri(a[i], a[i + 1], b[i + 1], BLADE_EDGE);
            }
            if b[i].distance_squared(b[i + 1]) > 1.0e-10 {
                builder.tri(a[i], b[i + 1], b[i], BLADE_EDGE);
            }
        }
    }
}

fn cap_profile(frame: &Frame, [a, b]: [Vec3; 2]) -> [Vec3; CAP_STEPS + 1] {
    let a_angle = (a.z - frame.center_z).atan2(a.y);
    let b_angle = (b.z - frame.center_z).atan2(b.y);
    let delta = b_angle - a_angle;
    let delta = delta.sin().atan2(delta.cos());
    let machined = at_diameter(frame, radius(frame, a)) && at_diameter(frame, radius(frame, b));
    std::array::from_fn(|i| {
        if i == 0 {
            return a;
        }
        if i == CAP_STEPS {
            return b;
        }
        let f = i as f32 / CAP_STEPS as f32;
        if machined {
            let angle = a_angle + f * delta;
            Vec3::new(
                a.x + (b.x - a.x) * f,
                frame.outlet_radius * angle.cos(),
                frame.center_z + frame.outlet_radius * angle.sin(),
            )
        } else {
            a.lerp(b, f)
        }
    })
}

#[derive(Clone, Copy)]
pub(crate) struct OutletSection {
    pub(crate) fiber: Fiber,
    pub(crate) segment: [Vec3; 2],
    pub(crate) baseline_mm: f32,
    pub(crate) thickness_mm: f32,
    pub(crate) pitch_mm: f32,
    /// Cantos de presión y succión ya cortados, en esta fibra.
    #[cfg(test)]
    pub(crate) pressure_tip: Vec3,
    #[cfg(test)]
    pub(crate) suction_tip: Vec3,
}

impl OutletSection {
    pub(crate) fn gap_mm(self) -> f32 {
        self.segment[0].distance(self.segment[1])
    }
}

pub(super) fn measure(
    fiber: Fiber,
    frame: &Frame,
    pitch: f32,
    pressure: &[Vec3],
    suction_tip: Vec3,
    nominal: Option<(&[Vec3], Vec3)>,
) -> Option<OutletSection> {
    let tip = *pressure.last()?;
    let axis_z = frame.center_z;
    let (sin, cos) = pitch.sin_cos();
    let neighbour = |p: Vec3| {
        let z = p.z - axis_z;
        Vec3::new(p.x, p.y * cos - z * sin, axis_z + p.y * sin + z * cos)
    };
    let measure = |pressure: &[Vec3], suction| {
        let exit = cap_profile(frame, [*pressure.last()?, suction]);
        pressure
            .windows(2)
            .flat_map(|pair| {
                let side = [neighbour(pair[0]), neighbour(pair[1])];
                (0..CAP_STEPS).map(move |i| closest([exit[i], exit[i + 1]], side))
            })
            .min_by(|a, b| distance_squared(*a).total_cmp(&distance_squared(*b)))
    };
    let segment = measure(pressure, suction_tip)?;
    let baseline = nominal
        .and_then(|(pressure, suction)| measure(pressure, suction))
        .unwrap_or(segment);
    let center = nominal
        .and_then(|(pressure, suction)| pressure.last().map(|&tip| (tip + suction) * 0.5))
        .unwrap_or((tip + suction_tip) * 0.5);
    let pitch_mm = center.y.hypot(center.z - axis_z) * pitch;
    Some(OutletSection {
        fiber,
        segment,
        baseline_mm: distance_squared(baseline).sqrt(),
        thickness_mm: cap_profile(frame, [tip, suction_tip])
            .windows(2)
            .map(|p| p[0].distance(p[1]))
            .sum(),
        pitch_mm,
        #[cfg(test)]
        pressure_tip: tip,
        #[cfg(test)]
        suction_tip,
    })
}

/// Distancia de un punto a la fila de presión del álabe vecino, en mm.
#[cfg(test)]
pub(super) fn distance_to_row(frame: &Frame, pitch: f32, point: Vec3, row: &[Vec3]) -> Option<f32> {
    if row.len() < 2 || !(pitch.is_finite() && pitch > 0.0) {
        return None;
    }
    let axis_z = frame.center_z;
    let (sin, cos) = pitch.sin_cos();
    let neighbour = |p: Vec3| {
        let z = p.z - axis_z;
        Vec3::new(p.x, p.y * cos - z * sin, axis_z + p.y * sin + z * cos)
    };
    let mut best = f32::INFINITY;
    for pair in row.windows(2) {
        let side = [neighbour(pair[0]), neighbour(pair[1])];
        let found = closest([point, point], side);
        best = best.min(found[0].distance(found[1]));
    }
    best.is_finite().then_some(best)
}

fn distance_squared([a, b]: [Vec3; 2]) -> f32 {
    a.distance_squared(b)
}

/// Mínimo sobre dos segmentos. Si la perpendicular común no cae dentro de
/// ambos, el mínimo incluye al menos uno de los cuatro extremos.
pub(super) fn closest([a, b]: [Vec3; 2], [p, q]: [Vec3; 2]) -> [Vec3; 2] {
    let project = |s: Vec3, e: Vec3, point: Vec3| {
        let delta = e - s;
        let squared = delta.length_squared();
        let t = if squared > 0.0 {
            (point - s).dot(delta) / squared
        } else {
            0.0
        };
        s + delta * t.clamp(0.0, 1.0)
    };
    let u = b - a;
    let v = q - p;
    let w = a - p;
    let (uu, uv, vv) = (u.dot(u), u.dot(v), v.dot(v));
    let denominator = uu * vv - uv * uv;
    if denominator > f32::EPSILON * uu * vv {
        let (uw, vw) = (u.dot(w), v.dot(w));
        let s = (uv * vw - vv * uw) / denominator;
        let t = (uu * vw - uv * uw) / denominator;
        if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
            return [a + u * s, p + v * t];
        }
    }
    [
        [a, project(p, q, a)],
        [b, project(p, q, b)],
        [project(a, b, p), p],
        [project(a, b, q), q],
    ]
    .into_iter()
    .min_by(|a, b| distance_squared(*a).total_cmp(&distance_squared(*b)))
    .expect("cuatro candidatos")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machining_meets_the_diameter_without_extending_an_inboard_span() {
        let frame = Frame {
            z_mid: 0.0,
            center_z: 12.0,
            outlet_radius: 20.0,
        };
        let point = |x, r| Vec3::new(x, r, frame.center_z);
        let mut pressure = [
            point(0.0, 10.0),
            point(1.0, 10.0),
            point(0.0, 22.0),
            point(1.0, 18.0),
        ];
        let mut suction = [
            point(0.0, 9.0),
            point(1.0, 9.0),
            point(0.0, 19.0),
            point(1.0, 17.0),
        ];
        machine(&frame, &mut pressure, &mut suction, [true, false]).unwrap();
        assert!(at_diameter(&frame, radius(&frame, pressure[2])));
        assert!(at_diameter(&frame, radius(&frame, suction[2])));
        assert_eq!(pressure[3], point(1.0, 18.0));
        assert_eq!(suction[3], point(1.0, 17.0));
        let arc = cap_profile(&frame, [point(0.0, 20.0), Vec3::new(0.0, 0.0, 32.0)]);
        assert!(arc.iter().all(|&p| at_diameter(&frame, radius(&frame, p))));
    }

    #[test]
    fn minimum_can_fall_inside_both_segments() {
        let segment = closest([-Vec3::X, Vec3::X], [Vec3::Z - Vec3::Y, Vec3::Z + Vec3::Y]);
        assert_eq!(segment, [Vec3::ZERO, Vec3::Z]);
        assert_eq!(
            closest([Vec3::X; 2], [Vec3::ZERO, Vec3::Y]),
            [Vec3::X, Vec3::ZERO]
        );
    }
}
