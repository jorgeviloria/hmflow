//! Comparación del metal triangulado con un STEP reabierto.

use std::path::Path;

use glam::{DVec2, DVec3, Vec3};

use super::{BladeMetal, ImpellerMesh, outlet};

const SPAN_FRACTIONS: [f64; 3] = [0.15, 0.5, 0.85];
const RIM_INSET_MM: f64 = 0.05;

fn prototype_file(radius: f64, suffix: &str) -> Option<std::path::PathBuf> {
    let root = std::path::PathBuf::from(std::env::var_os("HMFLOW_SOLIDCORE_FIXTURES")?);
    std::fs::create_dir_all(&root).expect("directorio de datos para SolidCore");
    Some(root.join(format!("{radius:.5}-{suffix}")))
}

pub(super) fn capture_prototype_input(
    hub: hm_cad_occt::impeller::Section<'_>,
    shroud: hm_cad_occt::impeller::Section<'_>,
    blade: hm_cad_occt::impeller::Blade<'_>,
    radius: f64,
) {
    let Some(path) = prototype_file(radius, "input.json") else {
        return;
    };
    let spans = |spans: &[hm_geometry::material_profile::CurveSpan]| {
        spans
            .iter()
            .map(|s| serde_json::json!({ "end": s.end, "arc_midpoint": s.arc_midpoint }))
            .collect::<Vec<_>>()
    };
    let section = |section: hm_cad_occt::impeller::Section<'_>| {
        serde_json::json!({
            "wall": section.wall, "outer": section.outer, "inlet": section.inlet,
            "face_spans": spans(section.face_spans), "inlet_spans": spans(section.inlet_spans),
        })
    };
    let input = serde_json::json!({
        "hub": section(hub), "shroud": section(shroud),
        "pressure": blade.pressure, "suction": blade.suction,
        "span": blade.span, "blade_count": blade.count, "radius_mm": radius,
    });
    std::fs::write(path, input.to_string()).expect("guardar rejillas para SolidCore");
}

pub(crate) fn measure(
    name: &str,
    mesh: &ImpellerMesh,
    path: &Path,
    radius_mm: f64,
    blade_count: u32,
) -> Result<(), String> {
    measure_sections(name, mesh, path, radius_mm, blade_count, None, || Ok(()))
}

pub(crate) fn measure_oblique(
    name: &str,
    mesh: &ImpellerMesh,
    path: &Path,
    material: &hm_design::material::ImpellerMaterial,
    blade_count: u32,
    write_step: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let lip = [&material.hub, &material.shroud].map(|section| *section.outer.last().unwrap());
    measure_sections(
        name,
        mesh,
        path,
        material.outlet_radius_mm,
        blade_count,
        Some(lip),
        write_step,
    )
}

