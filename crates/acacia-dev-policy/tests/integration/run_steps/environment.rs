use super::*;
use std::os::unix::fs::PermissionsExt;

pub(super) fn install_checker(root: &Path) {
    fs::create_dir(root.join("preflight-bin")).unwrap();
    let cargo = root.join("preflight-bin/cargo");
    fs::write(&cargo, r#"#!/bin/sh
jq -cn --arg executable "$RUN_STEPS_CHECKER" '{reason:"compiler-artifact",target:{name:"acacia-dev-check",kind:["bin"]},executable:$executable}'
"#).unwrap();
    fs::set_permissions(cargo, fs::Permissions::from_mode(0o755)).unwrap();
    let checker = root.join("checker");
    fs::write(
        &checker,
        r#"#!/bin/sh
for need in "$@"; do
    if [ -n "${RUN_STEPS_UNMET-}" ] && [ "$need" = "$RUN_STEPS_UNMET" ]; then
        jq -cn --arg need "$need" '[{need:$need,reason:"fixture tool is missing",fix:"install fixture tool"}]'
        exit 1
    fi
done
printf '[]\n'
"#,
    )
    .unwrap();
    fs::set_permissions(checker, fs::Permissions::from_mode(0o755)).unwrap();
}

fn catalog() -> Catalog {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"[group("environment")]
[metadata("id=environment.required", "host=any", "timeout=30", "needs=dotnet,mdbook,sccache")]
required:
    @touch "$RUN_STEPS_STATE/started"

[group("environment")]
[metadata("id=environment.plain", "host=any", "timeout=30")]
plain:
    @true

[group("environment")]
[metadata("id=environment.other-host", "host=windows", "timeout=30", "needs=node")]
other-host:
    @touch "$RUN_STEPS_STATE/other"
"#,
    )
    .unwrap();
    catalog
}

#[test]
fn an_unmet_selected_need_stops_before_any_step_and_names_the_fix_and_step() {
    for need in ["dotnet", "mdbook", "sccache"] {
        let catalog = catalog();
        let output = catalog
            .command(&["check", "environment", "--keep-going"])
            .env("RUN_STEPS_UNMET", need)
            .output()
            .unwrap();
        assert_exit(&output, 1);
        for expected in [
            need,
            "fixture tool is missing",
            "install fixture tool",
            "environment.required",
        ] {
            assert!(stderr(&output).contains(expected), "{}", stderr(&output));
        }
        assert!(ran(&output).is_empty());
        assert!(catalog.state("started").is_none());
    }
}

#[test]
fn unselected_and_other_host_needs_do_not_block_the_run() {
    let catalog = catalog();
    for (args, unmet) in [
        (vec!["check", "environment", "--only", "plain"], "dotnet"),
        (vec!["check", "environment"], "node"),
    ] {
        let output = catalog.command(&args).env("RUN_STEPS_UNMET", unmet).output().unwrap();
        assert_exit(&output, 0);
        assert!(ran(&output).contains(&"environment.plain".to_owned()));
        assert!(catalog.state("other").is_none());
    }
}

#[test]
fn met_needs_allow_the_selected_steps_to_run() {
    let catalog = catalog();
    let output = catalog.run(&["plan", "environment", "--json"]);
    assert_exit(&output, 0);
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(plan["steps"][0]["needs"], json!(["dotnet", "mdbook", "sccache"]));
    let output = catalog.run(&["check", "environment"]);
    assert_exit(&output, 0);
    assert!(stdout(&output).contains("satisfy environment requirements"));
    assert!(catalog.state("started").is_some());
}

#[test]
fn rows_inherit_their_recipes_needs_before_environment_admission() {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"[group("environment")]
[metadata("rows=fixture", "needs=dotnet")]
rows:
    @cat rows.jsonl
"#,
    )
    .unwrap();
    fs::write(
        catalog.root().join("rows.jsonl"),
        json!({
            "id": "environment.row", "command": ["touch", catalog.root().join("state/started")],
            "timeout": 30, "tiers": ["environment"], "host": ["any"], "needs": ["node"]
        })
        .to_string(),
    )
    .unwrap();
    let output = catalog.run(&["plan", "environment", "--json"]);
    assert_exit(&output, 0);
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(plan["steps"][0]["needs"], json!(["dotnet", "node"]));
    for need in ["dotnet", "node"] {
        let output = catalog
            .command(&["check", "environment"])
            .env("RUN_STEPS_UNMET", need)
            .output()
            .unwrap();
        assert_exit(&output, 1);
        assert!(stderr(&output).contains("environment.row"));
        assert!(catalog.state("started").is_none());
    }
}

#[test]
fn invalid_row_and_family_needs_are_catalog_errors() {
    for (family, needs, expected) in [
        ("", json!("dotnet"), "needs must be an array of strings"),
        ("", json!(["unknown"]), "unknown need `unknown`"),
        ("", json!(["dotnet", "dotnet"]), "need `dotnet` is named twice"),
        (", \"needs=unknown\"", json!([]), "unknown need `unknown`"),
        (", \"needs=dotnet,dotnet\"", json!([]), "need `dotnet` is named twice"),
    ] {
        let catalog = Catalog::new();
        fs::write(
            catalog.root().join("justfile"),
            format!("[group(\"environment\")]\n[metadata(\"rows=fixture\"{family})]\nrows:\n    @cat rows.jsonl\n"),
        )
        .unwrap();
        fs::write(
            catalog.root().join("rows.jsonl"),
            json!({
                "id": "environment.row", "command": ["true"], "timeout": 30,
                "tiers": ["environment"], "host": ["any"], "needs": needs
            })
            .to_string(),
        )
        .unwrap();
        let output = catalog.run(&["plan", "environment"]);
        assert_exit(&output, 2);
        assert!(stderr(&output).contains(expected), "{}", stderr(&output));
    }
}

