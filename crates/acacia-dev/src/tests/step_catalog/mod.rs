use serde_json::{json, Value};

use super::*;
use crate::cargo_inventory::{
    FeaturePredicate, GatedModule, InventoryKind, InventoryPackage, InventoryTarget, ModuleTest,
};

#[path = "bin_uplift/mod.rs"]
mod bin_uplift;
#[path = "browser.rs"]
mod browser;
#[path = "resources.rs"]
mod resources;

pub(crate) fn fixture_inventory(targets: Vec<InventoryTarget>) -> CargoInventory {
    CargoInventory {
        packages: BTreeMap::from([(
            "fixture".to_string(),
            InventoryPackage {
                features: BTreeMap::from([("gated".to_string(), Vec::new())]),
                dependency_features: BTreeMap::new(),
                dependency_available_features: BTreeMap::new(),
                targets,
            },
        )]),
    }
}

pub(crate) fn fixture_test(name: &str, custom: bool) -> InventoryTarget {
    InventoryTarget {
        name: name.to_string(),
        target_kind: "test".to_owned(),
        kind: if custom {
            InventoryKind::CustomHarness
        } else {
            InventoryKind::IntegrationTest
        },
        required_features: BTreeSet::from(["gated".to_string()]),
        source_feature_gate: None,
        modules: BTreeMap::new(),
        module_feature_gates: BTreeMap::new(),
        ungated_tests: Vec::new(),
        tested_by_default: true,
        benched_by_default: false,
        uses_libtest_harness: !custom,
        doctest: false,
    }
}

/// A target with no feature gate, which `cargo test` runs by default unless
/// it is an example or a benchmark.
pub(crate) fn fixture_target(
    name: &str,
    target_kind: &str,
    kind: InventoryKind,
) -> InventoryTarget {
    InventoryTarget {
        name: name.to_owned(),
        target_kind: target_kind.to_owned(),
        tested_by_default: !matches!(kind, InventoryKind::Example | InventoryKind::Bench),
        benched_by_default: kind == InventoryKind::Bench,
        uses_libtest_harness: kind != InventoryKind::CustomHarness,
        kind,
        required_features: BTreeSet::new(),
        source_feature_gate: None,
        modules: BTreeMap::new(),
        module_feature_gates: BTreeMap::new(),
        ungated_tests: Vec::new(),
        doctest: false,
    }
}

/// The module `name`, gated on `predicate`, holding one unignored test
/// `<name>::case`.
pub(crate) fn gated_module(name: &str, predicate: FeaturePredicate) -> GatedModule {
    GatedModule {
        predicate,
        tests: vec![ModuleTest {
            name: format!("{name}::case"),
            gate: None,
            ignored: false,
        }],
    }
}

/// A step with no tiers, host, probe, environment or producers that runs
/// `command`.
pub(crate) fn catalog_step(id: &str, kind: Option<&str>, command: &[&str]) -> CatalogStep {
    CatalogStep {
        id: id.to_owned(),
        tiers: Vec::new(),
        host: None,
        probe: None,
        resources: Vec::new(),
        exclusive: false,
        kind: kind.map(str::to_owned),
        env: BTreeMap::new(),
        unset: Vec::new(),
        command: owned(command),
        lines: vec![owned(command)],
        dependencies: Vec::new(),
    }
}

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn recipe(attributes: Value, body: &[&str]) -> Value {
    json!({
        "attributes": attributes,
        "body": body.iter().map(|line| [*line]).collect::<Vec<_>>(),
        "dependencies": [],
        "parameters": [],
        "priors": 0,
        "private": false,
        "shebang": false,
    })
}

fn step_recipe(id: &str) -> Value {
    recipe(
        json!([{ "metadata": [format!("id={id}")] }]),
        &["cargo build -p fixture"],
    )
}

fn with(mut recipe: Value, key: &str, value: Value) -> Value {
    recipe[key] = value;
    recipe
}

