use serde_json::{Value, json};

use super::*;
use crate::cargo_inventory::InventoryKind;
pub(crate) use crate::test_support::{
    catalog_step, fixture_inventory, fixture_target, fixture_test, gated_module, owned,
};

#[path = "animation_gate.rs"]
mod animation_gate;
#[path = "behavior_gate.rs"]
mod behavior_gate;
#[path = "bin_uplift/mod.rs"]
mod bin_uplift;
#[path = "browser.rs"]
mod browser;
#[path = "host_labels.rs"]
mod host_labels;
mod needs;
#[path = "resources.rs"]
mod resources;

fn recipe(attributes: Value, body: &[&str]) -> Value {
    json!({
        "attributes": attributes,
        "body": body.iter().map(|line| [*line]).collect::<Vec<_>>(),
        "dependencies": [],
        "parameters": [],
        "priors": 0,
        "private": true,
        "shebang": false,
    })
}

fn step_recipe(id: &str) -> Value {
    recipe(
        json!([{ "metadata": [format!("id={id}"), "host=any".to_owned()] }]),
        &["cargo build -p fixture"],
    )
}

fn build_groups_recipe(attributes: Value) -> Value {
    recipe(
        attributes,
        &["@cargo run --quiet -p acacia-dev-catalog --locked -- build-groups"],
    )
}

fn with(mut recipe: Value, key: &str, value: Value) -> Value {
    recipe[key] = value;
    recipe
}

