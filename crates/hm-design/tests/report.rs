use hm_design::geometry::{BladeSectionAngles, Fiber, geometry};
use hm_design::mechanics::{DEFAULT_SHAFT_SHEAR_STRESS, mechanics};
use hm_design::{
    DesignInput, DesignOptions, DesignReport, PARAM_SPECS, REPORT_FORMAT, REPORT_VERSION, design,
    design_with_options,
};
use hm_units::{parse_quantity, parse_unit};

fn input() -> DesignInput {
    DesignInput {
        q: parse_quantity("120 m3/h").unwrap(),
        h: parse_quantity("45 m").unwrap(),
        n: parse_quantity("2900 rpm").unwrap(),
        rho: parse_quantity("998.2 kg/m3").unwrap(),
        eta_m: 0.96,
        npsha: Some(parse_quantity("15 m").unwrap()),
        nu: None,
    }
}

fn report() -> DesignReport {
    let input = input();
    let result = design(&input).unwrap();
    let diagnostics = result.diagnostics.clone().into_vec();
    let mech = mechanics(&input, &result, DEFAULT_SHAFT_SHEAR_STRESS).unwrap();
    DesignReport::new(&input, &result, 11, diagnostics).with_mechanics(&mech)
}

#[test]
fn identifies_format_version_and_method() {
    let report = report();
    assert_eq!(report.format, REPORT_FORMAT);
    assert_eq!(report.version, REPORT_VERSION);
    assert_eq!(report.method, hm_design::METHOD);
}

#[test]
fn every_value_is_coherent_si() {
    let report = report();
    let mut measures: Vec<(&str, &hm_design::Measure)> = Vec::new();
    for map in [&report.input, &report.selection, &report.results] {
        measures.extend(map.iter().map(|(name, measure)| (name.as_str(), measure)));
    }
    for section in &report.volute_sections {
        measures.extend([
            ("angle", &section.angle),
            ("area", &section.area),
            ("diameter", &section.diameter),
            ("outer_radius", &section.outer_radius),
        ]);
    }
    let hydraulics = report
        .hydraulics
        .as_ref()
        .expect("el informe lleva hidráulica");
    measures.extend([
        ("beta1b", &hydraulics.beta1b),
        ("shockless_flow", &hydraulics.shockless_flow),
        ("throat_flow", &hydraulics.throat_flow),
        ("volute_matching_flow", &hydraulics.volute_matching_flow),
        ("transition_ratio", &hydraulics.transition_ratio),
        ("recirculation_onset", &hydraulics.recirculation_onset),
        ("leakage_eta_v", &hydraulics.leakage_eta_v),
        (
            "mechanical_eta_estimate",
            &hydraulics.mechanical_eta_estimate,
        ),
        ("disk_friction_ratio", &hydraulics.disk_friction_ratio),
        ("statistical_eta_h", &hydraulics.statistical_eta_h),
        ("loss_eta", &hydraulics.loss_eta),
        ("zero_head_flow_ratio", &hydraulics.zero_head_flow_ratio),
        ("head_slope", &hydraulics.head_slope),
        ("seal_leakage_ratio", &hydraulics.seal_leakage_ratio),
        ("seal_eta_v", &hydraulics.seal_eta_v),
    ]);
    // v0.9: deceleración de entrada, carga del álabe y garganta por momento
    // cinético. Opcionales: un informe anterior no los lleva.
    for (name, measure) in [
        ("inlet_deceleration", &hydraulics.inlet_deceleration),
        ("blade_loading", &hydraulics.blade_loading),
        (
            "blade_loading_allowable",
            &hydraulics.blade_loading_allowable,
        ),
        (
            "momentum_throat_diameter",
            &hydraulics.momentum_throat_diameter,
        ),
    ] {
        measures.push((name, measure.as_ref().expect(name)));
    }
    let mech = report
        .mechanics
        .as_ref()
        .expect("el informe lleva mecánica");
    measures.extend([
        ("shaft_torque", &mech.shaft_torque),
        ("shaft_shear_stress", &mech.shaft_shear_stress),
        ("shaft_min_diameter", &mech.shaft_min_diameter),
        ("hub_diameter", &mech.hub_diameter),
        (
            "radial_coefficient_shutoff",
            &mech.radial_coefficient_shutoff,
        ),
        ("radial_coefficient_design", &mech.radial_coefficient_design),
        ("radial_width", &mech.radial_width),
        ("radial_thrust_shutoff", &mech.radial_thrust_shutoff),
        ("radial_thrust_design", &mech.radial_thrust_design),
        ("radial_thrust_overload", &mech.radial_thrust_overload),
        ("front_seal_diameter", &mech.front_seal_diameter),
        ("shaft_seal_diameter", &mech.shaft_seal_diameter),
        ("axial_thrust_low", &mech.axial_thrust_low),
        ("axial_thrust_high", &mech.axial_thrust_high),
        ("blade_thickness_ratio", &mech.blade_thickness_ratio),
        ("blade_thickness", &mech.blade_thickness),
        ("trailing_edge_thickness", &mech.trailing_edge_thickness),
        ("shroud_thickness", &mech.shroud_thickness),
        ("seal_clearance", &mech.seal_clearance),
        ("rated_power", &mech.rated_power),
        ("driver_margin", &mech.driver_margin),
        ("driver_power", &mech.driver_power),
        ("curve_max_power", &mech.curve_max_power),
    ]);
    measures.extend(
        mech.motor_rating
            .iter()
            .map(|measure| ("motor_rating", measure)),
    );
    measures.extend(
        mech.volute_wrap
            .iter()
            .map(|measure| ("volute_wrap", measure)),
    );
    for point in &report.curve {
        measures.extend([
            ("q", &point.q),
            ("h", &point.h),
            ("eta", &point.eta),
            ("p_shaft", &point.p_shaft),
            ("npshr", &point.npshr),
        ]);
    }
    for (name, measure) in measures {
        let unit = parse_unit(&measure.unit).unwrap();
        assert!(
            (unit.factor - 1.0).abs() < 1e-12 && unit.offset == 0.0,
            "`{name}` en {} no es SI",
            measure.unit
        );
        assert!(measure.value.is_finite(), "`{name}` no es finito");
    }
}

