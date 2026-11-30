//! Construcción del rodete desde las mismas rejillas que recibe OCCT.

use std::error::Error;
use std::f64::consts::TAU;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use solidcore::nurbs::b_spline_curve::p1::BSplineCurve;
use solidcore::nurbs::crv_fit::p1::ParamMethod;
use solidcore::{Kernel, Vec3};
use solidcore_ops::body::{Body, make_cylinder};
use solidcore_ops::boolean::{BooleanOp, boolean};
use solidcore_record::brep::{Curve, Loop, Region, Shell, Surface};
use solidcore_step::write::product::{Header, solidcore_bodies};

type Point = [f64; 3];
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Span {
    end: usize,
    arc_midpoint: Option<[f64; 2]>,
}

#[derive(Deserialize)]
struct Profile {
    wall: Vec<[f64; 2]>,
    outer: Vec<[f64; 2]>,
    inlet: Vec<[f64; 2]>,
    face_spans: Vec<Span>,
    inlet_spans: Vec<Span>,
}

#[derive(Deserialize)]
struct Fixture {
    hub: Profile,
    shroud: Profile,
    pressure: Vec<Point>,
    suction: Vec<Point>,
    span: usize,
    blade_count: u32,
    radius_mm: f64,
}

#[derive(Deserialize)]
struct Audit {
    name: String,
    reference_step: String,
    probes: Vec<[Point; 2]>,
    rims: Vec<[Point; 2]>,
    blade_count: u32,
    mesh_gaps_mm: Vec<f32>,
}

#[derive(Serialize)]
struct SectionResult {
    cut_radius_mm: f64,
    cut_z_mm: f64,
    probe_count: usize,
    pressure_error_mm: f64,
    suction_error_mm: f64,
    thickness_error_mm: f64,
    mesh_gap_mm: f32,
    step_gap_mm: f64,
    free_passages: u32,
    pitch_error_mm: f64,
}

#[derive(Serialize)]
struct Inspection {
    diameter_mm: f64,
    bore_mm: f64,
    volume_mm3: f64,
    sections: Vec<SectionResult>,
}

#[derive(Serialize)]
struct CaseResult {
    name: String,
    occt: Option<Inspection>,
    solidcore: Option<Inspection>,
    build_error: Option<String>,
    reference_error: Option<String>,
    elapsed_s: f64,
}

fn stage<T, E: std::fmt::Display>(name: &str, value: std::result::Result<T, E>) -> Result<T> {
    value.map_err(|error| format!("{name}: {error}").into())
}

fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot((a[1] - b[1]).hypot(a[2] - b[2]))
}

fn line(start: Point, end: Point) -> Curve {
    Curve::Line { start, end }
}

fn spline(points: &[Point], params: Option<&[f64]>) -> Result<Curve> {
    let points: Vec<_> = points.iter().map(|&[x, y, z]| Vec3::new(x, y, z)).collect();
    let curve = BSplineCurve::create_interpolating_curve_with_params(
        ParamMethod::ChordLength,
        3,
        (points.len() - 1).min(3),
        &points,
        &[],
        None,
        false,
        params,
    )?;
    let curve = solidcore::curve::curve::Curve::from(curve);
    let record = solidcore::curve::from_parameters::record_of(
        &Kernel::default(),
        &curve,
        &curve.natural_interval(),
    )?;
    solidcore_convert::record_curve(record.nurbs.unwrap_or(record.curve))
        .map_err(|e| format!("{e:?}").into())
}

fn poles(points: &[Point], params: &[f64]) -> Result<(Vec<f64>, Vec<Point>)> {
    let Curve::Spline { knots, points } = spline(points, Some(params))? else {
        return Err("SolidCore devolvió una curva distinta de la spline interpolante".into());
    };
    Ok((knots, points))
}

fn normalized_steps(steps: impl Iterator<Item = f64>) -> Result<Vec<f64>> {
    let mut positions = vec![0.0];
    for step in steps {
        if !step.is_finite() || step <= 1e-10 {
            return Err("hay estaciones consecutivas coincidentes".into());
        }
        positions.push(positions.last().unwrap() + step);
    }
    let total = *positions.last().unwrap();
    if total <= 0.0 {
        return Err("falta desarrollo en la rejilla".into());
    }
    positions.iter_mut().for_each(|p| *p /= total);
    Ok(positions)
}

