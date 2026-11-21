use super::*;

fn text() -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks.toml")).unwrap()
}

#[test]
fn registry_derives_overlapping_sets_and_counts() {
    let registry = BenchmarkRegistry::parse(&text()).unwrap();
    let all = registry.select("all").unwrap().case_count();
    let mut value: toml::Table = toml::from_str(&text()).unwrap();
    let target = &mut value["targets"].as_array_mut().unwrap()[0];
    target["sets"]
        .as_array_mut()
        .unwrap()
        .push(toml::Value::String("cross-cutting".into()));
    let registry = BenchmarkRegistry::parse(&toml::to_string(&value).unwrap()).unwrap();
    assert_eq!(registry.select("all").unwrap().case_count(), all);
    assert_eq!(registry.select("cross-cutting").unwrap().targets.len(), 1);
}

#[test]
fn unknown_fields_duplicate_ids_and_metric_mismatches_are_rejected() {
    for change in ["unknown", "duplicate", "metric", "collision", "bound"] {
        let mut value: toml::Table = toml::from_str(&text()).unwrap();
        let targets = value["targets"].as_array_mut().unwrap();
        match change {
            "unknown" => {
                targets[0]
                    .as_table_mut()
                    .unwrap()
                    .insert("surprise".into(), true.into());
            }
            "duplicate" => {
                targets.push(targets[0].clone());
            }
            "metric" => {
                targets[0]
                    .as_table_mut()
                    .unwrap()
                    .insert("metric".into(), "bytes".into());
            }
            "collision" => {
                targets[0]["id"] = "core".into();
            }
            "bound" => {
                targets[0].as_table_mut().unwrap().insert(
                    "bounds".into(),
                    toml::Value::Array(vec![toml::Value::Table(toml::Table::from_iter([
                        ("case".into(), "ecs.missing.child".into()),
                        ("metric".into(), "instructions".into()),
                    ]))]),
                );
            }
            _ => unreachable!(),
        }
        assert!(
            BenchmarkRegistry::parse(&toml::to_string(&value).unwrap()).is_err(),
            "{change}"
        );
    }
}

#[test]
fn missing_bench_example_and_wrong_example_package_are_rejected() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (runner, field, replacement) in [
        ("cargo-instructions", "bench", "missing"),
        ("cargo-example", "example", "missing"),
        ("cargo-example", "package", "wrong-package"),
    ] {
        let mut registry = BenchmarkRegistry::parse(&text()).unwrap();
        let target = registry
            .targets
            .values_mut()
            .find(|target| target.runner.to_string() == runner)
            .unwrap();
        match field {
            "bench" => target.bench = Some(replacement.into()),
            "example" => target.example = Some(replacement.into()),
            "package" => target.package = Some(replacement.into()),
            _ => unreachable!(),
        }
        assert!(
            registry.validate_sources(&root).is_err(),
            "{runner} {field}"
        );
    }
}

#[test]
fn duplicate_cases_are_rejected() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = fs::read_to_string(root.join("benchmarks.toml")).unwrap();
    let duplicate = text.replacen("ecs.change-readers.32", "ecs.change-readers.0", 1);
    assert!(BenchmarkRegistry::parse(&duplicate).is_err());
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
        assert_eq!(target.runner.to_string(), runner);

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
fn time_only_adapters_reject_counter_bounds() {
    let registry = BenchmarkRegistry::parse(&text()).unwrap();
    for runner in [Runner::DotnetExample, Runner::CiBackends] {
        let mut target = registry
            .targets
            .values()
            .find(|target| target.runner == runner)
            .unwrap()
            .clone();
        target.bounds.push(MetricBounds {
            case: target.cases[0].clone(),
            metric: Metric::Bytes,
            minimum: None,
            maximum: Some(10.0),
        });
        assert!(
            validation::validate_target(&target, &mut BTreeSet::new())
                .unwrap_err()
                .contains("unsupported bound metric")
        );
    }
}
