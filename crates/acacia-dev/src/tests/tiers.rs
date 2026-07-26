#[test]
fn shell_viewport_model_link_has_the_editor_shell_timeout() {
    let steps = gpu_shell_steps();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].timeout, Duration::from_secs(600));
}

#[test]
fn tilemap_tier_covers_viewport_prep_collision_and_shader_contracts() {
    let steps = tilemap_steps();
    assert_eq!(steps.len(), 6);
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"visible_range")));
    assert!(steps.iter().any(|step| step.args.contains(&"frame_prep")));
    assert!(steps.iter().any(|step| step
        .args
        .contains(&"isometric_cell_from_local_picks_the_containing_diamond")));
    assert!(steps.iter().any(|step| step.args.contains(&"end_to_end")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"collision_integration")));
    assert!(steps.iter().any(|step| step.args.contains(&"shader_parse")));
}

#[test]
fn physics_tier_gates_all_four_backend_crates() {
    let steps = physics_steps();
    assert_eq!(steps.len(), 4);
    for crate_name in [
        "acacia-physics3d",
        "acacia-physics2d",
        "acacia-physics3d-rapier",
        "acacia-physics2d-rapier",
    ] {
        assert!(
            steps
                .iter()
                .any(|step| step.args == vec!["test", "-p", crate_name]),
            "physics tier missing test step for {crate_name}"
        );
    }
    assert_eq!(VerifyTier::Physics.steps(), physics_steps());
    assert!(headless_validation_steps()
        .iter()
        .any(|step| step.args == vec!["test", "-p", "acacia-physics3d-rapier"]));
}

#[test]
fn acceptance_tier_runs_deterministic_scenarios_under_the_tag_filter() {
    let steps = acceptance_steps();
    assert_eq!(steps.len(), 2);
    let contract = steps
        .iter()
        .find(|step| step.id.as_str() == "acceptance.feature-contract")
        .expect("acceptance tier must lint its Gherkin contract");
    assert_eq!(
        contract.args,
        vec![
            "test",
            "-p",
            "acacia-acceptance",
            "--test",
            "feature_contract",
        ]
    );
    let step = steps
        .iter()
        .find(|step| step.id.as_str() == "acceptance.deterministic-scenarios")
        .expect("acceptance tier must execute deterministic scenarios");
    assert_eq!(step.program, "cargo");
    assert_eq!(
        step.args,
        vec![
            "test",
            "-p",
            "acacia-acceptance",
            "--test",
            "acceptance",
            "--",
            "--tags",
            "@deterministic and not @gpu and not @wallclock",
        ]
    );
    let EvidencePolicy::CustomHarness(harness) = &step.evidence_policy else {
        panic!("acceptance scenarios must have custom-harness evidence");
    };
    assert_eq!(
        harness.success_marker,
        "ACACIA_ACCEPTANCE_FINAL_V1 selected=4 passed=4 failed=0 skipped=0"
    );
    assert_eq!(harness.count_prefix, "selected=");
    assert_eq!(harness.minimum_count, 4);
    assert!(step
        .workspace_env
        .contains(&(
            "ACACIA_ACCEPTANCE_FEATURES",
            "crates/acacia-acceptance/tests/features"
        )));
    assert!(step
        .workspace_env
        .contains(&(
            "ACACIA_ACCEPTANCE_EVIDENCE",
            "target/acacia-dev/evidence/acceptance.tsv"
        )));
    assert_eq!(step.produced_artifacts.len(), 1);
    assert_eq!(
        step.produced_artifacts[0].path,
        "target/acacia-dev/evidence/acceptance.tsv"
    );
    assert_eq!(step.timeout, Duration::from_secs(600));
    assert_eq!(VerifyTier::Acceptance.steps(), acceptance_steps());
    assert!(headless_validation_steps()
        .iter()
        .any(|candidate| candidate.args == step.args));
    for tier in [
        VerifyTier::Mac,
        VerifyTier::Linux,
        VerifyTier::Android,
        VerifyTier::AllAvailable,
    ] {
        assert!(
            tier.steps()
                .iter()
                .any(|candidate| candidate.args == step.args),
            "{tier:?} aggregate should inherit the acceptance step"
        );
    }
}

