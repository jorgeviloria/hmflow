use hm_design::geometry::{
    BLADE_STEPS, BLADE_STEPS_SHAPED, BladeAbscissa, BladePoint, BladeSectionAngles, Fiber,
    blade_length, chord_thickness, conformal_camber, conformal_length, geometry, wrap_angle,
};
use hm_design::{DesignInput, DesignOptions, design, design_with_options};
use hm_units::parse_quantity;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "actual {actual}, esperado {expected}, tolerancia {tolerance}"
    );
}

fn input(q: &str, h: &str, n: &str) -> DesignInput {
    DesignInput {
        q: parse_quantity(q).unwrap(),
        h: parse_quantity(h).unwrap(),
        n: parse_quantity(n).unwrap(),
        rho: parse_quantity("998.2 kg/m3").unwrap(),
        eta_m: 0.96,
        npsha: None,
        nu: None,
    }
}

#[test]
fn point_by_point_integration_reproduces_d1a1() {
    // Srinivasan 2017, tablas D1.A2 y D1.A3 (pp. 418-419): radios y ángulos
    // publicados; el envolvimiento acumulado termina en 111,06°.
    let table: [(f64, f64); 10] = [
        (0.0394, 25.00),
        (0.0450, 24.87),
        (0.0500, 24.74),
        (0.0550, 24.62),
        (0.0600, 24.49),
        (0.0650, 23.51),
        (0.0700, 23.51),
        (0.0800, 23.93),
        (0.0900, 23.63),
        (0.0940, 23.50),
    ];
    let points: Vec<(f64, f64)> = table
        .iter()
        .map(|(r, beta)| (*r, beta.to_radians()))
        .collect();
    close(wrap_angle(&points).to_degrees(), 111.06, 0.3);
    // Primer tramo: 16,44°.
    close(wrap_angle(&points[..2]).to_degrees(), 16.44, 0.05);
}

#[test]
fn camber_line_matches_the_design_ends() {
    let input = input("120 m3/h", "45 m", "2900 rpm");
    let result = design(&input).unwrap();
    let geometry = geometry(&input, &result).unwrap();
    let blade = &geometry.impeller.blade;

    // El ataque Bézier no cambia el muestreo: sin desviación ni tramo plano
    // la línea cilíndrica sigue en el paso del informe 2D.
    assert_eq!(blade.len(), BLADE_STEPS + 1);
    let first = &blade[0];
    let last = blade.last().unwrap();
    close(first.r, result.d1.si / 2.0, 1e-12);
    close(last.r, result.d2.si / 2.0, 1e-12);
    close(first.beta, geometry.impeller.beta1b, 1e-12);
    close(last.beta, result.selection.beta2_deg.to_radians(), 1e-12);
    close(first.theta, 0.0, 1e-12);
    close(last.theta, geometry.impeller.wrap_angle, 1e-12);
    assert!(
        result.nq <= hm_design::CYLINDRICAL_BLADE_MAX_NQ,
        "nq {}",
        result.nq
    );
    assert!(geometry.impeller.fibers.is_empty());
    // b(r) = Qth/(2π r cm): B1 en la entrada y B2 en la salida.
    close(first.width, result.b1.si, 1e-9);
    close(last.width, result.b2.si, 1e-9);
    for pair in blade.windows(2) {
        assert!(pair[1].theta > pair[0].theta);
    }
    // β1B = arctan(τ1·cm0/u1) + 2°, con τ1 ≥ 1. El bloqueo lo sube.
    let without_blockage = (result.selection.cm0 / result.u1.si).atan() + 2f64.to_radians();
    assert!(
        geometry.impeller.beta1b > without_blockage + 1.0e-3,
        "β1B {:.3}° sin bloqueo {:.3}°",
        geometry.impeller.beta1b.to_degrees(),
        without_blockage.to_degrees()
    );
}

#[test]
fn d1a1_blade_with_published_selections() {
    // Con el ojo y Z publicados, τ1 lleva β1B a 23,2°. El libro escribe 25°
    // con un bloqueo K1 = 1,5. El envolvimiento baja a 115°, frente a 111°.
    let input = input("0.016 m3/s", "13.8 m", "1800 rpm");
    let options = DesignOptions {
        psi: Some(0.87),
        phi: Some(0.13),
        beta2_rad: Some(23.5f64.to_radians()),
        blade_count: Some(7),
        c0: Some(3.6),
        cm0: Some(2.25),
        j: Some(1.03),
        // El ηv de Srinivasan (0,9722); el motor usa el de Gülich 3.5.10.
        eta_v: Some(0.9722),
        ..DesignOptions::default()
    };
    let result = design_with_options(&input, &options).unwrap();
    let geometry = geometry(&input, &result).unwrap();
    close(geometry.impeller.beta1b.to_degrees(), 23.18, 0.1);
    let wrap = geometry.impeller.wrap_angle.to_degrees();
    close(wrap, 115.4, 1.0);
}

#[test]
fn discharge_diffuser_meets_the_allowable_angle() {
    let input = input("120 m3/h", "45 m", "2900 rpm");
    let result = design(&input).unwrap();
    let outlet = geometry(&input, &result).unwrap().outlet.model.unwrap();

    let throat = result.model_volute.as_ref().unwrap().throat_diameter.si;
    assert!(outlet.nominal_diameter >= throat);
    close(
        outlet.area_ratio,
        (outlet.nominal_diameter / throat).powi(2),
        1e-12,
    );
    // Con L mínima el semiángulo es el admisible, 16,5°·√(R1/L), salvo que
    // ya se cumpla en el borde de la fig. 1.20 (L = R1).
    let allowable = 16.5f64.to_radians() * (throat / 2.0 / outlet.min_length).sqrt();
    let at_chart_edge = (outlet.min_length - throat / 2.0).abs() < 1e-12;
    assert!(outlet.half_angle <= allowable + 1e-9);
    if !at_chart_edge {
        close(outlet.half_angle, allowable, 1e-6);
    }
    assert!(outlet.min_length >= throat / 2.0 - 1e-12);
    let real = ((outlet.nominal_diameter - throat) / 2.0 / outlet.min_length).atan();
    close(outlet.half_angle, real, 1e-12);
}

