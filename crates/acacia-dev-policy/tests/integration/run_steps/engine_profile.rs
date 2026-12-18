use super::*;

fn profile_catalog() -> Catalog {
    let catalog = Catalog::new();
    let root = catalog.root();
    fs::write(
        root.join("justfile"),
        r#"[metadata("engine-profile=resolve")]
engine-profile selector="":
    @printf '%s\n' {{ quote(selector) }} >"$RUN_STEPS_STATE/profile-args"
    @sh resolve-profile.sh {{ quote(selector) }}

[group("demo")]
[metadata("id=demo.rewritten", "timeout=30", "host=any")]
demo-rewritten:
    @printf 'unrewritten\n' >"$RUN_STEPS_STATE/rewritten"

[group("demo")]
[metadata("id=demo.full-only", "timeout=30", "host=any", "profile=full")]
demo-full-only:
    @printf '%s\n' "$ACACIA_ENGINE_PROFILE" >"$RUN_STEPS_STATE/full-only"

[group("demo")]
[metadata("id=demo.consumer", "timeout=30", "host=any")]
demo-consumer: demo-full-only
    @printf 'ran\n' >"$RUN_STEPS_STATE/consumer"

[group("demo")]
[metadata("id=demo.outside", "timeout=30", "host=any")]
demo-outside:
    @printf 'outside\n' >"$RUN_STEPS_STATE/outside"

[group("demo")]
[metadata("id=demo.plain", "timeout=30", "host=any")]
demo-plain:
    @printf '%s|%s|%s\n' \
        "$ACACIA_ENGINE_PROFILE" \
        "${AcaciaEnginePackageDefines-unset}" \
        "${AcaciaDotnetOutputRoot-unset}" >"$RUN_STEPS_STATE/plain"

[group("demo")]
[metadata("id=demo.dotnet-test", "timeout=30", "host=any", "kind=dotnet")]
demo-dotnet-test:
    @printf '%s|%s\n' \
        "${AcaciaEnginePackageDefines-unset}" \
        "${AcaciaDotnetOutputRoot-unset}" >"$RUN_STEPS_STATE/dotnet-test"
    @echo 'Total tests: 1'
    @echo '     Passed: 1'

[group("demo")]
[metadata("id=demo.dotnet-build", "timeout=30", "host=any")]
demo-dotnet-build:
    @printf '%s|%s\n' \
        "${AcaciaEnginePackageDefines-unset}" \
        "${AcaciaDotnetOutputRoot-unset}" >"$RUN_STEPS_STATE/dotnet-build"
    @sh -c 'true'
    dotnet build --version >/dev/null 2>&1 || true

[group("demo")]
[metadata("rows=breadth")]
rows-breadth:
    @printf '%s\n' "$ACACIA_ENGINE_PROFILE" >"$RUN_STEPS_STATE/rows-profile"
    @sh rows-profile.sh

[metadata("groups=build")]
build-groups:
    @printf '%s\n' "$ACACIA_ENGINE_PROFILE" >"$RUN_STEPS_STATE/groups-profile"
    @sh groups-profile.sh
"#,
    )
    .unwrap();
    let full_json = json!({
        "source": "given",
        "selector": "full",
        "label": "full",
        "full": true,
        "requested": ["acacia-editor"],
        "enabled": ["acacia-core", "acacia-editor", "acacia-rendering3d"],
        "enabled_csv": "acacia-core,acacia-editor,acacia-rendering3d",
        "managed_defines": "",
        "dotnet_output_root": "",
    });
    let two_d_json = json!({
        "source": "given",
        "selector": "2d",
        "label": "2d",
        "full": false,
        "requested": ["acacia-editor", "acacia-rendering2d"],
        "enabled": ["acacia-core", "acacia-editor", "acacia-rendering2d"],
        "enabled_csv": "acacia-core,acacia-editor,acacia-rendering2d",
        "managed_defines": "ACACIA_ENGINE_PACKAGE_FILTERED;ACACIA_ENGINE_PACKAGE_ACACIA_CORE",
        "dotnet_output_root": "/tmp/acacia-dotnet-2d",
    });
    let default_json = json!({
        "source": "default",
        "selector": "core",
        "label": "core",
        "full": false,
        "requested": [],
        "enabled": ["acacia-core"],
        "enabled_csv": "acacia-core",
        "managed_defines": "ACACIA_ENGINE_PACKAGE_FILTERED;ACACIA_ENGINE_PACKAGE_ACACIA_CORE",
        "dotnet_output_root": "/tmp/acacia-dotnet-core",
    });
    fs::write(
        root.join("resolve-profile.sh"),
        format!(
            "#!/bin/sh\nset -eu\nselector=$1\n\
             if [ \"$selector\" = full ]; then\n  printf '%s\\n' '{full_json}'\n\
             elif [ \"$selector\" = 2d ]; then\n  printf '%s\\n' '{two_d_json}'\n\
             elif [ -z \"$selector\" ]; then\n  printf '%s\\n' '{default_json}'\n\
             else\n  echo \"unknown profile $selector\" >&2\n  exit 1\nfi\n"
        ),
    )
    .unwrap();
    let row_full = json!({
        "id": "breadth.row",
        "name": "Breadth row",
        "command": ["sh", "-c", "printf row-full > \"$RUN_STEPS_STATE/row\""],
        "timeout": 30,
        "tiers": ["demo"],
        "host": ["any"],
    });
    let row_narrow = json!({
        "id": "breadth.row",
        "name": "Breadth row",
        "command": ["sh", "-c", "printf row-narrow > \"$RUN_STEPS_STATE/row\""],
        "timeout": 30,
        "tiers": ["demo"],
        "host": ["any"],
        "profile_reason": "outside profile",
    });
    fs::write(
        root.join("rows-profile.sh"),
        format!(
            "#!/bin/sh\nset -eu\n\
             if [ \"$ACACIA_ENGINE_PROFILE\" = \"acacia-core,acacia-editor,acacia-rendering3d\" ]; then\n\
               cat <<'EOF'\n{row_full}\nEOF\n\
             else\n\
               cat <<'EOF'\n{row_narrow}\nEOF\n\
             fi\n"
        ),
    )
    .unwrap();
    let rewritten_group = json!({
        "id": "demo.rewritten",
        "command": [
            "sh",
            "-c",
            "printf '%s|%s' \"$STEP_ATTR\" \"$CALLER_VAR\" >> \"$RUN_STEPS_STATE/rewritten\""
        ],
        "lines": [
            ["sh", "-c", "printf 'first|' > \"$RUN_STEPS_STATE/rewritten\""],
            [
                "sh",
                "-c",
                "printf '%s|%s|%s' \"$STEP_ATTR\" \"$CALLER_VAR\" \"$ACACIA_ENGINE_PROFILE\" \
                 >> \"$RUN_STEPS_STATE/rewritten\""
            ]
        ],
        "env": {"STEP_ATTR": "from-attr"},
    });
    let outside_group = json!({"id": "demo.outside", "profile_reason": "outside profile"});
    fs::write(
        root.join("groups-profile.sh"),
        format!(
            "#!/bin/sh\nset -eu\n\
             if [ \"$ACACIA_ENGINE_PROFILE\" != \"acacia-core,acacia-editor,acacia-rendering3d\" ]; then\n\
               cat <<'EOF'\n{rewritten_group}\n{outside_group}\nEOF\n\
             fi\n"
        ),
    )
    .unwrap();
    catalog
}

