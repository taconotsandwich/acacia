
use super::*;

fn parse(source: &str, features: &[&str]) -> Result<Option<FeaturePredicate>, String> {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("target.rs");
    std::fs::write(&path, source).unwrap();
    FeaturePredicate::load(
        &path,
        &features
            .iter()
            .map(|feature| (*feature).to_owned())
            .collect(),
    )
    .map(|gate| gate.predicate)
}

#[test]
fn feature_predicates_normalize_and_match_inverse_configurations() {
    let predicate = parse(
        r#"#![cfg(all(feature = "physics-2d", not(feature = "render")))]"#,
        &["render", "physics-2d"],
    )
    .unwrap()
    .unwrap();
    assert_eq!(predicate.canonical(), "all(+physics-2d,-render)");
    assert!(predicate.matches(&BTreeSet::from(["physics-2d".to_owned()])));
    assert!(!predicate.matches(&BTreeSet::from([
        "physics-2d".to_owned(),
        "render".to_owned(),
    ])));
}

#[test]
fn platform_conjunctions_keep_only_the_feature_axis() {
    let predicate = parse(
        r#"#![cfg(all(unix, target_arch = "aarch64", feature = "native"))]"#,
        &["native"],
    )
    .unwrap()
    .unwrap();
    assert_eq!(predicate.canonical(), "+native");
    assert!(predicate.matches(&BTreeSet::from(["native".to_owned()])));
    assert!(parse(r#"#![cfg(all(unix, target_os = "linux"))]"#, &[])
        .unwrap()
        .is_none());
}

#[test]
fn mixed_feature_and_platform_disjunctions_fail_closed() {
    let error = parse(
        r#"#![cfg(any(feature = "portable", target_os = "linux"))]"#,
        &["portable"],
    )
    .unwrap_err();
    assert!(error.contains("cannot be projected honestly"), "{error}");
}

#[test]
fn undeclared_features_fail_inventory_construction() {
    let error = parse(r#"#![cfg(feature = "missing")]"#, &[]).unwrap_err();
    assert!(error.contains("undeclared package features"), "{error}");
    assert!(error.contains("missing"), "{error}");
}

#[test]
fn required_features_imply_only_open_world_truths() {
    let required = BTreeSet::from(["compute".to_owned(), "authoring".to_owned()]);
    let compute = FeaturePredicate::Feature("compute".to_owned());
    assert!(compute.is_implied_by_required_features(&required));

    let inverse = FeaturePredicate::Not(Box::new(FeaturePredicate::Feature("render".to_owned())));
    assert!(
        !inverse.is_implied_by_required_features(&required),
        "absence from Cargo required-features does not guarantee a feature is disabled"
    );

    let disjunction = FeaturePredicate::Any(vec![
        FeaturePredicate::Feature("compute".to_owned()),
        FeaturePredicate::Feature("fallback".to_owned()),
    ]);
    assert!(disjunction.is_implied_by_required_features(&required));
}

#[test]
fn constant_cfg_forms_are_handled_without_inventing_a_feature_gate() {
    assert!(parse("#![cfg(all())]", &[]).unwrap().is_none());
    assert!(parse("#![cfg(not(any()))]", &[]).unwrap().is_none());
    let error = parse("#![cfg(any())]", &[]).unwrap_err();
    assert!(error.contains("always false"), "{error}");
}

#[test]
fn multiple_crate_cfg_attributes_are_conjoined() {
    let predicate = parse(
        "#![cfg(feature = \"mesh\")]\n#![cfg(not(feature = \"animation\"))]",
        &["animation", "mesh"],
    )
    .unwrap()
    .unwrap();
    assert_eq!(predicate.canonical(), "all(+mesh,-animation)");
}

#[test]
fn cfg_attr_that_can_introduce_a_cfg_gate_fails_closed() {
    let error = parse(
        "#![cfg_attr(feature = \"dynamic\", cfg(feature = \"mesh\"))]",
        &["dynamic", "mesh"],
    )
    .unwrap_err();
    assert!(error.contains("introduces `cfg` is not modeled"), "{error}");
    assert!(parse(
        "#![cfg_attr(feature = \"dynamic\", allow(dead_code))]",
        &["dynamic"],
    )
    .unwrap()
    .is_none());
}
