use super::*;

fn explicit_step(args: Vec<&'static str>, claimed_targets: Vec<&'static str>) -> Step {
    Step::command(
        "fixture.explicit-selection",
        "explicit selection fixture",
        "cargo",
        args,
    )
    .with_evidence(EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        claimed_targets
            .into_iter()
            .map(|target| {
                LibtestSuite::new(
                    "fixture",
                    CargoTestTarget::IntegrationTest(target),
                    vec!["sentinel"],
                    1,
                )
            })
            .collect(),
    ))
}

#[test]
fn explicit_selection_rejects_a_selected_but_unclaimed_suite() {
    let inventory = fixture_inventory(vec![
        fixture_test("claimed", false),
        fixture_test("unclaimed", false),
    ]);
    let step = explicit_step(
        vec![
            "test",
            "-p",
            "fixture",
            "--features",
            "gated",
            "--test",
            "claimed",
            "--test",
            "unclaimed",
        ],
        vec!["claimed"],
    );

    let errors = validate_catalog(&inventory, &[step]);
    let mismatch = errors
        .iter()
        .find(|error| error.contains("explicit Cargo target selection"))
        .expect("selected-but-unclaimed suite must fail exact identity validation");
    assert!(mismatch.contains("unclaimed targets"));
    assert!(mismatch.contains("unclaimed"));
    assert!(mismatch.contains("non-selected claims []"));
}

#[test]
fn explicit_selection_rejects_a_claimed_but_unselected_suite() {
    let inventory = fixture_inventory(vec![
        fixture_test("selected", false),
        fixture_test("unselected", false),
    ]);
    let step = explicit_step(
        vec![
            "test",
            "-p",
            "fixture",
            "--features",
            "gated",
            "--test",
            "selected",
        ],
        vec!["selected", "unselected"],
    );

    let errors = validate_catalog(&inventory, &[step]);
    let mismatch = errors
        .iter()
        .find(|error| error.contains("explicit Cargo target selection"))
        .expect("claimed-but-unselected suite must fail exact identity validation");
    assert!(mismatch.contains("unclaimed targets []"));
    assert!(mismatch.contains("non-selected claims"));
    assert!(mismatch.contains("unselected"));
}
