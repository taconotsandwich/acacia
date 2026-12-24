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
fn the_instructions_set_holds_every_target_that_counts_them_and_no_other() {
    let registry = BenchmarkRegistry::parse(&text()).unwrap();
    let counted = |targets: Vec<BenchmarkTarget>| {
        targets
            .into_iter()
            .filter(|target| target.capabilities.iter().any(|id| id == "linux-instructions"))
            .map(|target| target.id)
            .collect::<Vec<_>>()
    };
    let instructions = registry.select("instructions").unwrap().targets;
    assert!(!instructions.is_empty() && instructions.len() < registry.targets.len());
    let selected = instructions.iter().map(|target| target.id.clone()).collect::<Vec<_>>();
    assert_eq!(selected, counted(instructions));
    assert_eq!(selected, counted(registry.select("all").unwrap().targets));
    assert!(registry.public_sets().any(|set| set == "instructions"));
}

#[test]
fn a_target_cannot_list_a_derived_set() {
    for set in ["all", "instructions"] {
        let mut value: toml::Table = toml::from_str(&text()).unwrap();
        value["targets"].as_array_mut().unwrap()[0]["sets"]
            .as_array_mut()
            .unwrap()
            .push(set.into());
        let error = BenchmarkRegistry::parse(&toml::to_string(&value).unwrap())
            .unwrap_err()
            .to_string();
        assert!(error.contains(&format!("{set} membership is derived")), "{error}");
    }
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
        assert!(validate_sources(&registry, &root).is_err(), "{runner} {field}");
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
fn registry_rejects_an_unsupported_manifest_schema() {
    use acacia_bench::registry::BENCHMARK_MANIFEST_SCHEMA;

    let mut document: toml::Table = toml::from_str(&text()).unwrap();
    document["schema_version"] = i64::from(BENCHMARK_MANIFEST_SCHEMA).into();
    BenchmarkRegistry::parse(&toml::to_string(&document).unwrap()).unwrap();

    let unsupported = BENCHMARK_MANIFEST_SCHEMA + 1;
    document["schema_version"] = i64::from(unsupported).into();
    let error = BenchmarkRegistry::parse(&toml::to_string(&document).unwrap()).unwrap_err();
    assert!(matches!(
        &error,
        acacia_bench::registry::RegistryError::UnsupportedSchemaVersion { found, expected }
            if *found == unsupported && *expected == BENCHMARK_MANIFEST_SCHEMA
    ));
    assert_eq!(
        error.to_string(),
        format!("benchmark registry: unsupported version {unsupported}; expected {BENCHMARK_MANIFEST_SCHEMA}")
    );
}

#[test]
fn committed_registry_passes_the_full_check() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let registry = load(&root).unwrap();
    for target in registry.targets.values() {
        for sample in &target.samples {
            sample_path(&root, sample).unwrap();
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
        registry
            .targets
            .retain(|_, candidate| candidate.package != target.package || candidate.bench != target.bench);
        let error = validate_sources(&registry, &root).unwrap_err();
        assert!(error.contains("not classified in benchmarks.toml"), "{error}");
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
        metric: Metric::from("bytes").resolve(&registry.metrics).unwrap(),
        minimum: None,
        maximum: Some(10.0),
    });
    assert!(
        acacia_bench::registry::validation::validate_target(&target, &mut BTreeSet::new())
            .unwrap_err()
            .to_string()
            .contains("unsupported bound metric")
    );
}

#[test]
fn bound_subcase_and_set_typos_are_errors() {
    let mut value: toml::Table = toml::from_str(&text()).unwrap();
    value["targets"].as_array_mut().unwrap()[0]["sets"] = vec!["typo-set"].into();
    assert!(matches!(
        BenchmarkRegistry::parse(&toml::to_string(&value).unwrap()).unwrap_err(),
        acacia_bench::registry::RegistryError::TargetUnknownSet { set, .. } if set == "typo-set"
    ));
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
            .to_string()
            .contains("invalid metric bounds")
    );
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
            .to_string()
            .contains("args requires a Cargo workload")
    );
}

#[test]
fn command_cases_cannot_mix_instruction_collection_modes() {
    for (primary, secondary) in [("count", "instructions"), ("instructions", "count")] {
        let document = format!(
            r#"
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
    assert!(
        matches!(
            &error,
            acacia_bench::registry::RegistryError::UnknownProbe { probe, .. } if probe == "misspelled-probe"
        ),
        "{error}"
    );
}

#[test]
fn counter_aliases_use_the_canonical_units_counter_field_mapping() {
    let document = r#"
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
    let registry = crate::test_support::registry(document).unwrap();
    let target = registry.targets.values().next().unwrap();
    assert!(target.metric.definition().unwrap().counter_fields.is_empty());
    assert_eq!(target.metric.scale(), 1000.0);

    for replacement in [
        document.replace(r#"counter_fields = ["completed"]"#, "counter_fields = []"),
        document.replacen(r#"unit = "events""#, r#"unit = "other""#, 1),
    ] {
        let error = crate::test_support::registry(&replacement).unwrap_err();
        assert!(error.contains("cannot produce"), "{error}");
    }
}