#[test]
fn acceptance_gate_cannot_inherit_an_external_feature_directory() {
    let step = acceptance_steps()
        .into_iter()
        .find(|step| step.id.as_str() == "acceptance.deterministic-scenarios")
        .unwrap();

    assert_eq!(
        step.workspace_env
            .iter()
            .find(|(key, _)| *key == "ACACIA_ACCEPTANCE_FEATURES"),
        Some(&(
            "ACACIA_ACCEPTANCE_FEATURES",
            "crates/acacia-acceptance/tests/features"
        )),
        "the command environment must replace any inherited feature override"
    );
}

#[test]
fn feature_isolation_builds_single_dimension_physics_ffi() {
    let steps = feature_isolation_steps();
    for feature in ["acacia-physics2d", "acacia-physics3d"] {
        assert!(
            steps.iter().any(|step| step.args
                == vec![
                    "build",
                    "-p",
                    "acacia-scripting-ffi",
                    "--no-default-features",
                    "--features",
                    feature,
                ]),
            "feature isolation missing single-dimension scripting-ffi build for {feature}"
        );
    }
}

#[test]
fn feature_isolation_checks_single_dimension_editor_runtime() {
    let steps = feature_isolation_steps();
    for features in [
        "editor-package-acacia-editor,editor-package-acacia-physics2d",
        "editor-package-acacia-editor,editor-package-acacia-physics3d",
    ] {
        assert!(
            steps.iter().any(|step| step.args
                == vec![
                    "check",
                    "-p",
                    "acacia-editor-runtime",
                    "--no-default-features",
                    "--features",
                    features,
                ]),
            "feature isolation missing single-dimension editor-runtime check for {features}"
        );
    }
}

#[test]
fn feature_isolation_wasm_render_builds_exclude_default_scripting() {
    let steps = feature_isolation_steps();
    for name in [
        "runtime wasm32 render-neutral check",
        "runtime wasm32 combined render check",
        "runtime wasm32 web-entry build",
        "runtime wasm32 scaffold web build",
    ] {
        let step = steps
            .iter()
            .find(|step| step.name == name)
            .unwrap_or_else(|| panic!("feature isolation is missing {name}"));
        assert!(step.args.contains(&"--no-default-features"));
        assert!(step.args.contains(&"wasm32-unknown-unknown"));
    }
}

#[test]
fn tilemap_collision_integration_runs_with_physics_feature_enabled() {
    let collision = tilemap_steps()
        .into_iter()
        .find(|step| step.name == "tilemap collision integration tests")
        .expect("tilemap tier must gate collision_integration");
    assert!(collision.args.contains(&"collision_integration"));
    assert!(
        collision.args.contains(&"--features") && collision.args.contains(&"physics-2d"),
        "collision_integration must run with physics-2d so the #![cfg]-gated tests execute"
    );
}

#[test]
fn heavy_and_ui_steps_are_process_isolated_with_timeouts() {
    for step in gpu_steps()
        .into_iter()
        .chain(replay_steps())
        .chain(ui_doc_steps())
        .chain(input_steps())
        .chain(viewport_steps())
        .chain(tilemap_steps())
        .chain(ui_linux_steps())
        .chain(ui_mac_steps())
        .chain(dogfood_steps())
        .chain(dogfood_runtime_steps())
        .chain(release_steps())
        .chain(build_matrix_steps())
        .chain(device_smoke_steps())
    {
        assert_eq!(step.program, "cargo");
        assert!(step.timeout >= Duration::from_secs(60), "{}", step.name);
    }
}

#[test]
fn all_tier_deduplicates_shared_steps() {
    let steps = VerifyTier::AllAvailable.steps();
    let session_tests = steps
        .iter()
        .filter(|step| step.name == "editor CLI session tests")
        .count();
    assert_eq!(session_tests, 1);
}

#[test]
fn platform_aggregate_tiers_keep_native_requirements_scoped() {
    let mac = VerifyTier::Mac.steps();
    assert!(mac
        .iter()
        .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::MacOs)));
    assert!(!mac
        .iter()
        .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::LinuxKde)));

    let linux = VerifyTier::Linux.steps();
    assert!(linux
        .iter()
        .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::LinuxKde)));
    assert!(!linux
        .iter()
        .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::MacOs)));

    let android = VerifyTier::Android.steps();
    assert_eq!(android, headless_validation_steps());
}

