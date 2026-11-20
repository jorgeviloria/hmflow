use hm_design::{
    DesignInput, DesignOptions, PFLEIDERER_VOLUTE_A, SlipModel, design_with_options,
};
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
