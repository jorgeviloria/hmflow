use hm_design::ImpellerKind;
use hm_design::geometry::BladeAbscissa;
use hm_engine::{
    CaseField, DensitySource, Entered, FluidKind, Intake, MANUAL_PARAMS, PARAM_SPECS,
    case_from_project,
};
use hm_project::{Param, Project, PumpType, Suction};

fn project() -> Project {
    Project::new("demo", PumpType::EndSuction)
}

fn manual(value: &str) -> Param {
    Param::Manual {
        value: value.to_string(),
    }
}

fn set(project: &mut Project, name: &str, value: &str) {
    project.params.insert(name.to_string(), manual(value));
}

#[test]
fn case_from_project_reads_every_manual_option() {
    let mut project = project();
    for (name, value) in [
        ("psi", "1.1"),
        ("phi", "0.06"),
        ("beta2", "20 deg"),
        ("blade_count", "7"),
        ("c0", "3.5 m/s"),
        ("cm0", "3.2 m/s"),
        ("A", "4.5"),
        ("J", "1.02"),
        ("margin", "1.15"),
        ("k3", "1.08"),
        ("volute_c", "0.06"),
        ("k_eff", "1.12"),
        ("eta_v_fixed", "0.95"),
        ("balance_holes", "1"),
        ("volute_ratio", "0.7"),
        ("impeller_roughness", "0.00005 m"),
        ("volute_channels", "2"),
        ("volute_wrap_deg", "150 deg"),
        ("incidence_deg", "3 deg"),
        ("beta_bow1_hub_deg", "5 deg"),
        ("beta_bow2_hub_deg", "-3 deg"),
        ("beta_bow1_shroud_deg", "4 deg"),
        ("beta_bow2_shroud_deg", "2 deg"),
        ("beta_hold1", "0.08"),
        ("beta_hold2", "0.05"),
        ("blade_thickness_hub", "8 mm"),
        ("blade_thickness_shroud", "6 mm"),
        ("draft_angle_deg", "1 deg"),
        ("outlet_hub_radius", "95 mm"),
    ] {
        set(&mut project, name, value);
    }

    let case = case_from_project(&project).unwrap();
    for (name, expected) in [
        ("psi", 1.1),
        ("phi", 0.06),
        ("beta2", 20.0),
        ("blade_count", 7.0),
        ("c0", 3.5),
        ("cm0", 3.2),
        ("A", 4.5),
        ("J", 1.02),
        ("margin", 1.15),
        ("k3", 1.08),
        ("volute_c", 0.06),
        ("k_eff", 1.12),
        ("eta_v_fixed", 0.95),
        ("balance_holes", 1.0),
        ("volute_ratio", 0.7),
        ("impeller_roughness", 0.00005),
        ("volute_channels", 2.0),
        ("volute_wrap_deg", 150.0),
        ("incidence_deg", 3.0),
        ("beta_bow1_hub_deg", 5.0),
        ("beta_bow2_hub_deg", -3.0),
        ("beta_bow1_shroud_deg", 4.0),
        ("beta_bow2_shroud_deg", 2.0),
        ("beta_hold1", 0.08),
        ("beta_hold2", 0.05),
        ("blade_thickness_hub", 0.008),
        ("blade_thickness_shroud", 0.006),
        ("draft_angle_deg", 1.0),
        ("outlet_hub_radius", 0.095),
    ] {
        let param = MANUAL_PARAMS
            .iter()
            .find(|param| param.name == name)
            .unwrap_or_else(|| panic!("falta {name} en MANUAL_PARAMS"));
        let actual =
            (param.get)(&case.design).unwrap_or_else(|| panic!("{name} no se leyó del proyecto"));
        assert!(
            (actual - expected).abs() < 1e-12,
            "{name}: {actual} frente a {expected}"
        );
    }
}