fn load_verify(verify: Value) -> Result<Vec<CatalogStep>, String> {
    let dump = serde_json::from_value::<dump::Dump>(json!({ "modules": { "verify": verify }, "recipes": {} }))
        .expect("a dump");
    // Only a rows recipe or a narrow profile reads the workspace, and these
    // have neither.
    let fixtures = BTreeMap::from([(
        "import-worker".to_owned(),
        BTreeMap::from([(
            "ACACIA_IMPORT_FIXTURE_WORKER_PATH".to_owned(),
            "target/fixture-worker".to_owned(),
        )]),
    )]);
    parse(Path::new("/nonexistent"), &dump, &fixtures, None).map_err(|error| error.to_string())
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
                "probe=macos-gui,gpu-adapter-hardware",
                "resource=gpu,ui-session",
                "kind=libtest",
                "optional=true",
                "packages=acacia-audio,acacia-ui",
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
        "private": true,
        "shebang": false,
    });
    let steps = load_recipes(json!({
        "consumer": consumer,
        "helper": with(recipe(json!([]), &["echo \"helper\""]), "private", json!(true)),
        "producer": recipe(
            json!([{ "group": "fast" }, { "metadata": ["id=fixture.producer", "host=any"] }]),
            &["cargo build -p fixture"],
        ),
    }))
    .unwrap();
    assert_eq!(
        steps,
        [
            CatalogStep {
                id: "fixture.consumer".to_owned(),
                needs: Vec::new(),
                tiers: owned(&["all", "fast", "macos"]),
                host: "macos-aarch64".to_owned(),
                probes: owned(&["macos-gui", "gpu-adapter-hardware"]),
                resources: owned(&["gpu", "ui-session"]),
                kind: Some("libtest".to_owned()),
                packages: owned(&["acacia-audio", "acacia-ui"]),
                profile_full: false,
                rewritten: false,
                left_out_reason: None,
                env: BTreeMap::from([
                    ("FROM_HOST".to_owned(), EnvValue::Literal("this".to_owned())),
                    ("NOT_FROM_HOST".to_owned(), EnvValue::Literal("other".to_owned()),),
                    ("OUTPUT".to_owned(), EnvValue::Workspace("target/out.json".to_owned()),),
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
                tiers: owned(&["fast", "any"]),
                ..catalog_step("fixture.producer", None, &["cargo", "build", "-p", "fixture"])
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
            json!([{ "env": ["KEY", value] }, { "metadata": ["id=fixture.step", "host=any"] }]),
            &["cargo build"],
        )
    };
    for (recipes, expected) in [
        (
            json!({ "a": with(step.clone(), "private", json!(false)) }),
            "steps, rows and groups recipes are private",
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
            json!({ "a": metadata(&["id=fixture.step"]) }),
            "host must name where the step runs, `any` if anywhere",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "host=moon"]) }),
            "host `moon` is not one of",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "host=any", "probe=macos-gui,"]) }),
            "probe lists an empty kind",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "host=any", "profile=2d"]) }),
            "profile `2d` must be `full`",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "host=any", "probe=qemu,qemu"]) }),
            "probe `qemu` is named twice",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "host=any", "resource=gpu,disk"]) }),
            "resource `disk` is not one of",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "host=any", "resource=gpu,gpu"]) }),
            "resource `gpu` is named twice",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "host=any", "kind=junit"]) }),
            "kind `junit` is not one of",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "host=any", "packages=acacia-moon"]) }),
            "package `acacia-moon` is neither a catalog package nor `every`",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "host=any", "packages=every,acacia-audio"]) }),
            "`packages=every` names no other package",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "host=any", "packages=acacia-ui,acacia-ui"]) }),
            "package `acacia-ui` is named twice",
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
                &["cargo run -p acacia-dev-catalog -- breadth"],
            ) }),
            "a rows recipe runs only `@cargo run --quiet -p acacia-dev-catalog --locked -- breadth`",
        ),
        (
            json!({ "a": metadata(&["id=fixture.step", "groups=build"]) }),
            "a step cannot also be a groups recipe",
        ),
        (
            json!({ "a": recipe(json!([{ "metadata": ["groups=build", "rows=breadth"] }]), &["x"]) }),
            "a groups recipe has only `groups` metadata, not `rows`",
        ),
        (
            json!({ "a": build_groups_recipe(json!([{ "metadata": ["groups=tests"] }])) }),
            "`groups=tests` names no groups; the catalog has `groups=build`",
        ),
        (
            json!({ "a": build_groups_recipe(json!([{ "group": "fast" }, { "metadata": ["groups=build"] }])) }),
            "a groups recipe is no step, so it has no tier `fast`",
        ),
        (
            json!({ "a": recipe(
                json!([{ "metadata": ["groups=build"] }]),
                &["cargo run -p acacia-dev-catalog -- build-groups"],
            ) }),
            "a groups recipe runs only `@cargo run --quiet -p acacia-dev-catalog --locked -- build-groups`",
        ),
        (
            json!({
                "a": build_groups_recipe(json!([{ "metadata": ["groups=build"] }])),
                "b": build_groups_recipe(json!([{ "metadata": ["groups=build"] }])),
            }),
            "recipe `verify::b`: the catalog has one groups recipe, `verify::a`",
        ),
    ] {
        let error = load_recipes(recipes).unwrap_err();
        assert!(error.contains(expected), "{expected}: {error}");
    }
    assert_eq!(
        load_recipes(json!({ "a": build_groups_recipe(json!([{ "metadata": ["groups=build"] }])) })),
        Ok(Vec::new())
    );

    let error = load_verify(json!({
        "recipes": {},
        "modules": { "nested": { "recipes": {}, "modules": {} } },
    }))
    .unwrap_err();
    assert!(error.contains("submodule `nested`"), "{error}");
    let error = parse(
        Path::new("/nonexistent"),
        &serde_json::from_value(json!({ "modules": {}, "recipes": {} })).unwrap(),
        &BTreeMap::new(),
        None,
    )
    .unwrap_err();
    assert!(error.to_string().contains("no `verify` module"), "{error}");
}

/// A narrow profile rescopes a scoped host's step against the workspace's
/// packages; the full profile and no profile keep it as its recipe writes it.
#[test]
fn only_a_narrow_profile_rewrites_the_steps() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let dump = serde_json::from_value::<dump::Dump>(json!({
        "modules": { "verify": { "recipes": { "a": recipe(
            json!([{ "metadata": ["id=fast.a", "host=any"] }]),
            &["cargo build -p acacia-cli --locked"],
        ) }, "modules": {} } },
        "recipes": {},
    }))
    .unwrap();
    let steps = |profile: Option<&ResolvedEnginePackages>| parse(&root, &dump, &BTreeMap::new(), profile).unwrap();
    let written = steps(None);
    assert_eq!(
        written[0].command,
        owned(&["cargo", "build", "-p", "acacia-cli", "--locked"])
    );
    assert!(!written[0].rewritten);
    let bundled = |id| {
        acacia_engine_packages::resolve_bundled_editor_build_profile(id)
            .unwrap()
            .packages
    };
    assert_eq!(steps(Some(&bundled("full"))), written);
    let narrow = steps(Some(&bundled("2d")));
    assert!(narrow[0].rewritten, "{:?}", narrow[0]);
    assert!(
        narrow[0].command.iter().any(|word| word == "--no-default-features"),
        "{:?}",
        narrow[0].command
    );
}