#[test]
fn report_lists_de_haller_per_fiber() {
    let input = input();
    let result = design(&input).unwrap();
    let report = DesignReport::new(&input, &result, 0, Vec::new());
    let haller = result.de_haller();
    for (name, ratio) in [
        ("de_haller_hub", haller.hub),
        ("de_haller_mean", haller.mean),
        ("de_haller_shroud", haller.shroud),
    ] {
        let ratio = ratio.unwrap_or_else(|| panic!("{name}"));
        assert!((report.results[name].value - ratio).abs() < 1e-12, "{name}");
        assert_eq!(report.results[name].unit, "1");
    }
}

#[test]
fn results_use_the_hmf_parameter_names() {
    let input = input();
    let result = design(&input).unwrap();
    let report = DesignReport::new(&input, &result, 11, Vec::new());
    for spec in PARAM_SPECS.iter().filter(|spec| spec.formula.is_some()) {
        assert!(
            report.results.contains_key(spec.name),
            "falta `{}`",
            spec.name
        );
    }
    assert_eq!(report.results["d2"].value, result.d2.si);
    assert_eq!(report.results["d2"].unit, "m");
    assert_eq!(
        report.volute_sections.len(),
        result.model_volute.as_ref().unwrap().sections.len()
    );
    assert_eq!(report.curve.len(), 11);
}

#[test]
fn round_trips_through_json() {
    let report = report();
    assert!(!report.diagnostics.is_empty());
    let text = serde_json::to_string_pretty(&report).unwrap();
    let back: DesignReport = serde_json::from_str(&text).unwrap();
    assert_eq!(back, report);
}

#[test]
fn readers_ignore_fields_added_later() {
    let mut value = serde_json::to_value(report()).unwrap();
    value["campo_futuro"] = serde_json::json!({"value": 1.0, "unit": "m"});
    let back: DesignReport = serde_json::from_value(value).unwrap();
    assert_eq!(back.version, REPORT_VERSION);
}