#[test]
fn the_beta_abscissa_is_read_from_design_and_rejects_unknown_tokens() {
    let mut project = project();
    assert_eq!(
        case_from_project(&project).unwrap().design.beta_abscissa,
        None
    );
    for (token, expected) in [
        ("radius", BladeAbscissa::Radius),
        ("arc", BladeAbscissa::Arc),
        ("conformal", BladeAbscissa::Conformal),
    ] {
        project.design.beta_abscissa = token.to_string();
        assert_eq!(
            case_from_project(&project).unwrap().design.beta_abscissa,
            Some(expected),
            "{token}"
        );
    }
    project.design.beta_abscissa = "spiral".to_string();
    let error = case_from_project(&project).unwrap_err();
    assert_eq!(error.field(), Some(CaseField::Param("beta_abscissa")));
    assert_eq!(error.code(), Some("HM-PROJ-033"));
}

#[test]
fn the_impeller_kind_is_read_from_design() {
    let mut project = project();
    assert_eq!(
        case_from_project(&project).unwrap().design.impeller_kind(),
        ImpellerKind::Radial
    );
    project.design.impeller = "semi_axial".to_string();
    assert_eq!(
        case_from_project(&project).unwrap().design.impeller_kind(),
        ImpellerKind::SemiAxial
    );
    project.design.impeller = "axial".to_string();
    let error = case_from_project(&project).unwrap_err();
    assert_eq!(error.field(), Some(CaseField::Param("impeller")));
    assert_eq!(error.code(), Some("HM-PROJ-034"));
}

#[test]
fn zero_means_no_data_for_every_option_and_balance_holes_is_strict() {
    let mut project = project();
    for param in MANUAL_PARAMS.iter().filter(|param| param.zero_is_none()) {
        let value = if param.unit == "1" {
            "0".to_string()
        } else {
            format!("0 {}", param.unit)
        };
        set(&mut project, param.name, &value);
    }

    let case = case_from_project(&project).unwrap();
    for param in MANUAL_PARAMS.iter().filter(|param| param.zero_is_none()) {
        assert_eq!(
            (param.get)(&case.design),
            None,
            "{} debería quedar sin dato",
            param.name
        );
    }

    let mut holes = project.clone();
    set(&mut holes, "balance_holes", "2");
    let error = case_from_project(&holes).unwrap_err();
    assert_eq!(error.field(), Some(CaseField::Param("balance_holes")));

    let mut blades = project;
    set(&mut blades, "blade_count", "0");
    assert!(case_from_project(&blades).is_err());
}

#[test]
fn override_is_rejected_with_its_code() {
    let mut project = project();
    project.params.insert(
        "psi".to_string(),
        Param::Override {
            expr: "0.5".to_string(),
            author: "test".to_string(),
            date: "2026-11-03".to_string(),
            reason: "golden".to_string(),
        },
    );

    let error = case_from_project(&project).unwrap_err();
    assert_eq!(error.field(), Some(CaseField::Param("psi")));
    assert_eq!(error.code(), Some("HM-PROJ-019"));
}

#[test]
fn entered_keeps_the_text_the_user_wrote() {
    let entered = Entered::parse("1060 gpm").unwrap();

    assert_eq!(entered.text, "1060 gpm");
    assert!((entered.quantity.value() - 1060.0).abs() < 1e-12);
}

#[test]
fn entered_quantity_comes_from_its_text() {
    let entered = Entered::parse("1000 mm").unwrap();

    assert!((entered.quantity.si - 1.0).abs() < 1e-12);
}

#[test]
fn water_density_follows_temperature_when_rho_is_missing() {
    let mut project = project();
    project.operating.temperature = "80 degC".to_string();

    let case = case_from_project(&project).unwrap();
    assert!(matches!(
        case.fluid.density.source,
        DensitySource::WaterAtTemperature
    ));
    assert!((case.fluid.density.value.value() - 971.8).abs() < 0.1);
}