#[test]
fn cutwater_defaults_to_gulich_and_warns_when_closer() {
    let input = input("120 m3/h", "45 m", "2900 rpm");
    let result = design(&input).unwrap();
    let k3 = result.volute.base_radius.si / (result.d2.si / 2.0);
    // 1,03 + 0,1·30,47/40 + 0,07·998,2·45/10⁶
    close(result.cutwater_min_ratio, 1.10933, 1e-4);
    close(k3, result.cutwater_min_ratio, 1e-12);
    let codes = |result: &hm_design::DesignResult| -> Vec<String> {
        result.diagnostics.iter().map(|d| d.code.clone()).collect()
    };
    assert!(!codes(&result).contains(&"HM-DES-023".to_string()));

    let close_tongue = design_with_options(
        &input,
        &DesignOptions {
            k3: Some(1.04),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    assert!(codes(&close_tongue).contains(&"HM-DES-023".to_string()));
}

fn point(r: f64, theta: f64) -> BladePoint {
    BladePoint {
        r,
        beta: 0.3,
        theta,
        width: 0.02,
        thickness: 0.0,
    }
}

#[test]
fn blade_length_follows_the_camber_line() {
    // Radial recto: de r = 0,1 a 0,2 sin envolvimiento mide 0,1 m.
    close(
        blade_length(&[point(0.1, 0.0), point(0.2, 0.0)]),
        0.1,
        1e-12,
    );
    // Arco a r = 0,2 con Δθ = 0,5 rad: r·Δθ = 0,1 m.
    close(
        blade_length(&[point(0.2, 0.0), point(0.2, 0.5)]),
        0.1,
        1e-12,
    );
    // Tramo con r medio 0,15: √(0,1² + (0,15·1)²) = 0,180278 m.
    close(
        blade_length(&[point(0.1, 0.0), point(0.2, 1.0)]),
        0.180_278,
        1e-6,
    );
    // Dos tramos suman; un solo punto no tiene longitud.
    close(
        blade_length(&[point(0.1, 0.0), point(0.2, 0.0), point(0.3, 0.0)]),
        0.2,
        1e-12,
    );
    close(blade_length(&[point(0.1, 0.0)]), 0.0, 0.0);
}

#[test]
fn conformal_camber_matches_the_radial_integral() {
    // La tabla D1.A1, sobre una fibra sin desarrollo axial. dM = Δr, así que
    // θ del plano conforme es el de wrap_angle en cada estación.
    let table: [(f64, f64); 10] = [
        (0.0394, 25.00),
        (0.0450, 24.87),
        (0.0500, 24.74),
        (0.0550, 24.62),
        (0.0600, 24.49),
        (0.0650, 23.51),
        (0.0700, 23.51),
        (0.0800, 23.93),
        (0.0900, 23.63),
        (0.0940, 23.50),
    ];
    let radial: Vec<(f64, f64)> = table
        .iter()
        .map(|(r, beta)| (*r, beta.to_radians()))
        .collect();
    let meridional: Vec<(f64, f64)> = radial.iter().map(|(r, _)| (*r, 0.0)).collect();
    let betas: Vec<f64> = radial.iter().map(|(_, beta)| *beta).collect();
    let curve = conformal_camber(&meridional, &betas).expect("fibra radial");
    for end in 1..radial.len() {
        close(curve[end].theta, wrap_angle(&radial[..=end]), 1e-12);
    }
    let blade: Vec<BladePoint> = curve
        .iter()
        .map(|point| BladePoint {
            r: point.r,
            beta: point.beta,
            theta: point.theta,
            width: 0.0,
            thickness: 0.0,
        })
        .collect();
    close(conformal_length(&curve), blade_length(&blade), 1e-12);
}

#[test]
fn constant_beta_is_a_straight_line_in_the_conformal_plane() {
    let beta = 0.5;
    let curve = conformal_camber(&[(0.1, 0.0), (0.16, 0.05)], &[beta, beta]).expect("tramo");
    let slope = (curve[1].m - curve[0].m) / curve[1].theta;
    close(slope, beta.tan(), 1e-12);
}

#[test]
fn an_axial_run_lengthens_the_wrap() {
    let betas = [0.40, 0.45, 0.50];
    let radial = conformal_camber(&[(0.05, 0.0), (0.10, 0.0), (0.15, 0.0)], &betas).unwrap();
    let curved = conformal_camber(&[(0.05, 0.0), (0.10, 0.04), (0.15, 0.09)], &betas).unwrap();
    assert!(curved.last().unwrap().theta > radial.last().unwrap().theta);
    assert!(curved.last().unwrap().arc > radial.last().unwrap().arc);
}

#[test]
fn conformal_camber_rejects_the_axis_and_a_right_angle() {
    assert!(conformal_camber(&[(0.0, 0.0), (0.1, 0.0)], &[0.4, 0.4]).is_none());
    assert!(
        conformal_camber(
            &[(0.05, 0.0), (0.1, 0.0)],
            &[0.4, std::f64::consts::FRAC_PI_2]
        )
        .is_none()
    );
}

#[test]
fn the_hub_fiber_is_born_at_its_own_leading_edge() {
    // El criterio S atrasa el nacimiento del cubo respecto al plano del ojo.
    // El triángulo potencial debe usar el radio en ese nacimiento.
    let input = input("600 m3/h", "45 m", "1750 rpm");
    let result = design(&input).unwrap();
    assert!(result.nq > hm_design::CYLINDRICAL_BLADE_MAX_NQ);
    let geometry = geometry(&input, &result).unwrap();
    let hub = fiber(&geometry, Fiber::Hub);
    let shroud = fiber(&geometry, Fiber::Shroud);
    assert!(
        hub.points[0].r > result.inlet_hub.radius,
        "el LE del cubo nace más tarde que el plano del ojo"
    );
    let flow = geometry
        .impeller
        .potential_meridional_flow
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap();
    let inlet = flow.triangles(Fiber::Hub).unwrap().inlet;
    let u = result.u2.si * hub.points[0].r / (result.d2.si * 0.5);
    close(inlet.u, u, 1e-12);
    close(inlet.beta_flow, inlet.cm.atan2(u), 1e-12);
    close(hub.points[0].beta, inlet.beta_blade, 1e-12);
    let twist = (shroud.wrap_angle - hub.wrap_angle).abs().to_degrees();
    assert!(
        twist < 25.0,
        "el borde de salida sale inclinado {twist:.1}°; la vela volvía con 47,7°"
    );
}

#[test]
fn above_nq_40_each_fiber_follows_its_meridian() {
    let input = input("1500 m3/h", "15 m", "1450 rpm");
    let result = design(&input).unwrap();
    assert!(result.nq > hm_design::CYLINDRICAL_BLADE_MAX_NQ);
    let geometry = geometry(&input, &result).unwrap();
    // La línea cilíndrica sigue siendo la del informe 2D. El ataque Bézier
    // no le añade tramos.
    assert_eq!(geometry.impeller.blade.len(), BLADE_STEPS + 1);
    let fibers = &geometry.impeller.fibers;
    assert!(fibers.len() >= 2, "faltan fibras: {}", fibers.len());
    let shroud = fibers
        .iter()
        .find(|fiber| fiber.fiber == Fiber::Shroud)
        .expect("tapa");
    let mean = fibers
        .iter()
        .find(|fiber| fiber.fiber == Fiber::Mean)
        .expect("media");
    close(geometry.impeller.blade[0].r, result.d1.si / 2.0, 1e-9);
    let flow = geometry.impeller.meridional_flow.as_ref().unwrap();
    let potential = geometry
        .impeller
        .potential_meridional_flow
        .as_ref()
        .expect("flujo potencial del rodete por fibras")
        .as_ref()
        .unwrap();
    assert_eq!(potential.stations.len(), flow.stations.len());
    assert_ne!(
        potential.triangles(Fiber::Mean).unwrap().inlet.cm,
        flow.triangles(Fiber::Mean).unwrap().inlet.cm,
    );
    let shroud_triangles = potential.triangles(Fiber::Shroud).unwrap();
    close(shroud.points[0].r, shroud_triangles.inlet.radius_m, 1e-9);
    close(
        shroud.points[0].beta,
        shroud_triangles.inlet.beta_blade,
        1e-12,
    );
    close(
        shroud.points.last().unwrap().beta,
        shroud_triangles.outlet.beta_blade,
        1e-12,
    );
    close(shroud.points.last().unwrap().r, result.d2.si / 2.0, 1e-9);
    close(shroud.points[0].theta, 0.0, 1e-12);
    close(shroud.points[0].m, 0.0, 1e-12);
    // La tapa entra axial y sale radial: el arco supera el salto de radio.
    let span = shroud.points.last().unwrap().r - shroud.points[0].r;
    assert!(shroud.points.last().unwrap().arc > span);
    close(
        shroud.overlap,
        f64::from(result.selection.blade_count) * shroud.wrap_angle / (2.0 * std::f64::consts::PI),
        1e-12,
    );
    let mean_triangles = potential.triangles(Fiber::Mean).unwrap();
    close(mean.points[0].beta, mean_triangles.inlet.beta_blade, 1e-12);
    close(
        mean.points.last().unwrap().beta,
        mean_triangles.outlet.beta_blade,
        1e-12,
    );
    // El trabajo específico u2·cu2 se iguala entre fibras cuando β2 es automático.
    close(
        shroud_triangles.outlet.u * shroud_triangles.outlet.cu,
        mean_triangles.outlet.u * mean_triangles.outlet.cu,
        1e-2,
    );
    assert!(shroud.length > 0.0);
    for pair in shroud.points.windows(2) {
        assert!(pair[1].m >= pair[0].m);
        assert!(pair[1].theta >= pair[0].theta);
    }
}

fn fiber(
    geometry: &hm_design::geometry::Geometry,
    name: Fiber,
) -> &hm_design::geometry::FiberCamber {
    geometry
        .impeller
        .fibers
        .iter()
        .find(|fiber| fiber.fiber == name)
        .unwrap_or_else(|| panic!("falta la fibra {}", name.name()))
}

#[test]
fn intermediate_sections_honor_attack_and_wrap_without_moving_the_other_fibers() {
    let duty = input("600 m3/h", "45 m", "1750 rpm");
    let mut angles = [BladeSectionAngles::default(); 5];
    let make_geometry = |angles| {
        let result = design_with_options(
            &duty,
            &DesignOptions {
                blade_sections: Some(angles),
                beta_bow1_deg: Some(4.0),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        geometry(&duty, &result).unwrap()
    };
    let automatic = make_geometry(angles);
    assert_eq!(
        automatic
            .impeller
            .fibers
            .iter()
            .map(|fiber| fiber.fiber)
            .collect::<Vec<_>>(),
        Fiber::SECTIONS
    );
    let original = fiber(&automatic, Fiber::Quarter);
    let wrap = original.wrap_angle.to_degrees() + 2.0;
    angles[Fiber::Quarter.section_index()] = BladeSectionAngles {
        leading_deg: Some(-3.0),
        wrap_deg: Some(wrap),
    };
    let edited = make_geometry(angles);
    let changed = fiber(&edited, Fiber::Quarter);
    let start = changed.points.first().unwrap();
    let end = changed.points.last().unwrap();
    close(start.theta.to_degrees(), -3.0, 1e-10);
    close((end.theta - start.theta).to_degrees(), wrap, 1e-7);
    close(changed.wrap_angle.to_degrees(), wrap, 1e-7);
    close(start.beta, original.points.first().unwrap().beta, 1e-12);
    close(end.beta, original.points.last().unwrap().beta, 1e-12);
    for section in [Fiber::Hub, Fiber::Mean, Fiber::ThreeQuarter, Fiber::Shroud] {
        assert_eq!(fiber(&automatic, section), fiber(&edited, section));
    }
}

#[test]
fn a_fiber_bow_changes_only_that_fiber() {
    let input = input("360 m3/h", "20 m", "1450 rpm");
    let plain_result = design(&input).unwrap();
    assert!(plain_result.nq > hm_design::CYLINDRICAL_BLADE_MAX_NQ);
    let plain = geometry(&input, &plain_result).unwrap();
    let options = DesignOptions {
        beta_bow1_hub_deg: Some(9.0),
        beta_bow2_hub_deg: Some(9.0),
        ..DesignOptions::default()
    };
    let bowed_result = design_with_options(&input, &options).unwrap();
    let bowed = geometry(&input, &bowed_result).unwrap();

    let hub_plain = fiber(&plain, Fiber::Hub);
    let hub_bowed = fiber(&bowed, Fiber::Hub);
    let mid = hub_plain.points.len() / 2;
    // La manija del cubo suma su desviación sobre el envoltorio común ya
    // resuelto: más β en el centro y menos envolvimiento, como se pide.
    assert!(
        hub_bowed.points[mid].beta > hub_plain.points[mid].beta,
        "la manija del cubo tiene que subir β"
    );
    assert!(
        hub_bowed.wrap_angle < hub_plain.wrap_angle,
        "más β en el medio deja menos envoltorio"
    );
    for name in [Fiber::Mean, Fiber::Shroud] {
        assert_eq!(fiber(&plain, name).points, fiber(&bowed, name).points);
    }
    // La línea cilíndrica del informe 2D tampoco se mueve.
    assert_eq!(plain.impeller.blade, bowed.impeller.blade);
}

#[test]
fn a_beta_hold_flattens_the_edges_and_leaves_the_triangle() {
    use hm_design::geometry::{
        BLADE_STEPS_SHAPED, beta_hold_fraction, beta_profile, wrap_bump_shape,
    };

    let input = input("360 m3/h", "20 m", "1450 rpm");
    let plain = design(&input).unwrap();
    assert!(plain.nq > hm_design::CYLINDRICAL_BLADE_MAX_NQ);
    let held_result = design_with_options(
        &input,
        &DesignOptions {
            beta_hold1: Some(0.2),
            beta_hold2: Some(0.1),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    assert_eq!(held_result.selection.blade_hold, (0.2, 0.1));
    assert_eq!(held_result.d2.si, plain.d2.si);
    assert_eq!(held_result.selection.beta2_deg, plain.selection.beta2_deg);
    assert_eq!(held_result.beta1b, plain.beta1b);

    let plain_geometry = geometry(&input, &plain).unwrap();
    let held_geometry = geometry(&input, &held_result).unwrap();
    assert_eq!(plain_geometry.impeller.blade.len(), BLADE_STEPS + 1);
    assert_eq!(held_geometry.impeller.blade.len(), BLADE_STEPS_SHAPED + 1);
    let blade = &held_geometry.impeller.blade;
    let at = |fraction: f64| {
        let index = (fraction * BLADE_STEPS_SHAPED as f64).round() as usize;
        blade[index].beta
    };
    close(at(0.1), blade[0].beta, 1e-12);
    close(at(0.95), blade.last().unwrap().beta, 1e-12);
    close(blade[0].beta, plain_geometry.impeller.blade[0].beta, 1e-12);
    close(
        blade.last().unwrap().beta,
        plain_geometry.impeller.blade.last().unwrap().beta,
        1e-12,
    );
    let remapped = beta_profile(
        blade[0].beta,
        blade.last().unwrap().beta,
        (0.0, 0.0),
        beta_hold_fraction(0.5, (0.2, 0.1)),
    );
    close(blade[BLADE_STEPS_SHAPED / 2].beta, remapped, 1e-12);
    assert!((held_geometry.impeller.wrap_angle - plain_geometry.impeller.wrap_angle).abs() > 1e-4);

    let plain_shroud = fiber(&plain_geometry, Fiber::Shroud);
    let held_shroud = fiber(&held_geometry, Fiber::Shroud);
    close(
        held_shroud.points[0].beta,
        plain_shroud.points[0].beta,
        1e-12,
    );
    close(
        held_shroud.points.last().unwrap().beta,
        plain_shroud.points.last().unwrap().beta,
        1e-12,
    );
    let total = held_shroud.points.last().unwrap().arc;
    let mut moved = false;
    for (before, after) in plain_shroud.points.iter().zip(&held_shroud.points) {
        let fraction = after.arc / total;
        if fraction > 0.2 && fraction < 0.9 && (after.beta - before.beta).abs() > 1e-8 {
            moved = true;
        }
        if fraction > 0.0 && fraction <= 0.2 {
            close(after.beta, held_shroud.points[0].beta, 1e-12);
        }
    }
    assert!(moved, "el tramo plano no movió el β interior de la tapa");
    assert!((held_shroud.wrap_angle - plain_shroud.wrap_angle).abs() > 1e-6);

    let leading = held_shroud.points.first().unwrap().beta;
    let trailing = held_shroud.points.last().unwrap().beta;
    let compensation: Vec<_> = held_shroud
        .points
        .iter()
        .map(|point| {
            let active = beta_hold_fraction(point.arc / total, (0.2, 0.1));
            let base = beta_profile(leading, trailing, (0.0, 0.0), active);
            (wrap_bump_shape(active), point.beta - base)
        })
        .collect();
    let &(weight, correction) = compensation
        .iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap();
    assert!(correction.abs() > 1e-4);
    let amplitude = correction / weight;
    for (weight, correction) in compensation {
        close(correction, amplitude * weight, 1e-12);
    }
}

#[test]
fn a_conformal_abscissa_keeps_the_edges_and_moves_beta_inside() {
    use hm_design::geometry::beta_profile;

    // B1 está por debajo de nq 40: una sola línea, la del álabe cilíndrico.
    let duty = input("1060 gpm", "83 m", "1750 rpm");
    let plain = design(&duty).unwrap();
    assert!(plain.nq <= hm_design::CYLINDRICAL_BLADE_MAX_NQ);
    assert_eq!(plain.selection.beta_abscissa, BladeAbscissa::Radius);
    let conformal = design_with_options(
        &duty,
        &DesignOptions {
            beta_abscissa: Some(BladeAbscissa::Conformal),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    assert_eq!(conformal.selection.beta_abscissa, BladeAbscissa::Conformal);

    let plain_geometry = geometry(&duty, &plain).unwrap();
    let conformal_geometry = geometry(&duty, &conformal).unwrap();
    let plain_blade = &plain_geometry.impeller.blade;
    let blade = &conformal_geometry.impeller.blade;
    // La abscisa conforme deja de ser lineal en r: se muestrea más fino, pero
    // los extremos y los radios de cada punto no se mueven.
    assert_eq!(blade.len(), BLADE_STEPS_SHAPED + 1);
    close(blade[0].beta, plain_blade[0].beta, 1e-12);
    close(
        blade.last().unwrap().beta,
        plain_blade.last().unwrap().beta,
        1e-12,
    );
    close(blade[0].r, plain_blade[0].r, 1e-12);
    close(
        blade.last().unwrap().r,
        plain_blade.last().unwrap().r,
        1e-12,
    );

    let mid = blade.len() / 2;
    let (r1, r2) = (plain_blade[0].r, plain_blade.last().unwrap().r);
    let fraction = (blade[mid].r / r1).ln() / (r2 / r1).ln();
    let expected = beta_profile(
        plain_blade[0].beta,
        plain_blade.last().unwrap().beta,
        (0.0, 0.0),
        fraction,
    );
    close(blade[mid].beta, expected, 1e-12);
    assert!((blade[mid].beta - plain_blade[BLADE_STEPS / 2].beta).abs() > 1e-4);
    assert!(
        (conformal_geometry.impeller.wrap_angle - plain_geometry.impeller.wrap_angle).abs() > 1e-4
    );
    // El triángulo y el número de álabes no son la abscisa de β.
    assert_eq!(conformal.d2.si, plain.d2.si);
    assert_eq!(conformal.selection.beta2_deg, plain.selection.beta2_deg);
    assert_eq!(conformal.selection.blade_count, plain.selection.blade_count);
}

#[test]
fn a_conformal_abscissa_repartes_beta_por_m_en_cada_fibra() {
    use hm_design::geometry::beta_profile;

    let duty = input("360 m3/h", "20 m", "1450 rpm");
    let plain = design(&duty).unwrap();
    assert!(plain.nq > hm_design::CYLINDRICAL_BLADE_MAX_NQ);
    assert_eq!(plain.selection.beta_abscissa, BladeAbscissa::Arc);
    let conformal = design_with_options(
        &duty,
        &DesignOptions {
            beta_abscissa: Some(BladeAbscissa::Conformal),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    let plain_geometry = geometry(&duty, &plain).unwrap();
    let conformal_geometry = geometry(&duty, &conformal).unwrap();
    let mut moved = false;
    for name in [Fiber::Hub, Fiber::Mean, Fiber::Shroud] {
        let before = fiber(&plain_geometry, name);
        let after = fiber(&conformal_geometry, name);
        assert_eq!(after.points.len(), before.points.len());
        close(after.points[0].beta, before.points[0].beta, 1e-12);
        close(
            after.points.last().unwrap().beta,
            before.points.last().unwrap().beta,
            1e-12,
        );
        let total = after.points.last().unwrap().m;
        let mut fitted = None::<f64>;
        for (old, new) in before.points.iter().zip(&after.points) {
            let fraction = new.m / total;
            let base = beta_profile(
                after.points[0].beta,
                after.points.last().unwrap().beta,
                (0.0, 0.0),
                fraction,
            );
            let shape = hm_design::geometry::wrap_bump_shape(fraction);
            if name == Fiber::Mean {
                // La línea de diseño no lleva bulto: perfil exacto.
                close(new.beta, base, 1e-12);
            } else if shape > 1e-3 {
                if let Some(a) = fitted {
                    close(new.beta, base + a * shape, 1e-9);
                } else {
                    fitted = Some((new.beta - base) / shape);
                }
            } else if let Some(a) = fitted {
                close(new.beta, base + a * shape, 1e-9);
            } else {
                assert!(
                    (new.beta - base).abs() <= 1e-3,
                    "{}: desviación sin bulto común",
                    name.name()
                );
            }
            if (new.beta - old.beta).abs() > 1e-8 {
                moved = true;
            }
        }
        assert!(
            (after.wrap_angle - before.wrap_angle).abs() > 1e-6,
            "{} no cambió de envolvimiento",
            name.name()
        );
    }
    assert!(moved, "la abscisa conforme no movió β en el interior");
    assert_ne!(
        conformal_geometry.impeller.blade,
        plain_geometry.impeller.blade
    );
}

#[test]
fn a_shroud_bow_that_leaves_beta_under_the_minimum_names_its_parameter() {
    let input = input("360 m3/h", "20 m", "1450 rpm");
    let options = DesignOptions {
        beta_bow1_shroud_deg: Some(-30.0),
        beta_bow2_shroud_deg: Some(-30.0),
        ..DesignOptions::default()
    };
    let error = design_with_options(&input, &options)
        .unwrap_err()
        .to_string();
    assert!(error.contains("beta_bow1_shroud_deg"), "{error}");
    assert!(error.contains("beta_bow2_shroud_deg"), "{error}");
    assert!(error.contains("tapa"), "{error}");
    assert!(error.contains("(5°, 90°)"), "{error}");
}

mod beta_bow {
    use hm_design::geometry::{
        BLADE_STEPS, BLADE_STEPS_SHAPED, BladeAbscissa, beta_hold_fraction, beta_profile,
        camber_line, camber_line_shaped,
    };

    const B1: f64 = 0.35;
    const B2: f64 = 0.44;

    fn line(bow: (f64, f64)) -> Vec<hm_design::geometry::BladePoint> {
        camber_line_shaped(
            (0.05, 0.14),
            (B1, B2),
            (2.0, 3.0),
            0.02,
            bow,
            (0.0, 0.0),
            BladeAbscissa::Radius,
            BLADE_STEPS_SHAPED,
        )
    }

    #[test]
    fn beta_profile_with_zero_bow_is_the_straight_line() {
        for f in [0.0, 0.25, 0.5, 1.0] {
            assert_eq!(beta_profile(B1, B2, (0.0, 0.0), f), B1 + (B2 - B1) * f);
        }
    }

    #[test]
    fn beta_profile_keeps_the_ends_fixed() {
        assert!((beta_profile(B1, B2, (20.0, -15.0), 0.0) - B1).abs() < 1.0e-12);
        assert!((beta_profile(B1, B2, (20.0, -15.0), 1.0) - B2).abs() < 1.0e-12);
    }

    #[test]
    fn camber_line_without_bow_is_unchanged() {
        let old = camber_line((0.05, 0.14), (B1, B2), (2.0, 3.0), 0.02, BLADE_STEPS);
        let new = camber_line_shaped(
            (0.05, 0.14),
            (B1, B2),
            (2.0, 3.0),
            0.02,
            (0.0, 0.0),
            (0.0, 0.0),
            BladeAbscissa::Radius,
            BLADE_STEPS,
        );
        assert_eq!(old, new);
    }

    #[test]
    fn zero_hold_returns_the_fraction() {
        for fraction in [0.0, 0.25, 0.5, 1.0] {
            assert_eq!(beta_hold_fraction(fraction, (0.0, 0.0)), fraction);
        }
    }

    #[test]
    fn a_hold_keeps_the_edge_angle_and_the_cubic_in_the_middle() {
        let hold = (0.25, 0.25);
        let bow = (10.0, -6.0);
        let held = camber_line_shaped(
            (0.05, 0.14),
            (B1, B2),
            (2.0, 3.0),
            0.02,
            bow,
            hold,
            BladeAbscissa::Radius,
            BLADE_STEPS_SHAPED,
        );
        let at = |fraction: f64| {
            let index = (fraction * BLADE_STEPS_SHAPED as f64).round() as usize;
            held[index].beta
        };
        assert!((at(0.1) - B1).abs() < 1.0e-12);
        assert!((at(0.9) - B2).abs() < 1.0e-12);
        let expected = beta_profile(B1, B2, bow, beta_hold_fraction(0.5, hold));
        assert!((at(0.5) - expected).abs() < 1.0e-12);
        // El centro del arco no es el de la recta: las manijas siguen en su sitio.
        let straight = B1 + (B2 - B1) * 0.5;
        assert!((expected - straight).abs() > 1.0e-4);
        assert_eq!(held[0].r, 0.05);
        assert_eq!(held.last().unwrap().r, 0.14);
    }

    #[test]
    fn positive_bow_raises_beta_and_shortens_the_wrap() {
        let straight = line((0.0, 0.0));
        let bowed = line((10.0, 10.0));
        let mid = straight.len() / 2;
        assert!(bowed[mid].beta > straight[mid].beta);
        assert!(bowed.last().unwrap().theta < straight.last().unwrap().theta);
    }

    #[test]
    fn bow_does_not_move_the_end_radii_or_widths() {
        let straight = line((0.0, 0.0));
        let bowed = line((10.0, -6.0));
        for (a, b) in [
            (&straight[0], &bowed[0]),
            (straight.last().unwrap(), bowed.last().unwrap()),
        ] {
            assert_eq!(a.r, b.r);
            assert_eq!(a.width, b.width);
        }
    }
}

#[test]
fn chord_thickness_follows_a_root_from_leading_to_trailing() {
    close(chord_thickness(0.004, 0.002, 0.0), 0.004, 1e-15);
    close(chord_thickness(0.004, 0.002, 1.0), 0.002, 1e-15);
    close(
        chord_thickness(0.004, 0.002, 0.25),
        0.002 + 0.002 * 0.75_f64.sqrt(),
        1e-15,
    );
    // Por encima de la recta: el metal se mantiene cerca del de ataque.
    assert!(chord_thickness(0.004, 0.002, 0.5) > 0.003);
    // Fuera de la cuerda el espesor se queda en el borde.
    close(chord_thickness(0.004, 0.002, -0.2), 0.004, 1e-15);
    close(chord_thickness(0.004, 0.002, 1.4), 0.002, 1e-15);
}

#[test]
fn below_nq_40_one_cylindrical_thickness_follows_the_shroud() {
    // B1 está bajo nq 40: una sola curva, la del álabe cilíndrico, que es la
    // tapa. Un cubo más grueso no dibuja una segunda.
    let duty = input("1060 gpm", "83 m", "1750 rpm");
    let plain = design(&duty).unwrap();
    assert!(plain.nq <= hm_design::CYLINDRICAL_BLADE_MAX_NQ);
    let hub_metal = plain.inlet_shroud.thickness * 2.0;
    let result = design_with_options(
        &duty,
        &DesignOptions {
            blade_thickness_hub: Some(hub_metal),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    assert!(result.nq <= hm_design::CYLINDRICAL_BLADE_MAX_NQ);
    let shape = geometry(&duty, &result).unwrap();
    assert!(shape.impeller.fibers.is_empty());
    let blade = &shape.impeller.blade;
    let leading = result.inlet_shroud.thickness;
    let trailing = result.outlet_shroud.thickness;
    assert!(
        (leading - hub_metal).abs() > 1e-6,
        "la sección 2D no debe tomar el metal del cubo"
    );
    let total = blade_length(blade);
    for (index, point) in blade.iter().enumerate() {
        let fraction = blade_length(&blade[..=index]) / total;
        close(
            point.thickness,
            chord_thickness(leading, trailing, fraction),
            1e-12,
        );
        assert!(point.thickness > 0.0);
    }
}

#[test]
fn above_nq_40_each_fiber_has_its_own_chord_thickness() {
    let duty = input("360 m3/h", "20 m", "1450 rpm");
    let base = design(&duty).unwrap();
    assert!(base.nq > hm_design::CYLINDRICAL_BLADE_MAX_NQ);
    let shroud_metal = base.inlet_shroud.thickness;
    let result = design_with_options(
        &duty,
        &DesignOptions {
            blade_thickness_hub: Some(shroud_metal * 2.0),
            blade_thickness_shroud: Some(shroud_metal * 0.7),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    assert!(result.nq > hm_design::CYLINDRICAL_BLADE_MAX_NQ);
    let shape = geometry(&duty, &result).unwrap();
    assert_eq!(shape.impeller.fibers.len(), 3);
    let mut mid_thickness = Vec::new();
    for (name, leading, trailing) in [
        (
            Fiber::Hub,
            result.inlet_hub.thickness,
            result.outlet_hub.thickness,
        ),
        (
            Fiber::Mean,
            result.inlet_mean.thickness,
            result.outlet_mean.thickness,
        ),
        (
            Fiber::Shroud,
            result.inlet_shroud.thickness,
            result.outlet_shroud.thickness,
        ),
    ] {
        let camber = fiber(&shape, name);
        let points = &camber.points;
        let total = conformal_length(points);
        let mid = points.len() / 2;
        let total_arc = points.last().unwrap().arc;
        let mut differs_from_arc = false;
        for (index, point) in points.iter().enumerate() {
            let fraction = conformal_length(&points[..=index]) / total;
            close(
                point.thickness,
                chord_thickness(leading, trailing, fraction),
                1e-12,
            );
            assert!(point.thickness > 0.0);
            let arc = point.arc / total_arc;
            differs_from_arc |=
                (point.thickness - chord_thickness(leading, trailing, arc)).abs() > 1e-9;
        }
        // La cuerda desarrollada no es el arco meridional con el que hoy se
        // reparte β. Esa abscisa sigue sin elegir.
        assert!(differs_from_arc, "{}", name.name());
        mid_thickness.push(points[mid].thickness);
    }
    assert!((mid_thickness[0] - mid_thickness[1]).abs() > 1e-6);
    assert!((mid_thickness[1] - mid_thickness[2]).abs() > 1e-6);
    assert!((mid_thickness[0] - mid_thickness[2]).abs() > 1e-6);
}

#[test]
fn filed_trailing_edge_applies_end_fraction_once_without_double_reduction() {
    use hm_design::blade_edges::{BladeEdges, EdgeProfile, EdgeShape};

    let duty = input("120 m3/h", "45 m", "2900 rpm");
    let edges = BladeEdges {
        trailing: EdgeProfile {
            shape: EdgeShape::FiledSuction,
            hub_end_fraction: 0.5,
            shroud_end_fraction: 0.5,
            ..EdgeProfile::default()
        },
        ..BladeEdges::default()
    };
    let result = design_with_options(
        &duty,
        &DesignOptions {
            blade_shape: hm_design::BladeShape::Free3d,
            blade_edges: edges,
            ..DesignOptions::default()
        },
    )
    .unwrap();
    let e_nom = result.inlet_mean.thickness;
    // El espesor efectivo de salida para τ2 es exactamente 0.5 · e_nom.
    close(result.outlet_mean.thickness, 0.5 * e_nom, 1e-12);

    let shape = geometry(&duty, &result).unwrap();
    let mean = fiber(&shape, Fiber::Mean);
    // El cuerpo que llega al borde de salida mantiene e_nom para que el limado
    // reduzca una sola vez a 0.5 · e_nom (nunca 0.25 · e_nom).
    let te_body = mean.points.last().unwrap().thickness;
    close(te_body, e_nom, 1e-9);
    let chord = conformal_length(&mean.points);
    let [ps, ss] = edges.offsets_with_tip(chord, chord, 0.5, [te_body, te_body]);
    close(ps - ss, 0.5 * e_nom, 1e-12);
}

#[test]
fn thickness_law_linear_and_bezier_avoid_infinite_derivative_at_te() {
    use hm_design::ThicknessLaw;
    use hm_design::geometry::body_thickness_with_deriv;

    let duty = input("120 m3/h", "45 m", "2900 rpm");
    for law in [
        ThicknessLaw::Constant,
        ThicknessLaw::Linear,
        ThicknessLaw::Bezier {
            p1: [0.35, -0.10],
            p2: [0.75, 0.45],
        },
    ] {
        let result = design_with_options(
            &duty,
            &DesignOptions {
                blade_shape: hm_design::BladeShape::Free3d,
                thickness_law: Some(law),
                ..DesignOptions::default()
            },
        )
        .unwrap();
        let (_, dedx_te) = body_thickness_with_deriv(
            &result.selection,
            result.inlet_mean.thickness,
            result.outlet_mean.thickness,
            1.0,
        );
        assert!(dedx_te.is_finite(), "{law:?}: derivada infinita en TE");
    }
}

#[test]
fn draft_angle_uses_real_meridional_edge_lengths_b_le_and_b_te() {
    let duty = input("120 m3/h", "45 m", "2900 rpm");
    let angle = 1.5_f64;
    let result = design_with_options(
        &duty,
        &DesignOptions {
            blade_shape: hm_design::BladeShape::Free3d,
            draft_angle_deg: Some(angle),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    let model = hm_design::meridian::meridional_model(&result).unwrap();
    let blade_meridian = model.blade_meridian();
    let st_le = &blade_meridian.stations[0];
    let st_te = blade_meridian.stations.last().unwrap();
    let b_le = (st_le.shroud_point[0] - st_le.hub_point[0])
        .hypot(st_le.shroud_point[1] - st_le.hub_point[1])
        / 1000.0;
    let b_te = (st_te.shroud_point[0] - st_te.hub_point[0])
        .hypot(st_te.shroud_point[1] - st_te.hub_point[1])
        / 1000.0;
    assert!(b_le > b_te);

    let shape = hm_design::geometry::geometry_with_meridian(&duty, &result, &model).unwrap();
    let flow = shape.impeller.blade_meridional_flow().unwrap();
    let le_hub = flow.triangles(Fiber::Hub).unwrap().inlet.thickness_m;
    let le_shroud = flow.triangles(Fiber::Shroud).unwrap().inlet.thickness_m;
    close(le_hub - le_shroud, b_le * angle.to_radians().tan(), 1e-9);
}

#[test]
fn analytic_thickness_normals_respect_all_three_directions() {
    use hm_design::ThicknessDirection;
    use hm_design::geometry::analytic_thickness_normal;

    let theta = 0.7_f64;
    let beta = 26.0_f64.to_radians();
    let m_unit = [0.6_f64, 0.8_f64]; // dz/dM = 0.6, dr/dM = 0.8
    let (st, ct) = theta.sin_cos();
    let (sb, cb) = beta.sin_cos();
    let e_m = [ct * m_unit[1], st * m_unit[1], m_unit[0]];
    let e_theta = [-st, ct, 0.0];
    let t_chord = [
        sb * e_m[0] + cb * e_theta[0],
        sb * e_m[1] + cb * e_theta[1],
        sb * e_m[2] + cb * e_theta[2],
    ];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let norm = |a: [f64; 3]| dot(a, a).sqrt();

    // 1) PerpendicularToMeanLine: unitaria y ortogonal a la línea media.
    let n_s1 = analytic_thickness_normal(
        ThicknessDirection::PerpendicularToMeanLine,
        theta,
        beta,
        m_unit,
        None,
    );
    close(norm(n_s1), 1.0, 1e-12);
    close(dot(n_s1, t_chord), 0.0, 1e-12);

    // 2) PerpendicularToSurface con álabe inclinado (lean): ortogonal a t_chord Y a v_span.
    let v_span = [0.25, -0.45, 0.85];
    let n_surf = analytic_thickness_normal(
        ThicknessDirection::PerpendicularToSurface,
        theta,
        beta,
        m_unit,
        Some(v_span),
    );
    close(norm(n_surf), 1.0, 1e-12);
    close(dot(n_surf, t_chord), 0.0, 1e-12);
    close(dot(n_surf, v_span), 0.0, 1e-12);
    assert!(dot(n_surf, n_s1) > 0.0);

    // 3) Tangential: alineada con ±e_theta.
    let n_tan = analytic_thickness_normal(
        ThicknessDirection::Tangential,
        theta,
        beta,
        m_unit,
        Some(v_span),
    );
    close(norm(n_tan), 1.0, 1e-12);
    close(dot(n_tan, e_theta).abs(), 1.0, 1e-12);
}
