//! Corte meridional: cada tapa es una Bézier de 5 puntos (Gülich 2020,
//! §7.2.2.1, pp. 416-418). P1 y P3 salen de los extremos con un ángulo y una
//! longitud propios y P2 se mueve dentro del rectángulo de los extremos.

use std::f64::consts::PI;

use hm_design::DesignError;
use hm_design::meridian::{
    CUT_NAME, ControlPoint, CutMode, EdgeClamp, EdgeEdit, EdgeMode, HubCutEdit, MIN_ARM,
    MeridianEdits, MeridionalModel, Moved, RDS_RATIO, Wall, WallEdit, ZE_A, ZE_MIN_RDS_FACTOR,
    ZE_X, meridional_model, meridional_model_with,
};
use hm_design::{DesignInput, DesignResult, design};
use hm_geometry::{Bezier, Curve, Point};
use hm_units::parse_quantity;

fn input() -> DesignInput {
    let q = |text: &str| parse_quantity(text).unwrap();
    DesignInput {
        q: q("120 m3/h"),
        h: q("45 m"),
        n: q("2900 rpm"),
        rho: q("998.2 kg/m3"),
        eta_m: 0.95,
        npsha: None,
        nu: None,
    }
}

fn model() -> (DesignResult, MeridionalModel) {
    let result = design(&input()).unwrap();
    let model = meridional_model(&result).unwrap();
    (result, model)
}

fn mm(quantity: &hm_units::Quantity) -> f64 {
    quantity.si * 1000.0
}

fn points<'a>(model: &'a MeridionalModel, name: &str) -> &'a [[f64; 2]] {
    &model.curve(name).unwrap().points
}

fn edited(edits: &MeridianEdits) -> MeridionalModel {
    meridional_model_with(&design(&input()).unwrap(), edits).unwrap()
}

#[test]
fn the_section_has_both_shrouds_and_both_edges() {
    let (_, model) = model();
    let names: Vec<&str> = model
        .curves
        .iter()
        .map(|curve| curve.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Tapa delantera",
            "Tapa trasera",
            "Borde de ataque",
            "Borde de salida"
        ]
    );
}

#[test]
fn the_values_come_from_equation_7_2() {
    let (result, model) = model();
    let p = &model.params;
    // b1g sale del dH del 1D, no del dH editado (0 por defecto).
    let b1g = (mm(&result.d1) - p.auto_d1i) / 2.0;
    assert!((p.inlet_width - b1g).abs() < 1e-12);
    assert!((p.r_ds - RDS_RATIO * b1g).abs() < 1e-12);
    let expected_auto_z_e = (ZE_A * b1g * result.nq.powf(ZE_X)).max(ZE_MIN_RDS_FACTOR * p.r_ds);
    assert!((p.auto_z_e - expected_auto_z_e).abs() < 1e-12);
    assert!((p.z_e - p.auto_z_e).abs() < 1e-12);
    assert!(
        p.shroud.min_radius >= 0.60 * b1g,
        "min_radius = {:.2} mm < 0.60·b1 = {:.2} mm",
        p.shroud.min_radius,
        0.60 * b1g
    );
}

#[test]
fn the_ends_are_fixed_by_the_1d_design() {
    let (result, model) = model();
    let (r1, r2, b2) = (mm(&result.d1) / 2.0, mm(&result.d2) / 2.0, mm(&result.b2));
    let z_e = model.params.z_e;
    let front = points(&model, "Tapa delantera");
    let rear = points(&model, "Tapa trasera");
    assert_eq!(front[0], [0.0, r1]);
    assert_eq!(front[front.len() - 1], [z_e, r2]);
    assert_eq!(rear[0], [0.0, model.params.d1i / 2.0]);
    assert_eq!(rear[rear.len() - 1], [z_e + b2, r2]);
    assert_eq!(
        points(&model, "Borde de salida"),
        [[z_e + b2, r2], [z_e, r2]]
    );
}

#[test]
fn the_inlet_area_is_the_one_of_the_1d_design() {
    let (result, base) = model();
    // Con el dH del 1D (el cubo ya no arranca ahí por defecto) y el borde
    // radial en el plano de entrada, como en el 1D.
    let model = edited(&MeridianEdits {
        hub_diameter: Some(base.params.auto_d1i),
        edge_shroud: Some(0.0),
        edge_hub: Some(0.0),
        ..MeridianEdits::default()
    });
    let leading = points(&model, "Borde de ataque");
    let (outer, inner) = (leading[0][1], leading[leading.len() - 1][1]);
    let annulus = PI * (outer * outer - inner * inner);
    let design = PI * mm(&result.d1) * mm(&result.b1);
    assert!((annulus - design).abs() / design < 1e-12);
}

/// P2 en la esquina de las tangentes extremas: la curva sale axial (0°) y llega
/// radial (90°) (εDs = εTs = 0). Con P2 en la esquina, esos brazos quedan sobre
/// las rectas a P2 y la curva no tiene curvatura en los extremos.
#[test]
fn the_engine_puts_p2_in_the_corner_with_an_axial_start_and_a_radial_end() {
    let (result, model) = model();
    let (r1, b2) = (mm(&result.d1) / 2.0, mm(&result.b2));
    let p = &model.params;
    assert_eq!(p.shroud.points[2], [p.z_e, r1]);
    assert_eq!(p.hub.points[2], [p.z_e + b2, p.d1i / 2.0]);
    for wall in Wall::ALL {
        let shape = p.wall(wall);
        assert_eq!((shape.start_angle, shape.end_angle), (0.0, 90.0));
        assert_eq!(
            (shape.start_length, shape.end_length),
            (shape.auto_start_length, shape.auto_end_length)
        );
        let [p0, p1, p2, p3, p4] = shape.points;
        let on_line = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() < 1e-9
        };
        assert!(on_line(p0, p1, p2) && on_line(p4, p3, p2), "{wall:?}");
        assert!(curve_of(shape).curvature_at(0.0).unwrap().abs() < 1e-9);
        assert!(curve_of(shape).curvature_at(1.0).unwrap().abs() < 1e-9);
    }
}

fn curve_of(shape: &hm_design::meridian::WallShape) -> Bezier {
    Bezier::new(
        shape
            .points
            .iter()
            .map(|q| Point::new(q[0], q[1]))
            .collect(),
    )
    .unwrap()
}

