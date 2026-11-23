use std::collections::BTreeMap;

use hm_design::mechanics::{DEFAULT_SHAFT_SHEAR_STRESS, blade_thicknesses, shaft_and_hub};
use hm_design::{
    CYLINDRICAL_BLADE_MAX_NQ, DesignInput, DesignOptions, ImpellerKind, PFLEIDERER_VOLUTE_A,
    SlipModel, blade_blockage, design_with_options,
};
use hm_formula::Registry;
use hm_units::parse_quantity;

fn input() -> DesignInput {
    DesignInput {
        q: parse_quantity("120 m3/h").unwrap(),
        h: parse_quantity("45 m").unwrap(),
        n: parse_quantity("2900 rpm").unwrap(),
        rho: parse_quantity("998.2 kg/m3").unwrap(),
        eta_m: 0.96,
        npsha: None,
        nu: None,
    }
}

fn locked(model: SlipModel) -> DesignOptions {
    DesignOptions {
        slip_model: model,
        beta2_rad: Some(23.5_f64.to_radians()),
        blade_count: Some(7),
        ..DesignOptions::default()
    }
}

#[test]
fn default_model_matches_gulich() {
    let plain = design_with_options(&input(), &DesignOptions::default()).unwrap();
    let named = design_with_options(
        &input(),
        &DesignOptions {
            slip_model: SlipModel::GulichWiesner,
            ..DesignOptions::default()
        },
    )
    .unwrap();
    assert_eq!(plain.slip, named.slip);
    assert_eq!(plain.selection.beta2_deg, named.selection.beta2_deg);
    assert_eq!(plain.selection.blade_count, named.selection.blade_count);
}

#[test]
fn other_models_change_the_locked_triangle() {
    let gulich = design_with_options(&input(), &locked(SlipModel::GulichWiesner)).unwrap();
    let aungier = design_with_options(&input(), &locked(SlipModel::AungierWiesner)).unwrap();
    let backstrom = design_with_options(&input(), &locked(SlipModel::Backstrom)).unwrap();
    let pfleiderer = design_with_options(&input(), &locked(SlipModel::Pfleiderer)).unwrap();

    assert!(aungier.slip > gulich.slip);
    assert!(backstrom.slip > 0.0 && backstrom.slip < 1.0);
    assert!(pfleiderer.slip > 0.0 && pfleiderer.slip < 1.0);
    assert!((backstrom.slip - gulich.slip).abs() > 1e-3);
    assert!((pfleiderer.slip - gulich.slip).abs() > 1e-3);
    assert_eq!(aungier.selection.blade_count, 7);
    assert!((aungier.selection.beta2_deg - 23.5).abs() < 1e-9);
}

#[test]
fn pfleiderer_a_moves_slip() {
    let low = design_with_options(&input(), &locked(SlipModel::Pfleiderer)).unwrap();
    let written = design_with_options(
        &input(),
        &DesignOptions {
            pfleiderer_a: Some(PFLEIDERER_VOLUTE_A),
            ..locked(SlipModel::Pfleiderer)
        },
    )
    .unwrap();
    assert!((low.slip - written.slip).abs() < 1e-12);
    let high = design_with_options(
        &input(),
        &DesignOptions {
            pfleiderer_a: Some(0.85),
            ..locked(SlipModel::Pfleiderer)
        },
    )
    .unwrap();
    assert!(high.slip < low.slip);
}