#[test]
fn explicit_density_is_kept_and_marked_explicit() {
    let mut project = project();
    set(&mut project, "rho", "1000 kg/m3");

    let case = case_from_project(&project).unwrap();
    match &case.fluid.density.source {
        DensitySource::Explicit { text } => assert_eq!(text, "1000 kg/m3"),
        other => panic!("se esperaba densidad explícita, llegó {other:?}"),
    }
    assert!((case.fluid.density.value.value() - 1000.0).abs() < 1e-12);
}

#[test]
fn installation_keeps_empty_fields_distinct_from_zero() {
    let mut project = project();
    project.suction = Some(Suction {
        pressure: "1 atm".to_string(),
        height: String::new(),
        losses: String::new(),
        vapor_pressure: String::new(),
    });

    let case = case_from_project(&project).unwrap();
    match case.intake {
        Intake::Installation {
            pressure,
            height,
            losses,
            vapor_pressure,
        } => {
            assert_eq!(pressure.text, "1 atm");
            assert!(height.is_none());
            assert!(losses.is_none());
            assert!(vapor_pressure.is_none());
        }
        other => panic!("se esperaba instalación, llegó {other:?}"),
    }
}

#[test]
fn legacy_method_is_not_rejected_by_case_from_project() {
    let mut project = project();
    project.design.method = "end_suction_v0.8".to_string();

    assert!(case_from_project(&project).is_ok());
}

#[test]
fn non_water_fluid_without_rho_falls_back_to_the_default_density() {
    let mut project = project();
    project.operating.fluid = "oil".to_string();

    let case = case_from_project(&project).unwrap();
    assert_eq!(case.fluid.kind, FluidKind::Custom("oil".to_string()));
    assert!(matches!(case.fluid.density.source, DensitySource::Fallback));
    assert!((case.fluid.density.value.value() - 998.2).abs() < 1e-12);
}

#[test]
fn manual_params_match_param_specs() {
    for param in MANUAL_PARAMS {
        let spec = PARAM_SPECS
            .iter()
            .find(|spec| spec.name == param.name)
            .unwrap_or_else(|| panic!("{} no está en PARAM_SPECS", param.name));
        assert_eq!(spec.unit, param.unit, "{}", param.name);
    }

    let exceptions = ["rho", "eta_m", "mm"];
    for spec in PARAM_SPECS {
        if spec.formula.is_none() && !exceptions.contains(&spec.name) {
            assert!(
                MANUAL_PARAMS.iter().any(|param| param.name == spec.name),
                "{} es manual y no está en MANUAL_PARAMS",
                spec.name
            );
        }
    }

    let incidence = MANUAL_PARAMS
        .iter()
        .find(|param| param.name == "incidence_deg")
        .unwrap();
    assert!(!incidence.zero_is_none());
}

#[test]
fn available_npsha_keeps_its_text() {
    let mut project = project();
    project.operating.npsha = "10 m".to_string();

    let case = case_from_project(&project).unwrap();
    match case.intake {
        Intake::Available(entered) => {
            assert_eq!(entered.text, "10 m");
            assert!((entered.quantity.si - 10.0).abs() < 1e-12);
        }
        other => panic!("se esperaba NPSHa disponible, llegó {other:?}"),
    }
}

#[test]
fn an_angle_without_a_unit_is_rejected_instead_of_read_as_radians() {
    for name in ["beta2", "volute_wrap_deg", "incidence_deg"] {
        let mut project = project();
        set(&mut project, name, "20");

        let error = case_from_project(&project).unwrap_err();
        assert_eq!(
            error.field(),
            Some(CaseField::Param(match name {
                "beta2" => "beta2",
                "volute_wrap_deg" => "volute_wrap_deg",
                _ => "incidence_deg",
            }))
        );
        assert_eq!(error.code(), Some("HM-PROJ-020"), "{name}");
    }
}

