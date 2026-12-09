use super::*;

fn selection_catalog() -> Catalog {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"[group("setup")]
[metadata("id=setup.producer", "timeout=30", "host=any", "kind=dotnet")]
producer:
    @echo 'Total tests: 1'
    @echo '     Passed: 1'

[group("breadth")]
[metadata("id=breadth.a", "timeout=30", "host=any", "kind=libtest")]
a: producer
    @echo 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s'

[group("breadth")]
[metadata("id=breadth.a-b", "timeout=30", "host=any", "kind=nextest")]
a-b:
    @echo 'Summary [0.01s] 1 test run: 1 passed, 0 skipped'

[group("breadth")]
[group("variants")]
[metadata("id=breadth.a.v", "timeout=30", "host=any", "kind=libtest")]
a-v:
    @echo 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s'

[group("breadth")]
[metadata("id=breadth.dotnet", "timeout=30", "host=any", "kind=dotnet")]
dotnet:
    @echo 'Total tests: 1'
    @echo '     Passed: 1'

[group("other")]
[metadata("id=other.c", "timeout=30", "host=any")]
other:
    @true
"#,
    )
    .unwrap();
    catalog
}

#[test]
fn an_exact_step_excludes_longer_names_and_variants() {
    let catalog = selection_catalog();
    for option in [vec!["--step", "breadth.a"], vec!["--step=breadth.a"]] {
        let output = catalog.run(&[vec!["check", "breadth"], option].concat());
        assert_exit(&output, 0);
        assert_eq!(ran(&output), ["setup.producer", "breadth.a"]);
    }
    let prefix = catalog.run(&["check", "breadth", "--only", "breadth.a"]);
    assert_exit(&prefix, 0);
    assert_eq!(
        ran(&prefix),
        ["setup.producer", "breadth.a", "breadth.a-b", "breadth.a.v"]
    );
}

#[test]
fn exact_steps_and_only_filters_select_their_union_once() {
    let output = selection_catalog().run(&[
        "check",
        "breadth",
        "--step",
        "breadth.a",
        "--step=breadth.dotnet",
        "--step=breadth.a",
        "--only",
        "a-b",
    ]);
    assert_exit(&output, 0);
    assert_eq!(
        ran(&output),
        ["setup.producer", "breadth.a", "breadth.a-b", "breadth.dotnet"]
    );
}

#[test]
fn an_exact_step_must_exist_in_a_selected_tier_and_not_a_skipped_tier() {
    let catalog = selection_catalog();
    for mode in ["check", "plan"] {
        for (options, error) in [
            (vec!["--step", "breadth.unknown"], "unknown step id `breadth.unknown`"),
            (
                vec!["--step=breadth.a.v", "--skip-tier", "variants"],
                "step `breadth.a.v` belongs to skipped tier `variants`",
            ),
            (
                vec!["--step", "other.c"],
                "step `other.c` is in no selected tier; its tiers: any, other",
            ),
            (
                vec!["--step=breadth.a", "--skip-tier=breadth"],
                "step `breadth.a` belongs to skipped tier `breadth`",
            ),
        ] {
            let output = catalog.run(&[vec![mode, "breadth"], options].concat());
            assert_exit(&output, 2);
            assert_eq!(stderr(&output), format!("run-steps: {error}\n"));
        }
    }
}

#[test]
fn kinds_filter_chosen_steps_before_adding_producers_of_every_kind() {
    let output = selection_catalog().run(&["check", "breadth", "--kind", "libtest", "--kind=nextest"]);
    assert_exit(&output, 0);
    assert_eq!(
        ran(&output),
        ["setup.producer", "breadth.a", "breadth.a-b", "breadth.a.v"]
    );
}

#[test]
fn kinds_must_be_known_and_leave_a_chosen_step() {
    let catalog = selection_catalog();
    for mode in ["check", "plan"] {
        let unknown = catalog.run(&[mode, "breadth", "--kind=unknown"]);
        assert_exit(&unknown, 2);
        assert_eq!(
            stderr(&unknown),
            "run-steps: unknown kind `unknown`; known kinds: libtest, nextest, dotnet\n"
        );
        let empty = catalog.run(&[mode, "breadth", "--step=breadth.a", "--kind", "dotnet"]);
        assert_exit(&empty, 2);
        assert_eq!(stderr(&empty), "run-steps: step filters selected no steps\n");
    }
}