fn load_verify(verify: Value) -> Result<Vec<CatalogStep>, String> {
    let dump = serde_json::from_value::<dump::Dump>(
        json!({ "modules": { "verify": verify }, "recipes": {} }),
    )
    .expect("a dump");
    // Only a rows recipe reads the workspace, and none of these has one.
    parse(Path::new("/nonexistent"), &dump)
}

fn load_recipes(recipes: Value) -> Result<Vec<CatalogStep>, String> {
    load_verify(json!({ "recipes": recipes, "modules": {} }))
}

#[test]
fn a_recipe_with_an_id_is_a_step_and_its_producers_are_steps() {
    let os = std::env::consts::OS;
    let consumer = json!({
        "attributes": [
            { "env": ["FROM_HOST", ["if", ["==", ["call", "os"], os], "this", "other"]] },
            { "env": ["NOT_FROM_HOST", ["if", ["!=", ["call", "os"], os], "this", "other"]] },
            { "env": ["OUTPUT", ["join", ["call", "justfile_directory"], "target/out.json"]] },
            { "env": ["THREADS", "1"] },
            { "group": "all" },
            { "group": "fast" },
            { "metadata": [
                "id=fixture.consumer",
                "timeout=60",
                "host=macos-aarch64",
                "probe=macos-gui",
                "resource=gpu,ui-session",
                "kind=libtest",
                "optional=true",
                "exclusive=true",
            ] },
        ],
        "body": [
            ["rm -f target/out.json"],
            ["@env -u CARGO_BUILD_TARGET -u OTHER cargo test -p fixture --test 'two words'"],
            [".config/just/require-produced target/out.json"],
        ],
        "dependencies": [{ "arguments": [], "recipe": "producer", "star": null }],
        "parameters": [],
        "priors": 1,
        "private": false,
        "shebang": false,
    });
    let steps = load_recipes(json!({
        "consumer": consumer,
        "helper": with(recipe(json!([]), &["echo \"helper\""]), "private", json!(true)),
        "producer": recipe(
            json!([{ "group": "fast" }, { "metadata": ["id=fixture.producer"] }]),
            &["cargo build -p fixture"],
        ),
    }))
    .unwrap();
    assert_eq!(
        steps,
        [
            CatalogStep {
                id: "fixture.consumer".to_owned(),
                tiers: owned(&["all", "fast"]),
                host: Some("macos-aarch64".to_owned()),
                probe: Some("macos-gui".to_owned()),
                resources: owned(&["gpu", "ui-session"]),
                exclusive: true,
                kind: Some("libtest".to_owned()),
                env: BTreeMap::from([
                    ("FROM_HOST".to_owned(), EnvValue::Literal("this".to_owned())),
                    (
                        "NOT_FROM_HOST".to_owned(),
                        EnvValue::Literal("other".to_owned()),
                    ),
                    (
                        "OUTPUT".to_owned(),
                        EnvValue::Workspace("target/out.json".to_owned()),
                    ),
                    ("THREADS".to_owned(), EnvValue::Literal("1".to_owned())),
                ]),
                unset: owned(&["CARGO_BUILD_TARGET", "OTHER"]),
                command: owned(&["cargo", "test", "-p", "fixture", "--test", "two words"]),
                lines: vec![
                    owned(&["rm", "-f", "target/out.json"]),
                    owned(&[
                        "env",
                        "-u",
                        "CARGO_BUILD_TARGET",
                        "-u",
                        "OTHER",
                        "cargo",
                        "test",
                        "-p",
                        "fixture",
                        "--test",
                        "two words",
                    ]),
                    owned(&[".config/just/require-produced", "target/out.json"]),
                ],
                dependencies: owned(&["fixture.producer"]),
            },
            CatalogStep {
                tiers: owned(&["fast"]),
                ..catalog_step(
                    "fixture.producer",
                    None,
                    &["cargo", "build", "-p", "fixture"]
                )
            },
        ]
    );
    assert_eq!(
        steps[0].command_words(),
        [
            "FROM_HOST=this",
            "NOT_FROM_HOST=other",
            "OUTPUT=<workspace>/target/out.json",
            "THREADS=1",
            "CARGO_BUILD_TARGET=<unset>",
            "OTHER=<unset>",
            "cargo",
            "test",
            "-p",
            "fixture",
            "--test",
            "two words",
        ]
    );
}