#[test]
fn an_angle_in_radians_or_degrees_is_accepted() {
    let mut project = project();
    set(&mut project, "beta2", "0.3490658503988659 rad");
    set(&mut project, "incidence_deg", "3 deg");

    let case = case_from_project(&project).unwrap();
    assert!((case.design.beta2_rad.unwrap().to_degrees() - 20.0).abs() < 1e-9);
    assert!((case.design.incidence_deg.unwrap() - 3.0).abs() < 1e-9);
}

#[test]
fn water_without_a_temperature_says_it_used_the_default() {
    let mut project = project();
    project.operating.temperature = String::new();

    let case = case_from_project(&project).unwrap();

    assert!(case.fluid.temperature.is_none());
    assert!(matches!(
        case.fluid.density.source,
        DensitySource::WaterAtDefaultTemperature
    ));
    assert!((case.fluid.density.value.value() - 998.2).abs() < 0.1);
}

#[test]
fn water_outside_the_density_correlation_falls_back_and_says_so() {
    let mut project = project();
    project.operating.temperature = "200 degC".to_string();

    let case = case_from_project(&project).unwrap();
    assert!(matches!(case.fluid.density.source, DensitySource::Fallback));
    assert!((case.fluid.density.value.value() - 998.2).abs() < 1e-12);
    assert!(case.fluid.temperature.is_some());
}

#[test]
fn npsha_in_operating_and_in_suction_is_an_error() {
    let mut project = project();
    project.operating.npsha = "6 m".to_string();
    project.suction = Some(Suction {
        pressure: "1 atm".to_string(),
        height: String::new(),
        losses: String::new(),
        vapor_pressure: String::new(),
    });

    let error = case_from_project(&project).unwrap_err();
    assert_eq!(error.field(), Some(CaseField::Npsha));
    assert_eq!(error.code(), Some("HM-PROJ-028"));
}

#[test]
fn a_bad_suction_value_names_which_one() {
    for (field, expected) in [
        ("pressure", "pressure"),
        ("height", "height"),
        ("losses", "losses"),
        ("vapor_pressure", "vapor_pressure"),
    ] {
        let mut suction = Suction {
            pressure: "1 atm".to_string(),
            height: String::new(),
            losses: String::new(),
            vapor_pressure: String::new(),
        };
        match field {
            "pressure" => suction.pressure = "abc".to_string(),
            "height" => suction.height = "abc".to_string(),
            "losses" => suction.losses = "abc".to_string(),
            _ => suction.vapor_pressure = "abc".to_string(),
        }
        let mut project = project();
        project.suction = Some(suction);

        let error = case_from_project(&project).unwrap_err();
        assert_eq!(error.field(), Some(CaseField::Suction));
        assert_eq!(error.code(), Some("HM-PROJ-027"));
        assert!(error.to_string().contains(expected), "{field}: {error}");
    }
}

#[test]
fn angles_in_degrees_keep_the_number_that_was_written() {
    let mut project = project();
    set(&mut project, "volute_wrap_deg", "120.975462 deg");
    set(&mut project, "beta2", "20.3 deg");

    let case = case_from_project(&project).unwrap();
    // Sin viaje a radianes y de vuelta: igual bit a bit.
    assert_eq!(case.design.volute_wrap_deg, Some(120.975462));
    assert_eq!(
        case.design.beta2_rad,
        Some(hm_units::parse_quantity("20.3 deg").unwrap().si)
    );
}

#[test]
fn balance_holes_must_be_zero_or_one_even_when_written_as_text() {
    let mut project = project();
    set(&mut project, "balance_holes", "true");

    let error = case_from_project(&project).unwrap_err();
    assert_eq!(error.field(), Some(CaseField::Param("balance_holes")));
    assert_eq!(error.code(), Some("HM-PROJ-020"));
    assert!(error.to_string().contains("0 o 1"), "{error}");
}

