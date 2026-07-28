use super::*;
use crate::verify::{CargoTestTarget, EvidencePolicy, LibtestSelection, LibtestSuite};

fn breadth_step(id: &'static str, package: &'static str) -> Step {
    Step::command(
        id,
        "breadth fixture",
        "cargo",
        vec!["test", "-p", package, "--lib"],
    )
    .with_evidence(EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            package,
            CargoTestTarget::Lib,
            vec!["sentinel"],
            1,
        )],
    ))
    .requiring_host(HostPlatform::MacOsAarch64)
}

#[test]
fn breadth_steps_are_mac_scoped_and_batch_bound() {
    let assignments = BTreeMap::from([
        ("acacia-core".to_owned(), CoverageBatch::E9),
        ("acacia-render".to_owned(), CoverageBatch::E10),
    ]);
    let valid = breadth_step("breadth.e9.acacia-core", "acacia-core");
    let active = validate_breadth_steps(&assignments, &[valid]).unwrap();
    assert_eq!(
        active[&CoverageBatch::E9],
        BTreeSet::from(["acacia-core".to_owned()])
    );

    let wrong_batch = breadth_step("breadth.e10.acacia-core", "acacia-core");
    let error = validate_breadth_steps(&assignments, &[wrong_batch]).unwrap_err();
    assert!(error.contains("assigned to E9"), "{error}");

    let mut wrong_host = breadth_step("breadth.e9.acacia-core", "acacia-core");
    wrong_host.kind = StepKind::Command;
    let error = validate_breadth_steps(&assignments, &[wrong_host]).unwrap_err();
    assert!(error.contains("Apple Silicon macOS"), "{error}");
}

#[test]
fn activated_batch_requires_every_package_and_only_reviewed_incompletes() {
    let assignments = BTreeMap::from([
        ("acacia-core".to_owned(), CoverageBatch::E9),
        ("acacia-pkg".to_owned(), CoverageBatch::E9),
    ]);
    let incomplete = BTreeMap::from([(
        "acacia-pkg:bench:resolver_cycles".to_owned(),
        DeferredTargetClass::Bench,
    )]);
    let partial = BTreeMap::from([(
        CoverageBatch::E9,
        BTreeSet::from(["acacia-core".to_owned()]),
    )]);
    let error =
        validate_active_batches(&assignments, &incomplete, &incomplete, &partial).unwrap_err();
    assert!(
        error.contains("does not execute every assigned package"),
        "{error}"
    );

    let active = BTreeMap::from([(
        CoverageBatch::E9,
        BTreeSet::from(["acacia-core".to_owned(), "acacia-pkg".to_owned()]),
    )]);
    let mut unreviewed = incomplete.clone();
    unreviewed.insert("acacia-core:lib".to_owned(), DeferredTargetClass::Library);
    let error =
        validate_active_batches(&assignments, &unreviewed, &incomplete, &active).unwrap_err();
    assert!(error.contains("unreviewed omissions"), "{error}");
    validate_active_batches(&assignments, &incomplete, &incomplete, &active).unwrap();
}

#[test]
fn incomplete_registry_binds_the_live_rationale() {
    let assignments = BTreeMap::from([("acacia-pkg".to_owned(), CoverageBatch::E9)]);
    let target = "acacia-pkg:bench:resolver_cycles".to_owned();
    let deferred = BTreeMap::from([(target.clone(), DeferredTargetClass::Bench)]);
    let incomplete = deferred.clone();
    let error = validate_incomplete_registry(
        &assignments,
        &deferred,
        &incomplete,
        "acacia-pkg:bench:resolver_cycles\tlive rationale",
        "acacia-pkg:bench:resolver_cycles\tdifferent rationale",
    )
    .unwrap_err();
    assert!(error.contains("different rationales"), "{error}");
}

#[test]
fn breadth_step_ids_fail_closed() {
    assert_eq!(
        breadth_batch("breadth.e12.acacia-winit").unwrap(),
        Some(CoverageBatch::E12)
    );
    assert!(breadth_batch("breadth.e13.acacia-core").is_err());
    assert!(breadth_batch("breadth.e9").is_err());
    assert_eq!(breadth_batch("fast.dev-tests").unwrap(), None);
}