#[test]
fn aggregate_platform_tiers_tolerate_unavailable_requirements() {
    let report = StepReport {
        id: "test.missing-platform".to_string(),
        name: "missing platform".to_string(),
        command: vec!["probe".to_string()],
        evidence_policy: "required-capability".to_string(),
        evidence: None,
        duration: Duration::from_millis(1),
        outcome: StepOutcome::Unavailable("not on this host".to_string()),
        stdout_log: None,
        stderr_log: None,
    };

    for tier in [
        VerifyTier::Mac,
        VerifyTier::Linux,
        VerifyTier::Android,
        VerifyTier::AllAvailable,
    ] {
        let summary = VerifySummary {
            tier,
            duration: Duration::from_millis(1),
            log_dir: PathBuf::from("target/test"),
            reports: vec![report.clone()],
        };
        assert!(
            summary.passed(),
            "{tier:?} should tolerate unavailable requirements"
        );
    }
}

#[test]
fn focused_dogfood_and_all_strict_require_every_host_requirement() {
    let report = StepReport {
        id: "test.missing-platform".to_string(),
        name: "missing platform".to_string(),
        command: vec!["probe".to_string()],
        evidence_policy: "required-capability".to_string(),
        evidence: None,
        duration: Duration::from_millis(1),
        outcome: StepOutcome::Unavailable("not on this host".to_string()),
        stdout_log: None,
        stderr_log: None,
    };

    for tier in [VerifyTier::Dogfood, VerifyTier::AllStrict] {
        let summary = VerifySummary {
            tier,
            duration: Duration::from_millis(1),
            log_dir: PathBuf::from("target/test"),
            reports: vec![report.clone()],
        };
        assert!(
            !summary.passed(),
            "{tier:?} must require every host requirement"
        );
    }
}

#[test]
fn every_action_has_non_happy_path_coverage() {
    assert!(
        ACTIONS.len() >= 110,
        "action inventory should stay explicit"
    );
    for spec in ACTIONS {
        assert!(
            spec.cases.iter().any(|case| case.is_non_happy_path()),
            "{} / {} only covers the happy path",
            spec.category,
            spec.action
        );
    }
}

#[test]
fn action_coverage_mapping_is_split_from_action_catalog() {
    let actions_src = include_str!("../actions.rs");
    let coverage_map_src = include_str!("../actions/coverage_map.rs");

    assert!(
        actions_src.contains("#[path = \"actions/coverage_map.rs\"]\nmod coverage_map;"),
        "actions root must load coverage mapping through a focused submodule"
    );
    assert!(
        actions_src.contains("pub(crate) use coverage_map::action_coverage;"),
        "actions root must preserve the existing action_coverage API"
    );
    for helper in [
        "pub(crate) fn action_coverage(",
        "fn play_action_coverage(",
        "fn viewport_action_coverage(",
        "fn dogfood_runtime_action_coverage(",
    ] {
        assert!(
            !actions_src.contains(helper),
            "actions root must not own coverage helper `{helper}`"
        );
        assert!(
            coverage_map_src.contains(helper),
            "coverage map module must own coverage helper `{helper}`"
        );
    }
    assert!(actions_src.contains("#[path = \"actions/catalog.rs\"]\nmod catalog;"));
    assert!(actions_src.contains("pub(crate) const ACTIONS: ActionCatalog"));
}

#[test]
fn linux_ui_tier_is_graphical_session_gated() {
    let steps = ui_linux_steps();
    assert_eq!(steps.len(), 3);
    assert!(steps
        .iter()
        .all(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::LinuxKde)));
}

#[test]
fn mac_ui_tier_is_graphical_session_gated() {
    let steps = ui_mac_steps();
    assert_eq!(steps.len(), 4);
    assert!(steps
        .iter()
        .all(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::MacOs)));
    assert!(steps
        .iter()
        .any(|step| step.name == "macOS native editor window automation"));
}