#[test]
fn counts_outside_one_to_one_hundred_are_rejected() {
    for value in ["101", "2.5", "-1"] {
        let mut project = project();
        set(&mut project, "volute_channels", value);

        let error = case_from_project(&project).unwrap_err();
        assert_eq!(
            error.field(),
            Some(CaseField::Param("volute_channels")),
            "{value}"
        );
    }
}

#[test]
fn a_non_positive_viscosity_is_a_case_error_with_its_code() {
    for text in ["-1 cSt", "0 cSt", "0 cP", "-5 cP"] {
        let mut project = project();
        project.operating.viscosity = text.to_string();

        let error = case_from_project(&project).unwrap_err();
        assert_eq!(error.field(), Some(CaseField::Viscosity), "{text}");
        assert_eq!(error.code(), Some("HM-PROJ-026"), "{text}");
        assert!(
            error.diagnostic().unwrap().message.contains("positiva"),
            "{text}"
        );
    }
}

#[test]
fn balance_holes_with_a_unit_is_not_a_flag() {
    for text in ["1 m", "1000 mm", "1 kg"] {
        let mut project = project();
        set(&mut project, "balance_holes", text);

        let error = case_from_project(&project).unwrap_err();
        assert_eq!(
            error.field(),
            Some(CaseField::Param("balance_holes")),
            "{text}"
        );
        assert_eq!(error.code(), Some("HM-PROJ-020"), "{text}");
    }
}

#[test]
fn a_bare_zero_angle_needs_no_unit() {
    let mut project = project();
    set(&mut project, "volute_wrap_deg", "0");
    set(&mut project, "incidence_deg", "0");

    let case = case_from_project(&project).unwrap();
    // 0 es «sin dato» para la envolvente y 0° válido para la incidencia.
    assert_eq!(case.design.volute_wrap_deg, None);
    assert_eq!(case.design.incidence_deg, Some(0.0));

    // Cualquier otro número sin unidad sigue rechazado.
    set(&mut project, "volute_wrap_deg", "150");
    assert!(case_from_project(&project).is_err());
}

#[test]
fn an_angle_with_the_wrong_unit_says_deg() {
    for name in ["beta2", "volute_wrap_deg", "incidence_deg"] {
        let mut project = project();
        set(&mut project, name, "20 m");

        let error = case_from_project(&project).unwrap_err();
        assert_eq!(error.code(), Some("HM-PROJ-020"), "{name}");
        assert!(
            error
                .diagnostic()
                .unwrap()
                .message
                .ends_with("debe ser deg"),
            "{name}: {error}"
        );
    }
}

#[test]
fn inlet_criteria_round_trip_and_an_old_project_omits_them() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hm-project/tests/fixtures/end_suction_v0.10.hmf");
    let old = Project::load(&path).unwrap();
    for name in ["radial_inlet", "nss", "cm_ratio"] {
        assert!(!old.params.contains_key(name), "{name}");
    }
    assert!(!hm_engine::audit(&old).has_errors());

    let mut project = project();
    set(&mut project, "nss", "180");
    set(&mut project, "cm_ratio", "0.8");
    set(&mut project, "radial_inlet", "1");
    let case = case_from_project(&project).unwrap();
    assert!((case.design.suction_specific_speed.unwrap() - 180.0).abs() < 1e-9);
    assert!((case.design.meridional_ratio.unwrap() - 0.8).abs() < 1e-9);
    assert!(case.design.radial_inlet);

    let plain = case_from_project(&self::project()).unwrap();
    assert_eq!(plain.design.suction_specific_speed, None);
    assert_eq!(plain.design.meridional_ratio, None);
    assert!(!plain.design.radial_inlet);
}

#[test]
fn bow_params_reach_the_design_options() {
    let mut project = project();
    set(&mut project, "beta_bow1_deg", "6 deg");
    set(&mut project, "beta_bow2_deg", "-4 deg");

    let case = case_from_project(&project).unwrap();
    assert!((case.design.beta_bow1_deg.unwrap() - 6.0).abs() < 1e-9);
    assert!((case.design.beta_bow2_deg.unwrap() + 4.0).abs() < 1e-9);

    let plain = case_from_project(&self::project()).unwrap();
    assert_eq!(plain.design.beta_bow1_deg, None);
    assert_eq!(plain.design.beta_bow2_deg, None);
}