#[test]
fn json_plan_with_exact_steps_and_kinds_keeps_its_shape() {
    let output = selection_catalog().run(&[
        "plan",
        "breadth",
        "--step=breadth.a",
        "--step",
        "breadth.dotnet",
        "--only=a-b",
        "--kind=libtest",
        "--json",
    ]);
    assert_exit(&output, 0);
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    let keys = plan.as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>();
    assert_eq!(keys, ["left_out", "only", "steps", "tiers"]);
    assert_eq!(plan["tiers"], json!(["breadth"]));
    assert_eq!(plan["only"], json!(["a-b"]));
    assert_eq!(plan["left_out"], json!([]));
    let steps = plan["steps"].as_array().unwrap();
    assert_eq!(
        steps.iter().map(|step| &step["id"]).collect::<Vec<_>>(),
        ["setup.producer", "breadth.a"]
    );
    assert_eq!(steps[0]["kind"], "dotnet");
    assert_eq!(steps[1]["kind"], "libtest");
}

/// The selection catalog with a covering recipe that keeps the paths it is
/// given and prints the ids in RUN_STEPS_COVERED.
fn covering_catalog() -> Catalog {
    let catalog = selection_catalog();
    let justfile = catalog.root().join("justfile");
    let mut text = fs::read_to_string(&justfile).unwrap();
    text.push_str(
        r#"
[metadata("covering=steps")]
covering paths:
    @printf '%s' {{ quote(paths) }} >"$RUN_STEPS_STATE/covering-paths"
    @for id in $RUN_STEPS_COVERED; do echo "$id"; done
"#,
    );
    fs::write(justfile, text).unwrap();
    catalog
}

fn run_covering(catalog: &Catalog, covered: &str, args: &[&str]) -> Output {
    catalog
        .command(args)
        .env("RUN_STEPS_COVERED", covered)
        .output()
        .unwrap()
}

#[test]
fn covering_paths_choose_the_steps_the_covering_recipe_prints_in_the_selected_tiers() {
    let catalog = covering_catalog();
    let output = run_covering(
        &catalog,
        "breadth.a-b other.c",
        &[
            "check",
            "breadth",
            "--covering",
            "crates/a/src/lib.rs",
            "--covering=a path",
        ],
    );
    assert_exit(&output, 0);
    // other.c is in no selected tier, so it is not chosen.
    assert_eq!(ran(&output), ["breadth.a-b"]);
    assert_eq!(
        catalog.state("covering-paths").as_deref(),
        Some(r#"["crates/a/src/lib.rs","a path"]"#)
    );
    let union = run_covering(
        &catalog,
        "breadth.a-b",
        &[
            "check",
            "breadth",
            "--covering",
            "crates/a/src/lib.rs",
            "--step",
            "breadth.a",
        ],
    );
    assert_exit(&union, 0);
    assert_eq!(ran(&union), ["setup.producer", "breadth.a", "breadth.a-b"]);
}

#[test]
fn covering_needs_one_covering_recipe_that_prints_only_steps() {
    let catalog = covering_catalog();
    for mode in ["check", "plan"] {
        let unknown = run_covering(
            &catalog,
            "breadth.a breadth.gone",
            &[mode, "breadth", "--covering", "x"],
        );
        assert_exit(&unknown, 2);
        assert_eq!(
            stderr(&unknown),
            "run-steps: the covering recipe printed `breadth.gone`, which is not a step\n"
        );
        let none = run_covering(&catalog, "", &[mode, "breadth", "--covering", "x"]);
        assert_exit(&none, 2);
        assert_eq!(stderr(&none), "run-steps: step filters selected no steps\n");
    }
    let without = selection_catalog();
    let output = without.run(&["plan", "breadth", "--covering", "x"]);
    assert_exit(&output, 2);
    assert!(
        stderr(&output).starts_with("run-steps: --covering needs exactly one recipe marked covering=steps in "),
        "{}",
        stderr(&output)
    );
}

#[test]
fn covering_output_larger_than_linux_arg_limit_still_selects_steps() {
    let catalog = selection_catalog();
    let long_id = format!("breadth.{}", "a".repeat(192));
    let covered_file = catalog.root().join("covered.txt");
    // Over 128 KiB (Linux MAX_ARG_STRLEN) of real catalog step ids so passing
    // the JSON array on the jq command line fails with Argument list too long.
    let repeated = format!("{long_id}\n").repeat(800);
    fs::write(&covered_file, repeated).unwrap();
    let justfile = catalog.root().join("justfile");
    let mut text = fs::read_to_string(&justfile).unwrap();
    text.push_str(&format!(
        r#"
[group("breadth")]
[metadata("id={long_id}", "timeout=30", "host=any")]
long-covered:
    @true

[metadata("covering=steps")]
covering paths:
    @cat covered.txt
"#
    ));
    fs::write(justfile, text).unwrap();

    let plan = catalog.run(&["plan", "breadth", "--covering", "crates/a/src/lib.rs", "--json"]);
    assert_exit(&plan, 0);
    let plan_json: Value = serde_json::from_slice(&plan.stdout).unwrap();
    let planned = plan_json["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(planned, [long_id.as_str()]);

    let check = catalog.run(&["check", "breadth", "--covering", "crates/a/src/lib.rs"]);
    assert_exit(&check, 0);
    assert_eq!(ran(&check), [long_id]);
}
