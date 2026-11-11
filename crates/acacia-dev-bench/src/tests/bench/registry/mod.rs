use super::*;

#[test]
fn committed_registry_has_the_required_public_inventory() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let registry = BenchmarkRegistry::load(&root).unwrap();
    for set in REQUIRED_SETS {
        assert!(registry.sets.contains_key(set), "{set}");
    }
}

#[test]
fn registry_accepts_manifest_defined_set_extensions() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = fs::read_to_string(root.join("benchmarks.toml")).unwrap();
    let all = BenchmarkRegistry::parse(&text)
        .unwrap()
        .select("all")
        .unwrap()
        .case_count();
    let extended = text
        .replacen(
            &format!("expected_count = {all}"),
            &format!("expected_count = {}", all + 1),
            1,
        )
        .replacen(
            "\"tilemap\", \"terrain\", \"build\"]",
            "\"tilemap\", \"terrain\", \"build\", \"smoke\"]",
            1,
        );
    let extended = format!(
        "{extended}\n\n[[targets]]\nid = \"smoke-case\"\nowner = \"smoke\"\nrunner = \"cargo-criterion\"\npackage = \"acacia-ecs\"\nbench = \"ecs_benchmarks\"\nsamples = [\"sample-core\"]\ncases = [\"smoke.case\"]\n\n[[sets]]\nid = \"smoke\"\nexpected_count = 1\ntargets = [\"smoke-case\"]\n"
    );
    let registry = BenchmarkRegistry::parse(&extended).unwrap();
    assert_eq!(registry.select("smoke").unwrap().case_count(), 1);
    assert_eq!(registry.select("all").unwrap().case_count(), all + 1);
}

#[test]
fn duplicate_case_and_unknown_sample_are_rejected() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = fs::read_to_string(root.join("benchmarks.toml")).unwrap();
    let duplicate = text.replacen("ecs.change-readers.32", "ecs.change-readers.0", 1);
    assert!(BenchmarkRegistry::parse(&duplicate).is_err());
    let unknown = text.replacen("samples = [\"sample-core\"]", "samples = [\"unknown\"]", 1);
    assert!(BenchmarkRegistry::parse(&unknown).is_err());
}

#[test]
fn registry_requires_manifest_schema_v1() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = fs::read_to_string(root.join("benchmarks.toml")).unwrap();
    let unsupported = text.replacen(
        "schema_version = 1",
        &format!("schema_version = {}", u32::MAX),
        1,
    );
    let error = BenchmarkRegistry::parse(&unsupported).unwrap_err();
    assert_eq!(
        error,
        format!(
            "benchmark registry: unsupported version {}; expected 1",
            u32::MAX
        )
    );
}

#[test]
fn committed_targets_use_the_canonical_sample_contract() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let registry = BenchmarkRegistry::load(&root).unwrap();
    let expected = BTreeMap::from([
        ("bundle-size", Vec::new()),
        ("ecs-core", vec!["sample-core"]),
        ("ecs-schedule", vec!["sample-core"]),
        ("gpu-hot-paths", vec!["sample-3d-minimal"]),
        ("navigation-hot-paths", vec!["sample-3d-minimal"]),
        ("network-authority-validation", vec!["sample-core"]),
        ("network-replay-cache", vec!["sample-core"]),
        ("network-replication", vec!["sample-core"]),
        ("network-replication-delta", vec!["sample-core"]),
        ("package-resolver", vec!["sample-core"]),
        ("render-pass-costs", vec!["sample-3d-minimal"]),
        ("render3d-frame-preparation", vec!["sample-3d-minimal"]),
        ("scripting-cs-managed", vec!["sample-core"]),
        ("scripting-rs-command-queue", vec!["sample-core"]),
        ("scripting-rs-dispatch", vec!["sample-core"]),
        ("terrain-hot-paths", vec!["sample-3d-minimal"]),
        ("tilemap-collision", vec!["sample-2d-minimal"]),
        (
            "transform-scale",
            vec!["sample-2d-minimal", "sample-3d-minimal"],
        ),
    ]);
    for (id, samples) in expected {
        assert_eq!(registry.targets[id].samples, samples, "{id}");
    }
    let gpu_targets = ["gpu-hot-paths", "render-pass-costs"];
    for id in gpu_targets {
        assert_eq!(registry.targets[id].capabilities, ["gpu"], "{id}");
    }
    assert!(
        registry
            .targets
            .iter()
            .filter(|(id, _)| !gpu_targets.contains(&id.as_str()))
            .all(|(_, target)| target.capabilities.is_empty())
    );
}

#[test]
fn manual_experiments_require_explicit_classification() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = fs::read_to_string(root.join("benchmarks.toml")).unwrap();
    for omitted in ["eviction", "eviction_allocations"] {
        let mut registry = BenchmarkRegistry::parse(&text).unwrap();
        let public = registry.select("all").unwrap();
        assert!(
            public
                .targets
                .iter()
                .all(|target| target.package.as_deref() != Some("acacia-loader"))
        );
        registry
            .manual_experiments
            .retain(|experiment| experiment.bench != omitted);
        let error = registry.validate_sources(&root).unwrap_err();
        assert!(
            error.contains("not classified in benchmarks.toml"),
            "{error}"
        );
        assert!(error.ends_with(&format!("/{omitted}.rs")), "{error}");
    }
}