#[test]
fn bow_with_a_wrong_unit_names_its_parameter() {
    for (name, text) in [
        ("beta_bow1_deg", "5 kg"),
        ("beta_bow2_deg", "5 kg"),
        ("beta_bow1_deg", "5"),
    ] {
        let mut project = project();
        set(&mut project, name, text);
        let error = case_from_project(&project).unwrap_err();
        let expected = if name == "beta_bow1_deg" {
            "beta_bow1_deg"
        } else {
            "beta_bow2_deg"
        };
        assert_eq!(
            error.field(),
            Some(CaseField::Param(expected)),
            "{name} {text}"
        );
    }
}

#[test]
fn a_project_without_bow_loads_and_saves_without_the_field() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hm-project/tests/fixtures/end_suction_v0.10.hmf");
    let project = Project::load(&path).unwrap();
    assert!(!project.params.contains_key("beta_bow1_deg"));
    let text = project.to_toml().unwrap();
    assert!(!text.contains("beta_bow"));
    // Y sigue auditándose sin el parámetro: es opcional.
    assert!(!hm_engine::audit(&project).has_errors());
}

#[test]
fn design_edits_show_only_a_set_bow() {
    let mut project = project();
    let edits = hm_engine::design_edits(&project);
    assert_eq!(
        (edits.beta_bow1.as_str(), edits.beta_bow2.as_str()),
        ("", "")
    );
    set(&mut project, "beta_bow1_deg", "6 deg");
    let edits = hm_engine::design_edits(&project);
    assert_eq!(edits.beta_bow1, "6 deg");
    assert_eq!(edits.beta_bow2, "");
}

#[test]
fn the_blade_handles_are_shown_written_and_read_back() {
    let mut project = project();
    let empty = hm_engine::design_edits(&project);
    for text in [
        &empty.beta_bow1_hub,
        &empty.beta_bow2_hub,
        &empty.beta_bow1_shroud,
        &empty.beta_bow2_shroud,
        &empty.beta_hold1,
        &empty.beta_hold2,
        &empty.thickness_hub,
        &empty.thickness_shroud,
        &empty.draft_angle,
        &empty.outlet_hub_radius,
    ] {
        assert!(text.is_empty());
    }

    for (name, value) in [
        ("beta_bow1_hub_deg", "5 deg"),
        ("beta_bow2_hub_deg", "-3 deg"),
        ("beta_bow1_shroud_deg", "4 deg"),
        ("beta_bow2_shroud_deg", "2 deg"),
        ("beta_hold1", "0.08"),
        ("beta_hold2", "0.05"),
        ("blade_thickness_hub", "8 mm"),
        ("blade_thickness_shroud", "6 mm"),
        ("draft_angle_deg", "1 deg"),
        ("outlet_hub_radius", "95 mm"),
    ] {
        set(&mut project, name, value);
    }
    let edits = hm_engine::design_edits(&project);
    assert_eq!(edits.beta_bow1_hub, "5 deg");
    assert_eq!(edits.beta_bow2_shroud, "2 deg");
    assert_eq!(edits.beta_hold1, "0.08");
    assert_eq!(edits.thickness_hub, "8 mm");
    assert_eq!(edits.draft_angle, "1 deg");
    assert_eq!(edits.outlet_hub_radius, "95 mm");

    let options = hm_engine::edited_options(Some(&project), &edits).unwrap();
    assert_eq!(options.beta_bow1_hub_deg, Some(5.0));
    assert_eq!(options.beta_bow2_hub_deg, Some(-3.0));
    assert_eq!(options.beta_bow1_shroud_deg, Some(4.0));
    assert_eq!(options.beta_bow2_shroud_deg, Some(2.0));
    assert_eq!(options.beta_hold1, Some(0.08));
    assert_eq!(options.beta_hold2, Some(0.05));
    assert_eq!(options.blade_thickness_hub, Some(0.008));
    assert_eq!(options.blade_thickness_shroud, Some(0.006));
    assert_eq!(options.draft_angle_deg, Some(1.0));
    assert_eq!(options.outlet_hub_radius, Some(0.095));
}