#[test]
fn user_slip_is_the_typed_value() {
    let result = design_with_options(
        &input(),
        &DesignOptions {
            slip_user: Some(0.75),
            ..locked(SlipModel::User)
        },
    )
    .unwrap();
    assert!((result.slip - 0.75).abs() < 1e-12);
    let solved = design_with_options(
        &input(),
        &DesignOptions {
            slip_model: SlipModel::User,
            slip_user: Some(0.75),
            blade_count: Some(7),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    assert!((solved.slip - 0.75).abs() < 1e-12);
    assert!(solved.selection.beta2_deg.is_finite());
}

#[test]
fn missing_or_absurd_slip_is_rejected() {
    let missing = design_with_options(&input(), &locked(SlipModel::User)).unwrap_err();
    assert!(missing.to_string().contains("slip_user"), "{missing}");

    let huge = design_with_options(
        &input(),
        &DesignOptions {
            slip_model: SlipModel::User,
            slip_user: Some(1.2),
            ..DesignOptions::default()
        },
    )
    .unwrap_err();
    assert!(huge.to_string().contains("slip_user"), "{huge}");

    let experience = design_with_options(
        &input(),
        &DesignOptions {
            slip_model: SlipModel::Pfleiderer,
            pfleiderer_a: Some(2.0),
            ..DesignOptions::default()
        },
    )
    .unwrap_err();
    assert!(
        experience.to_string().contains("pfleiderer_a"),
        "{experience}"
    );
}

/// `design.slip_factor` en el ε pedido, la misma expresión v3 del radial.
fn published_gulich(beta2_deg: f64, blades: u32, eps: f64) -> f64 {
    let registry = Registry::all();
    let mut inputs = BTreeMap::new();
    inputs.insert(
        "beta2".to_string(),
        parse_quantity(&format!("{beta2_deg} deg")).unwrap(),
    );
    inputs.insert(
        "Z".to_string(),
        parse_quantity(&blades.to_string()).unwrap(),
    );
    inputs.insert("eps".to_string(), parse_quantity(&eps.to_string()).unwrap());
    registry
        .evaluate("design.slip_factor", &inputs)
        .unwrap()
        .value()
}

#[test]
fn mixed_flow_scales_the_radial_f1() {
    let radial = design_with_options(&input(), &locked(SlipModel::GulichWiesner)).unwrap();
    let mixed = design_with_options(
        &input(),
        &DesignOptions {
            mixed_flow: true,
            ..locked(SlipModel::GulichWiesner)
        },
    )
    .unwrap();
    let f1 = 1.02 + 1.2e-3 * (radial.nq - 50.0);
    assert!(f1 > 0.98, "nq {}", radial.nq);
    assert!(
        (mixed.slip - radial.slip * f1 / 0.98).abs() < 1e-6,
        "mixto {} radial {} f1 {f1}",
        mixed.slip,
        radial.slip
    );

    let aungier = design_with_options(&input(), &locked(SlipModel::AungierWiesner)).unwrap();
    let ignored = design_with_options(
        &input(),
        &DesignOptions {
            mixed_flow: true,
            ..locked(SlipModel::AungierWiesner)
        },
    )
    .unwrap();
    assert!((aungier.slip - ignored.slip).abs() < 1e-12);
}

#[test]
fn the_semi_axial_kind_uses_the_same_f1_as_mixed_flow() {
    let mixed = design_with_options(
        &input(),
        &DesignOptions {
            mixed_flow: true,
            ..locked(SlipModel::GulichWiesner)
        },
    )
    .unwrap();
    let semi = design_with_options(
        &input(),
        &DesignOptions {
            impeller: Some(ImpellerKind::SemiAxial),
            ..locked(SlipModel::GulichWiesner)
        },
    )
    .unwrap();
    assert_eq!(mixed.selection.impeller, ImpellerKind::SemiAxial);
    assert_eq!(semi.selection.impeller, ImpellerKind::SemiAxial);
    assert!((mixed.slip - semi.slip).abs() < 1e-12);
}

fn high_nq() -> DesignInput {
    DesignInput {
        q: parse_quantity("1500 m3/h").unwrap(),
        h: parse_quantity("15 m").unwrap(),
        n: parse_quantity("1450 rpm").unwrap(),
        ..input()
    }
}

#[test]
fn below_nq_40_both_spans_keep_the_mean_angle() {
    let result = design_with_options(&input(), &DesignOptions::default()).unwrap();
    assert!(result.nq <= CYLINDRICAL_BLADE_MAX_NQ);
    assert!(!result.outlet_hub.matched);
    assert!(!result.outlet_shroud.matched);
    let mean = result.selection.beta2_deg.to_radians();
    assert!((result.outlet_hub.beta_b - mean).abs() < 1e-12);
    assert!((result.outlet_shroud.beta_b - mean).abs() < 1e-12);
    let average = 0.5 * (result.outlet_hub.slip + result.outlet_shroud.slip);
    assert!(
        (result.slip - average).abs() < 1e-6,
        "el medio {} y las fibras {average}",
        result.slip
    );
}

#[test]
fn above_nq_40_the_spans_share_angular_momentum() {
    let result = design_with_options(&high_nq(), &DesignOptions::default()).unwrap();
    assert!(result.nq > CYLINDRICAL_BLADE_MAX_NQ);
    assert_eq!(result.selection.blade_count, 7);
    assert!(result.outlet_hub.matched, "cubo");
    assert!(result.outlet_shroud.matched, "tapa");
    let momentum = result.cu2.si * result.d2.si / 2.0;
    assert!((result.outlet_hub.angular_momentum - momentum).abs() < 1e-4);
    assert!((result.outlet_shroud.angular_momentum - momentum).abs() < 1e-4);
    assert!(
        (result.outlet_hub.beta_b - result.outlet_shroud.beta_b).abs() > 0.2_f64.to_radians(),
        "cubo {:.2}° tapa {:.2}°",
        result.outlet_hub.beta_b.to_degrees(),
        result.outlet_shroud.beta_b.to_degrees()
    );
    for span in [result.outlet_hub, result.outlet_shroud] {
        let beta_f = (result.cm2.si / (result.u2.si - span.cu)).atan();
        assert!((span.beta_f - beta_f).abs() < 1e-9);
        assert!(span.deviation > 0.0);
    }
    let note = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "HM-DES-024")
        .expect("HM-DES-024");
    assert!(note.message.contains("cubo"), "{}", note.message);
    assert!(note.message.contains("tapa"), "{}", note.message);
}

#[test]
fn a_locked_beta2_stays_on_both_spans() {
    let locked_beta = 25.0_f64.to_radians();
    let result = design_with_options(
        &high_nq(),
        &DesignOptions {
            beta2_rad: Some(locked_beta),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    assert!(!result.outlet_hub.matched);
    assert!(!result.outlet_shroud.matched);
    assert!((result.outlet_hub.beta_b - locked_beta).abs() < 1e-12);
    assert!((result.outlet_shroud.beta_b - locked_beta).abs() < 1e-12);
    assert!(
        (result.outlet_hub.angular_momentum - result.outlet_shroud.angular_momentum).abs() > 1e-4
    );
    let note = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "HM-DES-024")
        .expect("HM-DES-024");
    assert!(note.message.contains("fijado"), "{}", note.message);
}

#[test]
fn hub_and_shroud_average_when_the_limit_bites() {
    let result = design_with_options(
        &input(),
        &DesignOptions {
            c0: Some(2.0),
            j: Some(1.1),
            ..locked(SlipModel::GulichWiesner)
        },
    )
    .unwrap();
    let shroud = (result.d1.si / result.d2.si).clamp(0.0, 0.999);
    let (_, hub) = shaft_and_hub(
        result.torque.si * result.selection.margin,
        DEFAULT_SHAFT_SHEAR_STRESS,
    )
    .unwrap();
    let hub_eps = (hub / result.d2.si).clamp(0.0, 0.999);
    let beta = result.selection.beta2_deg;
    let blades = result.selection.blade_count;
    let shroud_slip = published_gulich(beta, blades, shroud);
    let average = 0.5 * (shroud_slip + published_gulich(beta, blades, hub_eps));
    assert!(
        (shroud_slip - average).abs() > 1e-4,
        "el ojo no pasa εLim: tapa {shroud_slip}, cubo {hub_eps}, promedio {average}"
    );
    assert!(
        (result.slip - average).abs() < 1e-6,
        "deslizamiento {} promedio {average}",
        result.slip
    );
}

#[test]
fn splitters_enter_aungier_as_corrected_blade_count() {
    let plain = design_with_options(&input(), &locked(SlipModel::AungierWiesner)).unwrap();
    let split = design_with_options(
        &input(),
        &DesignOptions {
            splitter_count: Some(7),
            splitter_length_ratio: Some(0.5),
            ..locked(SlipModel::AungierWiesner)
        },
    )
    .unwrap();
    assert!(split.slip > plain.slip);

    let missing_ratio = design_with_options(
        &input(),
        &DesignOptions {
            splitter_count: Some(7),
            slip_model: SlipModel::AungierWiesner,
            ..DesignOptions::default()
        },
    )
    .unwrap_err();
    assert!(
        missing_ratio.to_string().contains("splitter_length_ratio"),
        "{missing_ratio}"
    );

    let wrong_model = design_with_options(
        &input(),
        &DesignOptions {
            splitter_count: Some(7),
            splitter_length_ratio: Some(0.5),
            ..DesignOptions::default()
        },
    )
    .unwrap_err();
    assert!(
        wrong_model.to_string().contains("splitter_count"),
        "{wrong_model}"
    );
}

#[test]
fn wastewater_uses_the_center_of_each_band() {
    let two = design_with_options(
        &input(),
        &DesignOptions {
            blade_count: Some(2),
            ..locked(SlipModel::Wastewater)
        },
    )
    .unwrap();
    assert!((two.slip - 0.59).abs() < 1e-9);

    let fixed_angle = design_with_options(
        &input(),
        &DesignOptions {
            slip_model: SlipModel::Wastewater,
            beta2_rad: Some(23.5_f64.to_radians()),
            ..DesignOptions::default()
        },
    )
    .unwrap();
    assert_eq!(fixed_angle.selection.blade_count, 3);
    assert!((fixed_angle.slip - 0.71).abs() < 1e-9);

    let automatic = design_with_options(
        &input(),
        &DesignOptions {
            slip_model: SlipModel::Wastewater,
            ..DesignOptions::default()
        },
    )
    .unwrap();
    assert!((1..=3).contains(&automatic.selection.blade_count));

    let rejected = design_with_options(
        &input(),
        &DesignOptions {
            slip_model: SlipModel::Wastewater,
            blade_count: Some(4),
            ..DesignOptions::default()
        },
    )
    .unwrap_err();
    assert!(rejected.to_string().contains("blade_count"), "{rejected}");
}

#[test]
fn inducer_deviation_lowers_the_outlet_triangle() {
    let pitch = 0.5;
    let result = design_with_options(
        &input(),
        &DesignOptions {
            inducer_pitch_ratio: Some(pitch),
            ..locked(SlipModel::Inducer)
        },
    )
    .unwrap();
    let beta_b = result.selection.beta2_deg.to_radians();
    let delta_deg = (2.0 + (result.selection.beta2_deg - result.beta1b.to_degrees()) / 3.0)
        * pitch.powf(1.0 / 3.0);
    let beta_f = beta_b - delta_deg.to_radians();
    let (_, _, trailing) = blade_thicknesses(
        result.selection.blade_count,
        result.u2.si,
        result.nq,
        result.d2.si,
    )
    .unwrap();
    let tau = blade_blockage(result.selection.blade_count, trailing, result.d2.si, beta_b);
    let gamma = 1.0 + tau * result.selection.phi * (1.0 / beta_b.tan() - 1.0 / beta_f.tan());
    assert!(gamma < 1.0, "{gamma}");
    assert!(
        (result.slip - gamma).abs() < 1e-6,
        "deslizamiento {} γ {gamma}",
        result.slip
    );

    let missing = design_with_options(&input(), &locked(SlipModel::Inducer)).unwrap_err();
    assert!(
        missing.to_string().contains("inducer_pitch_ratio"),
        "{missing}"
    );
}