struct Net {
    chord_knots: Vec<f64>,
    span_knots: Vec<f64>,
    points: Vec<Vec<Point>>,
}

fn net(face: &[Point], span: &[f64], chord: &[f64]) -> Result<Net> {
    // Las dos interpolaciones usan parámetros comunes a todas las columnas
    // y a ambas caras. Las cuatro tapas comparten exactamente esos bordes.
    let columns = (0..span.len())
        .map(|i| {
            poles(
                &face
                    .iter()
                    .skip(i)
                    .step_by(span.len())
                    .copied()
                    .collect::<Vec<_>>(),
                chord,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let rows = (0..columns[0].1.len())
        .map(|i| {
            poles(
                &columns.iter().map(|column| column.1[i]).collect::<Vec<_>>(),
                span,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Net {
        chord_knots: columns[0].0.clone(),
        span_knots: rows[0].0.clone(),
        points: rows.into_iter().map(|row| row.1).collect(),
    })
}

fn skin(u_knots: Vec<f64>, v_knots: Vec<f64>, points: Vec<Vec<Point>>) -> Surface {
    Surface::Spline {
        u_knots,
        v_knots,
        points,
    }
}

fn cap(knots: &[f64], a: &[Point], b: &[Point]) -> Option<Surface> {
    if a.iter().zip(b).all(|(&p, &q)| distance(p, q) <= 1e-7) {
        return None;
    }
    let points = a.iter().zip(b).map(|(&p, &q)| vec![p, q]).collect();
    Some(skin(knots.to_vec(), vec![0.0, 0.0, 1.0, 1.0], points))
}

fn blade(fixture: &Fixture) -> Result<Body> {
    let Fixture {
        pressure,
        suction,
        span,
        ..
    } = fixture;
    let span = *span;
    if span < 4 || pressure.len() != suction.len() || !pressure.len().is_multiple_of(span) {
        return Err("las rejillas del álabe no tienen las mismas dimensiones".into());
    }
    let stations = pressure.len() / span;
    if stations < 4 {
        return Err("faltan estaciones de cuerda para interpolar".into());
    }
    let chord = normalized_steps((1..stations).map(|i| {
        (0..span)
            .map(|j| {
                let (a, b) = ((i - 1) * span + j, i * span + j);
                distance(pressure[a], pressure[b]) + distance(suction[a], suction[b])
            })
            .sum::<f64>()
    }))?;
    let span = normalized_steps((1..span).map(|j| {
        (0..stations)
            .map(|i| {
                let a = i * span + j;
                distance(pressure[a - 1], pressure[a]) + distance(suction[a - 1], suction[a])
            })
            .sum::<f64>()
    }))?;
    let p = stage("interpolar presión", net(pressure, &span, &chord))?;
    let s = stage("interpolar succión", net(suction, &span, &chord))?;
    let mut caps = vec![
        cap(&p.span_knots, &p.points[0], &s.points[0]),
        cap(
            &p.span_knots,
            p.points.last().unwrap(),
            s.points.last().unwrap(),
        ),
    ];
    for column in [0, p.points[0].len() - 1] {
        let edge = |net: &Net| net.points.iter().map(|row| row[column]).collect::<Vec<_>>();
        caps.push(cap(&p.chord_knots, &edge(&p), &edge(&s)));
    }
    let surfaces = [
        skin(p.chord_knots, p.span_knots, p.points),
        skin(s.chord_knots, s.span_knots, s.points),
    ]
    .into_iter()
    .chain(caps.into_iter().flatten());
    let mut kernel = Kernel::default();
    let mut shell = solidcore::topology::brep::p3::new_brep(
        &mut kernel,
        fixture.radius_mm * 2.0,
        solidcore::geom::tol::USE_DEFAULT,
    )?;
    for surface in surfaces {
        let parameters = stage(
            "convertir la superficie spline",
            solidcore_convert::surface(&surface),
        )?;
        let (surface, _) = stage(
            "construir la superficie spline",
            solidcore::surface::from_parameters::from_parameters(
                &kernel,
                &parameters,
                [[0.0, 1.0]; 2],
            ),
        )?;
        stage(
            "crear cara spline",
            solidcore::blend::fillet_executive::api::create_face_from_surface(
                &mut kernel,
                &mut shell,
                &surface,
            ),
        )?;
    }
    shell.refresh_cached_topology();
    let (body, closed) = stage(
        "coser el álabe",
        solidcore_ops::stitch::stitch(Body::from_kernel(shell), 1e-5),
    )?;
    if closed {
        return Ok(body);
    }
    close_coincident_seam(&body)
}

fn close_coincident_seam(body: &Body) -> Result<Body> {
    let open = solidcore_ops::stitch::open_edges(body)?;
    let [first, second] = open.as_slice() else {
        return Err(format!("el álabe conserva {} aristas abiertas", open.len()).into());
    };
    let (mut record, _) = body.to_record()?;
    let a = &record.edges[*first];
    let b = &record.edges[*second];
    if a.curve != b.curve
        || a.nurbs != b.nurbs
        || a.interval != b.interval
        || a.vertices != b.vertices
        || a.uses.len() != 1
        || b.uses.len() != 1
        || a.uses[0].face == b.uses[0].face
        || a.uses[0].upper == b.uses[0].upper
        || !matches!(record.shells.as_slice(), [Shell::Faces { .. }])
        || !matches!(record.regions.as_slice(), [region] if region.shells == [0])
    {
        return Err("las aristas abiertas no forman una unión coincidente del álabe".into());
    }

    // Las dos caras ya comparten los vértices y la curva con sus parámetros.
    // Reutilizar la misma arista conserva las superficies y ambas curvas de recorte.
    let duplicate = record.edges.remove(*second);
    record.edges[*first].uses.extend(duplicate.uses);
    for face in &mut record.faces {
        for boundary in &mut face.loops {
            if let Loop::Edges { edges } = boundary {
                for edge in edges {
                    if edge.edge as usize == *second {
                        edge.edge = *first as u32;
                    } else if edge.edge as usize > *second {
                        edge.edge -= 1;
                    }
                }
            }
        }
    }
    record.regions.push(Region {
        shells: vec![0],
        void: false,
    });
    let (solid, _) = Body::from_record(&record, false)?;
    let (solid, closed) = solidcore_ops::stitch::stitch(solid, 1e-5)?;
    if !closed {
        return Err("el álabe no cierra después de unir las aristas coincidentes".into());
    }
    Ok(solid)
}

fn xyz([z, r]: [f64; 2]) -> Point {
    [r, 0.0, z]
}

fn profile_curve(points: &[[f64; 2]], reverse: bool) -> Result<Curve> {
    let mut points: Vec<_> = points.iter().copied().map(xyz).collect();
    if reverse {
        points.reverse();
    }
    if let [a, b] = points[..] {
        Ok(line(a, b))
    } else {
        spline(&points, None)
    }
}

fn profile_edges(points: &[[f64; 2]], spans: &[Span], reverse: bool) -> Result<Vec<Curve>> {
    if spans.is_empty() {
        // El redondeo exterior del cubo semiaxial invierte el avance radial.
        // SolidCore admite la revolución con el máximo como unión entre dos caras.
        let turn = points
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a[1].total_cmp(&b[1]))
            .map(|(index, _)| index)
            .unwrap_or(0);
        if turn > 0
            && turn + 1 < points.len()
            && points[turn][1] - points[points.len() - 1][1] > 0.01
        {
            let mut curves = vec![
                profile_curve(&points[..=turn], reverse)?,
                profile_curve(&points[turn..], reverse)?,
            ];
            if reverse {
                curves.reverse();
            }
            return Ok(curves);
        }
        return Ok(vec![profile_curve(points, reverse)?]);
    }
    let mut start = 0;
    let mut curves = Vec::new();
    for span in spans {
        let edge = if let Some(mid) = span.arc_midpoint {
            let mut samples = [xyz(points[start]), xyz(mid), xyz(points[span.end])];
            if reverse {
                samples.reverse();
            }
            solidcore_ops::curve::arc_through(samples)?
        } else {
            profile_curve(&points[start..=span.end], reverse)?
        };
        curves.push(edge);
        start = span.end;
    }
    if reverse {
        curves.reverse();
    }
    Ok(curves)
}

struct Section<'a> {
    wall: &'a [[f64; 2]],
    outer: &'a [[f64; 2]],
    inlet: &'a [[f64; 2]],
    wall_spans: &'a [Span],
    outer_spans: &'a [Span],
    inlet_spans: &'a [Span],
}

fn sweep_curve(curve: Curve) -> Result<solidcore_ops::sweep::Curve> {
    use solidcore_ops::sweep::Curve as Sweep;
    let (knots, points) = match curve {
        Curve::Line { start, end } => return Ok(Sweep::Line { start, end }),
        Curve::Spline { knots, points } => (
            knots,
            points
                .into_iter()
                .map(|[x, y, z]| [x, y, z, 1.0])
                .collect::<Vec<_>>(),
        ),
        Curve::RationalSpline { knots, homogeneous } => (
            knots,
            homogeneous
                .into_iter()
                .map(|[x, y, z, w]| [x / w, y / w, z / w, w])
                .collect(),
        ),
        _ => return Err("curva meridional incompatible con la revolución".into()),
    };
    Ok(Sweep::Nurbs {
        degree: knots.len() - points.len() - 1,
        knots,
        points,
    })
}

fn revolve(section: Section<'_>, radius: f64, stock: f64, extend_oblique: bool) -> Result<Body> {
    let mut wire = profile_edges(section.wall, section.wall_spans, false)?;
    let [inner, outer] = [section.wall, section.outer].map(|points| *points.last().unwrap());
    let finish = |points: &[[f64; 2]]| {
        let [a, b] = points.last_chunk::<2>().unwrap();
        let dr = b[1] - a[1];
        let slope = if dr.abs() < 1e-8 {
            0.0
        } else {
            ((b[0] - a[0]) / dr).clamp(-2.0, 2.0)
        };
        [b[0] + stock * slope, b[1] + stock]
    };
    let mut rim = vec![inner];
    if extend_oblique || ((inner[1] - radius).abs() < 1e-6 && (outer[1] - radius).abs() < 1e-6) {
        rim.extend([finish(section.wall), finish(section.outer)]);
    }
    rim.push(outer);
    let lines = |points: &[[f64; 2]]| {
        points
            .windows(2)
            .filter(|pair| pair[0] != pair[1])
            .map(|pair| line(xyz(pair[0]), xyz(pair[1])))
            .collect::<Vec<_>>()
    };
    wire.extend(lines(&rim));
    wire.extend(profile_edges(section.outer, section.outer_spans, true)?);
    let mut inlet = vec![section.outer[0]];
    inlet.extend_from_slice(section.inlet);
    let start = section.inlet_spans.last().map_or(0, |span| span.end);
    if start > 0 {
        wire.extend(profile_edges(&inlet[..=start], section.inlet_spans, false)?);
    }
    inlet.push(section.wall[0]);
    wire.extend(lines(&inlet[start..]));
    let wire = wire
        .into_iter()
        .map(sweep_curve)
        .collect::<Result<Vec<_>>>()?;
    Ok(solidcore_ops::sweep::revolve(
        &wire,
        [0.0; 3],
        [0.0, 0.0, 1.0],
        TAU,
        true,
    )?)
}

fn require_boolean(a: Body, b: Body, op: BooleanOp) -> Result<Body> {
    Ok(boolean(a, b, op)?.ok_or("la booleana dejó un cuerpo vacío")?)
}

fn build(f: &Fixture, label: &str, blade: &Body) -> Result<Body> {
    let mut inlet = f.hub.inlet.clone();
    inlet.extend([f.hub.wall[0], f.shroud.wall[0]]);
    let blank = stage(
        "envolvente",
        revolve(
            Section {
                wall: &f.shroud.outer,
                outer: &f.hub.outer,
                inlet: &inlet,
                wall_spans: &f.shroud.face_spans,
                outer_spans: &f.hub.face_spans,
                inlet_spans: &f.hub.inlet_spans,
            },
            f.radius_mm,
            0.6,
            false,
        ),
    )?;
    let eye_z = f.shroud.outer[0][0].min(f.shroud.wall[0][0]) - 0.6;
    let eye = [[eye_z, f.hub.wall[0][1]], [eye_z, f.shroud.wall[0][1]]];
    let oblique = (f.hub.wall.last().unwrap()[1] - f.shroud.wall.last().unwrap()[1]).abs() > 1e-6;
    let mut open_channel = stage(
        "canal",
        revolve(
            Section {
                wall: &f.shroud.wall,
                outer: &f.hub.wall,
                inlet: &eye,
                wall_spans: &[],
                outer_spans: &[],
                inlet_spans: &[],
            },
            f.radius_mm,
            0.9,
            oblique,
        ),
    )?;
    eprintln!("{label}: envolvente y canal revolucionados");
    for index in 0..f.blade_count {
        let (sin, cos) = (TAU * f64::from(index) / f64::from(f.blade_count)).sin_cos();
        let copy = blade.copy()?;
        copy.transform(&[
            [cos, sin, 0.0, 0.0],
            [-sin, cos, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])?;
        open_channel = stage(
            &format!("canal menos álabe {}", index + 1),
            require_boolean(open_channel, copy, BooleanOp::Subtract),
        )?;
        eprintln!("{label}: corte de álabe {}/{}", index + 1, f.blade_count);
    }
    let joined = stage(
        "envolvente menos pasos",
        require_boolean(blank, open_channel, BooleanOp::Subtract),
    )?;
    let z = f
        .hub
        .outer
        .iter()
        .chain(&f.shroud.outer)
        .map(|p| p[0])
        .chain(f.hub.inlet.iter().map(|p| p[0]));
    let low = z.clone().fold(f64::INFINITY, f64::min) - 2.0;
    let high = z.fold(f64::NEG_INFINITY, f64::max) + 2.0;
    let cylinder = make_cylinder([0.0, 0.0, low], f.radius_mm, high - low)?;
    stage(
        "mecanizado D2",
        require_boolean(joined, cylinder, BooleanOp::Intersect),
    )
}

fn inspect(path: &Path, audit: &Audit) -> Result<Inspection> {
    let cad = hm_cad_occt::impeller::inspect_step_adaptive(path, 1e-8)?;
    let comparison = hm_cad_occt::impeller::compare_step_blade_sections(
        path,
        &audit.probes,
        &audit.rims,
        audit.blade_count,
    )?;
    if comparison.sections.len() != audit.rims.len()
        || comparison.sections.len() != audit.mesh_gaps_mm.len()
        || comparison.offsets_mm.len() != audit.probes.len()
        || !audit.probes.len().is_multiple_of(audit.rims.len())
    {
        return Err("la auditoría devolvió una cantidad distinta de sondas o cortes".into());
    }
    if comparison.sections.iter().any(|section| {
        section.free_passages != audit.blade_count
            || !section.gap_mm.is_finite()
            || section.gap_mm <= 0.0
            || !(0.0..0.001).contains(&section.pitch_error_mm)
    }) {
        return Err("la descarga no conserva los pasos libres y su periodicidad".into());
    }
    let per_span = audit.probes.len() / audit.rims.len();
    let sections = comparison
        .sections
        .iter()
        .zip(&audit.mesh_gaps_mm)
        .zip(&audit.rims)
        .zip(comparison.offsets_mm.chunks_exact(per_span))
        .map(|(((section, &mesh_gap_mm), rim), offsets)| {
            let [p, s, t] = face_errors(offsets);
            let [x, y, z] = rim[0];
            SectionResult {
                cut_radius_mm: x.hypot(y),
                cut_z_mm: z,
                probe_count: offsets.len(),
                pressure_error_mm: p,
                suction_error_mm: s,
                thickness_error_mm: t,
                mesh_gap_mm,
                step_gap_mm: section.gap_mm,
                free_passages: section.free_passages,
                pitch_error_mm: section.pitch_error_mm,
            }
        })
        .collect();
    Ok(Inspection {
        diameter_mm: cad.diameter_mm,
        bore_mm: cad.bore_diameter_mm,
        volume_mm3: cad.volume_mm3,
        sections,
    })
}

fn face_errors(offsets: &[[f64; 2]]) -> [f64; 3] {
    offsets.iter().fold([0.0_f64; 3], |[p, s, t], &[a, b]| {
        [p.max(a.abs()), s.max(b.abs()), t.max((b - a).abs())]
    })
}

fn write_step(path: &Path, name: &str, body: &Body) -> Result<()> {
    let text = solidcore_bodies(&[(name, body)], &Header::default())?;
    Ok(fs::write(path, text)?)
}

fn run(input: &Path, output: &Path) -> Result<()> {
    let fixture: Fixture = serde_json::from_slice(&fs::read(input)?)?;
    let directory = input
        .parent()
        .ok_or("falta el directorio de las muestras")?;
    let stem = format!("{:.5}", fixture.radius_mm);
    let audit: Audit =
        serde_json::from_slice(&fs::read(directory.join(format!("{stem}-audit.json")))?)?;
    fs::create_dir_all(output)?;
    let report = output.join(format!("{}.json", audit.name));
    let step = output.join(format!("{}-solidcore.step", audit.name));
    let start = Instant::now();
    let create = || -> Result<Inspection> {
        let prototype_blade = stage("álabe", blade(&fixture))?;
        eprintln!("{}: álabe cosido", audit.name);
        let shape = build(&fixture, &audit.name, &prototype_blade)?;
        stage("escribir STEP", write_step(&step, &audit.name, &shape))?;
        let result = stage("auditar STEP de SolidCore con OCCT", inspect(&step, &audit))?;
        Ok(result)
    };
    let (solidcore, build_error) = match create() {
        Ok(result) => (Some(result), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let elapsed_s = start.elapsed().as_secs_f64();
    let (occt, mut reference_error) = match stage(
        "reabrir referencia OCCT",
        inspect(&directory.join(&audit.reference_step), &audit),
    ) {
        Ok(result) => (Some(result), None),
        Err(error) => (None, Some(error.to_string())),
    };
    if let (Some(native), Some(reference)) = (&solidcore, &occt) {
        if (native.diameter_mm - reference.diameter_mm).abs() > 0.01
            || (native.bore_mm - reference.bore_mm).abs() > 0.01
        {
            reference_error = Some(
                "el diámetro exterior o el agujero del eje difiere del STEP de referencia".into(),
            );
        }
    }
    let result = CaseResult {
        name: audit.name,
        occt,
        solidcore,
        build_error,
        reference_error,
        elapsed_s,
    };
    fs::write(&report, serde_json::to_string_pretty(&result)?)?;
    if let Some(error) = result.build_error.or(result.reference_error) {
        return Err(format!("{}: {error}", result.name).into());
    }
    eprintln!("{}: STEP reabierto y comparado", result.name);
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let input = args
        .next()
        .ok_or("uso: hmflow-solidcore-prototype REJILLA.json|MUESTRAS RESULTADOS")?;
    let output = args.next().ok_or("falta el directorio de resultados")?;
    if input.is_file() {
        return run(&input, &output);
    }
    let mut inputs = fs::read_dir(input)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.to_str()
                .is_some_and(|name| name.ends_with("-input.json"))
        })
        .collect::<Vec<_>>();
    inputs.sort();
    if inputs.is_empty() {
        return Err("no hay rejillas de rodete en el directorio".into());
    }
    let mut failures = 0;
    for input in inputs {
        if let Err(error) = run(&input, &output) {
            eprintln!("{error}");
            failures += 1;
        }
    }
    if failures > 0 {
        return Err(format!("{failures} rodetes no completaron la comparación").into());
    }
    Ok(())
}
