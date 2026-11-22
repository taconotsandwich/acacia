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
    value["sets"]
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
        let mut registry = BenchmarkRegistry::load(&root).unwrap();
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
            validate_sources(&registry, &root).is_err(),
            "{runner} {field}"
        );
    }
}

#[test]
fn duplicate_cases_are_rejected() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = fs::read_to_string(root.join("benchmarks.toml")).unwrap();
    let mut value: toml::Table = toml::from_str(&text).unwrap();
    let cases = value["targets"].as_array_mut().unwrap()[0]["cases"]
        .as_array_mut()
        .unwrap();
    cases.push(cases[0].clone());
    assert!(BenchmarkRegistry::parse(&toml::to_string(&value).unwrap()).is_err());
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
    for target in registry.targets.values() {
        for sample in &target.samples {
            acacia_project::scaffold::sample_project_path(sample).unwrap();
        }
        for capability in &target.capabilities {
            assert!(registry.capabilities.contains_key(capability));
        }
    }
}

#[test]
fn loader_benchmarks_are_runnable_and_discovery_rejects_omissions() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let registry = BenchmarkRegistry::load(&root).unwrap();
    for target in registry
        .targets
        .values()
        .filter(|target| matches!(target.runner, Runner::CargoCallgrind | Runner::CargoCounter))
    {
        let mut registry = BenchmarkRegistry::load(&root).unwrap();
        let selection = registry.select(&target.id).unwrap();
        assert_eq!(selection.targets.len(), 1);
        registry.targets.retain(|_, candidate| {
            candidate.package != target.package || candidate.bench != target.bench
        });
        let error = validate_sources(&registry, &root).unwrap_err();
        assert!(
            error.contains("not classified in benchmarks.toml"),
            "{error}"
        );
        assert!(
            error.ends_with(&format!("/{}.rs", target.bench.as_deref().unwrap())),
            "{error}"
        );
    }
}

#[test]
fn a_target_can_be_selected_without_building_its_whole_owner_set() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let registry = BenchmarkRegistry::load(&root).unwrap();
    let target = registry
        .targets
        .values()
        .find(|target| !target.samples.is_empty())
        .unwrap();
    let selection = registry.select(&target.id).unwrap();
    assert_eq!(selection.targets.len(), 1);
    assert_eq!(selection.targets[0].id, target.id);
    assert_eq!(selection.samples, target.samples);
}

#[test]
fn time_only_adapters_reject_counter_bounds() {
    let registry = BenchmarkRegistry::parse(&text()).unwrap();
    let mut target = registry
        .targets
        .values()
        .find(|target| target.runner == Runner::DotnetExample)
        .unwrap()
        .clone();
    target.bounds.push(MetricBounds {
        case: target.cases[0].clone(),
        metric: Metric::Bytes.resolve(&registry.metrics).unwrap(),
        minimum: None,
        maximum: Some(10.0),
    });
    assert!(
        acacia_bench::registry::validation::validate_target(&target, &mut BTreeSet::new())
            .unwrap_err()
            .contains("unsupported bound metric")
    );
}

#[test]
fn bound_subcase_and_set_typos_are_errors() {
    let mut value: toml::Table = toml::from_str(&text()).unwrap();
    value["targets"].as_array_mut().unwrap()[0]["sets"] = vec!["typo-set"].into();
    assert!(
        BenchmarkRegistry::parse(&toml::to_string(&value).unwrap())
            .unwrap_err()
            .contains("unknown set")
    );
    let registry = BenchmarkRegistry::parse(&text()).unwrap();
    let mut target = registry
        .targets
        .values()
        .find(|target| !target.bounds.is_empty())
        .unwrap()
        .clone();
    target.bounds[0].case = "unrelated.typo-child".into();
    assert!(
        acacia_bench::registry::validation::validate_target(&target, &mut BTreeSet::new())
            .unwrap_err()
            .contains("invalid metric bounds")
    );
}

#[test]
fn example_manifest_without_package_returns_a_named_error() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::create_dir_all(root.join("example")).unwrap();
    fs::write(
        root.join("example/Cargo.toml"),
        "[workspace]\n[[example]]\nname='missing-package'\n",
    )
    .unwrap();
    let mut registry = BenchmarkRegistry::parse(&text()).unwrap();
    let id = registry
        .targets
        .values()
        .find(|target| target.runner == Runner::CargoExample)
        .unwrap()
        .id
        .clone();
    registry.targets.retain(|target, _| target == &id);
    registry.targets.get_mut(&id).unwrap().project = Some("example/Cargo.toml".into());
    let error = validate_sources(&registry, root).unwrap_err();
    assert!(error.contains(&id), "{error}");
    assert!(error.contains("package"), "{error}");
}

