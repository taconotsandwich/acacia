use super::*;
use crate::cargo_target::CargoTestTarget;
use crate::verify::{EvidencePolicy, LibtestSelection, LibtestSuite};

fn breadth_step(id: &'static str, package: &'static str) -> Step {
    Step::command(
        id,
        "breadth fixture",
        "cargo",
        vec!["test", "-p", package, "--lib"],
    )
    .with_evidence(EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(package, CargoTestTarget::Lib)],
    ))
    .requiring_host(HostPlatform::MacOsAarch64)
}

#[test]
fn breadth_steps_are_mac_scoped_and_package_bound() {
    let packages = BTreeSet::from(["acacia-core".to_owned(), "acacia-render".to_owned()]);
    let valid = breadth_step("breadth.acacia-core", "acacia-core");
    let active = validate_breadth_steps(&packages, &[valid]).unwrap();
    assert_eq!(active, BTreeSet::from(["acacia-core".to_owned()]));

    let mismatched = breadth_step("breadth.acacia-render", "acacia-core");
    let error = validate_breadth_steps(&packages, &[mismatched]).unwrap_err();
    assert!(error.contains("breadth.acacia-core"), "{error}");

    let non_breadth = breadth_step("breadth.acacia-pkg", "acacia-pkg");
    let error = validate_breadth_steps(&packages, &[non_breadth]).unwrap_err();
    assert!(error.contains("not a breadth package"), "{error}");

    let mut wrong_host = breadth_step("breadth.acacia-core", "acacia-core");
    wrong_host.kind = StepKind::Command;
    let error = validate_breadth_steps(&packages, &[wrong_host]).unwrap_err();
    assert!(error.contains("Apple Silicon macOS"), "{error}");
}

#[test]
fn every_breadth_package_must_be_executed() {
    let packages = BTreeSet::from(["acacia-core".to_owned(), "acacia-pkg".to_owned()]);
    let partial = breadth_step("breadth.acacia-core", "acacia-core");
    let error = validate(&packages, &[partial]).unwrap_err();
    assert!(error.contains("missing=[\"acacia-pkg\"]"), "{error}");

    let complete = [
        breadth_step("breadth.acacia-core", "acacia-core"),
        breadth_step("breadth.acacia-pkg.full", "acacia-pkg"),
    ];
    validate(&packages, &complete).unwrap();
}