#[test]
fn the_beta_abscissa_is_shown_and_written_from_the_window() {
    let mut project = project();
    assert_eq!(hm_engine::design_edits(&project).beta_abscissa, "");
    project.design.beta_abscissa = "conformal".to_string();
    let mut edits = hm_engine::design_edits(&project);
    assert_eq!(edits.beta_abscissa, "conformal");
    let options = hm_engine::edited_options(Some(&project), &edits).unwrap();
    assert_eq!(options.beta_abscissa, Some(BladeAbscissa::Conformal));

    edits.beta_abscissa.clear();
    let options = hm_engine::edited_options(Some(&project), &edits).unwrap();
    assert_eq!(options.beta_abscissa, None);
}

#[test]
fn the_impeller_kind_is_shown_and_written_from_the_window() {
    let mut project = project();
    assert_eq!(hm_engine::design_edits(&project).impeller, "");
    project.design.impeller = "semi_axial".to_string();
    let mut edits = hm_engine::design_edits(&project);
    assert_eq!(edits.impeller, "semi_axial");
    let options = hm_engine::edited_options(Some(&project), &edits).unwrap();
    assert_eq!(options.impeller_kind(), ImpellerKind::SemiAxial);

    edits.impeller = "radial".to_string();
    let options = hm_engine::edited_options(Some(&project), &edits).unwrap();
    assert_eq!(options.impeller_kind(), ImpellerKind::Radial);
}

#[test]
fn a_written_zero_in_a_blade_handle_is_a_value_not_an_absence() {
    let mut project = project();
    set(&mut project, "beta_bow1_hub_deg", "0 deg");
    set(&mut project, "draft_angle_deg", "0 deg");

    let case = case_from_project(&project).unwrap();
    assert_eq!(case.design.beta_bow1_hub_deg, Some(0.0));
    assert_eq!(case.design.draft_angle_deg, Some(0.0));
    assert_eq!(case.design.beta_bow2_hub_deg, None);

    let edits = hm_engine::design_edits(&project);
    assert_eq!(edits.beta_bow1_hub, "0 deg");
    assert_eq!(edits.beta_bow2_hub, "");
    assert_eq!(edits.draft_angle, "0 deg");
}

#[test]
fn a_locked_beta2_is_a_decision_of_the_window() {
    let mut project = project();
    set(&mut project, "beta2", "20 deg");
    // Un beta2 en `manual` es lo que eligió el motor: la caja va vacía.
    assert_eq!(hm_engine::design_edits(&project).beta2, "");

    let mut edits = hm_engine::design_edits(&project);
    edits.beta2 = "24 deg".to_string();
    let options = hm_engine::edited_options(Some(&project), &edits).unwrap();
    assert!((options.beta2_rad.unwrap().to_degrees() - 24.0).abs() < 1e-9);

    // Lo escrito queda fijado y la ventana lo vuelve a mostrar.
    let mut locked = project.clone();
    locked.params.insert(
        "beta2".to_string(),
        Param::Locked {
            value: "24 deg".to_string(),
        },
    );
    assert_eq!(hm_engine::design_edits(&locked).beta2, "24 deg");

    // Vaciar la caja quita el fijado.
    let mut cleared = hm_engine::design_edits(&locked);
    cleared.beta2 = String::new();
    let options = hm_engine::edited_options(Some(&locked), &cleared).unwrap();
    assert_eq!(options.beta2_rad, None);
}