#[test]
fn viscous_block_is_si_and_round_trips() {
    let input = input();
    let result = design(&input).unwrap();
    let correction = hm_design::viscous_correction(&input, &result, 100e-6).unwrap();
    let report = DesignReport::new(&input, &result, 5, Vec::new()).with_viscous(&correction);
    let viscous = report.viscous.as_ref().unwrap();
    for measure in [
        &viscous.nu,
        &viscous.reynolds_mod,
        &viscous.f_q,
        &viscous.f_h,
        &viscous.f_eta,
        &viscous.flow,
        &viscous.head,
        &viscous.efficiency,
        &viscous.shaft_power,
    ] {
        let unit = parse_unit(&measure.unit).unwrap();
        assert!(
            (unit.factor - 1.0).abs() < 1e-12 && unit.offset == 0.0,
            "{}",
            measure.unit
        );
    }
    let text = serde_json::to_string(&report).unwrap();
    let back: DesignReport = serde_json::from_str(&text).unwrap();
    assert_eq!(back, report);

    // Sin corrección, el campo no se escribe.
    let plain = serde_json::to_value(DesignReport::new(&input, &result, 5, Vec::new())).unwrap();
    assert!(plain.get("viscous").is_none());
}

#[test]
fn geometry_block_is_si_and_round_trips() {
    let input = input();
    let result = design(&input).unwrap();
    let shape = hm_design::geometry::geometry(&input, &result).unwrap();
    let report = DesignReport::new(&input, &result, 5, Vec::new()).with_geometry(&shape);
    let geometry = report.geometry.as_ref().unwrap();
    let outlet = geometry.volute_outlet.as_ref().unwrap();
    let mut measures = vec![
        &geometry.impeller.beta1b,
        &geometry.impeller.wrap_angle,
        &outlet.cutwater_radius,
        &outlet.cutwater_min_radius,
        &outlet.nominal_diameter,
        &outlet.area_ratio,
        &outlet.min_length,
        &outlet.half_angle,
    ];
    for point in &geometry.impeller.blade {
        measures.extend([
            &point.r,
            &point.beta,
            &point.theta,
            &point.width,
            &point.thickness,
        ]);
    }
    for measure in measures {
        let unit = parse_unit(&measure.unit).unwrap();
        assert!(
            (unit.factor - 1.0).abs() < 1e-12 && unit.offset == 0.0,
            "{}",
            measure.unit
        );
        assert!(measure.value.is_finite());
    }
    assert_eq!(geometry.impeller.blade.len(), shape.impeller.blade.len());
    assert!(geometry.impeller.fibers.is_empty());
    assert_eq!(geometry.impeller.wrap_reference.as_deref(), Some("radial"));
    assert!(geometry.impeller.fiber_wrap.is_none());
    let mut value = serde_json::to_value(&report).unwrap();
    value["geometry"]["impeller"]["blade"][0]
        .as_object_mut()
        .unwrap()
        .remove("thickness");
    let legacy: DesignReport = serde_json::from_value(value).unwrap();
    assert_eq!(
        legacy.geometry.unwrap().impeller.blade[0].thickness.value,
        0.0
    );
    let text = serde_json::to_string(&report).unwrap();
    let back: DesignReport = serde_json::from_str(&text).unwrap();
    assert_eq!(back, report);
    let value = serde_json::to_value(&report).unwrap();
    assert!(value["geometry"]["impeller"].get("fibers").is_none());
    assert_eq!(value["geometry"]["impeller"]["wrap_reference"], "radial");
    assert!(value["geometry"]["impeller"].get("fiber_wrap").is_none());
    // Un informe anterior no trae la etiqueta y sigue siendo la línea radial.
    let mut legacy = value;
    legacy["geometry"]["impeller"]
        .as_object_mut()
        .unwrap()
        .remove("wrap_reference");
    let legacy: DesignReport = serde_json::from_value(legacy).unwrap();
    assert!(legacy.geometry.unwrap().impeller.wrap_reference.is_none());
}

