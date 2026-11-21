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
    let mut extended: toml::Table = toml::from_str(&text).unwrap();
    let all_set = extended
        .get_mut("sets")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|set| set["id"].as_str() == Some("all"))
        .unwrap()
        .as_table_mut()
        .unwrap();
    all_set.insert(
        "expected_count".to_owned(),
        toml::Value::Integer((all + 1).try_into().unwrap()),
    );
    all_set
        .get_mut("sets")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .push(toml::Value::String("smoke".to_owned()));
    let extended = toml::to_string(&extended).unwrap();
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
    let mut unknown: toml::Table = toml::from_str(&text).unwrap();
    unknown["targets"].as_array_mut().unwrap()[0]["samples"] =
        toml::Value::Array(vec![toml::Value::String("unknown".into())]);
    assert!(BenchmarkRegistry::parse(&toml::to_string(&unknown).unwrap()).is_err());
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
    for target in registry.targets.values() {
        for capability in &target.capabilities {
            assert!(CAPABILITIES.contains(&capability.as_str()));
        }
    }
}

#[test]
fn loader_benchmarks_are_runnable_and_discovery_rejects_omissions() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (bench, runner) in [
        ("eviction", "cargo-callgrind"),
        ("eviction_allocations", "cargo-counter"),
    ] {
        let mut registry = BenchmarkRegistry::load(&root).unwrap();
        let public = registry.select("all").unwrap();
        let target = public
            .targets
            .iter()
            .find(|target| {
                target.package.as_deref() == Some("acacia-loader")
                    && target.bench.as_deref() == Some(bench)
            })
            .unwrap_or_else(|| panic!("loader bench {bench} is absent from the runnable registry"));
        assert_eq!(target.runner, runner);

        registry.targets.remove(&target.id).unwrap();
        let error = registry.validate_sources(&root).unwrap_err();
        assert!(
            error.contains("not classified in benchmarks.toml"),
            "{error}"
        );
        assert!(error.ends_with(&format!("/{bench}.rs")), "{error}");
    }
}

#[test]
fn a_target_can_be_selected_without_building_its_whole_owner_set() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let registry = BenchmarkRegistry::load(&root).unwrap();
    let selection = registry.select("scripting-cs-managed").unwrap();
    assert_eq!(selection.targets.len(), 1);
    assert_eq!(selection.targets[0].id, "scripting-cs-managed");
    assert_eq!(selection.samples, ["sample-core"]);
}

#[test]
fn secondary_bounds_cannot_conflict_with_retained_primary_limits() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = fs::read_to_string(root.join("benchmarks.toml")).unwrap();
    let registry = BenchmarkRegistry::parse(&text).unwrap();
    let mut target = registry.targets["ecs-core"].clone();
    target.cases = vec!["probe.case".into()];
    target.case_metrics.clear();
    target.metric = super::super::metrics::Metric::Instructions;
    target.minimums = BTreeMap::from([("probe.case".into(), 10.0)]);
    target.limits = BTreeMap::from([("probe.case".into(), 20.0)]);
    target.bounds = vec![MetricBounds {
        case: "probe.case".into(),
        metric: super::super::metrics::Metric::Instructions,
        minimum: None,
        maximum: None,
    }];
    assert!(validation::validate_target(&target, &registry.sets, &mut BTreeSet::new()).is_ok());
    target.bounds[0].minimum = Some(25.0);
    assert!(validation::validate_target(&target, &registry.sets, &mut BTreeSet::new()).is_err());
    target.bounds[0].minimum = None;
    target.bounds[0].maximum = Some(5.0);
    assert!(validation::validate_target(&target, &registry.sets, &mut BTreeSet::new()).is_err());
}