#[test]
fn narrow_engine_profile_rewrites_steps_leaves_out_with_reasons_and_scopes_dotnet() {
    let catalog = profile_catalog();
    let plan = catalog.run(&["plan", "demo", "--engine-profile", "2d"]);
    assert_exit(&plan, 0);
    let plan_stdout = stdout(&plan);
    assert!(
        plan_stdout
            .contains("engine profile: 2d (given; 3 packages: acacia-core, acacia-editor, acacia-rendering2d)\n"),
        "{plan_stdout}"
    );
    assert!(plan_stdout.contains("left out: 4 steps\n"), "{plan_stdout}");
    assert!(plan_stdout.contains("demo.full-only  (full only)\n"), "{plan_stdout}");
    assert!(
        plan_stdout.contains("demo.consumer  (after demo.full-only)\n"),
        "{plan_stdout}"
    );
    assert!(
        plan_stdout.contains("demo.outside  (outside profile)\n"),
        "{plan_stdout}"
    );
    assert!(
        plan_stdout.contains("breadth.row  (outside profile)\n"),
        "{plan_stdout}"
    );

    let plan_json = catalog.run(&["plan", "demo", "--engine-profile=2d", "--json"]);
    assert_exit(&plan_json, 0);
    let data: Value = serde_json::from_slice(&plan_json.stdout).unwrap();
    assert_eq!(data["engine_profile"]["source"], "given");
    assert_eq!(data["engine_profile"]["label"], "2d");
    assert_eq!(data["engine_profile"]["full"], false);
    assert_eq!(
        data["engine_profile"]["enabled"],
        json!(["acacia-core", "acacia-editor", "acacia-rendering2d"])
    );
    let rewritten = data["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["id"] == "demo.rewritten")
        .unwrap();
    assert_eq!(rewritten["command"][0], "sh");
    let left_out = data["left_out"].as_array().unwrap();
    let reason_of = |id: &str| left_out.iter().find(|step| step["id"] == id).unwrap()["profile_reason"].clone();
    assert_eq!(reason_of("demo.full-only"), "full only");
    assert_eq!(reason_of("demo.outside"), "outside profile");
    assert_eq!(reason_of("breadth.row"), "outside profile");
    assert_eq!(reason_of("demo.consumer"), Value::Null);

    let logs = catalog.root().join("logs-2d");
    let check = catalog.run(&[
        "check",
        "demo",
        "--engine-profile",
        "2d",
        "--env",
        "CALLER_VAR=from-caller",
        "--log-dir",
        logs.to_str().unwrap(),
    ]);
    assert_exit(&check, 0);
    assert_eq!(
        ran(&check),
        ["demo.rewritten", "demo.plain", "demo.dotnet-test", "demo.dotnet-build"]
    );
    // Generators received ACACIA_ENGINE_PROFILE.
    assert_eq!(
        catalog.state("rows-profile").as_deref(),
        Some("acacia-core,acacia-editor,acacia-rendering2d\n")
    );
    assert_eq!(
        catalog.state("groups-profile").as_deref(),
        Some("acacia-core,acacia-editor,acacia-rendering2d\n")
    );
    // Rewritten recipe ran its rewritten multi-line body with env attributes and --env.
    assert_eq!(
        catalog.state("rewritten").as_deref(),
        Some("first|from-attr|from-caller|acacia-core,acacia-editor,acacia-rendering2d")
    );
    // Non-dotnet step saw ACACIA_ENGINE_PROFILE but NOT dotnet defines/output root.
    assert_eq!(
        catalog.state("plain").as_deref(),
        Some("acacia-core,acacia-editor,acacia-rendering2d|unset|unset\n")
    );
    // Dotnet steps saw both AcaciaEnginePackageDefines and AcaciaDotnetOutputRoot.
    let expected_dotnet = "ACACIA_ENGINE_PACKAGE_FILTERED;ACACIA_ENGINE_PACKAGE_ACACIA_CORE|/tmp/acacia-dotnet-2d\n";
    assert_eq!(catalog.state("dotnet-test").as_deref(), Some(expected_dotnet));
    assert_eq!(catalog.state("dotnet-build").as_deref(), Some(expected_dotnet));
    assert_eq!(catalog.state("full-only"), None);
    assert_eq!(catalog.state("consumer"), None);
    assert_eq!(catalog.state("outside"), None);
    assert_eq!(catalog.state("row"), None);

    let check_stdout = stdout(&check);
    let expected_summary = concat!(
        "run-steps: engine profile 2d (given), 4 passed, 0 failed, 0 timed out, ",
        "0 unavailable, 0 not run, 4 left out (1 full only, 2 outside profile, 1 after producer)\n"
    );
    assert!(check_stdout.contains(expected_summary), "{check_stdout}");
    let steps_json: Value = serde_json::from_str(&fs::read_to_string(logs.join("steps.json")).unwrap()).unwrap();
    assert_eq!(steps_json["engine_profile"]["label"], "2d");
    assert_eq!(steps_json["engine_profile"]["source"], "given");
    assert_eq!(steps_json["summary"]["left_out"], 4);
}

#[test]
fn core_default_and_full_engine_profile_behave_as_specified() {
    let catalog = profile_catalog();

    // No --engine-profile: the recipe gets an empty selector and its core
    // default is named as the default.
    let default = catalog.run(&["plan", "demo"]);
    assert_exit(&default, 0);
    let text = stdout(&default);
    assert!(
        text.contains("engine profile: core (default; 1 package: acacia-core)\n"),
        "{text}"
    );
    assert_eq!(catalog.state("profile-args").as_deref(), Some("\n"));
    let default_check = catalog.run(&["check", "demo"]);
    assert_exit(&default_check, 0);
    assert_eq!(catalog.state("plain").as_deref(), Some("acacia-core|unset|unset\n"));
    assert_eq!(catalog.state("full-only"), None);
    assert!(
        stdout(&default_check).contains("run-steps: engine profile core (default), 4 passed"),
        "{}",
        stdout(&default_check)
    );

    // Explicit `full` runs profile=full steps, leaves dotnet vars unset, and runs original recipe.
    let full_check = catalog.run(&["check", "demo", "--engine-profile", "full"]);
    assert_exit(&full_check, 0);
    assert_eq!(catalog.state("rewritten").as_deref(), Some("unrewritten\n"));
    assert_eq!(
        catalog.state("full-only").as_deref(),
        Some("acacia-core,acacia-editor,acacia-rendering3d\n")
    );
    assert_eq!(catalog.state("consumer").as_deref(), Some("ran\n"));
    assert_eq!(catalog.state("dotnet-test").as_deref(), Some("unset|unset\n"));
    assert_eq!(catalog.state("dotnet-build").as_deref(), Some("unset|unset\n"));
    assert_eq!(catalog.state("row").as_deref(), Some("row-full"));
    assert!(
        stdout(&full_check).contains("run-steps: engine profile full (given), 8 passed"),
        "{}",
        stdout(&full_check)
    );
    assert!(
        stdout(&full_check).ends_with(", 0 left out\n"),
        "{}",
        stdout(&full_check)
    );
}

#[test]
fn engine_profile_validation_and_all_left_out_errors_exit_2() {
    let catalog = profile_catalog();
    let only_full = catalog.run(&["plan", "demo", "--step", "demo.full-only", "--engine-profile", "2d"]);
    assert_exit(&only_full, 2);
    assert!(
        stderr(&only_full).contains("no selected step runs here under engine profile 2d (full only)"),
        "{}",
        stderr(&only_full)
    );

    let empty_flag = catalog.run(&["plan", "demo", "--engine-profile", ""]);
    assert_exit(&empty_flag, 2);
    assert_eq!(stderr(&empty_flag), "run-steps: --engine-profile must not be empty\n");

    let bad_tiers = catalog.run(&["tiers", "--engine-profile", "2d"]);
    assert_exit(&bad_tiers, 2);

    // Without an engine-profile recipe, --engine-profile fails cleanly.
    let without = Catalog::new();
    let missing_recipe = without.run(&["plan", "basic", "--engine-profile", "2d"]);
    assert_exit(&missing_recipe, 2);
    assert!(
        stderr(&missing_recipe).contains("--engine-profile needs exactly one recipe marked engine-profile=resolve"),
        "{}",
        stderr(&missing_recipe)
    );

    // Invalid profile metadata value is rejected.
    let dir = tempfile::Builder::new().prefix("run steps ").tempdir().unwrap();
    let justfile = dir.path().join("justfile");
    fs::write(
        &justfile,
        r#"[group("t")]
[metadata("id=bad.profile", "timeout=5", "host=any", "profile=2d")]
bad-profile:
    @true
"#,
    )
    .unwrap();
    let invalid = runner(&justfile, &["plan", "t"]).output().unwrap();
    assert_exit(&invalid, 2);
    assert!(
        stderr(&invalid).contains("recipe `bad-profile`: profile must be `full`"),
        "{}",
        stderr(&invalid)
    );
}