#[test]
fn a_step_needs_its_probe_session_else_its_host() {
    let mut step = catalog_step("fixture.step", None, &["cargo", "test"]);
    assert_eq!(step.required_environment(), "headless");
    step.host = "per-host".to_owned();
    assert_eq!(step.required_environment(), "headless");
    step.host = "any-dev-only-host".to_owned();
    assert_eq!(step.required_environment(), "dev-only-host");
    for host in HOSTS
        .iter()
        .filter(|host| !matches!(**host, "any" | "per-host" | "any-dev-only-host"))
    {
        step.host = (*host).to_owned();
        assert_eq!(step.required_environment(), *host);
    }
    step.host = "linux-x86_64".to_owned();
    step.probes = vec!["gpu-adapter-hardware".to_owned()];
    assert_eq!(step.required_environment(), "linux-x86_64");
    for probe in ["linux-kde-gui", "macos-gui"] {
        step.probes = vec!["gpu-adapter-hardware".to_owned(), probe.to_owned()];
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
            "acacia-dev-formal",
            "--",
            "kani",
            "--harness",
            "x",
        ],
    ] {
        let step = catalog_step("fixture.step", None, command);
        assert!(step.is_test_bearing(), "{command:?}");
        if command[0] == "cargo" {
            let mut locked = command.to_vec();
            let separator = locked.iter().position(|word| *word == "--").unwrap_or(locked.len());
            locked.insert(separator, "--locked");
            assert!(
                catalog_step("fixture.locked", None, &locked).is_test_bearing(),
                "{locked:?}"
            );
        }
    }
    for command in [
        &["cargo", "test", "-p", "fixture", "--no-run"][..],
        &["cargo", "nextest", "run", "--no-run"],
        &["cargo", "build", "-p", "fixture"],
        &["cargo", "run", "-p", "acacia-dev-formal", "--", "miri"],
        &["dotnet", "build"],
        &["cargo", "run", "-p", "acacia-dev-formal", "--", "--locked", "kani"],
    ] {
        let step = catalog_step("fixture.step", None, command);
        assert!(!step.is_test_bearing(), "{command:?}");
        if command[0] == "cargo" {
            let mut locked = command.to_vec();
            let separator = locked.iter().position(|word| *word == "--").unwrap_or(locked.len());
            locked.insert(separator, "--locked");
            assert!(
                !catalog_step("fixture.locked", None, &locked).is_test_bearing(),
                "{locked:?}"
            );
        }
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
        assert_eq!(families.remove(family), Some(tiers.into_iter().collect()), "{family}");
    }
    assert!(families.is_empty(), "{families:?}");
}

#[test]
fn the_step_runner_reads_the_build_groups_from_one_recipe() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let dump = dump::read(&root).unwrap();
    let module = dump.verify_module().unwrap();
    let sources = module
        .recipes
        .iter()
        .filter_map(|(name, recipe)| dump::attributes(name, recipe).unwrap().metadata.get("groups").cloned())
        .collect::<Vec<_>>();
    assert_eq!(sources, ["build"]);
}

#[test]
fn host_metadata_supplies_the_host_tier_without_group_repetition() {
    for (host, tier) in [
        ("any", "any"),
        ("any-dev-only-host", "any-dev-only-host"),
        ("per-host", "host"),
        ("linux-x86_64", "linux"),
        ("macos-aarch64", "macos"),
        ("dev-only-host", "dev-only-host"),
        ("android-ndk", "android"),
    ] {
        let steps = load_recipes(json!({"step": recipe(
            json!([{"group":"quality"}, {"metadata":["id=fixture.step", format!("host={host}")]}]),
            &["cargo build -p fixture"]
        )}))
        .unwrap();
        assert_eq!(steps[0].tiers, ["quality", tier]);
    }
}

#[test]
fn shared_fixture_environment_is_resolved_and_validated() {
    let make = |names: &str| {
        load_recipes(json!({"step": recipe(
            json!([{"metadata":["id=fixture.step", "host=any", format!("fixtures={names}")]}]),
            &["cargo build -p fixture"]
        )}))
    };
    let steps = make("import-worker").unwrap();
    assert_eq!(
        steps[0].env["ACACIA_IMPORT_FIXTURE_WORKER_PATH"],
        EnvValue::Workspace("target/fixture-worker".to_owned())
    );
    assert!(make("missing").unwrap_err().contains("unknown fixture environment"));
    assert!(make("import-worker,import-worker").unwrap_err().contains("named twice"));
}