#[test]
fn cargo_arguments_are_passed_only_to_cargo_workloads() {
    let registry = BenchmarkRegistry::parse(&text()).unwrap();
    let mut target = registry
        .targets
        .values()
        .find(|target| target.runner == Runner::CargoExample)
        .unwrap()
        .clone();
    target.args = vec!["selected-workload".into(), "--count=3".into()];
    acacia_bench::registry::validation::validate_target(&target, &mut BTreeSet::new()).unwrap();
    target.runner = Runner::DotnetExample;
    assert!(
        acacia_bench::registry::validation::validate_target(&target, &mut BTreeSet::new())
            .unwrap_err()
            .contains("args requires a Cargo workload")
    );
}

#[test]
fn quiet_requires_a_target_with_a_time_metric() {
    let registry = BenchmarkRegistry::parse(&text()).unwrap();
    for timed in [false, true] {
        let mut target = registry
            .targets
            .values()
            .find(|target| {
                if timed {
                    target.runner == Runner::CargoExample && target.metric.time()
                } else {
                    target.runner == Runner::CargoInstructions
                }
            })
            .unwrap()
            .clone();
        target.quiet = true;
        let result =
            acacia_bench::registry::validation::validate_target(&target, &mut BTreeSet::new());
        if timed {
            result.unwrap();
        } else {
            assert!(result.unwrap_err().contains("quiet requires"));
        }
    }
}

#[test]
fn workload_timing_cannot_claim_the_controllers_quiet_flag() {
    let mut registry = BenchmarkRegistry::parse(&text()).unwrap();
    let target = registry
        .targets
        .values_mut()
        .find(|target| target.metric.time())
        .unwrap();
    target.timing_source = acacia_bench::registry::TimingSource::Workload;
    target.quiet = true;
    let mut cases = BTreeSet::new();
    let error =
        acacia_bench::registry::validation::validate_target(target, &mut cases).unwrap_err();
    assert!(error.contains("quiet"), "{error}");
}

#[test]
fn command_cases_cannot_mix_instruction_collection_modes() {
    for (primary, secondary) in [("count", "instructions"), ("instructions", "count")] {
        let document = format!(
            r#"
schema_version=1
sets=["fixture"]
[[targets]]
id="command"
sets=["fixture"]
runner="command"
source="workload.py"
command=["python3","{{output}}/workload.py"]
cases=["case.first","case.second"]
metric="{primary}"
case_metrics={{"case.second"="{secondary}"}}
"#
        );
        let error = crate::test_support::registry(&document).unwrap_err();
        assert!(error.contains("instruction collection mode"), "{error}");
    }
}

#[test]
fn native_counter_requires_a_single_output_prefix() {
    let document = r#"
schema_version=1
sets=["fixture"]
[[targets]]
id="counter"
sets=["fixture"]
runner="cargo-counter"
package="fixture"
bench="fixture"
cases=["case.first","case.second"]
metric="count"
"#;
    let error = crate::test_support::registry(document).unwrap_err();
    assert!(error.contains("one case prefix"), "{error}");
}

#[test]
fn unknown_capability_probe_is_rejected_before_preparation() {
    let mut registry: toml::Value = toml::from_str(&text()).unwrap();
    let capability = registry["capabilities"]
        .as_table_mut()
        .unwrap()
        .iter_mut()
        .map(|(_, value)| value)
        .find(|value| value.get("probe").is_some())
        .unwrap();
    capability["probe"] = "misspelled-probe".into();
    let error = BenchmarkRegistry::parse(&toml::to_string(&registry).unwrap()).unwrap_err();
    assert!(error.contains("unknown probe misspelled-probe"), "{error}");
}

#[test]
fn counter_aliases_use_the_canonical_units_counter_field_mapping() {
    let document = r#"
schema_version = 1
sets = ["fixture"]
[metrics.event-total]
unit = "events"
meaning = "counter"
direction = "lower"
relative_threshold = 0.05
counter_fields = ["completed"]
[metrics.kilo-events]
unit = "events"
meaning = "counter"
scale = 1000.0
direction = "lower"
relative_threshold = 0.05
[[targets]]
id = "counter"
sets = ["fixture"]
runner = "cargo-counter"
package = "fixture"
bench = "fixture"
cases = ["case"]
metric = "kilo-events"
required_outputs = [{case = "case.operation.1.completed", metric = "kilo-events"}]
bounds = [{case = "case.operation.1.completed", metric = "kilo-events", maximum = 2}]
"#;
    let registry = BenchmarkRegistry::parse(document).unwrap();
    let target = registry.targets.values().next().unwrap();
    assert!(
        target
            .metric
            .definition()
            .unwrap()
            .counter_fields
            .is_empty()
    );
    assert_eq!(target.metric.scale(), 1000.0);

    for replacement in [
        document.replace(r#"counter_fields = ["completed"]"#, "counter_fields = []"),
        document.replacen(r#"unit = "events""#, r#"unit = "other""#, 1),
    ] {
        let error = BenchmarkRegistry::parse(&replacement).unwrap_err();
        assert!(error.contains("cannot produce"), "{error}");
    }
}