fn measure_sections(
    name: &str,
    mesh: &ImpellerMesh,
    path: &Path,
    radius_mm: f64,
    blade_count: u32,
    lip: Option<[[f64; 2]; 2]>,
    write_step: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let metal = mesh.metal.as_ref().ok_or("Falta la malla del metal.")?;
    let to_cad = |p: Vec3| {
        DVec3::new(
            f64::from(p.y),
            f64::from(p.z) - f64::from(metal.frame.center_z),
            f64::from(metal.frame.z_mid) - f64::from(p.x),
        )
    };
    let cad = |face: &[Vec3]| face.iter().copied().map(to_cad).collect::<Vec<_>>();
    let pressure = cad(&metal.pressure);
    let suction = cad(&metal.suction);
    let sections = pressure.len() / metal.span;
    let chord_start = sections / 20;
    let chord_end = sections - 1 - chord_start;
    let stride = ((chord_end - chord_start) / 48).max(1);
    let lip_radius = |z: f64| {
        lip.map_or(radius_mm, |[[zh, rh], [zs, rs]]| {
            (rh + (rs - rh) * (z - zh) / (zs - zh)).min(radius_mm)
        })
    };
    let stations = (chord_start..chord_end)
        .step_by(stride)
        .take_while(|&station| {
            lip.is_none()
                || SPAN_FRACTIONS.iter().all(|&span| {
                    [0.0, 0.5].iter().all(|&chord| {
                        [&pressure, &suction].iter().all(|face| {
                            let p = face_point(face, metal, station, chord, span);
                            p.x.hypot(p.y) < lip_radius(p.z) - RIM_INSET_MM
                        })
                    })
                })
        })
        .collect::<Vec<_>>();
    if stations.is_empty() {
        return Err("No hay sondas dentro del labio de descarga.".into());
    }
    let pitch = std::f64::consts::TAU / f64::from(blade_count);
    let mut probes = Vec::new();
    let mut rims = Vec::new();
    let mut gaps = Vec::new();
    for span in SPAN_FRACTIONS {
        for &station in &stations {
            for chord in [0.0, 0.5] {
                probes.push(
                    [&pressure, &suction]
                        .map(|face| face_point(face, metal, station, chord, span).to_array()),
                );
            }
        }
        let [ps, ss] =
            [&pressure, &suction].map(|face| face_point(face, metal, sections - 2, 1.0, span));
        let z = 0.5 * (ps.z + ss.z);
        let pressure_slice = plane_segments(&pressure, metal, z);
        let suction_slice = plane_segments(&suction, metal, z);
        let outer = |slice: &[[DVec2; 2]]| {
            slice
                .iter()
                .flatten()
                .map(|p| p.length())
                .fold(0.0_f64, f64::max)
        };
        let limit = if lip.is_some() {
            outer(&pressure_slice)
                .min(outer(&suction_slice))
                .min(lip_radius(z))
        } else {
            radius_mm
        };
        let radius = limit - RIM_INSET_MM;
        let rim = [
            rim_point(&pressure_slice, radius, ps),
            rim_point(&suction_slice, radius, ss),
        ];
        let [Some(p), Some(s)] = rim else {
            return Err(format!("La malla no alcanza el corte a {z:.3} mm."));
        };
        rims.push([[p.x, p.y, z], [s.x, s.y, z]]);
        gaps.push(mesh_gap(radius, p, s, pitch, &pressure_slice));
    }
    if let Some(output) = prototype_file(radius_mm, "audit.json") {
        let audit = serde_json::json!({
            "name": name, "reference_step": format!("{radius_mm:.5}-occt.step"),
            "probes": probes, "rims": rims, "blade_count": blade_count,
            "mesh_gaps_mm": gaps,
        });
        std::fs::write(output, audit.to_string()).map_err(|e| e.to_string())?;
    }
    write_step()?;
    if let Some(output) = prototype_file(radius_mm, "occt.step") {
        std::fs::copy(path, output).map_err(|e| e.to_string())?;
    }
    let compare =
        hm_cad_occt::impeller::compare_step_blade_sections(path, &probes, &rims, blade_count)
            .map_err(|error| error.to_string())?;
    assert_eq!(compare.offsets_mm.len(), probes.len());
    assert_eq!(compare.sections.len(), rims.len());
    let per_span = probes.len() / SPAN_FRACTIONS.len();
    for (index, span) in SPAN_FRACTIONS.into_iter().enumerate() {
        let offsets = &compare.offsets_mm[index * per_span..(index + 1) * per_span];
        let mut maximum = [0.0_f64; 3];
        let mut at_station = [0.0_f64; 3];
        let mut between = [0.0_f64; 3];
        let mut worst_face_sample = 0;
        for (sample, &[p, s]) in offsets.iter().enumerate() {
            let errors = [p.abs(), s.abs(), (s - p).abs()];
            if errors[0].max(errors[1]) > maximum[0].max(maximum[1]) {
                worst_face_sample = sample;
            }
            for (i, e) in errors.into_iter().enumerate() {
                assert!(e.is_finite());
                maximum[i] = maximum[i].max(e);
                if sample % 2 == 1 {
                    between[i] = between[i].max(e);
                } else {
                    at_station[i] = at_station[i].max(e);
                }
            }
        }
        let station = stations[worst_face_sample / 2];
        let row = station as f64 + (worst_face_sample % 2) as f64 * 0.5;
        let step = compare.sections[index];
        let mesh_gap = gaps[index];
        let [x, y, _] = rims[index][0];
        let radius = x.hypot(y);
        assert_eq!(step.free_passages, blade_count);
        assert!(step.pitch_error_mm < 0.001, "{step:?}");
        assert!(mesh_gap.is_finite() && mesh_gap > 0.0 && step.gap_mm > 0.0);
        println!(
            "step_fidelity {name} S={span:.2} n={per_span} R={radius:.5} z={:.5} caras={:.6}/{:.6} esp={:.6} nodos={:.6}/{:.6}/{:.6} entre={:.6}/{:.6}/{:.6} peor_fila={row:.1}/{} garganta={mesh_gap:.6}/{:.6} Δg={:+.6} pasos={} periodicidad={:.8}",
            rims[index][0][2],
            maximum[0],
            maximum[1],
            maximum[2],
            at_station[0],
            at_station[1],
            at_station[2],
            between[0],
            between[1],
            between[2],
            sections - 1,
            step.gap_mm,
            step.gap_mm - f64::from(mesh_gap),
            step.free_passages,
            step.pitch_error_mm,
        );
    }
    Ok(())
}