#[test]
fn mixed_geometry_labels_the_radial_wrap_and_shows_the_fiber_interval() {
    // 360 m³/h, 20 m, 1450 rpm, cubo +9° en las dos manijas. La línea radial
    // no es la de las fibras: el informe la etiqueta y publica la media y el
    // intervalo. Editar solo el cubo mueve su métrica.
    let duty = DesignInput {
        q: parse_quantity("360 m3/h").unwrap(),
        h: parse_quantity("20 m").unwrap(),
        n: parse_quantity("1450 rpm").unwrap(),
        ..input()
    };
    let plain = design(&duty).unwrap();
    let bowed = design_with_options(
        &duty,
        &DesignOptions {
            beta_bow1_hub_deg: Some(9.0),
            beta_bow2_hub_deg: Some(9.0),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    let plain_shape = geometry(&duty, &plain).unwrap();
    let shape = geometry(&duty, &bowed).unwrap();
    let report = DesignReport::new(&duty, &bowed, 5, Vec::new()).with_geometry(&shape);
    let impeller = &report.geometry.as_ref().unwrap().impeller;

    assert_eq!(impeller.wrap_reference.as_deref(), Some("radial"));
    assert!((impeller.wrap_angle.value - shape.impeller.wrap_angle).abs() < 1e-12);
    let radial = impeller.wrap_angle.value.to_degrees();
    let hub = published(impeller, "hub");
    let mean = published(impeller, "mean");
    let shroud = published(impeller, "shroud");
    // La referencia radial sigue en 63,144°. Cubo y media se apartan de ella
    // y entre sí; media y tapa coinciden por envoltorio común.
    close_deg(radial, 63.144);
    assert!(hub.wrap_angle.value > impeller.wrap_angle.value);
    assert!(mean.wrap_angle.value > hub.wrap_angle.value);
    close_deg(
        shroud.wrap_angle.value.to_degrees(),
        mean.wrap_angle.value.to_degrees(),
    );
    // El campo radial sigue siendo θ de salida menos θ de entrada.
    let blade = &impeller.blade;
    assert!(
        (impeller.wrap_angle.value - (blade.last().unwrap().theta.value - blade[0].theta.value))
            .abs()
            < 1e-12
    );
    for fiber in [hub, mean, shroud] {
        let span = fiber.blade.last().unwrap().theta.value - fiber.blade[0].theta.value;
        assert!((fiber.wrap_angle.value - span).abs() < 1e-12);
    }
    let interval = impeller
        .fiber_wrap
        .as_ref()
        .expect("la mixta publica las fibras");
    assert!((interval.mean.value - mean.wrap_angle.value).abs() < 1e-12);
    assert!((interval.low.value - hub.wrap_angle.value).abs() < 1e-12);
    assert!((interval.high.value - mean.wrap_angle.value).abs() < 1e-12);
    assert_eq!(interval.mean.unit, "rad");

    let plain_report = DesignReport::new(&duty, &plain, 5, Vec::new()).with_geometry(&plain_shape);
    let plain_impeller = &plain_report.geometry.as_ref().unwrap().impeller;
    assert!((plain_impeller.wrap_angle.value - impeller.wrap_angle.value).abs() < 1e-12);
    assert!(
        (published(plain_impeller, "mean").wrap_angle.value - mean.wrap_angle.value).abs() < 1e-12
    );
    assert!(
        (published(plain_impeller, "hub").wrap_angle.value - hub.wrap_angle.value).abs() > 1e-3
    );

    // Un envolvimiento escrito en el cubo es θ de salida menos θ de entrada
    // y no mueve la línea radial ni la fibra media.
    let sections = DesignOptions {
        beta_bow1_hub_deg: Some(9.0),
        beta_bow2_hub_deg: Some(9.0),
        blade_sections: Some([BladeSectionAngles::default(); 5]),
        ..DesignOptions::default()
    };
    let open = design_with_options(&duty, &sections).unwrap();
    let open_shape = geometry(&duty, &open).unwrap();
    let open_report = DesignReport::new(&duty, &open, 5, Vec::new()).with_geometry(&open_shape);
    let open_impeller = &open_report.geometry.as_ref().unwrap().impeller;
    let mut angles = [BladeSectionAngles::default(); 5];
    let manual = published(open_impeller, "hub")
        .wrap_angle
        .value
        .to_degrees()
        + 2.0;
    angles[Fiber::Hub.section_index()] = BladeSectionAngles {
        leading_deg: None,
        wrap_deg: Some(manual),
    };
    let written = design_with_options(
        &duty,
        &DesignOptions {
            blade_sections: Some(angles),
            ..sections
        },
    )
    .unwrap();
    let written_shape = geometry(&duty, &written).unwrap();
    let written_report =
        DesignReport::new(&duty, &written, 5, Vec::new()).with_geometry(&written_shape);
    let written_impeller = &written_report.geometry.unwrap().impeller;
    assert!((written_impeller.wrap_angle.value - impeller.wrap_angle.value).abs() < 1e-12);
    let written_hub = published(written_impeller, "hub");
    close_deg(written_hub.wrap_angle.value.to_degrees(), manual);
    let span = written_hub.blade.last().unwrap().theta.value - written_hub.blade[0].theta.value;
    assert!((written_hub.wrap_angle.value - span).abs() < 1e-9);
    assert!(
        (published(written_impeller, "mean").wrap_angle.value
            - published(open_impeller, "mean").wrap_angle.value)
            .abs()
            < 1e-12
    );
    let written_interval = written_impeller.fiber_wrap.as_ref().unwrap();
    assert!(
        (written_interval.mean.value - published(open_impeller, "mean").wrap_angle.value).abs()
            < 1e-12
    );
    assert!(
        (written_interval.low.value - open_impeller.fiber_wrap.as_ref().unwrap().low.value).abs()
            > 1e-4
    );
}

fn published<'a>(
    impeller: &'a hm_design::ReportImpeller,
    name: &str,
) -> &'a hm_design::ReportFiber {
    impeller
        .fibers
        .iter()
        .find(|fiber| fiber.fiber == name)
        .unwrap_or_else(|| panic!("falta la fibra {name}"))
}