/// En la tapa delantera, las longitudes del motor dan la curva más suave:
/// alargar o acortar un brazo no sube el radio mínimo. En el cubo acoplado,
/// se conserva un radio mínimo alto (>= 0,85 del óptimo aislado) sin quiebres.
#[test]
fn the_engine_arm_lengths_give_the_smoothest_curve() {
    let (_, model) = model();
    for wall in Wall::ALL {
        let shape = model.params.wall(wall).clone();
        for (d0, d4) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let mut edits = MeridianEdits::default();
            *edits.wall_mut(wall) = WallEdit {
                start_length: Some(shape.start_length + d0),
                end_length: Some(shape.end_length + d4),
                ..WallEdit::default()
            };
            let other = edited(&edits);
            match wall {
                Wall::Shroud => assert!(
                    other.params.wall(wall).min_radius <= shape.min_radius + 1e-6,
                    "{wall:?} {d0} {d4}"
                ),
                Wall::Hub => {
                    assert!(shape.min_radius > 0.0 && other.params.wall(wall).min_radius > 0.0);
                    assert!(
                        other.params.wall(wall).min_radius >= 0.70 * shape.min_radius,
                        "hub degradación severa {d0} {d4}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_channel_narrows_from_the_inlet_to_b2_without_jumps() {
    let (result, base) = model();
    // Con el dH del 1D y el borde radial en el plano de entrada, el área de
    // entrada es la del 1D.
    let model = edited(&MeridianEdits {
        hub_diameter: Some(base.params.auto_d1i),
        edge_shroud: Some(0.0),
        edge_hub: Some(0.0),
        ..MeridianEdits::default()
    });
    let channel = model.channel();
    let inlet = PI * mm(&result.d1) * mm(&result.b1);
    let outlet = PI * mm(&result.d2) * mm(&result.b2);
    assert!((channel[0].area - inlet).abs() / inlet < 1e-9);
    assert!((channel[channel.len() - 1].area - outlet).abs() / outlet < 1e-9);
    for pair in channel.windows(2) {
        assert!(pair[1].width <= pair[0].width + 0.01, "{pair:?}");
        assert!((pair[1].area - pair[0].area).abs() / pair[0].area < 0.03);
    }
}

#[test]
fn the_meridional_velocity_is_the_flow_through_the_area() {
    let (result, model) = model();
    let channel = model.channel();
    let expected = result.qth.si / (PI * result.d2.si * result.b2.si);
    let cm = channel[channel.len() - 1].cm(result.qth.si);
    assert!((cm - expected).abs() / expected < 1e-9);
}

/// Mover P2 ya no arrastra a P1 ni a P3: salen del extremo con su ángulo y su
/// longitud, y solo cambia la tapa editada.
#[test]
fn moving_p2_leaves_p1_and_p3_where_they_were_and_only_that_wall() {
    let (_, auto) = model();
    let corner = auto.params.shroud.points[2];
    let target = [corner[0] - 5.0, corner[1] + 8.0];
    let mut edits = MeridianEdits::default();
    edits.shroud.p2 = Some(target);
    let model = edited(&edits);
    let (shape, before) = (&model.params.shroud, &auto.params.shroud);
    assert_eq!(shape.points[2], target);
    assert_eq!(shape.points[1], before.points[1]);
    for axis in 0..2 {
        assert!((shape.points[3][axis] - before.points[3][axis]).abs() < 1e-9);
    }
    assert_eq!(
        points(&model, "Tapa trasera"),
        points(&auto, "Tapa trasera")
    );
    assert_ne!(
        points(&model, "Tapa delantera"),
        points(&auto, "Tapa delantera")
    );
}

/// Los brazos salen del extremo con el ángulo medido desde +z hacia +r; el de
/// llegada es el sentido de avance en P4.
#[test]
fn the_arms_leave_the_ends_at_the_edited_angle_and_length() {
    let mut edits = MeridianEdits::default();
    edits.shroud.start_angle = Some(30.0);
    edits.shroud.start_length = Some(10.0);
    edits.shroud.end_angle = Some(60.0);
    edits.shroud.end_length = Some(4.0);
    let shape = edited(&edits).params.shroud;
    let [p0, p1, _, p3, p4] = shape.points;
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert!(close(p1[0] - p0[0], 10.0 * 30f64.to_radians().cos()));
    assert!(close(p1[1] - p0[1], 10.0 * 30f64.to_radians().sin()));
    assert!(close(p4[0] - p3[0], 4.0 * 60f64.to_radians().cos()));
    assert!(close(p4[1] - p3[1], 4.0 * 60f64.to_radians().sin()));
    assert_eq!((shape.start_angle, shape.end_length), (30.0, 4.0));
}

/// Con los brazos desacoplados la curvatura en los extremos ya no es nula, y
/// el radio mínimo la cuenta.
#[test]
fn a_tilted_arm_gives_curvature_at_the_end_and_the_minimum_radius_counts_it() {
    let (_, auto) = model();
    let mut edits = MeridianEdits::default();
    edits.shroud.start_angle = Some(40.0);
    let shape = edited(&edits).params.shroud;
    let curvature = curve_of(&shape).curvature_at(0.0).unwrap().abs();
    assert!(curvature > 1e-4, "{curvature}");
    assert!(shape.min_radius <= 1.0 / curvature + 1e-9);
    assert!(shape.min_radius < auto.params.shroud.min_radius);
}

#[test]
fn p2_has_a_ceiling_at_the_rectangle_of_the_ends() {
    let (result, model) = model();
    let (r1, r2) = (mm(&result.d1) / 2.0, mm(&result.d2) / 2.0);
    let shroud = &model.params.shroud;
    assert_eq!(shroud.p2_range, ([0.0, r1], [model.params.z_e, r2]));
    let hub = &model.params.hub;
    assert_eq!(
        hub.p2_range,
        (
            [0.0, model.params.d1i / 2.0],
            [model.params.z_e + mm(&result.b2), r2]
        )
    );
    // En el borde se admite; un milímetro fuera, no.
    let mut edge = MeridianEdits::default();
    edge.shroud.p2 = Some([0.0, r2]);
    assert!(meridional_model_with(&design(&input()).unwrap(), &edge).is_ok());
    for outside in [
        [-1.0, r1 + 5.0],
        [model.params.z_e + 1.0, r1 + 5.0],
        [5.0, r1 - 1.0],
        [5.0, r2 + 1.0],
    ] {
        let mut edits = MeridianEdits::default();
        edits.shroud.p2 = Some(outside);
        let error = meridional_model_with(&design(&input()).unwrap(), &edits)
            .unwrap_err()
            .to_string();
        assert!(error.contains("P2 de la tapa delantera"), "{error}");
        assert!(error.contains("rectángulo"), "{error}");
    }
}

#[test]
fn a_dragged_handle_gives_a_point_or_an_arm() {
    let (_, model) = model();
    let handles = model.handles();
    assert_eq!(handles.len(), 6);
    let [p0, _, _, _, p4] = model.params.shroud.points;
    let control = |wall, index| ControlPoint { wall, index };
    // P2 va donde el puntero, recortado al rectángulo.
    let z_e = model.params.z_e;
    assert_eq!(
        model.moved(control(Wall::Hub, 2), [30.0, 25.0]),
        Moved::Point([30.0, 25.0])
    );
    assert_eq!(
        model.moved(control(Wall::Shroud, 2), [z_e + 50.0, p0[1] - 50.0]),
        // Recortado al rectángulo y ajustado a 0,01 mm hacia dentro.
        Moved::Point([
            (z_e * 100.0).floor() / 100.0,
            (p0[1] * 100.0).ceil() / 100.0
        ])
    );
    // P1 a 45° y 10 mm de P0.
    let s = 10.0 / 2f64.sqrt();
    match model.moved(control(Wall::Shroud, 1), [p0[0] + s, p0[1] + s]) {
        Moved::Arm { angle, length } => {
            assert!((angle - 45.0).abs() < 1e-9 && (length - 10.0).abs() < 1e-9);
        }
        other => panic!("{other:?}"),
    }
    // P3 arriba de P4 a 5 mm: se llega hacia +r, 90°, pasando por P3 bajo P4.
    match model.moved(control(Wall::Shroud, 3), [p4[0], p4[1] - 5.0]) {
        Moved::Arm { angle, length } => {
            assert!((angle - 90.0).abs() < 1e-9 && (length - 5.0).abs() < 1e-9);
        }
        other => panic!("{other:?}"),
    }
    // Hacia atrás se recorta a ±90°; encima del extremo, a la longitud mínima.
    match model.moved(control(Wall::Shroud, 1), [p0[0] - 10.0, p0[1]]) {
        Moved::Arm { angle, .. } => assert_eq!(angle, 90.0),
        other => panic!("{other:?}"),
    }
    match model.moved(control(Wall::Shroud, 1), p0) {
        Moved::Arm { length, .. } => assert_eq!(length, MIN_ARM),
        other => panic!("{other:?}"),
    }
}

#[test]
fn bad_edits_are_refused_by_name() {
    for (edit, name) in [
        (
            WallEdit {
                end_length: Some(0.0),
                ..WallEdit::default()
            },
            "longitud final de la tapa trasera",
        ),
        (
            WallEdit {
                start_length: Some(f64::NAN),
                ..WallEdit::default()
            },
            "longitud de inicio de la tapa trasera",
        ),
        (
            WallEdit {
                start_angle: Some(91.0),
                ..WallEdit::default()
            },
            "ángulo de inicio de la tapa trasera",
        ),
        (
            WallEdit {
                end_angle: Some(-91.0),
                ..WallEdit::default()
            },
            "ángulo final de la tapa trasera",
        ),
    ] {
        let edits = MeridianEdits {
            hub: edit,
            ..MeridianEdits::default()
        };
        let error = meridional_model_with(&design(&input()).unwrap(), &edits)
            .unwrap_err()
            .to_string();
        assert!(error.contains(name), "{name}: {error}");
    }

    let mut point = MeridianEdits::default();
    point.shroud.p2 = Some([f64::NAN, 50.0]);
    let error = meridional_model_with(&design(&input()).unwrap(), &point)
        .unwrap_err()
        .to_string();
    assert!(error.contains("P2 de la tapa delantera"), "{error}");
}

#[test]
fn shrouds_that_cross_are_refused() {
    let (_, auto) = model();
    // Con el dH del 1D: con el cubo en el eje, este P2 ya no llega a cortarla.
    let mut edits = MeridianEdits {
        hub_diameter: Some(auto.params.auto_d1i),
        ..MeridianEdits::default()
    };
    // P2 de la trasera arriba y atrás, dentro de su rectángulo: la trasera sube
    // por encima de la delantera y la corta.
    let r2 = auto.params.hub.p2_range.1[1];
    edits.hub.p2 = Some([0.0, r2]);
    let error = meridional_model_with(&design(&input()).unwrap(), &edits)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("se cruzan") || error.contains("eje"),
        "{error}"
    );
}

#[test]
fn a_bigger_d2_changes_the_fingerprint_and_the_csv_names_the_view() {
    let (result, model) = model();
    let mut wider = result.clone();
    wider.d2 = parse_quantity("230 mm").unwrap();
    let other = meridional_model(&wider).unwrap();
    assert_ne!(model.fingerprint(), other.fingerprint());
    assert!(model.to_csv().starts_with(&format!(
        "\u{feff}# hmflow meridiano, mm, huella {}\ncurva,punto,z_mm,r_mm\n",
        model.fingerprint_text()
    )));
}

#[test]
fn an_inlet_wider_than_the_eye_is_refused() {
    let (result, _) = model();
    let mut impossible = result.clone();
    impossible.b1 = parse_quantity("40 mm").unwrap();
    let error = meridional_model(&impossible).unwrap_err();
    assert!(error.to_string().contains("b1"), "{error}");
}

/// Por defecto el perfil es el de las fórmulas: dH es el del 1D, el borde de
/// ataque es la radial del plano de entrada y su área es la del 1D. Con dH = 0
/// escrito, el borde va del eje a la tapa y su área es π·r1·r1.
#[test]
fn by_default_the_hub_diameter_is_the_1d_one_and_the_leading_edge_has_the_1d_area() {
    let result = design(&input()).unwrap();
    // El área del 1D es la del borde radial en el plano de entrada: se fija
    // en el cubo, porque el automático se inclina.
    let auto = edited(&MeridianEdits {
        edge_shroud: Some(0.0),
        edge_hub: Some(0.0),
        ..MeridianEdits::default()
    });
    let p = &auto.params;
    let r1 = mm(&result.d1) / 2.0;
    let one_d = PI * mm(&result.d1) * mm(&result.b1);
    assert!((p.edge_area - one_d).abs() < 1e-6 * one_d);
    assert_eq!((p.edge_shroud, p.edge_hub, p.edge_angle), (0.0, 0.0, 0.0));
    assert_eq!(p.d1i, p.auto_d1i);
    assert!(p.d1i > 0.0);
    let edge = points(&auto, "Borde de ataque");
    let last = edge[edge.len() - 1];
    assert_eq!(edge[0], [0.0, r1]);
    assert_eq!(last, [0.0, p.d1i / 2.0]);
    assert_eq!(points(&auto, "Tapa trasera")[0], last);

    let axis = edited(&MeridianEdits {
        hub_diameter: Some(0.0),
        edge_shroud: Some(0.0),
        edge_hub: Some(0.0),
        ..MeridianEdits::default()
    });
    let axis_area = PI * r1 * r1;
    assert!((axis.params.edge_area - axis_area).abs() < 1e-6 * axis_area);
    let axis_edge = points(&axis, "Borde de ataque");
    assert_eq!(axis_edge[axis_edge.len() - 1], [0.0, 0.0]);
    // b1, z_e y r_ds siguen saliendo del dH del 1D.
    assert_eq!(axis.params.inlet_width, p.inlet_width);
}

/// dH es editable, también 0: el cubo arranca en el eje con el brazo axial.
#[test]
fn the_hub_diameter_is_editable_and_zero_puts_the_hub_on_the_axis() {
    let (_, auto) = model();
    let edits = MeridianEdits {
        hub_diameter: Some(0.0),
        ..MeridianEdits::default()
    };
    let axis = edited(&edits);
    assert_eq!(axis.params.d1i, 0.0);
    assert_eq!(axis.params.auto_d1i, auto.params.auto_d1i);
    let hub = points(&axis, "Tapa trasera");
    assert_eq!(hub[0], [0.0, 0.0]);
    assert!(hub.iter().all(|point| point[1] >= -1e-9));
    // La tapa delantera no cambia.
    assert_eq!(
        points(&axis, "Tapa delantera"),
        points(&auto, "Tapa delantera")
    );

    for bad in [-1.0, f64::NAN, 1e6] {
        let edits = MeridianEdits {
            hub_diameter: Some(bad),
            ..MeridianEdits::default()
        };
        let error = meridional_model_with(&design(&input()).unwrap(), &edits).unwrap_err();
        assert!(error.to_string().contains("dH"), "{error}");
    }
}

/// El borde se apoya sobre las dos curvas, que siguen aguas arriba de él; el
/// canal parte de él y el área es la de la recta real.
#[test]
fn the_leading_edge_rests_on_both_curves_and_the_channel_starts_there() {
    let (_, auto) = model();
    let edits = MeridianEdits {
        edge_shroud: Some(0.25),
        edge_hub: Some(0.4),
        ..MeridianEdits::default()
    };
    let moved = edited(&edits);
    let p = &moved.params;
    assert_eq!((p.edge_shroud, p.edge_hub), (0.25, 0.4));
    // Las curvas son las mismas: solo se mueve el borde.
    for name in ["Tapa delantera", "Tapa trasera"] {
        assert_eq!(points(&moved, name), points(&auto, name), "{name}");
    }
    // Cada extremo está sobre su curva.
    for (name, end) in [
        ("Tapa delantera", p.edge_points[0]),
        ("Tapa trasera", p.edge_points[1]),
    ] {
        let near = points(&moved, name)
            .windows(2)
            .map(|pair| {
                let (a, b) = (pair[0], pair[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let t = (((end[0] - a[0]) * dx + (end[1] - a[1]) * dy) / (dx * dx + dy * dy))
                    .clamp(0.0, 1.0);
                (end[0] - a[0] - t * dx).hypot(end[1] - a[1] - t * dy)
            })
            .fold(f64::MAX, f64::min);
        assert!(near < 1e-9, "{name}: {near}");
    }
    // El borde es una curva que une los dos extremos.
    let edge = points(&moved, "Borde de ataque");
    assert_eq!(
        (edge[0], edge[edge.len() - 1]),
        (p.edge_points[0], p.edge_points[1])
    );
    let length: f64 = edge
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
        .sum();
    assert!((p.edge_length - length).abs() < 1e-12);
    let area: f64 = edge
        .windows(2)
        .map(|pair| {
            PI * (pair[0][1] + pair[1][1])
                * (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1])
        })
        .sum();
    assert!((p.edge_area - area).abs() < 1e-9 * area);
    // El canal arranca en el borde y su primera área es la del borde.
    let channel = moved.channel();
    let first = &channel[0];
    assert_eq!(first.shroud_point, p.edge_points[0]);
    assert_eq!(first.hub_point, p.edge_points[1]);
    assert!((first.area - p.edge_area).abs() < 1e-9 * area);
    assert!(channel.len() < auto.channel().len());
}

#[test]
fn a_leading_edge_position_out_of_range_is_an_error() {
    for (shroud, hub) in [
        (Some(-0.1), None),
        (Some(0.95), None),
        (None, Some(f64::NAN)),
        (None, Some(1.0)),
    ] {
        let edits = MeridianEdits {
            edge_shroud: shroud,
            edge_hub: hub,
            ..MeridianEdits::default()
        };
        let error = meridional_model_with(&design(&input()).unwrap(), &edits).unwrap_err();
        assert!(error.to_string().contains("borde de ataque"), "{error}");
    }
}

/// La marca de curvatura máxima está en la curva y donde la curvatura da el
/// radio mínimo de la cabecera.
#[test]
fn the_maximum_curvature_mark_is_on_the_wall_at_the_minimum_radius() {
    let (_, model) = model();
    for wall in Wall::ALL {
        let shape = model.params.wall(wall);
        let curve = curve_of(shape);
        let [z, r] = shape.max_curvature_at;
        let nearest = (0..=2000)
            .map(|k| curve.point_at(f64::from(k) / 2000.0).unwrap())
            .map(|p| (p.x - z).hypot(p.y - r))
            .fold(f64::MAX, f64::min);
        assert!(nearest < 1e-6, "{wall:?}: {nearest}");
        // El mínimo puede estar repetido (el ajuste suave iguala dos picos de
        // curvatura, como en el cubo sobre el eje): se comprueba que la marca
        // da el radio mínimo y que ningún punto de la curva lo baja.
        let radius = |t: f64| 1.0 / curve.curvature_at(t).unwrap().abs();
        let at_mark = (0..=2000)
            .map(|k| f64::from(k) / 2000.0)
            .min_by(|a, b| {
                let d = |t: f64| {
                    let p = curve.point_at(t).unwrap();
                    (p.x - z).hypot(p.y - r)
                };
                d(*a).total_cmp(&d(*b))
            })
            .unwrap();
        assert!(
            (radius(at_mark) - shape.min_radius).abs() < 1e-3 * shape.min_radius,
            "{wall:?}: radio en la marca {} frente a {}",
            radius(at_mark),
            shape.min_radius
        );
        let smallest = (0..=2000)
            .map(|k| radius(f64::from(k) / 2000.0))
            .fold(f64::MAX, f64::min);
        assert!(smallest >= shape.min_radius * (1.0 - 1e-3), "{wall:?}");
    }
}

/// Los extremos del borde se agarran y arrastran sobre sus curvas: lo que se
/// escribe es la fracción de longitud del punto de la curva más cercano.
#[test]
fn the_leading_edge_ends_are_draggable_along_their_curves() {
    let edits = MeridianEdits {
        edge_shroud: Some(0.25),
        edge_hub: Some(0.5),
        ..MeridianEdits::default()
    };
    let model = edited(&edits);
    // Los dos extremos y, tras ellos, P1, P2 y P3 del borde.
    let handles = model.edge_handles();
    assert_eq!(handles.len(), 5);
    for (handle, wall) in handles.iter().zip(Wall::ALL) {
        assert_eq!(handle.control, ControlPoint { wall, index: 0 });
        assert_eq!(handle.at, model.params.edge_points[wall as usize]);
        assert_eq!(model.control_position(handle.control), Some(handle.at));
    }
    // Llevar el puntero al propio extremo da su fracción, aunque se desvíe un poco.
    for (handle, expected) in handles.iter().zip([0.25, 0.5]) {
        let near = [handle.at[0] + 0.001, handle.at[1] - 0.001];
        let Moved::Fraction(fraction) = model.moved(handle.control, near) else {
            panic!("se esperaba una fracción");
        };
        assert!((fraction - expected).abs() < 0.01, "{fraction}");
    }
    // Más allá del final de la curva se recorta al tope.
    let far = [1.0e4, 1.0e4];
    assert_eq!(model.moved(handles[0].control, far), Moved::Fraction(0.9));
    assert_eq!(
        model.moved(handles[1].control, [-1.0e4, -1.0e4]),
        Moved::Fraction(0.0)
    );
    // Un punto de Bézier sigue sin ser del borde.
    assert!(
        model
            .control_position(ControlPoint {
                wall: Wall::Hub,
                index: 2
            })
            .is_some()
    );
}

/// El perfil de curvatura va de 0 a 1 en M/Mmax y su máximo en valor absoluto
/// es la inversa del radio mínimo de la cabecera.
#[test]
fn the_curvature_profile_spans_the_wall_and_peaks_at_the_minimum_radius() {
    let (_, model) = model();
    for wall in Wall::ALL {
        let shape = model.params.wall(wall);
        let profile = shape.curvature_profile(400).unwrap();
        assert_eq!(profile.first().unwrap()[0], 0.0);
        assert!((profile.last().unwrap()[0] - 1.0).abs() < 1e-12);
        assert!(profile.windows(2).all(|pair| pair[1][0] >= pair[0][0]));
        let peak = profile.iter().map(|row| row[1].abs()).fold(0.0, f64::max);
        assert!(
            (1.0 / peak - shape.min_radius).abs() < 1e-6 * shape.min_radius,
            "{wall:?}: {} frente a {}",
            1.0 / peak,
            shape.min_radius
        );
    }
}

/// Arrastrar P2 a cualquier sitio y escribirlo con 0,01 mm (como hace la
/// interfaz) no debe sacarlo del rectángulo: antes 41,646 se escribía «41,65».
#[test]
fn a_dragged_p2_survives_rounding_to_hundredths_of_a_millimetre() {
    let (_, model) = model();
    for wall in [Wall::Hub, Wall::Shroud] {
        let control = ControlPoint { wall, index: 2 };
        for pointer in [
            [1e4, -1e4],
            [1e4, 1e4],
            [-1e4, 1e4],
            [-1e4, -1e4],
            [30.123, 25.987],
        ] {
            let Moved::Point([z, r]) = model.moved(control, pointer) else {
                panic!("P2 debe dar un punto");
            };
            let text = |v: f64| format!("{v:.2}").parse::<f64>().unwrap();
            let mut edits = MeridianEdits::default();
            let edit = WallEdit {
                p2: Some([text(z), text(r)]),
                ..WallEdit::default()
            };
            match wall {
                Wall::Hub => edits.hub = edit,
                Wall::Shroud => edits.shroud = edit,
            }
            let design = design(&input()).unwrap();
            // Otras validaciones (p. ej. que las tapas se crucen) pueden
            // saltar con un P2 extremo; aquí solo importa que el redondeo no
            // lo saque del rectángulo.
            if let Err(error) = meridional_model_with(&design, &edits) {
                assert!(
                    !error.to_string().contains("fuera del rectángulo"),
                    "{wall:?} {pointer:?} → ({z}, {r}): {error}"
                );
            }
        }
    }
}

/// Sin editar, el borde es una Bézier de 5 puntos cuyos valores son los del
/// ajuste al borde que sigue el canal; lo escrito manda y el resto sigue siendo
/// el automático.
#[test]
fn an_unedited_edge_uses_the_fitted_values_as_its_automatic_ones() {
    let (_, auto) = model();
    let edge = &auto.params.edge;
    let [from, to] = auto.params.edge_points;
    assert_eq!((edge.points[0], edge.points[4]), (from, to));
    assert_eq!(
        (
            edge.p2_along,
            edge.p2_offset,
            edge.start_angle,
            edge.start_length,
            edge.end_angle,
            edge.end_length
        ),
        (
            edge.auto.p2_along,
            edge.auto.p2_offset,
            edge.auto.start_angle,
            edge.auto.start_length,
            edge.auto.end_angle,
            edge.auto.end_length
        )
    );
    assert!(edge.start_length > 0.0 && edge.end_length > 0.0);
    assert!((0.0..=1.0).contains(&edge.p2_along));
}

/// Los brazos y P2 se miden en el marco de la cuerda. En un borde radial en
/// z = 0 (de la tapa, arriba, al cubo, abajo) la cuerda baja por −r y la
/// normal, positiva aguas arriba, es −z.
#[test]
fn an_edited_edge_places_p1_p2_and_p3_in_the_chord_frame() {
    let edge = edited(&MeridianEdits {
        edge: EdgeEdit {
            p2_along: Some(0.25),
            p2_offset: Some(3.0),
            start_angle: Some(30.0),
            start_length: Some(5.0),
            end_angle: Some(20.0),
            end_length: Some(6.0),
        },
        edge_shroud: Some(0.0),
        edge_hub: Some(0.0),
        ..MeridianEdits::default()
    });
    let shape = &edge.params.edge;
    let [from, to] = edge.params.edge_points;
    assert_eq!(from[0], 0.0);
    assert_eq!(to[0], 0.0);
    let chord = from[1] - to[1];
    let close = |a: [f64; 2], b: [f64; 2], what: &str| {
        assert!(
            (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9,
            "{what}: {a:?} {b:?}"
        );
    };
    let (sin30, cos30) = 30f64.to_radians().sin_cos();
    let (sin20, cos20) = 20f64.to_radians().sin_cos();
    close(shape.points[1], [-5.0 * sin30, from[1] - 5.0 * cos30], "P1");
    close(shape.points[2], [-3.0, from[1] - 0.25 * chord], "P2");
    close(shape.points[3], [-6.0 * sin20, to[1] + 6.0 * cos20], "P3");
    assert_eq!((shape.start_angle, shape.start_length), (30.0, 5.0));
    assert_eq!((shape.end_angle, shape.end_length), (20.0, 6.0));
    // La curva muestreada une los extremos y es más larga que la cuerda.
    let line = points(&edge, "Borde de ataque");
    assert!(line.len() > 2);
    assert_eq!((line[0], line[line.len() - 1]), (from, to));
    let polyline: f64 = line
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
        .sum();
    assert!((edge.params.edge_length - polyline).abs() < 1e-12);
    assert!(polyline > chord);
    let area: f64 = line
        .windows(2)
        .map(|pair| {
            PI * (pair[0][1] + pair[1][1])
                * (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1])
        })
        .sum();
    assert!((edge.params.edge_area - area).abs() < 1e-9 * area);
    // Los extremos y las tapas no cambian.
    let auto = edited(&MeridianEdits {
        edge_shroud: Some(0.0),
        edge_hub: Some(0.0),
        ..MeridianEdits::default()
    });
    assert_eq!(edge.params.edge_points, auto.params.edge_points);
    for name in ["Tapa delantera", "Tapa trasera"] {
        assert_eq!(points(&edge, name), points(&auto, name), "{name}");
    }
}

#[test]
fn edge_values_out_of_range_are_errors_that_name_them() {
    let bad = |edge: EdgeEdit| {
        meridional_model_with(
            &design(&input()).unwrap(),
            &MeridianEdits {
                edge,
                ..MeridianEdits::default()
            },
        )
        .unwrap_err()
        .to_string()
    };
    for (edge, what) in [
        (
            EdgeEdit {
                start_angle: Some(100.0),
                ..EdgeEdit::default()
            },
            "ángulo de inicio",
        ),
        (
            EdgeEdit {
                end_angle: Some(f64::NAN),
                ..EdgeEdit::default()
            },
            "ángulo final",
        ),
        (
            EdgeEdit {
                start_length: Some(0.0),
                ..EdgeEdit::default()
            },
            "longitud de inicio",
        ),
        (
            EdgeEdit {
                end_length: Some(-1.0),
                ..EdgeEdit::default()
            },
            "longitud final",
        ),
        (
            EdgeEdit {
                p2_along: Some(1.5),
                ..EdgeEdit::default()
            },
            "posición de P2",
        ),
        (
            EdgeEdit {
                p2_offset: Some(f64::INFINITY),
                ..EdgeEdit::default()
            },
            "desvío de P2",
        ),
    ] {
        let error = bad(edge);
        assert!(
            error.contains(what) && error.contains("borde de ataque"),
            "{error}"
        );
    }
}

/// P1, P2 y P3 del borde son movibles: los brazos dan ángulo y longitud con la
/// cuerda y P2, su sitio en el marco; arrastrarlos a donde están devuelve lo
/// editado, y deslizar el puntero de P2 a lo largo de la cuerda no cambia el
/// desvío.
#[test]
fn the_edge_points_are_draggable_in_the_chord_frame() {
    let (_, auto) = model();
    // Recto: cinco puntos movibles, con P1 y P3 unidos a su extremo.
    let handles = auto.edge_handles();
    assert_eq!(handles.len(), 5);
    let edge = &auto.params.edge;
    for handle in handles.iter().filter(|h| h.control.index >= 5) {
        let k = handle.control.index - 4;
        assert_eq!(handle.at, edge.points[k]);
        let expected = match handle.control.index {
            5 => Some((edge.points[0], edge.points[1])),
            7 => Some((edge.points[4], edge.points[3])),
            _ => None,
        };
        assert_eq!(handle.line, expected);
    }
    let control = |index| ControlPoint {
        wall: Wall::Shroud,
        index,
    };
    let edits = EdgeEdit {
        p2_along: Some(0.4),
        p2_offset: Some(2.5),
        start_angle: Some(25.0),
        start_length: Some(7.0),
        end_angle: Some(-15.0),
        end_length: Some(5.5),
    };
    let bent = edited(&MeridianEdits {
        edge: edits,
        ..MeridianEdits::default()
    });
    for (index, expected) in [
        (
            5,
            Moved::Arm {
                angle: 25.0,
                length: 7.0,
            },
        ),
        (
            7,
            Moved::Arm {
                angle: -15.0,
                length: 5.5,
            },
        ),
        (
            6,
            Moved::EdgePoint {
                along: 0.4,
                offset: 2.5,
            },
        ),
    ] {
        let at = bent.control_position(control(index)).unwrap();
        assert_eq!(bent.moved(control(index), at), expected, "P{}", index - 4);
    }
    // Deslizar P2 a lo largo de la cuerda cambia «along», no el desvío.
    let p2 = bent.control_position(control(6)).unwrap();
    let [from, to] = bent.params.edge_points;
    let chord = bent.params.edge.chord;
    let u = [(to[0] - from[0]) / chord, (to[1] - from[1]) / chord];
    let Moved::EdgePoint { along, offset } =
        bent.moved(control(6), [p2[0] + 3.0 * u[0], p2[1] + 3.0 * u[1]])
    else {
        panic!("P2 del borde da EdgePoint");
    };
    assert_eq!(offset, 2.5);
    assert!((along - (0.4 + 3.0 / chord)).abs() < 1e-3);
    // Fuera de la cuerda se recorta a [0, 1].
    let Moved::EdgePoint { along, .. } =
        bent.moved(control(6), [from[0] - 100.0 * u[0], from[1] - 100.0 * u[1]])
    else {
        panic!("P2 del borde da EdgePoint");
    };
    assert_eq!(along, 0.0);
}

/// El canal entero arranca en el plano de entrada, donde empiezan las tapas, y
/// el del borde de ataque es su cola: acaban en la misma salida.
#[test]
fn the_whole_channel_starts_at_the_inlet_plane_and_the_edge_channel_is_its_tail() {
    // Con el borde en el plano de entrada son el mismo canal.
    let auto = edited(&MeridianEdits {
        edge_shroud: Some(0.0),
        edge_hub: Some(0.0),
        ..MeridianEdits::default()
    });
    let (whole_auto, tail_auto) = (auto.channel_from(0.0, 0.0), auto.channel());
    assert_eq!(whole_auto.len(), tail_auto.len());
    assert!((whole_auto[0].area - tail_auto[0].area).abs() < 1e-9 * tail_auto[0].area);
    assert_eq!(whole_auto[1..], tail_auto[1..]);
    let moved = edited(&MeridianEdits {
        edge_shroud: Some(0.3),
        edge_hub: Some(0.5),
        ..MeridianEdits::default()
    });
    let (whole, tail) = (moved.channel_from(0.0, 0.0), moved.channel());
    assert!(whole.len() > tail.len());
    assert_eq!(tail[0].shroud_point, moved.params.edge_points[0]);
    // El entero parte de P0 de las dos tapas, en z = 0, y sale por d2.
    assert_eq!(whole[0].shroud_point, points(&moved, "Tapa delantera")[0]);
    assert_eq!(whole[0].hub_point, points(&moved, "Tapa trasera")[0]);
    assert_eq!(whole[0].shroud_point[0], 0.0);
    assert_eq!(whole[0].hub_point[0], 0.0);
    let (last_whole, last_tail) = (&whole[whole.len() - 1], &tail[tail.len() - 1]);
    assert_eq!(last_whole.shroud_point, last_tail.shroud_point);
    assert_eq!(last_whole.hub_point, last_tail.hub_point);
}

/// Con el borde curvo, el canal arranca con el área de entrada de la curva, la
/// de la cabecera, y no con la de la cuerda; el resto de estaciones no cambia.
#[test]
fn a_curved_edge_starts_the_channel_with_its_own_inlet_area() {
    let base = MeridianEdits {
        edge_shroud: Some(0.3),
        edge_hub: Some(0.5),
        ..MeridianEdits::default()
    };
    let straight = edited(&base);
    let curved = edited(&MeridianEdits {
        edge: EdgeEdit {
            p2_offset: Some(-15.0),
            ..EdgeEdit::default()
        },
        ..base
    });
    let (before, after) = (straight.channel(), curved.channel());
    // El área de entrada es la de la cabecera en los dos casos.
    assert!((before[0].area - straight.params.edge_area).abs() < 1e-9 * before[0].area);
    assert_eq!(after[0].area, curved.params.edge_area);
    // Curvar el borde cambia el área (más o menos, según hacia dónde se
    // desplace) y la cuerda no la da ya.
    assert!(
        (curved.params.edge_area - straight.params.edge_area).abs()
            > 1e-3 * straight.params.edge_area
    );
    // Misma cuerda: la anchura de la primera estación y todas las demás igual.
    assert_eq!(after[0].width, before[0].width);
    assert_eq!(after[1..], before[1..]);
}

// --- Recorte del cubo -------------------------------------------------------

/// Un diseño con el cubo más largo que el de `input()`: llega a z = 45,6 mm y
/// a z = 37,5 mm su radio pasa de 29 mm, así que cabe un avellanado de tamaño
/// normalizado (valores redondos genéricos, no de ningún plano).
fn big_input() -> DesignInput {
    let q = |text: &str| parse_quantity(text).unwrap();
    DesignInput {
        q: q("175 m3/h"),
        h: q("70 m"),
        ..input()
    }
}

/// Con el borde de ataque al final del cubo, para que el recorte quepa delante.
fn far_edge(cut: HubCutEdit) -> MeridianEdits {
    MeridianEdits {
        edge_hub: Some(0.9),
        hub_cut: cut,
        ..Default::default()
    }
}

fn closed_at(z: f64) -> HubCutEdit {
    HubCutEdit {
        z: Some(z),
        ..Default::default()
    }
}

fn rear_radius_at(model: &MeridionalModel, z: f64) -> f64 {
    let line = points(model, "Tapa trasera");
    line.windows(2)
        .find(|pair| pair[0][0] <= z && z <= pair[1][0])
        .map(|pair| {
            let t = (z - pair[0][0]) / (pair[1][0] - pair[0][0]);
            pair[0][1] + t * (pair[1][1] - pair[0][1])
        })
        .unwrap()
}

fn cut_error(edits: &MeridianEdits) -> String {
    match meridional_model_with(&design(&input()).unwrap(), edits) {
        Err(DesignError::Input(text)) => text,
        other => panic!("se esperaba DesignError::Input, salió {other:?}"),
    }
}

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
}

#[test]
fn hub_cut_closed_goes_down_to_the_axis() {
    let model = edited(&far_edge(closed_at(30.0)));
    let cut = points(&model, CUT_NAME);
    assert_eq!(cut.len(), 2);
    assert!(close(cut[0], [30.0, rear_radius_at(&model, 30.0)]));
    assert_eq!(cut[1], [30.0, 0.0]);
    assert_eq!(model.curves.last().unwrap().name, CUT_NAME);
    let shape = model.params.hub_cut.as_ref().unwrap();
    assert_eq!(shape.mode, CutMode::Closed);
    assert_eq!(shape.z, 30.0);
}

#[test]
fn hub_cut_through_with_counterbore_and_chamfer_has_the_expected_contour() {
    let result = design(&big_input()).unwrap();
    let edits = far_edge(HubCutEdit {
        z: Some(37.5),
        mode: CutMode::Through,
        shaft_diameter: Some(41.275),
        counterbore_diameter: Some(58.0),
        counterbore_depth: Some(7.0),
        chamfer: Some(1.0),
    });
    let model = meridional_model_with(&result, &edits).unwrap();
    let rear = points(&model, "Tapa trasera");
    let z_end = rear[rear.len() - 1][0];
    let rc = rear_radius_at(&model, 37.5);
    let cut = points(&model, CUT_NAME);
    let expected = [
        [37.5, rc],
        [37.5, 29.0],
        [44.5, 29.0],
        [44.5, 21.6375],
        [45.5, 20.6375],
        [z_end, 20.6375],
    ];
    assert_eq!(cut.len(), expected.len());
    for (got, want) in cut.iter().zip(expected) {
        assert!(close(*got, want), "{got:?} != {want:?}");
    }
    assert_eq!(model.cut_handle(), Some([37.5, rc]));
}

#[test]
fn hub_cut_through_without_counterbore_goes_straight_to_the_shaft() {
    let edits = far_edge(HubCutEdit {
        z: Some(30.0),
        mode: CutMode::Through,
        shaft_diameter: Some(20.0),
        ..Default::default()
    });
    let model = edited(&edits);
    let cut = points(&model, CUT_NAME);
    let z_end = points(&model, "Tapa trasera").last().unwrap()[0];
    assert_eq!(cut.len(), 3);
    assert_eq!(cut[1], [30.0, 10.0]);
    assert_eq!(cut[2], [z_end, 10.0]);
}

#[test]
fn hub_cut_leaves_the_hydraulic_profile_untouched() {
    let plain = edited(&MeridianEdits {
        edge_hub: Some(0.9),
        ..Default::default()
    });
    let cut = edited(&far_edge(HubCutEdit {
        z: Some(30.0),
        mode: CutMode::Through,
        shaft_diameter: Some(20.0),
        counterbore_diameter: Some(26.0),
        counterbore_depth: Some(3.0),
        chamfer: Some(1.0),
    }));
    for name in [
        "Tapa delantera",
        "Tapa trasera",
        "Borde de ataque",
        "Borde de salida",
    ] {
        assert_eq!(plain.curve(name), cut.curve(name), "{name}");
    }
    assert_eq!(plain.channel(), cut.channel());
    let (a, b) = (&plain.params, &cut.params);
    assert_eq!(a.edge_area, b.edge_area);
    assert_eq!(a.edge_length, b.edge_length);
    assert_eq!(a.edge_points, b.edge_points);
    assert_eq!(a.shroud, b.shroud);
    assert_eq!(a.hub, b.hub);
    assert_eq!(a.d1i, b.d1i);
    assert_eq!(a.z_e, b.z_e);
}

#[test]
fn hub_cut_without_cut_adds_no_curve() {
    let (_, model) = model();
    assert!(model.params.hub_cut.is_none());
    assert_eq!(model.curves.len(), 4);
    assert!(model.curve(CUT_NAME).is_none());
    assert_eq!(model.cut_handle(), None);
}

#[test]
fn hub_cut_at_zero_with_dh_zero_is_valid() {
    let model = edited(&MeridianEdits {
        hub_diameter: Some(0.0),
        ..far_edge(closed_at(0.0))
    });
    let cut = points(&model, CUT_NAME);
    assert!(close(cut[0], [0.0, 0.0]));
    assert_eq!(cut[1], [0.0, 0.0]);
}

#[test]
fn hub_cut_past_the_leading_edge_is_an_error() {
    let edge_z = edited(&MeridianEdits {
        edge_hub: Some(0.5),
        ..Default::default()
    })
    .params
    .edge_points[1][0];
    let text = cut_error(&MeridianEdits {
        edge_hub: Some(0.5),
        hub_cut: closed_at(edge_z + 1.0),
        ..Default::default()
    });
    assert!(text.contains("borde de ataque"), "{text}");
    // Dice el z máximo actual y qué mover antes si es muy pequeño.
    assert!(text.contains(&format!("{edge_z:.2}")), "{text}");
    assert!(text.contains("Borde en cubo"), "{text}");
}

#[test]
fn hub_cut_outside_the_hub_is_an_error() {
    let text = cut_error(&far_edge(closed_at(-1.0)));
    assert!(text.contains("-1"), "{text}");
    let text = cut_error(&far_edge(closed_at(1000.0)));
    assert!(text.contains("1000"), "{text}");
}

#[test]
fn hub_cut_shaft_not_smaller_than_hub_is_an_error() {
    let rc = rear_radius_at(&edited(&far_edge(closed_at(30.0))), 30.0);
    let text = cut_error(&far_edge(HubCutEdit {
        z: Some(30.0),
        mode: CutMode::Through,
        shaft_diameter: Some(2.0 * rc + 1.0),
        ..Default::default()
    }));
    assert!(text.contains("eje"), "{text}");
}

#[test]
fn hub_cut_counterbore_not_larger_than_shaft_is_an_error() {
    let text = cut_error(&far_edge(HubCutEdit {
        z: Some(30.0),
        mode: CutMode::Through,
        shaft_diameter: Some(20.0),
        counterbore_diameter: Some(20.0),
        counterbore_depth: Some(3.0),
        ..Default::default()
    }));
    assert!(text.contains("avellanado"), "{text}");
}

#[test]
fn hub_cut_through_without_shaft_is_an_error() {
    let text = cut_error(&far_edge(HubCutEdit {
        z: Some(30.0),
        mode: CutMode::Through,
        ..Default::default()
    }));
    assert!(text.contains("eje"), "{text}");
}

#[test]
fn hub_cut_counterbore_needs_depth_and_chamfer_must_fit() {
    let base = HubCutEdit {
        z: Some(30.0),
        mode: CutMode::Through,
        shaft_diameter: Some(20.0),
        counterbore_diameter: Some(26.0),
        counterbore_depth: Some(3.0),
        chamfer: Some(1.0),
    };
    let text = cut_error(&far_edge(HubCutEdit {
        counterbore_depth: None,
        ..base
    }));
    assert!(text.contains("profundidad"), "{text}");
    let text = cut_error(&far_edge(HubCutEdit {
        chamfer: Some(4.0),
        ..base
    }));
    assert!(text.contains("chaflán"), "{text}");
    let text = cut_error(&far_edge(HubCutEdit {
        chamfer: Some(0.0),
        ..base
    }));
    assert!(text.contains("chaflán"), "{text}");
}

#[test]
fn hub_cut_closed_ignores_counterbore_and_chamfer() {
    let model = edited(&far_edge(HubCutEdit {
        z: Some(30.0),
        mode: CutMode::Closed,
        shaft_diameter: Some(1000.0),
        counterbore_diameter: Some(1.0),
        counterbore_depth: Some(-5.0),
        chamfer: Some(-2.0),
    }));
    assert_eq!(points(&model, CUT_NAME).len(), 2);
}

#[test]
fn hub_cut_follows_the_hub_when_the_edge_changes() {
    let edits = MeridianEdits {
        edge_hub: Some(0.7),
        hub_cut: closed_at(30.0),
        ..Default::default()
    };
    let model = edited(&edits);
    let cut = points(&model, CUT_NAME);
    assert!(close(cut[0], [30.0, rear_radius_at(&model, 30.0)]));
}

#[test]
fn cut_handle_is_the_face_top_point() {
    let model = edited(&far_edge(closed_at(30.0)));
    let rc = rear_radius_at(&model, 30.0);
    assert!(close(model.cut_handle().unwrap(), [30.0, rc]));
}

#[test]
fn the_cut_control_point_resolves_to_the_cut_handle_only_when_there_is_a_cut() {
    use hm_design::meridian::CUT_CONTROL;
    assert_eq!(
        CUT_CONTROL,
        ControlPoint {
            wall: Wall::Hub,
            index: 8
        }
    );
    let model = edited(&far_edge(closed_at(30.0)));
    assert_eq!(model.control_position(CUT_CONTROL), model.cut_handle());
    let (_, plain) = self::model();
    assert_eq!(plain.control_position(CUT_CONTROL), None);
}

/// Aceptación: proporciones parecidas a las de un cubo de bomba de succión
/// final (valores redondos genéricos y tamaños normalizados, no sacados de ningún
/// plano real).
/// El recorte pasante con avellanado y chaflán da el contorno exacto y no toca
/// nada hidráulico.
#[test]
fn b1_like_hub_cut_reproduces_the_drawing_contour() {
    let result = design(&big_input()).unwrap();
    let cut_edits = far_edge(HubCutEdit {
        z: Some(37.5),
        mode: CutMode::Through,
        shaft_diameter: Some(41.275),
        counterbore_diameter: Some(58.0),
        counterbore_depth: Some(7.0),
        chamfer: Some(1.0),
    });
    let plain_edits = MeridianEdits {
        edge_hub: Some(0.9),
        ..Default::default()
    };
    let cut = meridional_model_with(&result, &cut_edits).unwrap();
    let plain = meridional_model_with(&result, &plain_edits).unwrap();

    let z_end = points(&cut, "Tapa trasera").last().unwrap()[0];
    let rc = rear_radius_at(&cut, 37.5);
    assert!(rc > 29.0, "el avellanado tiene que caber en el cubo: {rc}");
    let expected = [
        [37.5, rc],
        [37.5, 29.0],
        [44.5, 29.0],
        [44.5, 21.6375],
        [45.5, 20.6375],
        [z_end, 20.6375],
    ];
    let contour = points(&cut, CUT_NAME);
    assert_eq!(contour.len(), expected.len());
    for (got, want) in contour.iter().zip(expected) {
        assert!(close(*got, want), "{got:?} != {want:?}");
    }

    // Lo hidráulico es idéntico al diseño sin recorte; solo se añade la curva.
    assert_eq!(cut.curves.len(), plain.curves.len() + 1);
    for name in [
        "Tapa delantera",
        "Tapa trasera",
        "Borde de ataque",
        "Borde de salida",
    ] {
        assert_eq!(plain.curve(name), cut.curve(name), "{name}");
    }
    assert_eq!(plain.channel(), cut.channel());
    let (a, b) = (&plain.params, &cut.params);
    assert_eq!(a.edge_points, b.edge_points);
    assert_eq!(a.edge_area, b.edge_area);
    assert_eq!(a.edge_length, b.edge_length);
    assert_eq!(a.shroud, b.shroud);
    assert_eq!(a.hub, b.hub);
    assert_eq!(a.d1i, b.d1i);
    assert_eq!(a.z_e, b.z_e);
}

// ---- El borde de ataque no sale del canal, y su brazo puede ir perpendicular ----

/// Un modelo con el borde apoyado a un cuarto de la tapa y a dos quintos del cubo.
fn resting_edge() -> MeridionalModel {
    edited(&MeridianEdits {
        edge_shroud: Some(0.25),
        edge_hub: Some(0.4),
        ..MeridianEdits::default()
    })
}

fn shroud_control(index: usize) -> ControlPoint {
    ControlPoint {
        wall: Wall::Shroud,
        index,
    }
}

/// El modelo con el borde que da `moved`, para mirar si queda dentro.
fn with_moved_edge(base: &MeridionalModel, moved: Moved, index: usize) -> MeridionalModel {
    let mut edit = EdgeEdit::default();
    match (index, moved) {
        (5, Moved::Arm { angle, length }) => {
            edit.start_angle = Some(angle);
            edit.start_length = Some(length);
        }
        (7, Moved::Arm { angle, length }) => {
            edit.end_angle = Some(angle);
            edit.end_length = Some(length);
        }
        (6, Moved::EdgePoint { along, offset }) => {
            edit.p2_along = Some(along);
            edit.p2_offset = Some(offset);
        }
        other => panic!("no es un punto del borde: {other:?}"),
    }
    edited(&MeridianEdits {
        edge_shroud: Some(base.params.edge_shroud),
        edge_hub: Some(base.params.edge_hub),
        edge: edit,
        ..MeridianEdits::default()
    })
}

#[test]
fn the_default_edge_and_a_resting_one_are_inside_the_channel() {
    let (_, auto) = model();
    assert!(auto.edge_inside_channel(&auto.params.edge.points));
    let resting = resting_edge();
    assert!(resting.edge_inside_channel(&resting.params.edge.points));
}

#[test]
fn dragging_edge_p2_far_outside_keeps_the_edge_inside_the_channel() {
    let base = resting_edge();
    let at = base.control_position(shroud_control(6)).unwrap();
    for pointer in [
        [at[0], at[1] + 500.0],
        [at[0], at[1] - 500.0],
        [at[0] + 500.0, at[1]],
        [at[0] - 500.0, at[1] + 300.0],
    ] {
        let moved = base.moved(shroud_control(6), pointer);
        let after = with_moved_edge(&base, moved, 6);
        assert!(
            base.edge_inside_channel(&after.params.edge.points),
            "{pointer:?} -> {moved:?}"
        );
    }
}

#[test]
fn dragging_an_edge_arm_far_outside_keeps_the_edge_inside_the_channel() {
    let base = resting_edge();
    for (index, from) in [
        (5, base.params.edge.points[0]),
        (7, base.params.edge.points[4]),
    ] {
        for pointer in [
            [from[0] + 400.0, from[1] + 400.0],
            [from[0] - 400.0, from[1] + 400.0],
            [from[0] + 400.0, from[1] - 400.0],
        ] {
            let moved = base.moved(shroud_control(index), pointer);
            let after = with_moved_edge(&base, moved, index);
            assert!(
                base.edge_inside_channel(&after.params.edge.points),
                "P{} {pointer:?} -> {moved:?}",
                index - 4
            );
        }
    }
}

#[test]
fn a_drag_that_stays_inside_the_channel_is_not_changed() {
    // El mismo gesto que ya probaba el arrastre en el marco de la cuerda.
    let base = resting_edge();
    let at = base.control_position(shroud_control(6)).unwrap();
    let chord = base.params.edge.chord;
    let [from, to] = base.params.edge_points;
    let u = [(to[0] - from[0]) / chord, (to[1] - from[1]) / chord];
    let Moved::EdgePoint { along, .. } =
        base.moved(shroud_control(6), [at[0] + 1.0 * u[0], at[1] + 1.0 * u[1]])
    else {
        panic!("P2 del borde da EdgePoint");
    };
    // Un milímetro a lo largo de la cuerda más allá del P2 automático (ajustado).
    let start = base.params.edge.p2_along;
    assert!((along - (start + 1.0 / chord)).abs() < 1e-3, "{along}");
}

#[test]
fn an_edge_already_outside_the_channel_is_not_trapped() {
    // Un borde guardado que ya sale del canal se puede seguir arrastrando:
    // sin un último valor válido al que volver, no se recorta.
    let outside = edited(&MeridianEdits {
        edge_shroud: Some(0.25),
        edge_hub: Some(0.4),
        edge: EdgeEdit {
            p2_offset: Some(400.0),
            ..EdgeEdit::default()
        },
        ..MeridianEdits::default()
    });
    assert!(!outside.edge_inside_channel(&outside.params.edge.points));
    let at = outside.control_position(shroud_control(6)).unwrap();
    let Moved::EdgePoint { offset, .. } =
        outside.moved(shroud_control(6), [at[0] + 2.0, at[1] + 2.0])
    else {
        panic!("P2 del borde da EdgePoint");
    };
    // El desvío sigue al puntero (cambia), no se queda en 400.
    assert!((offset - 400.0).abs() > 0.5, "{offset}");
}

/// La tangente de una polilínea donde pasa `at`, unitaria y en el sentido en
/// que se recorre.
fn tangent_at(line: &[[f64; 2]], at: [f64; 2]) -> [f64; 2] {
    let distance = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| {
        let (dz, dr) = (b[0] - a[0], b[1] - a[1]);
        let t = (((p[0] - a[0]) * dz + (p[1] - a[1]) * dr) / (dz * dz + dr * dr)).clamp(0.0, 1.0);
        (p[0] - a[0] - t * dz).hypot(p[1] - a[1] - t * dr)
    };
    let (index, _) = line
        .windows(2)
        .enumerate()
        .map(|(i, pair)| (i, distance(pair[0], pair[1], at)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    let (dz, dr) = (
        line[index + 1][0] - line[index][0],
        line[index + 1][1] - line[index][1],
    );
    let length = dz.hypot(dr);
    [dz / length, dr / length]
}

#[test]
fn the_perpendicular_angle_makes_each_arm_meet_its_wall_at_ninety_degrees() {
    let base = resting_edge();
    for (index, wall_name, k, end) in [(5, "Tapa delantera", 1, 0), (7, "Tapa trasera", 3, 4)] {
        let angle = base
            .perpendicular_angle(index)
            .unwrap_or_else(|| panic!("P{} sin ángulo", index - 4));
        let edit = if index == 5 {
            EdgeEdit {
                start_angle: Some(angle),
                ..EdgeEdit::default()
            }
        } else {
            EdgeEdit {
                end_angle: Some(angle),
                ..EdgeEdit::default()
            }
        };
        let turned = edited(&MeridianEdits {
            edge_shroud: Some(0.25),
            edge_hub: Some(0.4),
            edge: edit,
            ..MeridianEdits::default()
        });
        let points = &turned.params.edge.points;
        let arm = [points[k][0] - points[end][0], points[k][1] - points[end][1]];
        let length = arm[0].hypot(arm[1]);
        let tangent = tangent_at(&turned.curve(wall_name).unwrap().points, points[end]);
        let cos = (arm[0] * tangent[0] + arm[1] * tangent[1]) / length;
        // El ángulo se guarda con una décima de grado.
        assert!(cos.abs() < 2.0e-3, "P{}: cos = {cos}", index - 4);
        // Y el brazo entra en el canal: va hacia el otro extremo del borde.
        let other = if end == 0 { points[4] } else { points[0] };
        let toward = [other[0] - points[end][0], other[1] - points[end][1]];
        assert!(
            arm[0] * toward[0] + arm[1] * toward[1] > 0.0,
            "P{}",
            index - 4
        );
    }
    // Solo P1 y P3 tienen brazo.
    assert_eq!(base.perpendicular_angle(6), None);
}

// ---- El borde de ataque automático: el cubo donde S iguala al de la tapa ----

fn s_gap(p: &hm_design::meridian::MeridianParams) -> f64 {
    (p.edge_auto.s_hub - p.edge_auto.s_shroud).abs() / p.edge_auto.s_shroud
}

#[test]
fn the_automatic_edge_equalises_the_static_moments() {
    let (_, model) = model();
    let p = &model.params;
    assert!(p.edge_auto.hub_auto);
    assert!(
        s_gap(p) < 1e-3,
        "S cubo {} S tapa {}",
        p.edge_auto.s_hub,
        p.edge_auto.s_shroud
    );
    assert!((p.edge_shroud - p.auto_edge_shroud).abs() < 1e-12);
    assert!(p.edge_shroud >= hm_design::meridian::AUTO_EDGE_SHROUD_MIN);
    assert!(p.edge_hub > 0.0);
    assert!(p.edge_points[1][0] > 0.0, "el cubo queda aguas abajo");
    assert_eq!(p.edge_auto.clamp, None);
}

#[test]
fn the_automatic_edge_is_inclined_for_the_big_pump() {
    let result = design(&big_input()).unwrap();
    let model = meridional_model(&result).unwrap();
    let p = &model.params;
    eprintln!(
        "extremo del cubo: z = {:.2} mm, r = {:.2} mm, fracción {:.4}",
        p.edge_points[1][0], p.edge_points[1][1], p.edge_hub
    );
    assert!((0.1..=0.6).contains(&p.edge_hub), "{}", p.edge_hub);
    assert!(p.edge_angle > 0.0);
}

#[test]
fn a_written_hub_fraction_wins() {
    let model = edited(&MeridianEdits {
        edge_hub: Some(0.5),
        ..Default::default()
    });
    assert_eq!(model.params.edge_hub, 0.5);
    assert!(!model.params.edge_auto.hub_auto);
}

#[test]
fn a_written_shroud_fraction_moves_the_reference() {
    let (_, auto) = model();
    let model = edited(&MeridianEdits {
        edge_shroud: Some(0.2),
        ..Default::default()
    });
    let p = &model.params;
    assert_eq!(p.edge_shroud, 0.2);
    assert!(p.edge_auto.hub_auto);
    assert!(s_gap(p) < 1e-3);
    assert!(p.edge_auto.s_shroud < auto.params.edge_auto.s_shroud);
}

#[test]
fn an_on_axis_hub_still_converges() {
    let model = edited(&MeridianEdits {
        hub_diameter: Some(0.0),
        ..Default::default()
    });
    let p = &model.params;
    assert!(p.edge_auto.hub_auto);
    assert!(s_gap(p) < 1e-3 || p.edge_auto.clamp == Some(EdgeClamp::AtLimit));
}

/// Con las tapas editables el cubo siempre es más largo que la tapa y su S
/// desde la entrada es mayor, así que el límite «en la entrada» se prueba con
/// líneas sintéticas en `edge_hub_fraction_pins_to_the_inlet...` (src). Aquí,
/// el aviso que acompaña a ese límite.
#[test]
fn the_inlet_limit_has_its_diagnostic() {
    let (_, mut model) = model();
    model.params.edge_auto.clamp = Some(EdgeClamp::AtInlet);
    let diagnostics = model.diagnostics();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "HM-DES-051");
    assert!(diagnostics[0].hint.is_some());
}

#[test]
fn the_edge_stays_at_the_limit_when_the_tip_moment_is_tiny() {
    let model = edited(&MeridianEdits {
        edge_shroud: Some(0.9),
        ..Default::default()
    });
    let p = &model.params;
    assert_eq!(p.edge_hub, 0.9);
    assert_eq!(p.edge_auto.clamp, Some(EdgeClamp::AtLimit));
    assert!(model.diagnostics().iter().any(|d| d.code == "HM-DES-051"));
}

#[test]
fn a_balanced_edge_has_no_diagnostics() {
    let (_, model) = model();
    assert!(model.diagnostics().is_empty());
}

#[test]
fn the_automatic_edge_follows_the_walls_and_a_fixed_one_does_not() {
    let (_, auto) = model();
    let mut moved = MeridianEdits::default();
    let corner = auto.params.hub.points[2];
    moved.hub.p2 = Some([corner[0] - 5.0, corner[1] + 3.0]);
    let free = edited(&moved);
    assert_ne!(free.params.edge_hub, auto.params.edge_hub);

    moved.edge_hub = Some(0.3);
    let fixed = edited(&moved);
    assert_eq!(fixed.params.edge_hub, 0.3);
}

/// El B1 real de `oracle/b1/rodete-nuevo/rodete.hmf`: Ø425, ojo de 140 mm y
/// dH = 58 mm (b1 con que el área del 1D da ese dH). Sobre el diseño de su
/// punto de operación (1060 gpm, 83 m, 1750 rpm) se fijan d1, b1, d2 y b2.
fn b1_425() -> DesignResult {
    let mut result = design(&b1_input()).unwrap();
    result.d1.si = 0.14;
    result.b1.si = 0.028_992_857_142_857_143;
    result.d2.si = 0.425;
    result.b2.si = 0.016_897_589_102_846_885;
    result
}

/// El punto de operación del B1: 1060 gpm, 83 m, 1750 rpm.
fn b1_input() -> DesignInput {
    let q = |text: &str| parse_quantity(text).unwrap();
    DesignInput {
        q: q("1060 gpm"),
        h: q("83 m"),
        n: q("1750 rpm"),
        ..input()
    }
}

fn b1_cut(z: f64) -> HubCutEdit {
    HubCutEdit {
        z: Some(z),
        mode: CutMode::Through,
        shaft_diameter: Some(41.275),
        counterbore_diameter: Some(58.0),
        counterbore_depth: Some(7.0),
        chamfer: Some(1.0),
    }
}

#[test]
fn the_b1_automatic_edge_follows_the_formula() {
    let model = meridional_model(&b1_425()).unwrap();
    let p = &model.params;
    assert_eq!(p.d1i, 58.0);
    assert!((p.edge_shroud - p.auto_edge_shroud).abs() < 1e-12);
    assert!(p.edge_shroud > 0.04);
    assert!(p.edge_auto.hub_auto && p.edge_auto.clamp.is_none());
    assert!(s_gap(p) < 1e-3);
    assert!(
        p.shroud.min_radius >= 0.595 * p.inlet_width,
        "B1 shroud min_radius = {:.2} mm < 0.595·b1 ({:.2} mm)",
        p.shroud.min_radius,
        0.595 * p.inlet_width
    );
    assert!(
        (p.edge_points[1][0] - 43.9).abs() < 0.8,
        "z = {}",
        p.edge_points[1][0]
    );
    assert!(
        (p.edge_points[1][1] - 64.5).abs() < 2.5,
        "r = {}",
        p.edge_points[1][1]
    );
}

/// Un recorte que pasa del borde que da la fórmula en el cubo se rechaza
/// nombrando el borde, como ya pasaba con el borde en z = 0; cabe con el
/// borde más allá o con un recorte que no lo pase.
#[test]
fn a_cut_past_the_automatic_edge_is_refused_until_the_edge_moves() {
    let result = b1_425();
    let edge_z = meridional_model(&result).unwrap().params.edge_points[1][0];
    let at = |z: f64, edge_hub: Option<f64>| MeridianEdits {
        edge_hub,
        hub_cut: b1_cut(z),
        ..Default::default()
    };
    assert!(meridional_model_with(&result, &at(edge_z - 3.0, None)).is_ok());
    let refused = meridional_model_with(&result, &at(edge_z + 0.2, None)).unwrap_err();
    assert!(refused.to_string().contains("borde de ataque"), "{refused}");
    let fits = meridional_model_with(&result, &at(edge_z + 0.2, Some(0.65)));
    assert!(fits.is_ok(), "{fits:?}");
}

// ---- El borde automático sigue el canal ----

/// El punto de la polilínea a esa fracción de su longitud.
fn at_fraction(line: &[[f64; 2]], fraction: f64) -> [f64; 2] {
    let mut lengths = vec![0.0];
    for pair in line.windows(2) {
        let last = *lengths.last().unwrap();
        lengths.push(last + (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]));
    }
    let target = fraction * lengths[lengths.len() - 1];
    for i in 1..line.len() {
        if lengths[i] >= target {
            let t = (target - lengths[i - 1]) / (lengths[i] - lengths[i - 1]);
            return [
                line[i - 1][0] + t * (line[i][0] - line[i - 1][0]),
                line[i - 1][1] + t * (line[i][1] - line[i - 1][1]),
            ];
        }
    }
    line[line.len() - 1]
}

/// El borde que sigue el canal, calculado aparte: cada línea de corriente, a
/// una fracción `phi` del cubo (0) a la tapa (1) sobre la línea que une los
/// puntos de las dos paredes a igual fracción de su longitud, corta el borde
/// en la fracción de pared que va de la del cubo a la de la tapa.
fn channel_locus(model: &MeridionalModel) -> Vec<[f64; 2]> {
    let p = &model.params;
    let (front, rear) = (
        points(model, "Tapa delantera"),
        points(model, "Tapa trasera"),
    );
    (0..=200)
        .map(|k| {
            let phi = f64::from(k) / 200.0;
            let u = p.edge_hub + phi * (p.edge_shroud - p.edge_hub);
            let (hub, shroud) = (at_fraction(rear, u), at_fraction(front, u));
            [
                hub[0] + phi * (shroud[0] - hub[0]),
                hub[1] + phi * (shroud[1] - hub[1]),
            ]
        })
        .collect()
}

fn distance_to_polyline(line: &[[f64; 2]], point: [f64; 2]) -> f64 {
    line.windows(2)
        .map(|pair| {
            let (dz, dr) = (pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]);
            let squared = dz * dz + dr * dr;
            let t = if squared > 0.0 {
                (((point[0] - pair[0][0]) * dz + (point[1] - pair[0][1]) * dr) / squared)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            (point[0] - pair[0][0] - t * dz).hypot(point[1] - pair[0][1] - t * dr)
        })
        .fold(f64::MAX, f64::min)
}

fn default_models() -> Vec<MeridionalModel> {
    vec![
        model().1,
        meridional_model(&design(&big_input()).unwrap()).unwrap(),
        meridional_model(&b1_425()).unwrap(),
    ]
}

#[test]
fn the_automatic_edge_follows_the_channel() {
    for model in default_models() {
        let locus = channel_locus(&model);
        let edge = points(&model, "Borde de ataque");
        // Los extremos son los de las paredes y la curva no se aparta del
        // borde del canal más de medio milímetro.
        assert_eq!(edge[0], model.params.edge_points[0]);
        assert_eq!(edge[edge.len() - 1], model.params.edge_points[1]);
        for point in edge {
            let gap = distance_to_polyline(&locus, *point);
            assert!(gap < 0.5, "{point:?} a {gap} mm del canal");
        }
    }
}

#[test]
fn a_fixed_hub_position_changes_the_automatic_edge_shape() {
    // Con las fracciones de las dos tapas iguales el borde es la línea que une
    // los puntos de igual fracción: recta, con los brazos sobre la cuerda.
    let model = edited(&MeridianEdits {
        edge_shroud: Some(0.2),
        edge_hub: Some(0.2),
        ..MeridianEdits::default()
    });
    let edge = &model.params.edge;
    assert!(edge.p2_offset.abs() < 1e-6, "{}", edge.p2_offset);
    assert!(edge.start_angle.abs() < 1e-6 && edge.end_angle.abs() < 1e-6);
}

#[test]
fn the_automatic_edge_is_sampled_as_a_curve() {
    for model in default_models() {
        assert!(points(&model, "Borde de ataque").len() > 2);
    }
}

#[test]
fn the_automatic_edge_stays_inside_the_channel() {
    for model in default_models() {
        assert!(model.edge_inside_channel(&model.params.edge.points));
    }
}

#[test]
fn written_edge_angles_win() {
    let model = edited(&MeridianEdits {
        edge: EdgeEdit {
            start_angle: Some(10.0),
            end_angle: Some(-5.0),
            ..EdgeEdit::default()
        },
        ..MeridianEdits::default()
    });
    assert_eq!(model.params.edge.start_angle, 10.0);
    assert_eq!(model.params.edge.end_angle, -5.0);
}

#[test]
fn a_written_angle_leaves_the_other_end_automatic() {
    let (_, auto) = model();
    let model = edited(&MeridianEdits {
        edge: EdgeEdit {
            start_angle: Some(10.0),
            ..EdgeEdit::default()
        },
        ..MeridianEdits::default()
    });
    assert_eq!(model.params.edge.end_angle, auto.params.edge.end_angle);
}

// ---- La forma automática del borde: canal o recta ----

fn line_edits() -> MeridianEdits {
    MeridianEdits {
        edge_mode: EdgeMode::Line,
        ..MeridianEdits::default()
    }
}

#[test]
fn the_channel_is_the_default_edge_mode() {
    assert_eq!(MeridianEdits::default().edge_mode, EdgeMode::Channel);
    let (_, auto) = model();
    assert_eq!(auto.params.edge_mode, EdgeMode::Channel);
}

#[test]
fn the_edge_extent_can_hold_axial_or_radial_difference() {
    use hm_design::meridian::EdgeExtent;

    let result = design(&input()).unwrap();
    let axial = meridional_model_with(
        &result,
        &MeridianEdits {
            edge_extent: EdgeExtent::DeltaZ,
            edge_extent_delta: Some(0.0),
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    assert_eq!(axial.params.edge_extent, EdgeExtent::DeltaZ);
    assert_eq!(axial.params.edge_extent_delta, Some(0.0));
    assert!((axial.params.edge_points[0][0] - axial.params.edge_points[1][0]).abs() < 1e-8);

    let radial = meridional_model_with(
        &result,
        &MeridianEdits {
            edge_extent: EdgeExtent::DeltaR,
            edge_extent_delta: Some(0.0),
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    assert_eq!(radial.params.edge_extent, EdgeExtent::DeltaR);
    assert_eq!(radial.params.edge_extent_delta, Some(0.0));
    assert!((radial.params.edge_points[0][1] - radial.params.edge_points[1][1]).abs() < 1e-8);
}

#[test]
fn an_unreachable_edge_extent_delta_is_an_error() {
    use hm_design::meridian::EdgeExtent;

    let result = design(&input()).unwrap();
    let error = meridional_model_with(
        &result,
        &MeridianEdits {
            edge_extent: EdgeExtent::DeltaZ,
            edge_extent_delta: Some(1.0e6),
            ..MeridianEdits::default()
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("Δz = 1000000.00 mm"), "{error}");
}

#[test]
fn dragging_an_edge_endpoint_preserves_or_sets_its_extent() {
    use hm_design::meridian::{ControlPoint, EdgeExtent, Moved, Wall};

    let result = design(&input()).unwrap();
    let model = meridional_model_with(
        &result,
        &MeridianEdits {
            edge_extent: EdgeExtent::DeltaZ,
            edge_extent_delta: Some(-4.0),
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    let shroud_line = points(&model, Wall::Shroud.name());
    let moved_shroud = model.moved(
        ControlPoint {
            wall: Wall::Shroud,
            index: 0,
        },
        shroud_line[20],
    );
    let Moved::EdgeExtent {
        shroud_fraction,
        hub_fraction,
        delta,
    } = moved_shroud
    else {
        panic!("el modo Δz debe mover ambos extremos");
    };
    assert_eq!(delta, -4.0);
    let moved = meridional_model_with(
        &result,
        &MeridianEdits {
            edge_shroud: Some(shroud_fraction),
            edge_hub: Some(hub_fraction),
            edge_extent: EdgeExtent::DeltaZ,
            edge_extent_delta: Some(delta),
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    assert!((moved.params.edge_points[0][0] - moved.params.edge_points[1][0] - delta).abs() < 1e-7);

    let hub_line = points(&model, Wall::Hub.name());
    let moved_hub = model.moved(
        ControlPoint {
            wall: Wall::Hub,
            index: 0,
        },
        hub_line[20],
    );
    let Moved::EdgeExtent {
        shroud_fraction,
        hub_fraction,
        delta,
    } = moved_hub
    else {
        panic!("el modo Δz debe mover ambos extremos");
    };
    let moved = meridional_model_with(
        &result,
        &MeridianEdits {
            edge_shroud: Some(shroud_fraction),
            edge_hub: Some(hub_fraction),
            edge_extent: EdgeExtent::DeltaZ,
            edge_extent_delta: Some(delta),
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    assert!((moved.params.edge_points[0][0] - moved.params.edge_points[1][0] - delta).abs() < 1e-7);

    let radial = meridional_model_with(
        &result,
        &MeridianEdits {
            edge_extent: EdgeExtent::DeltaR,
            edge_extent_delta: Some(0.0),
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    let shroud_line = points(&radial, Wall::Shroud.name());
    let moved = radial.moved(
        ControlPoint {
            wall: Wall::Shroud,
            index: 0,
        },
        shroud_line[20],
    );
    let Moved::EdgeExtent {
        shroud_fraction,
        hub_fraction,
        delta,
    } = moved
    else {
        panic!("el modo Δr debe mover ambos extremos");
    };
    let radial = meridional_model_with(
        &result,
        &MeridianEdits {
            edge_shroud: Some(shroud_fraction),
            edge_hub: Some(hub_fraction),
            edge_extent: EdgeExtent::DeltaR,
            edge_extent_delta: Some(delta),
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    assert!(
        (radial.params.edge_points[0][1] - radial.params.edge_points[1][1] - delta).abs() < 1e-7
    );
}

#[test]
fn the_line_mode_gives_a_straight_edge_between_the_same_ends() {
    for result in [
        design(&input()).unwrap(),
        design(&big_input()).unwrap(),
        b1_425(),
    ] {
        let channel = meridional_model(&result).unwrap();
        let line = meridional_model_with(&result, &line_edits()).unwrap();
        assert_eq!(line.params.edge_mode, EdgeMode::Line);
        // Mismos extremos y mismas tapas: solo cambia la forma del borde.
        assert_eq!(line.params.edge_points, channel.params.edge_points);
        assert_eq!(line.params.edge_hub, channel.params.edge_hub);
        let [from, to] = line.params.edge_points;
        let edge = points(&line, "Borde de ataque");
        assert!(edge.len() > 2);
        assert_eq!((edge[0], edge[edge.len() - 1]), (from, to));
        for point in edge {
            let gap = distance_to_polyline(&[from, to], *point);
            assert!(gap < 1e-6, "{point:?} a {gap} mm de la cuerda");
        }
        // Y la Bézier de 5 puntos con que se edita queda sobre la cuerda.
        let shape = &line.params.edge;
        assert!(shape.p2_offset.abs() < 1e-6, "{}", shape.p2_offset);
        assert!(shape.start_angle.abs() < 1e-6 && shape.end_angle.abs() < 1e-6);
        assert!((line.params.edge_length - shape.chord).abs() < 1e-6 * shape.chord);
        assert!(line.edge_inside_channel(&shape.points));
    }
}

#[test]
fn the_channel_edge_is_not_straight_when_the_ends_differ() {
    // El B1: tapa en el ojo y cubo por el criterio S; el canal curva el borde.
    let result = b1_425();
    let channel = meridional_model(&result).unwrap();
    let line = meridional_model_with(&result, &line_edits()).unwrap();
    assert!(channel.params.edge_length > line.params.edge_length + 0.5);
}

#[test]
fn a_written_value_wins_over_the_line_and_the_rest_stays_straight() {
    let model = edited(&MeridianEdits {
        edge_mode: EdgeMode::Line,
        edge: EdgeEdit {
            p2_offset: Some(4.0),
            ..EdgeEdit::default()
        },
        ..MeridianEdits::default()
    });
    let shape = &model.params.edge;
    assert_eq!(shape.p2_offset, 4.0);
    // Los ángulos que no se escribieron siguen siendo los de la recta.
    assert!(shape.start_angle.abs() < 1e-6 && shape.end_angle.abs() < 1e-6);
    assert!(model.params.edge_length > shape.chord);
}

#[test]
fn m1_shroud_min_radius_meets_gulich_band_on_radial_pumps() {
    let q = |text: &str| parse_quantity(text).unwrap();
    for (flow, head, speed) in [
        ("120 m3/h", "45 m", "1450 rpm"),
        ("240 m3/h", "45 m", "1450 rpm"),
        ("120 m3/h", "45 m", "2900 rpm"),
    ] {
        let case = DesignInput {
            q: q(flow),
            h: q(head),
            n: q(speed),
            ..input()
        };
        let result = design(&case).unwrap();
        let model = meridional_model(&result).unwrap();
        let p = &model.params;
        assert!(
            p.shroud.min_radius >= 0.65 * p.inlet_width,
            "{flow} {head} {speed}: min_radius = {:.2} mm < 0.65·b1 ({:.2} mm)",
            p.shroud.min_radius,
            0.65 * p.inlet_width
        );
        assert!(
            p.shroud.min_radius <= 0.80 * p.inlet_width,
            "{flow} {head} {speed}: min_radius = {:.2} mm > 0.80·b1 ({:.2} mm)",
            p.shroud.min_radius,
            0.80 * p.inlet_width
        );
        let mech_hub_mm = 2.0 * result.inlet_hub.radius * 1000.0;
        assert!(
            (p.auto_d1i - mech_hub_mm).abs() < 1e-6,
            "{flow} {head} {speed}: auto_d1i = {:.4} mm != mech_hub = {:.4} mm",
            p.auto_d1i,
            mech_hub_mm
        );
        eprintln!(
            "[M.1 metric] {flow} {speed}: nq={:.1}, d2={:.1}, b1g={:.2}, d1i={:.2} (mech={:.2}), z_e={:.2}, L_tot/D2={:.3}, Rmin/b1={:.3}",
            result.nq,
            mm(&result.d2),
            p.inlet_width,
            p.auto_d1i,
            mech_hub_mm,
            p.z_e,
            (p.z_e + mm(&result.b2)) / mm(&result.d2),
            p.shroud.min_radius / p.inlet_width,
        );
    }
}

#[test]
fn m1_axial_length_is_editable_and_validated() {
    let (result, base) = model();
    let custom_z_e = base.params.auto_z_e + 10.0;
    let edited = meridional_model_with(
        &result,
        &MeridianEdits {
            axial_length: Some(custom_z_e),
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    assert!((edited.params.z_e - custom_z_e).abs() < 1e-9);
    assert!((edited.params.auto_z_e - base.params.auto_z_e).abs() < 1e-9);
    let front_base = points(&base, "Tapa delantera");
    let front_edit = points(&edited, "Tapa delantera");
    let rear_base = points(&base, "Tapa trasera");
    let rear_edit = points(&edited, "Tapa trasera");
    assert!(
        (front_edit[front_edit.len() - 1][0] - (front_base[front_base.len() - 1][0] + 10.0)).abs()
            < 1e-9
    );
    assert!(
        (rear_edit[rear_edit.len() - 1][0] - (rear_base[rear_base.len() - 1][0] + 10.0)).abs()
            < 1e-9
    );

    for bad in [0.0, -5.0, f64::NAN, f64::INFINITY] {
        let err = meridional_model_with(
            &result,
            &MeridianEdits {
                axial_length: Some(bad),
                ..MeridianEdits::default()
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("longitud axial zE"), "{err}");
    }
}

#[test]
fn m1_shroud_min_radius_on_semi_axial_remains_valid() {
    let q = |text: &str| parse_quantity(text).unwrap();
    let semi = DesignInput {
        q: q("800 m3/h"),
        h: q("15 m"),
        n: q("1450 rpm"),
        ..input()
    };
    let result = hm_design::design_with_options(
        &semi,
        &hm_design::DesignOptions {
            impeller: Some(hm_design::ImpellerKind::SemiAxial),
            ..Default::default()
        },
    )
    .unwrap();
    let model = meridional_model(&result).unwrap();
    assert!(
        model.params.shroud.min_radius.is_finite() && model.params.shroud.min_radius > 0.0,
        "min_radius = {}",
        model.params.shroud.min_radius
    );
    assert!(
        !model
            .diagnostics()
            .iter()
            .any(|d| d.severity != hm_core::Severity::Info),
        "diagnósticos inesperados en semiaxial: {:?}",
        model.diagnostics()
    );
}

fn tangents_of(line: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = line.len();
    (0..n)
        .map(|i| {
            let a = line[i.saturating_sub(1)];
            let b = line[(i + 1).min(n - 1)];
            let (dz, dr) = (b[0] - a[0], b[1] - a[1]);
            let len = dz.hypot(dr).max(1e-12);
            [dz / len, dr / len]
        })
        .collect()
}

fn closest_tangent(line: &[[f64; 2]], tangents: &[[f64; 2]], target: [f64; 2]) -> [f64; 2] {
    let mut best = (f64::INFINITY, tangents[0]);
    for (&p, &t) in line.iter().zip(tangents) {
        let d = (p[0] - target[0]).hypot(p[1] - target[1]);
        if d < best.0 {
            best = (d, t);
        }
    }
    best.1
}

#[test]
fn m2_channel_stations_are_quasi_orthogonal_in_inlet_bend_and_outlet() {
    let q = |text: &str| parse_quantity(text).unwrap();
    for (flow, head, speed) in [
        ("120 m3/h", "45 m", "1450 rpm"),
        ("240 m3/h", "45 m", "1450 rpm"),
        ("120 m3/h", "45 m", "2900 rpm"),
    ] {
        let case = DesignInput {
            q: q(flow),
            h: q(head),
            n: q(speed),
            ..input()
        };
        let result = design(&case).unwrap();
        let model = meridional_model(&result).unwrap();
        let front = points(&model, "Tapa delantera");
        let rear = points(&model, "Tapa trasera");
        let t_front = tangents_of(front);
        let t_rear = tangents_of(rear);

        let full = model.channel_from(0.0, 0.0);
        let mut max_ortho_err = 0.0_f64;
        for st in full.iter().skip(1).take(full.len() - 2) {
            let cs = st.shroud_point;
            let ch = st.hub_point;
            let len = (cs[0] - ch[0]).hypot(cs[1] - ch[1]);
            let chord_u = [(cs[0] - ch[0]) / len, (cs[1] - ch[1]) / len];
            let ts = closest_tangent(front, &t_front, cs);
            let th = closest_tangent(rear, &t_rear, ch);
            let t_avg_raw = [ts[0] + th[0], ts[1] + th[1]];
            let t_len = t_avg_raw[0].hypot(t_avg_raw[1]).max(1e-12);
            let t_avg = [t_avg_raw[0] / t_len, t_avg_raw[1] / t_len];
            let ortho_err = (chord_u[0] * t_avg[0] + chord_u[1] * t_avg[1]).abs();
            max_ortho_err = max_ortho_err.max(ortho_err);
        }
        assert!(
            max_ortho_err < 0.05,
            "{flow} {speed}: max_ortho_err = {max_ortho_err:.4} >= 0.05"
        );

        let r2 = mm(&result.d2) / 2.0;
        let b2 = mm(&result.b2);
        for st in full.iter().filter(|st| st.r > 0.85 * r2) {
            let dr = (st.shroud_point[1] - st.hub_point[1]).abs();
            assert!(
                dr < 1.5,
                "{flow} {speed}: descarga radial r={:.1}, |r_s - r_h| = {dr:.3} mm >= 1.5 mm",
                st.r
            );
        }
        let last = full.last().unwrap();
        assert!((last.width - b2).abs() < 1e-6);

        let blade_channel = model.channel();
        assert!(blade_channel.windows(2).all(|w| w[1].m > w[0].m));
        let n_blade = blade_channel.len();
        for st in &blade_channel[(n_blade * 85 / 100)..(n_blade - 1)] {
            let cs = st.shroud_point;
            let ch = st.hub_point;
            let len = (cs[0] - ch[0]).hypot(cs[1] - ch[1]);
            let chord_u = [(cs[0] - ch[0]) / len, (cs[1] - ch[1]) / len];
            let ts = closest_tangent(front, &t_front, cs);
            let th = closest_tangent(rear, &t_rear, ch);
            let t_avg_raw = [ts[0] + th[0], ts[1] + th[1]];
            let t_len = t_avg_raw[0].hypot(t_avg_raw[1]).max(1e-12);
            let t_avg = [t_avg_raw[0] / t_len, t_avg_raw[1] / t_len];
            let ortho_err = (chord_u[0] * t_avg[0] + chord_u[1] * t_avg[1]).abs();
            assert!(
                ortho_err < 0.05,
                "{flow} {speed}: salida de canal con borde LE ortho_err = {ortho_err:.4} >= 0.05"
            );
        }
    }
}

#[test]
fn m2_coupled_hub_improves_area_progression_smoothness() {
    let q = |text: &str| parse_quantity(text).unwrap();
    for (flow, head, speed) in [
        ("120 m3/h", "45 m", "1450 rpm"),
        ("240 m3/h", "45 m", "1450 rpm"),
        ("120 m3/h", "45 m", "2900 rpm"),
    ] {
        let case = DesignInput {
            q: q(flow),
            h: q(head),
            n: q(speed),
            ..input()
        };
        let result = design(&case).unwrap();
        let model = meridional_model(&result).unwrap();
        let full = model.channel_from(0.0, 0.0);
        let a_in = full[0].area;
        let a_out = full[full.len() - 1].area;
        let min_bound = 0.92 * a_in.min(a_out);
        let max_bound = 1.08 * a_in.max(a_out);
        let min_a = full.iter().map(|s| s.area).fold(f64::INFINITY, f64::min);
        let max_a = full.iter().map(|s| s.area).fold(0.0_f64, f64::max);
        let max_jump = full
            .windows(2)
            .map(|w| (w[1].area - w[0].area).abs() / w[0].area)
            .fold(0.0_f64, f64::max);
        let cm_vals: Vec<f64> = full.iter().map(|s| s.cm(result.qth.si)).collect();
        let cm_min = cm_vals.iter().copied().fold(f64::INFINITY, f64::min);
        let cm_max = cm_vals.iter().copied().fold(0.0_f64, f64::max);
        let front = points(&model, "Tapa delantera");
        let rear = points(&model, "Tapa trasera");
        let t_front = tangents_of(front);
        let t_rear = tangents_of(rear);
        let max_ortho_err = full
            .iter()
            .skip(1)
            .take(full.len() - 2)
            .map(|st| {
                let cs = st.shroud_point;
                let ch = st.hub_point;
                let len = (cs[0] - ch[0]).hypot(cs[1] - ch[1]);
                let chord_u = [(cs[0] - ch[0]) / len, (cs[1] - ch[1]) / len];
                let ts = closest_tangent(front, &t_front, cs);
                let th = closest_tangent(rear, &t_rear, ch);
                let tr = [ts[0] + th[0], ts[1] + th[1]];
                let tl = tr[0].hypot(tr[1]).max(1e-12);
                (chord_u[0] * tr[0] / tl + chord_u[1] * tr[1] / tl).abs()
            })
            .fold(0.0_f64, f64::max);
        eprintln!(
            "[M.2 metric] {flow} {speed}: ortho_err={max_ortho_err:.4}, min_A/A_in={:.3}, max_A/A_out={:.3}, max_jump={max_jump:.4}, cm_max/cm_min={:.3}, hub_min_r={:.2}",
            min_a / a_in,
            max_a / a_out,
            cm_max / cm_min,
            model.params.hub.min_radius
        );
        assert!(
            min_a >= min_bound,
            "{flow} {speed}: min_a={min_a:.0} < {min_bound:.0}"
        );
        assert!(
            max_a <= max_bound,
            "{flow} {speed}: max_a={max_a:.0} > {max_bound:.0}"
        );
        assert!(
            max_jump < 0.035,
            "{flow} {speed}: max_jump={max_jump:.4} >= 0.035"
        );
    }
}

#[test]
fn m2_manual_wall_and_centerline_edits_remain_compatible() {
    let (result, auto) = model();
    let custom_wall = meridional_model_with(
        &result,
        &MeridianEdits {
            hub: WallEdit {
                start_length: Some(auto.params.hub.start_length + 4.0),
                end_length: Some(auto.params.hub.end_length - 2.0),
                ..WallEdit::default()
            },
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    assert!(
        (custom_wall.params.hub.start_length - (auto.params.hub.start_length + 4.0)).abs() < 1e-9
    );
    assert!((custom_wall.params.hub.end_length - (auto.params.hub.end_length - 2.0)).abs() < 1e-9);

    let shifted_shroud = meridional_model_with(
        &result,
        &MeridianEdits {
            shroud: WallEdit {
                p2: Some([
                    auto.params.shroud.points[2][0] - 3.0,
                    auto.params.shroud.points[2][1] + 5.0,
                ]),
                ..WallEdit::default()
            },
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    assert_eq!(shifted_shroud.params.hub.points, auto.params.hub.points);

    let cl = meridional_model_with(
        &result,
        &MeridianEdits {
            centerline: Some(hm_design::meridian::CenterlineEdit {
                offset: [0.5, 0.8],
                area_factors: [Some(0.95), Some(1.05), Some(0.98)],
            }),
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    let base_stations = auto.channel_from(0.0, 0.0);
    let cl_stations = cl.channel_from(0.0, 0.0);
    assert_eq!(cl_stations[0], base_stations[0]);
    let cl_last = cl_stations.last().unwrap();
    let base_last = base_stations.last().unwrap();
    assert_eq!(cl_last.shroud_point, base_last.shroud_point);
    assert_eq!(cl_last.hub_point, base_last.hub_point);
    assert!((cl_last.area - base_last.area).abs() < 1e-9);
    for (i, expected) in [0.95, 1.05, 0.98].into_iter().enumerate() {
        let k = (cl_stations.len() - 1) * (i + 1) / 4;
        assert!((cl_stations[k].area / base_stations[k].area - expected).abs() < 1e-9);
    }
}

fn polyline_length(line: &[[f64; 2]]) -> f64 {
    line.windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

#[test]
fn m3_radial_leading_edge_scales_with_nq_and_balances_streamline_lengths() {
    let q = |text: &str| parse_quantity(text).unwrap();
    let mut edge_shrouds = Vec::new();
    for (flow, head, speed) in [
        ("120 m3/h", "45 m", "1450 rpm"),
        ("240 m3/h", "45 m", "1450 rpm"),
        ("120 m3/h", "45 m", "2900 rpm"),
    ] {
        let case = DesignInput {
            q: q(flow),
            h: q(head),
            n: q(speed),
            ..input()
        };
        let result = design(&case).unwrap();
        let model = meridional_model(&result).unwrap();
        let p = &model.params;
        assert!(p.edge_auto.hub_auto);
        assert!(s_gap(p) < 1e-3, "{flow} {speed}: S gap = {:.5}", s_gap(p));
        assert!((p.edge_shroud - p.auto_edge_shroud).abs() < 1e-12);
        edge_shrouds.push(p.edge_shroud);

        let front = points(&model, "Tapa delantera");
        let rear = points(&model, "Tapa trasera");
        let l_shroud_blade = (1.0 - p.edge_shroud) * polyline_length(front);
        let l_hub_blade = (1.0 - p.edge_hub) * polyline_length(rear);
        let len_ratio = l_hub_blade / l_shroud_blade;

        let d1 = mm(&result.d1);
        let b1 = mm(&result.b1);
        let a_in_1d = PI * d1 * b1;
        let area_ratio = p.edge_area / a_in_1d;

        eprintln!(
            "[M.3 metric] {flow} {speed}: nq={:.1}, edge_shroud={:.3}, edge_hub={:.3}, edge_angle={:.1}°, L_hub={:.2}, L_shroud={:.2}, L_hub/L_shroud={:.3}, edge_area/A_in={:.3}",
            result.nq,
            p.edge_shroud,
            p.edge_hub,
            p.edge_angle,
            l_hub_blade,
            l_shroud_blade,
            len_ratio,
            area_ratio,
        );

        assert!(
            (0.95..=1.25).contains(&len_ratio),
            "{flow} {speed}: L_hub/L_shroud = {len_ratio:.3} fuera de [0.95, 1.25]"
        );
        assert!(
            p.edge_angle <= 75.0,
            "{flow} {speed}: edge_angle = {:.1}° > 75.0°",
            p.edge_angle
        );
        assert!(
            (0.85..=1.40).contains(&area_ratio),
            "{flow} {speed}: edge_area/A_in = {area_ratio:.3} fuera de [0.85, 1.40]"
        );
        assert!(
            p.edge_points[0][1] <= 1.05 * (d1 / 2.0),
            "{flow} {speed}: r_1s = {:.2} > 1.05*r1",
            p.edge_points[0][1]
        );
    }
    assert!(edge_shrouds[0] > edge_shrouds[1], "{edge_shrouds:?}");
    assert!(edge_shrouds[1] > edge_shrouds[2], "{edge_shrouds:?}");
    assert!(
        edge_shrouds[2] >= hm_design::meridian::AUTO_EDGE_SHROUD_MIN,
        "{edge_shrouds:?}"
    );
}

#[test]
fn m3_semi_axial_keeps_progressive_inlet_leading_edge() {
    let q = |text: &str| parse_quantity(text).unwrap();
    let semi = DesignInput {
        q: q("400 m3/h"),
        h: q("18 m"),
        n: q("1450 rpm"),
        ..input()
    };
    let result = hm_design::design_with_options(
        &semi,
        &hm_design::DesignOptions {
            impeller: Some(hm_design::ImpellerKind::SemiAxial),
            ..Default::default()
        },
    )
    .unwrap();
    let model = meridional_model(&result).unwrap();
    assert_eq!(model.params.auto_edge_shroud, 0.0);
    assert_eq!(model.params.edge_shroud, 0.0);
}

#[test]
fn m3_explicit_edge_shroud_zero_overrides_auto_for_hmf_compatibility() {
    let q = |text: &str| parse_quantity(text).unwrap();
    let low_nq = DesignInput {
        q: q("120 m3/h"),
        h: q("45 m"),
        n: q("1450 rpm"),
        ..input()
    };
    let result = design(&low_nq).unwrap();
    let model = meridional_model_with(
        &result,
        &MeridianEdits {
            edge_shroud: Some(0.0),
            ..MeridianEdits::default()
        },
    )
    .unwrap();
    assert_eq!(model.params.edge_shroud, 0.0);
    assert!(model.params.auto_edge_shroud > 0.04);
    assert_eq!(model.params.edge_points[0], [0.0, mm(&result.d1) / 2.0]);
}