fn quad(face: &[DVec3], span: usize, station: usize, row: usize) -> [DVec3; 4] {
    let i = station * span + row;
    [face[i], face[i + 1], face[i + span + 1], face[i + span]]
}

fn face_point(face: &[DVec3], metal: &BladeMetal, station: usize, u: f64, span: f64) -> DVec3 {
    let across = span * (metal.span - 1) as f64;
    let row = across as usize;
    let v = across - row as f64;
    let [a, b, c, d] = quad(face, metal.span, station, row);
    if metal.span == 2 {
        if u + v <= 1.0 {
            a * (1.0 - u - v) + b * v + d * u
        } else {
            b * (1.0 - u) + c * (u + v - 1.0) + d * (1.0 - v)
        }
    } else if v >= u {
        a * (1.0 - v) + b * (v - u) + c * u
    } else {
        a * (1.0 - u) + c * v + d * (u - v)
    }
}

fn plane_segments(face: &[DVec3], metal: &BladeMetal, z: f64) -> Vec<[DVec2; 2]> {
    let mut segments = Vec::new();
    for station in 0..face.len() / metal.span - 1 {
        for row in 0..metal.span - 1 {
            let [a, b, c, d] = quad(face, metal.span, station, row);
            let triangles = if metal.span == 2 {
                [[a, b, d], [b, c, d]]
            } else {
                [[a, b, c], [a, c, d]]
            };
            for [a, b, c] in triangles {
                let mut hits = [DVec2::ZERO; 2];
                let mut next = 0;
                for (p, q) in [(a, b), (b, c), (c, a)] {
                    if (p.z <= z) != (q.z <= z) {
                        hits[next] = p.lerp(q, (z - p.z) / (q.z - p.z)).truncate();
                        next += 1;
                    }
                }
                if next == 2 && hits[0] != hits[1] {
                    segments.push(hits);
                }
            }
        }
    }
    segments
}

fn rim_point(segments: &[[DVec2; 2]], radius: f64, guide: DVec3) -> Option<DVec2> {
    segments
        .iter()
        .flat_map(|&[a, b]| {
            let d = b - a;
            let length = d.length_squared();
            let projection = a.dot(d);
            let discriminant =
                projection * projection - length * (a.length_squared() - radius * radius);
            let root = discriminant.sqrt();
            [(-projection - root) / length, (-projection + root) / length]
                .into_iter()
                .filter(|t| (0.0..=1.0).contains(t))
                .map(move |t| a + t * d)
        })
        .min_by(|p, q| {
            p.distance_squared(guide.truncate())
                .total_cmp(&q.distance_squared(guide.truncate()))
        })
}

fn mesh_gap(radius: f64, pressure: DVec2, suction: DVec2, pitch: f64, slice: &[[DVec2; 2]]) -> f32 {
    let a = pressure.y.atan2(pressure.x);
    let delta = suction.y.atan2(suction.x) - a;
    let sweep = delta.sin().atan2(delta.cos());
    let point = |i| {
        let theta = a + sweep * f64::from(i) / 64.0;
        (DVec2::from_angle(theta) * radius).as_vec2().extend(0.0)
    };
    let turn = DVec2::from_angle(pitch);
    let neighbor = slice
        .iter()
        .map(|p| p.map(|v| turn.rotate(v).as_vec2().extend(0.0)));
    neighbor
        .flat_map(|side| {
            (0..64).map(move |i| {
                let [a, b] = outlet::closest([point(i), point(i + 1)], side);
                a.distance(b)
            })
        })
        .fold(f32::INFINITY, f32::min)
}