fn close_deg(value: f64, expected: f64) {
    assert!(
        (value - expected).abs() < 0.001,
        "{value}° no es {expected}°"
    );
}

#[test]
fn above_nq_40_the_report_lists_each_conformal_fiber() {
    let input = DesignInput {
        q: parse_quantity("1500 m3/h").unwrap(),
        h: parse_quantity("15 m").unwrap(),
        n: parse_quantity("1450 rpm").unwrap(),
        ..input()
    };
    let result = design(&input).unwrap();
    let shape = hm_design::geometry::geometry(&input, &result).unwrap();
    let report = DesignReport::new(&input, &result, 5, Vec::new()).with_geometry(&shape);
    let fibers = &report.geometry.unwrap().impeller.fibers;
    assert!(fibers.len() >= 2);
    for fiber in fibers {
        assert!(fiber.wrap_angle.value.is_finite());
        assert_eq!(fiber.wrap_angle.unit, "rad");
        assert_eq!(fiber.overlap.unit, "1");
        assert_eq!(fiber.length.unit, "m");
        assert!(!fiber.blade.is_empty());
        assert_eq!(fiber.blade[0].m.unit, "1");
        assert_eq!(fiber.blade[0].theta.value, 0.0);
        assert_eq!(fiber.blade[0].thickness.unit, "m");
        assert!(fiber.blade[0].thickness.value > 0.0);
    }
}

#[test]
fn report_says_which_volute_the_radial_thrust_assumes() {
    // Sin ángulo de envolvente el empuje radial es el de una voluta simple
    // (kR,opt = 0,08); con él, el de voluta doble (tabla 9.7 (1)). El informe
    // lo dice para que no haya que adivinarlo a partir de los coeficientes.
    let mech = report().mechanics.expect("el informe lleva mecánica");
    assert_eq!(mech.radial_volute.as_deref(), Some("simple"));
    assert!(mech.volute_wrap.is_none());

    let input = input();
    let result = design_with_options(
        &input,
        &DesignOptions {
            volute_wrap_deg: Some(165.0),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    let measured = mechanics(&input, &result, DEFAULT_SHAFT_SHEAR_STRESS).unwrap();
    let report = DesignReport::new(&input, &result, 11, result.diagnostics.clone().into_vec())
        .with_mechanics(&measured);
    let mech = report.mechanics.expect("el informe lleva mecánica");
    assert_eq!(mech.radial_volute.as_deref(), Some("doble"));
    let wrap = mech
        .volute_wrap
        .expect("la voluta doble lleva su envolvente");
    assert_eq!(wrap.unit, "rad");
    assert!((wrap.value - 165.0_f64.to_radians()).abs() < 1e-9);
}

#[test]
fn blade_loading_is_left_out_above_the_cylindrical_blade_range() {
    // Con nq > 40 la línea media 2D sobrestima la carga (2–3×): el informe
    // no publica ξeff ni ξal ahí, en vez de publicar un número engañoso.
    let input = DesignInput {
        q: parse_quantity("954 m3/h").unwrap(),
        h: parse_quantity("15 m").unwrap(),
        n: parse_quantity("1450 rpm").unwrap(),
        ..input()
    };
    let result = design(&input).unwrap();
    assert!(result.nq > hm_design::CYLINDRICAL_BLADE_MAX_NQ);
    let report = DesignReport::new(&input, &result, 11, Vec::new());
    let hydraulics = report.hydraulics.expect("hidráulica");
    assert!(hydraulics.blade_loading.is_none());
    assert!(hydraulics.blade_loading_allowable.is_none());
    assert!(hydraulics.inlet_deceleration.is_some());
}