#[test]
fn the_catalog_rejects_recipes_the_step_runner_does_not_run() {
    let step = step_recipe("fixture.step");
    let metadata = |entries: &[&str]| recipe(json!([{ "metadata": entries }]), &["cargo build"]);
    let depending = |dependency: Value, priors: usize| {
        with(
            with(step.clone(), "dependencies", json!([dependency])),
            "priors",
            json!(priors),
        )
    };
    let env = |value: Value| {
        recipe(
            json!([{ "env": ["KEY", value] }, { "metadata": ["id=fixture.step"] }]),
            &["cargo build"],
        )
    };
    for (recipes, expected) in [
        (
            json!({ "a": with(step.clone(), "private", json!(true)) }),
            "steps and rows recipes are public",
        ),
        (
            json!({ "a": with(step.clone(), "shebang", json!(true)) }),
            "shebang recipes are not supported",
        ),
        (
            json!({ "a": with(step.clone(), "parameters", json!([{ "name": "x" }])) }),
            "take no parameters",
        ),
        (
            json!({ "a": with(step.clone(), "body", json!([["cargo test ", ["variable", "x"]]])) }),
            "without interpolation",
        ),
        (
            json!({ "a": recipe(json!(["no-cd"]), &["cargo build"]) }),
            "unsupported attribute",
        ),
        (
            json!({ "a": recipe(json!([{ "group": "all", "extra": "x" }]), &["cargo build"]) }),
            "unsupported attribute",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "colour=red"]) }),
            "unknown metadata key `colour`",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "optional"]) }),
            "is not `key=value`",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "id=fixture.other"]) }),
            "metadata key `id` is given twice",
        ),
        (
            json!({ "a": metadata(&["id=Fixture.Step"]) }),
            "`Fixture.Step` is not a step id",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "host=windows"]) }),
            "host `windows` is not one of",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "probe=macos-gui,linux-kde-gui"]) }),
            "a step names at most one probe",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "resource=gpu,disk"]) }),
            "resource `disk` is not one of",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "resource=gpu,gpu"]) }),
            "resource `gpu` is named twice",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "kind=junit"]) }),
            "kind `junit` is not one of",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "exclusive=yes"]) }),
            "exclusive `yes` is not `true` or `false`",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "rows=breadth"]) }),
            "a step cannot also be a rows recipe",
        ),
        (
            json!({
                "a": depending(json!({ "arguments": [], "recipe": "helper" }), 1),
                "helper": recipe(json!([]), &["echo"]),
            }),
            "dependency `helper` is not a step",
        ),
        (
            json!({
                "a": depending(json!({ "arguments": [], "recipe": "b" }), 0),
                "b": step_recipe("fixture.other"),
            }),
            "dependencies after `&&` are not supported",
        ),
        (
            json!({
                "a": depending(json!({ "arguments": ["x"], "recipe": "b" }), 1),
                "b": step_recipe("fixture.other"),
            }),
            "dependency `b` takes no arguments",
        ),
        (
            json!({ "a": step.clone(), "b": step.clone() }),
            "step id `fixture.step` is declared twice",
        ),
        (
            json!({ "a": env(json!(["call", "env_var", "HOME"])) }),
            "env `KEY` is neither a literal nor a path under the workspace",
        ),
        (
            json!({ "a": env(json!(["join", ["call", "invocation_directory"], "x"])) }),
            "env `KEY` is neither a literal nor a path under the workspace",
        ),
        (
            json!({ "a": env(json!(["if", ["==", ["call", "arch"], "aarch64"], "a", "b"])) }),
            "env `KEY` is neither a literal nor a path under the workspace",
        ),
        (
            json!({ "a": recipe(
                json!([{ "env": ["KEY", "a"] }, { "env": ["KEY", "b"] }]),
                &["cargo build"],
            ) }),
            "env `KEY` is given twice",
        ),
        (
            json!({ "a": recipe(json!([{ "metadata": ["rows=breadth", "timeout=5"] }]), &["x"]) }),
            "a rows recipe has only `rows` metadata, not `timeout`",
        ),
        (
            json!({ "a": recipe(json!([{ "metadata": ["rows=missing"] }]), &["x"]) }),
            "`missing` is not a rows family",
        ),
        (
            json!({ "a": recipe(
                json!([{ "metadata": ["rows=breadth"] }]),
                &["cargo run -p acacia-dev -- rows breadth"],
            ) }),
            "a rows recipe runs only `@cargo run --quiet -p acacia-dev -- rows breadth`",
        ),
    ] {
        let error = load_recipes(recipes).unwrap_err();
        assert!(error.contains(expected), "{expected}: {error}");
    }

    let error = load_verify(json!({
        "recipes": {},
        "modules": { "nested": { "recipes": {}, "modules": {} } },
    }))
    .unwrap_err();
    assert!(error.contains("submodule `nested`"), "{error}");
    let error = parse(
        Path::new("/nonexistent"),
        &serde_json::from_value(json!({ "modules": {}, "recipes": {} })).unwrap(),
    )
    .unwrap_err();
    assert!(error.contains("no `verify` module"), "{error}");
}

