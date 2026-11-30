//! Trazas de construcción sobre los mismos triángulos que dibujan el álabe.

use glam::Vec3;
use hm_design::blade_edges::{BladeEdges, EdgeProfile};

#[derive(Clone, Copy)]
pub(crate) enum BladeEnd {
    Leading = 0,
    Trailing = 1,
}

#[derive(Clone, Default)]
pub(crate) struct EdgeGuides {
    pub(crate) sections: Vec<[Vec3; 2]>,
    pub(crate) rounding: Vec<[Vec3; 2]>,
}

/// En la cilíndrica original, las dos generatrices son las caras del cubo y
/// de la tapa. Se conserva la diagonal que usa la triangulación de su malla.
pub(super) fn ruled(guides: &mut [EdgeGuides; 2], rings: &[[Vec3; 4]]) {
    let pressure: Vec<_> = rings.iter().flat_map(|p| [p[0], p[1]]).collect();
    let suction: Vec<_> = rings.iter().flat_map(|p| [p[3], p[2]]).collect();
    let lengths: [Vec<f64>; 2] = std::array::from_fn(|row| {
        let center = |ring: &[Vec3; 4]| (ring[row] + ring[3 - row]) * 0.5;
        std::iter::once(0.0)
            .chain(rings.windows(2).scan(0.0, |length, pair| {
                *length += f64::from(center(&pair[0]).distance(center(&pair[1])));
                Some(*length)
            }))
            .collect()
    });
    capture(
        guides,
        &pressure,
        &suction,
        &lengths,
        // Esta malla es la cilíndrica de cantos rectos. El ataque por defecto
        // ya es Bézier, así que aquí el perfil tiene que ser el romo explícito.
        BladeEdges {
            leading: EdgeProfile::default(),
            trailing: EdgeProfile::default(),
        },
        &[0, 1],
    );
}

pub(super) fn capture<const SPANS: usize>(
    guides: &mut [EdgeGuides; 2],
    pressure: &[Vec3],
    suction: &[Vec3],
    lengths: &[Vec<f64>; SPANS],
    edges: BladeEdges,
    rows: &[usize],
) {
    let count = lengths[0].len();
    if count < 2 {
        return;
    }
    for (end, profile) in [
        (BladeEnd::Leading, edges.leading),
        (BladeEnd::Trailing, edges.trailing),
    ] {
        let output = &mut guides[end as usize];
        let tip_start = match end {
            BladeEnd::Leading => 0,
            BladeEnd::Trailing => (count - 1) * SPANS,
        };
        let chord = |row: usize| lengths[row][count - 1];
        let distance = |vertex: usize| {
            let step = vertex / SPANS;
            let row = vertex % SPANS;
            match end {
                BladeEnd::Leading => lengths[row][step],
                BladeEnd::Trailing => chord(row) - lengths[row][step],
            }
        };
        let shoulder = |vertex: usize| distance(vertex) - 0.22 * chord(vertex % SPANS);
        let rounding = |vertex: usize| {
            let row = vertex % SPANS;
            distance(vertex) - profile.rounding_length(chord(row), row as f64 / (SPANS - 1) as f64)
        };
        let rounded = profile.rounding_length(1.0, 0.0) > 0.0;

        for face in [pressure, suction] {
            let tips = if rounded {
                &mut output.rounding
            } else {
                &mut output.sections
            };
            tips.extend(
                face[tip_start..tip_start + SPANS]
                    .windows(2)
                    .map(|p| [p[0], p[1]]),
            );
            for &row in rows {
                for step in 0..count - 1 {
                    let i = step * SPANS + row;
                    let vertices = [i, i + SPANS];
                    trace(&mut output.sections, face, vertices, &shoulder);
                    if rounded {
                        trace(&mut output.rounding, face, vertices, &rounding);
                    }
                }
            }
            for step in 0..count - 1 {
                for row in 0..SPANS - 1 {
                    let a = step * SPANS + row;
                    let (b, c, d) = (a + 1, a + SPANS + 1, a + SPANS);
                    for tri in [[a, b, c], [a, c, d]] {
                        if let Some(segment) = cut(face, tri, &shoulder) {
                            output.sections.push(segment);
                        }
                        if rounded && let Some(segment) = cut(face, tri, &rounding) {
                            output.rounding.push(segment);
                        }
                    }
                }
            }
        }
        if !rounded {
            output.sections.extend(rows.iter().map(|&row| {
                let tip = tip_start + row;
                [pressure[tip], suction[tip]]
            }));
        }
    }
}

fn trace(
    target: &mut Vec<[Vec3; 2]>,
    face: &[Vec3],
    [a, b]: [usize; 2],
    field: &impl Fn(usize) -> f64,
) {
    let (fa, fb) = (field(a), field(b));
    match (fa <= 0.0, fb <= 0.0) {
        (true, true) => target.push([face[a], face[b]]),
        (true, false) => target.push([face[a], interpolate(face[a], face[b], fa, fb)]),
        (false, true) => target.push([interpolate(face[a], face[b], fa, fb), face[b]]),
        (false, false) => {}
    }
}

fn cut(face: &[Vec3], [a, b, c]: [usize; 3], field: &impl Fn(usize) -> f64) -> Option<[Vec3; 2]> {
    // Interpolación baricéntrica en las aristas del triángulo renderizado.
    let mut points = [[0.0; 3]; 2];
    let mut count = 0;
    for (i, j) in [(a, b), (b, c), (c, a)] {
        let (fi, fj) = (field(i), field(j));
        if (fi <= 0.0) != (fj <= 0.0) {
            points[count] = interpolate(face[i], face[j], fi, fj).to_array();
            count += 1;
        }
    }
    (count == 2).then(|| points.map(Vec3::from_array))
}

fn interpolate(a: Vec3, b: Vec3, fa: f64, fb: f64) -> Vec3 {
    a.lerp(b, (fa / (fa - fb)) as f32)
}
