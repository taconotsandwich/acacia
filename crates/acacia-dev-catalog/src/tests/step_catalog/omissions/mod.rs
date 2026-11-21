use super::*;
use crate::step_catalog::tests::{catalog_step, fixture_inventory, fixture_test};

fn benchmark_fixture(text: &str) -> String {
    let committed = acacia_bench::registry::BenchmarkRegistry::load(
        &acacia_dev_support::workspace_root().unwrap(),
    )
    .unwrap();
    let mut fixture = text.to_owned();
    for (id, definition) in committed.metrics {
        let id = serde_json::to_string(id.as_str()).unwrap();
        let unit = serde_json::to_string(&definition.unit).unwrap();
        let direction = serde_json::to_string(&definition.direction).unwrap();
        fixture.push_str(&format!(
            "\n[metrics.{id}]\nunit={unit}\ndirection={direction}\nrelative_threshold={}\n",
            definition.relative_threshold
        ));
    }
    fixture
}

#[test]
fn global_omissions_inventory_is_complete_and_deterministic() {
    let inventory = fixture_inventory(vec![
        fixture_test("covered", false),
        fixture_test("omitted_a", false),
        fixture_test("omitted_b", false),
    ]);
    let steps = [catalog_step(
        "fixture.step",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "fixture",
            "--test",
            "covered",
            "--features",
            "gated",
        ],
    )];
    let tests = crate::step_catalog::cargo_tests(&inventory, &steps).expect("a cargo test step");
    let covered = crate::step_catalog::guard::covered_targets(&inventory, &tests);
    assert_eq!(
        target_omissions(&inventory, &covered),
        vec![
            "fixture:test:omitted_a [required-features=gated]",
            "fixture:test:omitted_b [required-features=gated]",
        ]
    );
}

#[test]
fn deferred_target_ledger_requires_exact_sorted_rationalized_omissions() {
    let inventory = fixture_inventory(vec![fixture_test("omitted", false)]);
    let none = BTreeSet::new();
    let target = "fixture:test:omitted [required-features=gated]";
    let rationale = "Deferred until an exact-evidence step owns this target.";
    let valid = format!("{target}\t{rationale}\n");
    assert!(validate_deferred_target_ledger_text(&inventory, &none, &valid).is_empty());

    let missing = validate_deferred_target_ledger_text(&inventory, &none, "");
    assert!(missing[0].contains("unreviewed Cargo target omissions"));

    let stale = format!("{target}\t{rationale}\nfixture:test:stale\t{rationale}\n");
    let stale_errors = validate_deferred_target_ledger_text(&inventory, &none, &stale);
    assert!(
        stale_errors
            .iter()
            .any(|error| error.contains("no longer omitted"))
    );

    for invalid in [
        format!("{target}\n"),
        format!("{target}\t\n"),
        format!("{target}\t{rationale}\n{target}\t{rationale}\n"),
        format!("fixture:test:z\t{rationale}\n{target}\t{rationale}\n"),
        format!(" {target}\t{rationale}\n"),
    ] {
        let errors = validate_deferred_target_ledger_text(&inventory, &none, &invalid);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("deferred-target ledger"), "{errors:?}");
    }
}

#[test]
fn registered_bench_and_example_coverage_uses_metadata_feature_gates() {
    let mut bench = fixture_test("hot", true);
    bench.target_kind = "bench".into();
    bench.kind = InventoryKind::Bench;
    let mut example = fixture_test("meter", true);
    example.target_kind = "example".into();
    example.kind = InventoryKind::Example;
    let inventory = fixture_inventory(vec![bench, example]);
    let registry = r#"
schema_version = 1
sets = ["fixture-set"]
[[targets]]
id = "fixture-hot"
sets = ["fixture-set"]
runner = "cargo-instructions"
cases = ["fixture.hot"]
package = "fixture"
bench = "hot"
[[targets]]
id = "fixture-meter"
sets = ["fixture-set"]
runner = "cargo-example"
metric = "nanoseconds"
cases = ["fixture.meter"]
package = "fixture"
example = "meter"
"#;
    let covered = benchmark_coverage(&inventory, &benchmark_fixture(registry)).unwrap();
    assert_eq!(covered.len(), 2);
    assert!(
        covered
            .iter()
            .all(|target| target.required_features == BTreeSet::from(["gated".into()]))
    );
    assert!(target_omissions(&inventory, &covered).is_empty());
    assert_eq!(target_omissions(&inventory, &BTreeSet::new()).len(), 2);
}

#[test]
fn benchmark_coverage_rejects_unknown_packages_and_targets() {
    let inventory = fixture_inventory(vec![]);
    for (package, bench, expected) in [
        ("missing", "hot", "unknown Cargo package missing"),
        (
            "fixture",
            "missing",
            "unknown Cargo target fixture:bench:missing",
        ),
    ] {
        let registry = format!(
            r#"schema_version = 1
sets = ["fixture-set"]
[[targets]]
id = "fixture-target"
sets = ["fixture-set"]
runner = "cargo-instructions"
cases = ["fixture.case"]
package = "{package}"
bench = "{bench}"
"#
        );
        let error = benchmark_coverage(&inventory, &benchmark_fixture(&registry)).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}
