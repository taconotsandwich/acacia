use super::*;
use crate::step_catalog::tests::{fixture_inventory, fixture_test};
use crate::verify::evidence::{LibtestSelection, LibtestSuite};

#[path = "explicit_selection.rs"]
mod explicit_selection;

fn libtest_fixture_step(args: Vec<&'static str>, target: &'static str, package_wide: bool) -> Step {
    Step::command("fixture.step", "fixture", "cargo", args).with_evidence(EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false).with_package_wide(package_wide),
        vec![LibtestSuite::new(
            "fixture",
            CargoTestTarget::IntegrationTest(target),
        )],
    ))
}

#[test]
fn handwritten_catalog_validation_skips_generated_breadth_steps() {
    let inventory = fixture_inventory(vec![fixture_test("gated_test", false)]);
    let mut step = libtest_fixture_step(
        vec!["test", "-p", "fixture", "--test", "gated_test"],
        "gated_test",
        false,
    );
    step.id = crate::verify::StepId::new("breadth.fixture");

    assert!(!validate_catalog(&inventory, &[step.clone()]).is_empty());
    assert!(validate_handwritten_catalog(&inventory, &[step]).is_empty());
}

#[test]
fn inventory_reports_every_omitted_package_wide_target() {
    let inventory = fixture_inventory(vec![
        fixture_test("claimed", false),
        fixture_test("omitted_a", false),
        fixture_test("omitted_b", false),
    ]);
    let step = libtest_fixture_step(
        vec!["test", "-p", "fixture", "--features", "gated"],
        "claimed",
        true,
    );
    let errors = validate_catalog(&inventory, &[step]);
    let coverage = errors
        .iter()
        .find(|error| error.contains("uncovered targets"))
        .expect("package-wide omission error");
    assert!(coverage.contains("omitted_a"));
    assert!(coverage.contains("omitted_b"));
}
