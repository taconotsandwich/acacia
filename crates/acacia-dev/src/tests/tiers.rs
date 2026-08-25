#[test]
fn tilemap_tier_covers_viewport_prep_collision_and_shader_contracts() {
    let steps = tilemap_steps();
    assert_eq!(steps.len(), 7);
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"visible_range")));
    assert!(steps.iter().any(|step| step.args.contains(&"frame_prep")));
    assert!(steps.iter().any(|step| step
        .args
        .contains(&"isometric_cell_from_local_picks_the_containing_diamond")));
    assert!(steps.iter().any(|step| step.args.contains(&"end_to_end")));
    for target in ["collision_integration", "collision_invalidation"] {
        assert!(steps.iter().any(|step| step.args.contains(&target)));
    }
    assert!(steps.iter().any(|step| step.args.contains(&"shader_parse")));
}
#[test]
fn physics_tier_gates_all_four_backend_crates() {
    let steps = physics_steps();
    assert_eq!(steps.len(), 6);
    for expected_args in [
        vec!["test", "-p", "acacia-physics3d"],
        vec!["test", "-p", "acacia-physics2d"],
        vec!["test", "-p", "acacia-physics3d-rapier"],
        vec!["test", "-p", "acacia-physics2d-rapier"],
    ] {
        assert!(
            steps.iter().any(|step| step.args == expected_args),
            "physics tier missing test step {expected_args:?}"
        );
    }
    assert!(
        steps.iter().any(|step| step.args
            == vec![
                "test",
                "-p",
                "acacia-physics3d",
                "--no-default-features",
                "--features",
                "ffi",
                "--test",
                "ffi",
            ]),
        "physics tier missing the 3D FFI domain step"
    );
    assert!(
        steps.iter().any(|step| step.args
            == vec![
                "test",
                "-p",
                "acacia-physics2d",
                "--no-default-features",
                "--features",
                "ffi",
                "--test",
                "ffi",
            ]),
        "physics tier missing the 2D FFI domain step"
    );
    assert_eq!(VerifyTier::Physics.steps(), physics_steps());
    assert!(headless_validation_steps()
        .iter()
        .any(|step| { step.args == vec!["test", "-p", "acacia-physics3d-rapier"] }));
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
        let step = steps
            .iter()
            .find(|step| {
                step.args
                == vec![
                    "check",
                    "-p",
                    "acacia-editor-runtime",
                    "--no-default-features",
                    "--features",
                    features,
                ]
            })
            .unwrap_or_else(|| {
                panic!("feature isolation missing single-dimension editor-runtime check for {features}")
            });
        assert_eq!(step.kind, StepKind::HostRequired(HostPlatform::UnixDesktop));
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
fn tilemap_collision_targets_run_with_physics_feature_enabled() {
    for target in ["collision_integration", "collision_invalidation"] {
        let collision = tilemap_steps()
            .into_iter()
            .find(|step| step.args.contains(&target))
            .unwrap_or_else(|| panic!("tilemap tier must gate {target}"));
        assert!(
            collision.args.contains(&"--features") && collision.args.contains(&"physics-2d"),
            "{target} must run with physics-2d so its feature-gated tests execute"
        );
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
fn platform_tiers_map_acceptance_target_device_scopes() {
    const WINDOWS: &str = "acceptance.automated-platform-windows-scenarios";
    const IOS: &str = "acceptance.automated-platform-ios-scenarios";
    const ANDROID: &str = "acceptance.automated-platform-android-scenarios";
    const CATALOG: &str = "acceptance.complete-catalog";

    assert_eq!(
        VerifyTier::Windows
            .steps()
            .iter()
            .map(|step| step.id.as_str())
            .collect::<Vec<_>>(),
        [WINDOWS]
    );
    assert!(VerifyTier::Windows.is_aggregate());
    assert!(VerifyTier::Windows.host_requirement_error().is_none());

    let mac = VerifyTier::Mac.steps();
    assert!(mac.iter().any(|step| step.id.as_str() == IOS));
    assert!(mac.iter().any(|step| step.id.as_str() == ANDROID));
    assert!(!mac.iter().any(|step| step.id.as_str() == WINDOWS));
    assert!(!mac.iter().any(|step| step.id.as_str() == CATALOG));

    let linux = VerifyTier::Linux.steps();
    assert!(linux.iter().any(|step| step.id.as_str() == ANDROID));
    assert!(!linux.iter().any(|step| step.id.as_str() == IOS));
    assert!(!linux.iter().any(|step| step.id.as_str() == WINDOWS));
    assert!(!linux.iter().any(|step| step.id.as_str() == CATALOG));

    let all = VerifyTier::AllAvailable.steps();
    for expected in [WINDOWS, IOS, ANDROID, CATALOG] {
        assert!(
            all.iter().any(|step| step.id.as_str() == expected),
            "all tier is missing {expected}"
        );
    }
}

#[test]
fn mac_steps_keep_check_mac_reachable_without_linux_host_requirements() {
    assert!(
        mac_steps().iter().all(|step| {
            step.kind != StepKind::HostRequired(HostPlatform::LinuxX86_64)
        }),
        "check mac cannot tolerate an unavailable Linux host requirement"
    );
}

#[test]
fn linux_and_all_steps_keep_dogfood_backend_conformance() {
    for (tier, steps) in [("linux", linux_steps()), ("all", all_steps())] {
        assert!(
            steps
                .iter()
                .any(|step| step.id.as_str() == "dogfood.backend-conformance"),
            "{tier} steps must keep dogfood backend conformance"
        );
    }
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

    assert_eq!(
        VerifyTier::Mac.host_requirement_error().is_none(),
        cfg!(all(target_os = "macos", target_arch = "aarch64"))
    );
    assert_eq!(
        VerifyTier::Linux.host_requirement_error().is_none(),
        cfg!(all(
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))
    );
}

fn requirement_report(outcome: StepOutcome, optional_capability: bool) -> StepReport {
    StepReport {
        id: "test.missing-platform".to_string(),
        name: "missing platform".to_string(),
        command: vec!["probe".to_string()],
        evidence_policy: "required-capability".to_string(),
        optional_capability,
        evidence: None,
        duration: Duration::from_millis(1),
        outcome,
        stdout_log: None,
        stderr_log: None,
    }
}

#[test]
fn only_all_available_tolerates_unavailable_requirements() {
    let report = requirement_report(
        StepOutcome::Unavailable("not on this host".to_string()),
        false,
    );

    let tier = VerifyTier::AllAvailable;
    let summary = VerifySummary {
        tier,
        mode: VerifyMode::Check,
        duration: Duration::from_millis(1),
        log_dir: PathBuf::from("target/test"),
        reports: vec![report],
    };
    assert!(
        summary.passed(),
        "{tier:?} should tolerate unavailable requirements"
    );
}

#[test]
fn focused_and_platform_tiers_require_their_host_requirements() {
    let report = requirement_report(
        StepOutcome::Unavailable("not on this host".to_string()),
        false,
    );

    for tier in [
        VerifyTier::Dogfood,
        VerifyTier::Mac,
        VerifyTier::Linux,
        VerifyTier::Windows,
    ] {
        let summary = VerifySummary {
            tier,
            mode: VerifyMode::Check,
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
fn unavailable_optional_capability_does_not_block_platform_tier() {
    let report = requirement_report(
        StepOutcome::Unavailable("target device is not configured".to_string()),
        true,
    );

    assert!(!report.blocks_success(VerifyTier::Mac));
}

#[test]
fn unavailable_required_capability_still_blocks_platform_tier() {
    let report = requirement_report(
        StepOutcome::Unavailable("required device is not configured".to_string()),
        false,
    );

    assert!(report.blocks_success(VerifyTier::Mac));
}

#[test]
fn failed_optional_capability_still_blocks_platform_tier() {
    let report = requirement_report(
        StepOutcome::Failed("target-device configuration is invalid".to_string()),
        true,
    );

    assert!(report.blocks_success(VerifyTier::Mac));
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
    assert_eq!(steps.len(), 4);
    assert_eq!(steps[0].id.as_str(), "import.fixture-worker");
    assert_eq!(steps[1].id.as_str(), "coreclr.fixture-import-worker");
    assert!(steps[2].args.contains(&"--no-run"));
    assert!(steps[3].args.contains(&"--ignored"));
    assert!(steps[3].args.contains(&"--exact"));
    assert!(steps[3].args.contains(&"--test-threads=1"));
    assert!(steps[3].env.contains(&("RUST_TEST_THREADS", "1")));
    assert!(steps[3]
        .env
        .contains(&("ACACIA_VERIFY_STRICT_CORECLR", "1")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"runtime_api_probe")));
}
#[test]
fn release_tier_covers_build_contracts_before_release_builds() {
    let steps = release_steps();
    assert_eq!(
        steps
            .iter()
            .map(|step| step.id.as_str())
            .collect::<Vec<_>>(),
        [
            "release.build-target-profile-contracts",
            "release.desktop-bundle-contracts",
            "release.real-macos-signing-dmg",
            "release.real-unix-tarball",
            "release.editor-build-streaming",
            "release.cli-minimal-build",
            "release.cli-default-build",
            "release.cli-full-build",
            "release.editor-shell-build",
        ]
    );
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
    let full_cli = steps
        .iter()
        .find(|step| {
            step.args
                == vec![
                    "build",
                    "-p",
                    "acacia-cli",
                    "--release",
                    "--no-default-features",
                    "--features",
                    "full",
                ]
        })
        .expect("release tier must build the full CLI feature closure");
    assert_eq!(
        full_cli.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    let editor_shell = steps
        .iter()
        .find(|step| step.args == vec!["build", "-p", "acacia-editor-shell", "--release"])
        .expect("release tier must build the editor shell");
    assert_eq!(
        editor_shell.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
}
#[test]
fn quality_tier_gates_architecture_and_supply_chain() {
    let steps = quality_steps();
    assert_eq!(
        steps
            .iter()
            .map(|step| step.id.as_str())
            .collect::<Vec<_>>(),
        [
            "formal.reachability.ecs-schedule",
            "formal.reachability.ecs-transform-scale",
            "formal.reachability.net-authority-validation",
            "formal.reachability.net-replication-delta-dense",
            "formal.reachability.net-replication-sparse",
            "formal.reachability.net-smoke-example",
            "formal.reachability.scripting-command-queue",
            "formal.reachability.terrain-hot-paths",
            "formal.reachability.tilemap-collision-regeneration",
            "formal.reachability.boot-linkcheck-bare",
            "formal.reachability.boot-linkcheck-qemu",
            "formal.reachability.boot-linkcheck-desktop",
            "formal.materialize-structure",
            "formal.structure-gate",
            "quality.toolchain-pins",
            "quality.dependency-contract",
            "quality.managed-abi-contract",
            "quality.warnings-runtime-clean",
            "quality.warnings-editor",
            "quality.cargo-machete",
            "quality.cargo-deny",
            "quality.coverage-floor",
            "quality.mutation-score",
            "quality.nativeaot-link",
        ]
    );
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"dependency_contract")));
    assert!(steps.iter().any(|step| {
        step.args.contains(&"acacia-bindgen")
            && step.args.contains(&"--test")
            && step.args.contains(&"managed_abi_contract")
    }));
    let toolchain = steps
        .iter()
        .find(|step| step.id.as_str() == "quality.toolchain-pins")
        .expect("quality tier must verify active toolchain pins");
    assert_eq!(
        toolchain.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    assert_eq!(
        toolchain.args,
        vec!["run", "-p", "acacia-dev", "--", "toolchain-check"]
    );
    assert!(toolchain.no_cache);
    assert!(!toolchain.cache_eligible());
    let runtime_clean = steps
        .iter()
        .find(|step| step.id.as_str() == "quality.warnings-runtime-clean")
        .expect("quality tier must lint runtime/game packages");
    let editor = steps
        .iter()
        .find(|step| step.id.as_str() == "quality.warnings-editor")
        .expect("quality tier must lint editor packages");
    for step in [runtime_clean, editor] {
        assert_eq!(step.program, "cargo");
        assert_eq!(step.args.first(), Some(&"clippy"));
        assert!(!step.args.contains(&"run"));
        assert!(step.args.windows(2).any(|pair| pair == ["-D", "warnings"]));
    }
    assert_eq!(runtime_clean.kind, StepKind::Command);
    assert!(runtime_clean
        .args
        .windows(2)
        .any(|pair| pair == ["-p", "acacia-runtime"]));
    for package in ["acacia-render3d", "acacia-vfx"] {
        assert!(runtime_clean
            .args
            .windows(2)
            .any(|pair| pair == ["-p", package]));
    }
    assert!(!runtime_clean.args.windows(2).any(|pair| {
        pair[0] == "-p"
            && matches!(
                pair[1],
                "acacia-editor"
                    | "acacia-editor-cli"
                    | "acacia-editor-mcp"
                    | "acacia-editor-runtime"
                    | "acacia-editor-shell"
            )
    }));
    assert_eq!(
        editor.kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    for package in [
        "acacia-acceptance",
        "acacia-dev",
        "acacia-editor",
        "acacia-editor-cli",
        "acacia-editor-mcp",
        "acacia-editor-runtime",
        "acacia-editor-shell",
    ] {
        assert!(editor.args.windows(2).any(|pair| pair == ["-p", package]));
    }
    for id in [
        "quality.toolchain-pins",
        "quality.dependency-contract",
        "quality.cargo-machete",
        "quality.cargo-deny",
        "quality.nativeaot-link",
    ] {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == id)
            .unwrap_or_else(|| panic!("quality tier must contain {id}"));
        assert_eq!(step.kind, StepKind::HostRequired(HostPlatform::UnixDesktop));
    }
    for (id, subcommand) in [
        ("quality.cargo-machete", "machete"),
        ("quality.cargo-deny", "deny"),
        ("quality.nativeaot-link", "nativeaot-link"),
    ] {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == id)
            .unwrap_or_else(|| panic!("quality tier must contain {id}"));
        assert_eq!(step.args, vec!["run", "-p", "acacia-dev", "--", subcommand]);
        assert!(
            step.no_cache,
            "{id} consumes an independently changing external tool or policy database"
        );
        assert!(
            !step.cache_eligible(),
            "{id} must execute instead of reusing a historical external-tool result"
        );
    }
    assert_eq!(VerifyTier::Quality.steps(), quality_steps());
}
