use super::*;

const MANIFEST: &str = r#"
[package]
name = "probe"

[features]
default = ["std"]
std = []
runtime = ["dep:serde"]
authoring = ["runtime", "serde/derive", "loader?/authoring"]
loader = []

[[bench]]
name = "hot_paths"
harness = false
required-features = ["authoring", "std"]

[[bench]]
name = "plain"
harness = false
"#;

fn check(bench: &str, features: &[&str]) -> Result<(), String> {
    let features: Vec<String> = features.iter().map(|feature| feature.to_string()).collect();
    validate_required_features(
        "probe-target",
        Path::new("crates/probe/Cargo.toml"),
        MANIFEST,
        "bench",
        bench,
        &features,
    )
}

#[test]
fn requested_and_default_features_satisfy_the_bench() {
    check("hot_paths", &["authoring"]).unwrap();
    check("plain", &[]).unwrap();
}

#[test]
fn a_feature_implied_by_a_requested_one_counts() {
    let manifest = MANIFEST.replace(
        "required-features = [\"authoring\", \"std\"]",
        "required-features = [\"runtime\"]",
    );
    validate_required_features(
        "probe-target",
        Path::new("crates/probe/Cargo.toml"),
        &manifest,
        "bench",
        "hot_paths",
        &["authoring".to_string()],
    )
    .unwrap();
}

#[test]
fn an_unmet_requirement_names_the_missing_feature() {
    let error = check("hot_paths", &["runtime"]).unwrap_err();
    assert_eq!(
        error,
        "benchmark target 'probe-target' does not enable the features bench 'hot_paths' requires in crates/probe/Cargo.toml: missing authoring"
    );
}

#[test]
fn dependency_items_enable_no_package_feature() {
    let manifest = MANIFEST.replace(
        "required-features = [\"authoring\", \"std\"]",
        "required-features = [\"loader\"]",
    );
    let error = validate_required_features(
        "probe-target",
        Path::new("crates/probe/Cargo.toml"),
        &manifest,
        "bench",
        "hot_paths",
        &["authoring".to_string()],
    )
    .unwrap_err();
    assert!(error.ends_with("missing loader"), "{error}");
}

#[test]
fn an_undeclared_bench_is_rejected() {
    let error = check("missing", &[]).unwrap_err();
    assert_eq!(
        error,
        "benchmark target 'probe-target' names bench 'missing', which crates/probe/Cargo.toml does not declare"
    );
}

#[test]
fn example_feature_gate_is_checked() {
    let manifest = MANIFEST.replace("[[bench]]", "[[example]]");
    assert!(
        validate_required_features(
            "probe",
            Path::new("Cargo.toml"),
            &manifest,
            "example",
            "hot_paths",
            &[]
        )
        .unwrap_err()
        .contains("missing authoring")
    );
}