#[test]
fn dogfood_tier_runs_backend_conformance_in_isolation() {
    let steps = dogfood_steps();
    assert_eq!(steps.len(), 1);
    assert!(steps[0].args.contains(&"backend_conformance"));
    assert!(steps[0].args.contains(&"--locked"));
    assert!(steps[0].args.contains(&"--ignored"));
    assert!(steps[0].args.contains(&"--exact"));
    assert!(steps[0].args.contains(&"--test-threads=1"));
    assert!(steps[0]
        .env
        .iter()
        .all(|(name, _)| *name != "CARGO_BUILD_JOBS"));
    assert!(steps[0].env.contains(&("RUST_TEST_THREADS", "1")));
    assert!(!steps[0]
        .env
        .iter()
        .any(|(key, _)| *key == "ACACIA_CONFORMANCE_SOAK_SECONDS"));
    assert_eq!(
        steps[0].kind,
        StepKind::HostRequired(HostPlatform::LinuxX86_64)
    );
    let options = VerifyOptions::parse_plan(vec!["dogfood".into()]).unwrap();
    let plan = verify_plan_json(options.tier, &steps, &options);
    assert_eq!(plan["steps"][0]["requires"], "linux-x86_64");
    assert!(plan["steps"][0]["display"]
        .as_str()
        .unwrap()
        .starts_with("[requires-linux-x86_64] "));
}

#[test]
fn dogfood_runtime_tier_is_process_isolated() {
    let steps = dogfood_runtime_steps();
    assert_eq!(steps.len(), 2);
    assert!(steps[0].args.contains(&"--no-run"));
    assert!(steps[1].args.contains(&"--ignored"));
    assert!(steps[1].args.contains(&"--exact"));
    assert!(steps[1].args.contains(&"--test-threads=1"));
    assert!(steps[1].env.contains(&("RUST_TEST_THREADS", "1")));
    assert!(steps[1]
        .env
        .contains(&("ACACIA_VERIFY_STRICT_CORECLR", "1")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"runtime_api_probe")));
}

#[test]
fn release_tier_covers_build_contracts_before_release_builds() {
    let steps = release_steps();
    assert_eq!(steps.len(), 7);
    assert!(steps.iter().any(|step| {
        step.args.contains(&"acacia-build")
            && step.args.contains(&"--lib")
            && step.args.contains(&"platform::tests::")
    }));
    assert!(steps.iter().any(|step| {
        step.args.contains(&"acacia-build")
            && step.args.contains(&"--lib")
            && step.args.contains(&"bundle::tests::test_bundle_")
    }));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"run_streaming_command")));
    assert!(steps.iter().any(|step| step.args
        == vec![
            "build",
            "-p",
            "acacia-cli",
            "--release",
            "--no-default-features"
        ]));
    assert!(steps
        .iter()
        .any(|step| step.args == vec!["build", "-p", "acacia-cli", "--release"]));
    assert!(steps.iter().any(|step| step.args
        == vec![
            "build",
            "-p",
            "acacia-cli",
            "--release",
            "--no-default-features",
            "--features",
            "full"
        ]));
    assert!(steps
        .iter()
        .any(|step| step.args == vec!["build", "-p", "acacia-editor-shell", "--release"]));
}

#[test]
fn quality_tier_gates_architecture_and_supply_chain() {
    let steps = quality_steps();
    assert_eq!(steps.len(), 5);
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"dependency_contract")));
    assert!(steps.iter().any(|step| {
        step.args.contains(&"acacia-bindgen")
            && step.args.contains(&"--test")
            && step.args.contains(&"managed_abi_contract")
    }));
    assert!(steps.iter().any(|step| step.args.contains(&"warnings")));
    assert!(steps.iter().any(|step| step.args.contains(&"machete")));
    assert!(steps.iter().any(|step| step.args.contains(&"deny")));
    assert_eq!(VerifyTier::Quality.steps(), quality_steps());
}

#[test]
fn build_matrix_tier_has_no_sample_backed_player_targets() {
    let steps = build_matrix_steps();
    assert!(steps.is_empty());
}

#[test]
fn device_smoke_tier_has_no_sample_backed_launches() {
    let steps = device_smoke_steps();
    assert!(steps.is_empty());
}