#[test]
fn a_step_needs_its_probe_session_else_its_host() {
    let mut step = catalog_step("fixture.step", None, &["cargo", "test"]);
    assert_eq!(step.required_environment(), "headless");
    for host in HOSTS {
        step.host = Some((*host).to_owned());
        assert_eq!(step.required_environment(), *host);
    }
    step.probe = Some("gpu-adapter-hardware".to_owned());
    assert_eq!(step.required_environment(), "linux-x86_64");
    for probe in ["linux-kde-gui", "macos-gui"] {
        step.probe = Some(probe.to_owned());
        assert_eq!(step.required_environment(), probe);
    }
}

#[test]
fn a_step_bears_tests_when_it_runs_them() {
    for command in [
        &["cargo", "test", "-p", "fixture"][..],
        &["cargo", "test", "-p", "fixture", "--", "--no-run"],
        &["cargo", "nextest", "run", "-p", "fixture"],
        &["dotnet", "test", "fixture.csproj"],
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev",
            "--",
            "kani",
            "--harness",
            "x",
        ],
        &["cargo", "run", "-p", "acacia-acceptance", "--", "catalog"],
    ] {
        let step = catalog_step("fixture.step", None, command);
        assert!(step.is_test_bearing(), "{command:?}");
    }
    for command in [
        &["cargo", "test", "-p", "fixture", "--no-run"][..],
        &["cargo", "nextest", "run", "--no-run"],
        &["cargo", "build", "-p", "fixture"],
        &["cargo", "run", "-p", "acacia-dev", "--", "miri"],
        &["dotnet", "build"],
    ] {
        let step = catalog_step("fixture.step", None, command);
        assert!(!step.is_test_bearing(), "{command:?}");
    }
}

#[test]
fn each_rows_family_runs_in_the_tiers_of_its_rows() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let inventory = CargoInventory::workspace(&root).unwrap();
    let dump = dump::read(&root).unwrap();
    let module = dump.verify_module().unwrap();
    let mut families = BTreeMap::new();
    for (name, recipe) in &module.recipes {
        let attributes = dump::attributes(name, recipe).unwrap();
        if let Some(family) = attributes.metadata.get("rows") {
            let mut groups = attributes.groups;
            groups.sort();
            families.insert(family.clone(), groups);
        }
    }
    for family in ["breadth", "feature-coverage"] {
        let tiers = rows::family(family)
            .unwrap()
            .rows(&root, &inventory)
            .unwrap()
            .iter()
            .flat_map(|row| row.tiers)
            .map(|tier| (*tier).to_owned())
            .collect::<BTreeSet<_>>();
        assert_eq!(
            families.remove(family),
            Some(tiers.into_iter().collect()),
            "{family}"
        );
    }
    assert!(families.is_empty(), "{families:?}");
}