#[test]
fn private_steps_receive_shared_fixture_bindings() {
    let catalog = Catalog::new();
    let directory = catalog.root();
    let justfile = directory.as_path().join("justfile");
    fs::write(
        &justfile,
        r#"[private]
[group("fixture")]
[metadata("id=fixture.env", "host=any", "timeout=30", "fixtures=editor-dotnet")]
read:
    @printf '%s' "$ACACIA_EDITOR_DOTNET_DIR" > "$RESULT"
"#,
    )
    .unwrap();
    let result = directory.as_path().join("result");
    let output = catalog
        .command(&["check", "fixture"])
        .env("RESULT", &result)
        .output()
        .unwrap();
    assert_exit(&output, 0);
    assert_eq!(
        fs::read_to_string(result).unwrap(),
        fs::canonicalize(directory.as_path())
            .unwrap()
            .join("target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug")
            .to_str()
            .unwrap()
    );
}

/// A producer that stages files beside the chosen steps' test executables
/// builds them as the steps do, from the variables as one JSON object.
#[test]
fn step_variables_reach_the_chosen_steps_and_their_producers_only_as_one_object() {
    let catalog = Catalog::new();
    fs::write(
        catalog.root().join("justfile"),
        r#"[group("setup")]
[metadata("id=setup.made", "timeout=30", "host=any")]
made:
    @printf '%s|%s\n' "${STEP_VALUE-unset}" "${ACACIA_CHECK_STEP_ENV-unset}" > "$RUN_STEPS_STATE/made"

[group("env")]
[metadata("id=env.test", "timeout=30", "host=any")]
test: made
    @printf '%s|%s\n' "${STEP_VALUE-unset}" "${ACACIA_CHECK_STEP_ENV-unset}" > "$RUN_STEPS_STATE/test"
"#,
    )
    .unwrap();
    let output = catalog.run(&[
        "check",
        "env",
        "--env",
        "STEP_VALUE=first",
        "--env=STEP_VALUE=a=b c",
        "--env",
        "OTHER=\"quoted\"",
    ]);
    assert_exit(&output, 0);
    assert_eq!(ran(&output), ["setup.made", "env.test"]);
    assert_eq!(
        catalog.state("made").as_deref(),
        Some("unset|{\"STEP_VALUE\":\"a=b c\",\"OTHER\":\"\\\"quoted\\\"\"}\n")
    );
    assert_eq!(catalog.state("test").as_deref(), Some("a=b c|unset\n"));

    let output = catalog.run(&["check", "env"]);
    assert_exit(&output, 0);
    assert_eq!(catalog.state("made").as_deref(), Some("unset|unset\n"));
}

#[test]
fn a_steps_own_environment_and_unset_outrank_step_variables() {
    let catalog = Catalog::new();
    let output = catalog.run(&[
        "check",
        "rows",
        "--step",
        "rows.env",
        "--env",
        "ROW_VALUE=other",
        "--env",
        "RUN_STEPS_GONE=present",
    ]);
    assert_exit(&output, 0);
    assert_eq!(ran(&output), ["rows.env"]);
    assert_eq!(
        catalog.state("row"),
        Some(format!("two words|unset|{}\n", catalog.root().display()))
    );
}

#[test]
fn step_variables_need_a_name_and_a_check() {
    let catalog = Catalog::new();
    for variable in ["NO_VALUE", "1BAD=x", "=x", "BAD-NAME=x"] {
        let output = catalog.run(&["check", "basic", "--env", variable]);
        assert_exit(&output, 2);
        assert_eq!(
            stderr(&output),
            format!("run-steps: --env takes <name>=<value>, not `{variable}`\n")
        );
    }
    let plan = catalog.run(&["plan", "basic", "--env", "STEP_VALUE=x"]);
    assert_exit(&plan, 2);
    assert!(stderr(&plan).starts_with("usage: run-steps"), "{}", stderr(&plan));
}

#[test]
fn plan_json_includes_recipe_env_attributes_over_fixture_bindings() {
    let catalog = Catalog::new();
    let directory = catalog.root();
    fs::write(
        directory.as_path().join("justfile"),
        r#"[private]
[group("gpu")]
[metadata("id=gpu.sample", "host=any", "timeout=30", "fixtures=import-worker")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("SAMPLE_DIR", justfile_directory() / "target/sample")]
[env("SAMPLE_OS", if os() == "macos" { "macos" } else if os() == "windows" { "windows" } else { "linux" })]
sample:
    @true
"#,
    )
    .unwrap();
    let output = catalog.run(&["plan", "gpu", "--json"]);
    assert_exit(&output, 0);
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    let root = fs::canonicalize(directory.as_path()).unwrap();
    let expected_os = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    };
    let worker = format!(
        "{}/target/acacia-dev/import-fixture-worker/debug/acacia-import-worker",
        root.display()
    );
    assert_eq!(
        plan["steps"][0]["env"],
        json!({
            "ACACIA_IMPORT_FIXTURE_WORKER_PATH": worker,
            "ACACIA_REQUIRE_GPU": "1",
            "ACACIA_GPU_TEST_ADAPTER": "any",
            "SAMPLE_DIR": format!("{}/target/sample", root.display()),
            "SAMPLE_OS": expected_os,
        })
    );
}
