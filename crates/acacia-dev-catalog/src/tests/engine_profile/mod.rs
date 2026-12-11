use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    process::Command,
};

use acacia_engine_packages::{
    CargoFeatureContext, resolve_bundled_editor_build_profile, resolve_editor_engine_packages, scoped_cargo_features,
};

use super::*;
use crate::{
    cargo_inventory::CargoInventory,
    step_catalog::{EnvValue, build_groups},
    test_support::{catalog_step, owned},
};

fn workspace_inventory() -> CargoInventory {
    let root = acacia_dev_support::workspace_root().unwrap();
    CargoInventory::workspace(&root).unwrap()
}

fn bundled(id: &str) -> ResolvedEnginePackages {
    resolve_bundled_editor_build_profile(id).unwrap().packages
}

#[test]
fn scoped_host_context_maps_the_five_hosts_and_leaves_acceptance_untouched() {
    assert_eq!(
        scoped_host_context("acacia-editor-app"),
        Some(CargoFeatureContext::EditorApp)
    );
    assert_eq!(
        scoped_host_context("acacia-editor-cli"),
        Some(CargoFeatureContext::EditorCli)
    );
    assert_eq!(
        scoped_host_context("acacia-play-child"),
        Some(CargoFeatureContext::PlayChild)
    );
    assert_eq!(scoped_host_context("acacia-cli"), Some(CargoFeatureContext::Cli));
    assert_eq!(scoped_host_context("acacia-import"), Some(CargoFeatureContext::Import));
    assert_eq!(scoped_host_context("acacia-acceptance"), None);
    assert_eq!(scoped_host_context("acacia-runtime"), None);
    assert_eq!(scoped_host_context("acacia-core"), None);
}

#[test]
fn parse_enabled_profile_validates_and_expands_requires() {
    let core = parse_enabled_profile("acacia-core").unwrap();
    assert_eq!(core.enabled(), ["acacia-core"]);
    assert!(!is_full_profile(&core));

    let phys = parse_enabled_profile("acacia-physics2d").unwrap();
    assert_eq!(phys.enabled(), ["acacia-core", "acacia-physics", "acacia-physics2d"]);
    assert!(!is_full_profile(&phys));

    let full = bundled("full");
    assert!(is_full_profile(&full));
    let roundtrip = parse_enabled_profile(&full.enabled().join(",")).unwrap();
    assert!(is_full_profile(&roundtrip));
    assert_eq!(roundtrip.enabled(), full.enabled());

    for invalid in [
        "",
        " , ",
        "acacia-core,",
        "acacia-does-not-exist",
        "acacia-core,acacia-core",
        "acacia-audio,acacia-audio",
    ] {
        assert!(parse_enabled_profile(invalid).is_err(), "{invalid:?}");
    }
}

#[test]
fn feature_gate_packages_reads_package_and_editor_package_gates_only() {
    let source = r#"
        #[cfg(feature = "acacia-cloth")]
        fn a() {}
        #[cfg(all(feature="editor-package-acacia-rendering2d", feature = "benchmarks"))]
        fn b() {}
        const X: bool = cfg!(feature  =  "acacia-audio");
        #[cfg(feature = "acacia-core")]
        fn c() {}
        let my_feature = "acacia-water";
        let features = "acacia-video";
        let broken = "feature = \"acacia-tilemap\n\"";
        let not_quoted = feature = acacia-physics2d;
    "#;
    assert_eq!(
        feature_gate_packages(source),
        BTreeSet::from(["acacia-audio", "acacia-cloth", "acacia-core", "acacia-rendering2d"])
    );
    assert!(feature_gate_packages("fn plain() {}").is_empty());
}

#[test]
fn resolve_given_profile_handles_bundled_custom_and_file_selectors() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let two_d = resolve_given_profile(&root, "2d").unwrap();
    assert_eq!(two_d.source, "given");
    assert_eq!(two_d.label, "2d");
    assert!(!two_d.full);
    assert!(two_d.enabled.contains(&"acacia-rendering2d".to_owned()));
    assert!(!two_d.enabled.contains(&"acacia-rendering3d".to_owned()));
    assert!(two_d.managed_defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED"));
    assert!(
        two_d
            .managed_defines
            .contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D")
    );
    assert!(two_d.dotnet_output_root.contains("target/dotnet/filtered/profile-"));

    let full = resolve_given_profile(&root, "full").unwrap();
    assert_eq!(full.source, "given");
    assert_eq!(full.label, "full");
    assert!(full.full);
    assert!(full.managed_defines.is_empty());
    assert!(full.dotnet_output_root.is_empty());

    let custom = resolve_given_profile(&root, "acacia-physics2d,acacia-ui").unwrap();
    assert_eq!(custom.source, "given");
    assert_eq!(custom.label, "custom");
    assert!(!custom.full);
    for expected in [
        "acacia-core",
        "acacia-input",
        "acacia-physics",
        "acacia-physics2d",
        "acacia-rendering",
        "acacia-ui",
        "acacia-window",
    ] {
        assert!(custom.enabled.iter().any(|id| id == expected), "missing {expected}");
    }

    let file = root.join("crates/acacia-engine-packages/profiles/editor/core.toml");
    let from_file = resolve_given_profile(&root, file.to_str().unwrap()).unwrap();
    assert_eq!(from_file.source, "given");
    assert_eq!(from_file.label, "core");
    assert_eq!(from_file.enabled, ["acacia-core"]);
    assert!(!from_file.managed_defines.is_empty());
    assert_ne!(from_file.dotnet_output_root, two_d.dotnet_output_root);

    assert!(resolve_given_profile(&root, "nonexistent-profile").is_err());
}

#[test]
fn derive_profile_from_paths_computes_minimum_scope_and_defaults_empty_to_full() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let metadata = acacia_dev_support::workspace_metadata(&root).unwrap();

    let empty = derive_profile_from_paths(&root, &metadata, &[]).unwrap();
    assert_eq!(empty.source, "derived");
    assert_eq!(empty.label, "full");
    assert!(empty.full);
    assert!(empty.managed_defines.is_empty());
    assert!(empty.dotnet_output_root.is_empty());

    let cloth = derive_profile_from_paths(&root, &metadata, &["crates/acacia-cloth/src/lib.rs".to_owned()]).unwrap();
    assert_eq!(cloth.source, "derived");
    assert_eq!(cloth.label, "derived");
    assert!(!cloth.full);
    assert_eq!(
        cloth.enabled,
        [
            "acacia-cloth",
            "acacia-core",
            "acacia-physics",
            "acacia-physics3d",
            "acacia-post",
            "acacia-rendering",
            "acacia-rendering3d",
        ]
    );

    let phys2d =
        derive_profile_from_paths(&root, &metadata, &["crates/acacia-physics2d/src/lib.rs".to_owned()]).unwrap();
    assert_eq!(phys2d.enabled, ["acacia-core", "acacia-physics", "acacia-physics2d"]);

    let phys2d_editor = derive_profile_from_paths(
        &root,
        &metadata,
        &["crates/acacia-physics2d-editor/src/lib.rs".to_owned()],
    )
    .unwrap();
    assert!(phys2d_editor.enabled.contains(&"acacia-editor".to_owned()));
    assert!(phys2d_editor.enabled.contains(&"acacia-physics2d".to_owned()));
    assert!(phys2d_editor.enabled.contains(&"acacia-ui".to_owned()));

    let dev_only =
        derive_profile_from_paths(&root, &metadata, &["crates/acacia-dev-catalog/src/lib.rs".to_owned()]).unwrap();
    assert_eq!(dev_only.label, "core");
    assert_eq!(dev_only.enabled, ["acacia-core"]);

    let shared_dev =
        derive_profile_from_paths(&root, &metadata, &["crates/acacia-dev-support/src/lib.rs".to_owned()]).unwrap();
    assert_eq!(shared_dev.label, "derived");
    assert!(shared_dev.enabled.contains(&"acacia-editor".to_owned()));
    assert!(shared_dev.enabled.contains(&"acacia-ui".to_owned()));
}

#[test]
fn derive_profile_from_paths_includes_feature_gates_in_changed_files() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let metadata = acacia_dev_support::workspace_metadata(&root).unwrap();
    let probe = root.join("target/acacia-dev/test-derive-gate-probe.rs");
    fs::create_dir_all(probe.parent().unwrap()).unwrap();
    fs::write(
        &probe,
        "#[cfg(feature = \"acacia-water\")]\n#[cfg(feature = \"editor-package-acacia-audio\")]\nfn f() {}\n",
    )
    .unwrap();
    let relative = "target/acacia-dev/test-derive-gate-probe.rs".to_owned();
    let derived = derive_profile_from_paths(&root, &metadata, &[relative]).unwrap();
    let _ = fs::remove_file(&probe);
    assert_eq!(derived.source, "derived");
    assert_eq!(derived.label, "derived");
    assert!(derived.enabled.contains(&"acacia-water".to_owned()));
    assert!(derived.enabled.contains(&"acacia-audio".to_owned()));
    assert!(derived.enabled.contains(&"acacia-rendering3d".to_owned()));
    assert!(!derived.enabled.contains(&"acacia-cloth".to_owned()));
}

#[test]
fn git_changed_paths_collects_branch_uncommitted_and_untracked_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(root)
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {:?}: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "-b", "main"]);
    fs::write(root.join("base.txt"), "base\n").unwrap();
    git(&["add", "base.txt"]);
    git(&["commit", "-m", "init"]);
    assert!(git_changed_paths(root, "main").unwrap().is_empty());

    git(&["checkout", "-b", "feature"]);
    fs::write(root.join("committed.txt"), "one\n").unwrap();
    git(&["add", "committed.txt"]);
    git(&["commit", "-m", "branch edit"]);
    fs::write(root.join("base.txt"), "modified\n").unwrap();
    fs::write(root.join("untracked.txt"), "new\n").unwrap();

    assert_eq!(
        git_changed_paths(root, "main").unwrap(),
        ["base.txt", "committed.txt", "untracked.txt"]
    );
    assert!(git_changed_paths(root, "missing-branch").is_err());
}

#[test]
fn rewrite_step_handles_full_only_default_narrow_targets_and_acceptance() {
    let inventory = workspace_inventory();
    let two_d = bundled("2d");
    let three_d = bundled("3d");
    let core = bundled("core");
    let full = bundled("full");

    // profile=full is left out with `full only` under narrow profiles, kept at `full`.
    let mut full_only = catalog_step(
        "release.cli-default-build",
        None,
        &["cargo", "build", "-p", "acacia-cli", "--release", "--locked"],
    );
    full_only.profile_full = true;
    assert_eq!(
        rewrite_step(&full_only, &inventory, &two_d),
        RewriteOutcome::LeftOut(FULL_ONLY_REASON.to_owned())
    );
    assert_eq!(rewrite_step(&full_only, &inventory, &full), RewriteOutcome::Unchanged);

    // acacia-acceptance is never rewritten or left out.
    let acceptance = catalog_step(
        "breadth.acacia-acceptance",
        Some("libtest"),
        &["cargo", "test", "-p", "acacia-acceptance", "--locked", "--no-fail-fast"],
    );
    assert_eq!(rewrite_step(&acceptance, &inventory, &two_d), RewriteOutcome::Unchanged);
    assert_eq!(rewrite_step(&acceptance, &inventory, &core), RewriteOutcome::Unchanged);

    // feature-coverage rows stay unchanged.
    let feat_cov = catalog_step(
        "feature-coverage.acacia-cli.x86_64-unknown-linux-gnu.each",
        None,
        &["cargo", "hack", "check", "-p", "acacia-cli"],
    );
    assert_eq!(rewrite_step(&feat_cov, &inventory, &two_d), RewriteOutcome::Unchanged);

    // Default-features recipe step with extra feature + multi-line body (env -u + rm -f + check).
    let mut cli_session = catalog_step(
        "editor.cli-session",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "acacia-editor-cli",
            "--features",
            "import-worker-fixtures",
            "--lib",
            "--locked",
        ],
    );
    cli_session.lines = vec![
        owned(&["rm", "-f", "target/out"]),
        owned(&[
            "env",
            "-u",
            "CARGO_BUILD_TARGET",
            "cargo",
            "test",
            "-p",
            "acacia-editor-cli",
            "--features",
            "import-worker-fixtures",
            "--lib",
            "--locked",
        ]),
        owned(&[".config/just/require-produced", "target/out"]),
    ];
    let mut expected_cli_features = scoped_cargo_features(CargoFeatureContext::EditorCli, &two_d);
    expected_cli_features.push("import-worker-fixtures".to_owned());
    let expected_cli_csv = expected_cli_features.join(",");
    let expected_cmd = owned(&[
        "cargo",
        "test",
        "-p",
        "acacia-editor-cli",
        "--no-default-features",
        "--features",
        &expected_cli_csv,
        "--lib",
        "--locked",
    ]);
    match rewrite_step(&cli_session, &inventory, &two_d) {
        RewriteOutcome::Rewritten { command, lines } => {
            assert_eq!(command, expected_cmd);
            assert_eq!(lines[0], owned(&["rm", "-f", "target/out"]));
            assert_eq!(
                lines[1],
                [owned(&["env", "-u", "CARGO_BUILD_TARGET"]), expected_cmd.clone()].concat()
            );
            assert_eq!(lines[2], owned(&[".config/just/require-produced", "target/out"]));
        }
        other => panic!("expected Rewritten, got {other:?}"),
    }

    // Default-features acacia-cli drops `lighting` when acacia-rendering3d is absent.
    let breadth_cli = catalog_step(
        "breadth.acacia-cli",
        Some("libtest"),
        &["cargo", "test", "-p", "acacia-cli", "--locked", "--no-fail-fast"],
    );
    match rewrite_step(&breadth_cli, &inventory, &two_d) {
        RewriteOutcome::Rewritten { command, .. } => {
            let idx = command.iter().position(|arg| arg == "--features").unwrap();
            let features = &command[idx + 1];
            assert!(features.split(',').any(|f| f == "build"));
            assert!(features.split(',').any(|f| f == "acacia-rendering2d"));
            assert!(!features.split(',').any(|f| f == "lighting"));
            assert!(!features.split(',').any(|f| f == "acacia-rendering3d"));
        }
        other => panic!("expected Rewritten, got {other:?}"),
    }

    // Default-features acacia-editor-app --lib runs at 2d, left out at core (source gate).
    let editor_lib = catalog_step(
        "breadth.acacia-editor-app.lib",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "acacia-editor-app",
            "--features",
            "import-worker-fixtures",
            "--lib",
            "--locked",
            "--no-fail-fast",
        ],
    );
    assert!(matches!(
        rewrite_step(&editor_lib, &inventory, &two_d),
        RewriteOutcome::Rewritten { .. }
    ));
    assert_eq!(
        rewrite_step(&editor_lib, &inventory, &core),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );

    // Default-features acacia-editor-app --test integration requires 3d -> outside profile at 2d.
    let editor_viewport = catalog_step(
        "breadth.acacia-editor-app.viewport",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "acacia-editor-app",
            "--features",
            "import-worker-fixtures",
            "--test",
            "integration",
            "--locked",
            "--no-fail-fast",
        ],
    );
    assert_eq!(
        rewrite_step(&editor_viewport, &inventory, &two_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );

    // Default-features acacia-import with import-worker-fixtures (requires acacia-ui):
    // rewritten at 2d, outside profile at core.
    let breadth_import = catalog_step(
        "breadth.acacia-import",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "acacia-import",
            "--features",
            "import-worker-fixtures",
            "--locked",
            "--no-fail-fast",
        ],
    );
    assert!(matches!(
        rewrite_step(&breadth_import, &inventory, &two_d),
        RewriteOutcome::Rewritten { .. }
    ));
    assert_eq!(
        rewrite_step(&breadth_import, &inventory, &core),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );

    // Narrow steps: unchanged when inside profile, left out when outside profile.
    let bake_lighting = catalog_step(
        "fast.cli-bake-lighting",
        Some("nextest"),
        &[
            "cargo",
            "nextest",
            "run",
            "--no-fail-fast",
            "--locked",
            "-p",
            "acacia-cli",
            "--no-default-features",
            "--features",
            "lighting,acacia-rendering3d",
            "--lib",
        ],
    );
    assert_eq!(
        rewrite_step(&bake_lighting, &inventory, &two_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    assert_eq!(
        rewrite_step(&bake_lighting, &inventory, &three_d),
        RewriteOutcome::Unchanged
    );

    let cli_full = catalog_step(
        "release.cli-full-build",
        None,
        &[
            "cargo",
            "build",
            "-p",
            "acacia-cli",
            "--release",
            "--no-default-features",
            "--features",
            "full",
            "--locked",
        ],
    );
    assert_eq!(
        rewrite_step(&cli_full, &inventory, &two_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );

    let script_rs = catalog_step(
        "fast.test-framework-cli-process",
        Some("nextest"),
        &[
            "cargo",
            "nextest",
            "run",
            "--no-fail-fast",
            "--locked",
            "-p",
            "acacia-cli",
            "--no-default-features",
            "--features",
            "test,scripting-rs",
            "--test",
            "integration",
        ],
    );
    assert_eq!(
        rewrite_step(&script_rs, &inventory, &two_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    let with_rs = resolve_editor_engine_packages(["acacia-script-rs"]).unwrap();
    assert_eq!(
        rewrite_step(&script_rs, &inventory, &with_rs),
        RewriteOutcome::Unchanged
    );

    let editor_only_lint = catalog_step(
        "isolation.editor-only-lint",
        None,
        &[
            "cargo",
            "clippy",
            "--no-deps",
            "-p",
            "acacia-editor",
            "-p",
            "acacia-import",
            "--all-targets",
            "--no-default-features",
            "--features",
            "acacia-import/acacia-ui",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
    );
    assert_eq!(
        rewrite_step(&editor_only_lint, &inventory, &two_d),
        RewriteOutcome::Unchanged
    );
    assert_eq!(
        rewrite_step(&editor_only_lint, &inventory, &core),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );

    let play_minimal = catalog_step(
        "fast.play-child-tests",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "acacia-play-child",
            "--no-default-features",
            "--features",
            "play-backend",
            "--locked",
            "--no-fail-fast",
        ],
    );
    assert_eq!(
        rewrite_step(&play_minimal, &inventory, &core),
        RewriteOutcome::Unchanged
    );

    let all_feats = catalog_step(
        "custom.all-features",
        None,
        &["cargo", "check", "-p", "acacia-cli", "--all-features"],
    );
    assert_eq!(
        rewrite_step(&all_feats, &inventory, &two_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
}

#[test]
fn apply_to_steps_and_build_groups_emit_rewritten_payloads_and_left_out_reasons() {
    let inventory = workspace_inventory();
    let two_d = bundled("2d");

    let mut rewritten = catalog_step(
        "editor.cli-session",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "acacia-editor-cli",
            "--features",
            "import-worker-fixtures",
            "--lib",
            "--locked",
        ],
    );
    rewritten.env = BTreeMap::from([
        ("MODE".to_owned(), EnvValue::Literal("narrow".to_owned())),
        ("WORKER".to_owned(), EnvValue::Workspace("target/worker".to_owned())),
    ]);
    let mut left_out = catalog_step(
        "release.cli-default-build",
        None,
        &["cargo", "build", "-p", "acacia-cli", "--release", "--locked"],
    );
    left_out.profile_full = true;

    let mut steps = vec![rewritten, left_out];
    apply_to_steps(&mut steps, &inventory, &two_d);
    assert!(steps[0].rewritten);
    assert_eq!(steps[0].left_out_reason, None);
    assert!(!steps[1].rewritten);
    assert_eq!(steps[1].left_out_reason.as_deref(), Some(FULL_ONLY_REASON));

    let groups = build_groups(Path::new("/workspace"), &inventory, &steps, &|_| None);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].id, "editor.cli-session");
    assert!(groups[0].group.as_deref().unwrap().starts_with("acacia-editor-cli["));
    assert!(!groups[0].group.as_deref().unwrap().contains("default"));
    assert_eq!(groups[0].command.as_ref(), Some(&steps[0].command));
    assert_eq!(groups[0].lines.as_ref(), Some(&steps[0].lines));
    assert_eq!(
        groups[0].env.as_ref(),
        Some(&BTreeMap::from([
            ("MODE".to_owned(), "narrow".to_owned()),
            ("WORKER".to_owned(), "/workspace/target/worker".to_owned()),
        ]))
    );
    assert_eq!(groups[0].profile_reason, None);

    assert_eq!(groups[1].id, "release.cli-default-build");
    assert_eq!(groups[1].group, None);
    assert_eq!(groups[1].list, None);
    assert!(groups[1].folders.is_empty());
    assert_eq!(groups[1].profile_reason.as_deref(), Some(FULL_ONLY_REASON));
}

#[test]
fn split_lint_command_isolates_scoped_hosts_and_leaves_acceptance_intact() {
    let inventory = workspace_inventory();
    let two_d = bundled("2d");
    let core = bundled("core");
    let full = bundled("full");

    let editor_lint = owned(&[
        "cargo",
        "clippy",
        "-p",
        "acacia-acceptance",
        "-p",
        "acacia-editor",
        "-p",
        "acacia-editor-app",
        "-p",
        "acacia-play-child",
        "--all-targets",
        "--locked",
        "--features",
        "acacia-acceptance/harness",
        "--features",
        "acacia-editor-app/editor-package-acacia-rendering3d",
        "--features",
        "acacia-editor-app/benchmarks",
        "--features",
        "acacia-play-child/play-backend",
        "--",
        "-D",
        "warnings",
    ]);

    assert_eq!(
        split_lint_command(&editor_lint, &inventory, &full),
        vec![editor_lint.clone()]
    );

    let split_2d = split_lint_command(&editor_lint, &inventory, &two_d);
    assert_eq!(split_2d.len(), 3);
    assert!(split_2d[0].contains(&"acacia-acceptance".to_owned()));
    assert!(split_2d[0].contains(&"acacia-editor".to_owned()));
    assert!(!split_2d[0].contains(&"acacia-editor-app".to_owned()));
    assert!(!split_2d[0].contains(&"acacia-play-child".to_owned()));
    assert!(split_2d[0].contains(&"acacia-acceptance/harness".to_owned()));
    assert!(!split_2d[0].contains(&"acacia-editor-app/benchmarks".to_owned()));

    assert!(split_2d[1].contains(&"acacia-editor-app".to_owned()));
    assert!(split_2d[1].contains(&"--no-default-features".to_owned()));
    let app_feats_idx = split_2d[1].iter().position(|a| a == "--features").unwrap();
    let app_feats = &split_2d[1][app_feats_idx + 1];
    assert!(app_feats.split(',').any(|f| f == "benchmarks"));
    assert!(!app_feats.split(',').any(|f| f == "editor-package-acacia-rendering3d"));

    let split_core = split_lint_command(&editor_lint, &inventory, &core);
    assert_eq!(split_core.len(), 3);
    // At core (no acacia-editor), benchmarks is dropped from acacia-editor-app.
    assert!(!split_core[1].iter().any(|a| a == "--features"));

    let cli_lint = owned(&[
        "cargo",
        "clippy",
        "--no-deps",
        "-p",
        "acacia-cli",
        "--all-targets",
        "--locked",
        "--features",
        "acacia-cli/acacia-rendering",
        "--",
        "-D",
        "warnings",
    ]);
    let cli_core = split_lint_command(&cli_lint, &inventory, &core);
    assert_eq!(cli_core.len(), 1);
    assert!(cli_core[0].contains(&"--no-default-features".to_owned()));
    let idx = cli_core[0].iter().position(|a| a == "--features").unwrap();
    assert!(!cli_core[0][idx + 1].split(',').any(|f| f == "acacia-rendering"));

    let runtime_lint = owned(&[
        "cargo",
        "clippy",
        "-p",
        "acacia-core",
        "-p",
        "acacia-import",
        "--all-targets",
        "--locked",
        "--features",
        "acacia-import/import-worker",
        "--features",
        "acacia-import/import-worker-fixtures",
        "--",
        "-D",
        "warnings",
    ]);
    let rt_2d = split_lint_command(&runtime_lint, &inventory, &two_d);
    assert_eq!(rt_2d.len(), 2);
    let idx = rt_2d[1].iter().position(|a| a == "--features").unwrap();
    assert!(rt_2d[1][idx + 1].split(',').any(|f| f == "import-worker"));
    assert!(rt_2d[1][idx + 1].split(',').any(|f| f == "import-worker-fixtures"));

    let rt_core = split_lint_command(&runtime_lint, &inventory, &core);
    assert_eq!(rt_core.len(), 2);
    let idx = rt_core[1].iter().position(|a| a == "--features").unwrap();
    assert!(!rt_core[1][idx + 1].split(',').any(|f| f == "import-worker"));
    assert!(!rt_core[1][idx + 1].split(',').any(|f| f == "import-worker-fixtures"));
}

#[test]
fn scoped_host_context_maps_import_cli_and_test_runner() {
    assert_eq!(
        scoped_host_context("acacia-import-cli"),
        Some(CargoFeatureContext::ImportCli)
    );
    assert_eq!(
        scoped_host_context("acacia-test-runner"),
        Some(CargoFeatureContext::TestRunner)
    );
}

#[test]
fn rewrite_step_scopes_import_cli_and_test_runner() {
    let inventory = workspace_inventory();
    let two_d = bundled("2d");
    let three_d = bundled("3d");
    let full = bundled("full");

    let import_cli_default = catalog_step(
        "custom.import-cli-default",
        Some("libtest"),
        &["cargo", "test", "-p", "acacia-import-cli", "--lib", "--locked"],
    );
    let expected_import_cli_csv = scoped_cargo_features(CargoFeatureContext::ImportCli, &two_d).join(",");
    assert_eq!(
        rewrite_step(&import_cli_default, &inventory, &two_d),
        RewriteOutcome::Rewritten {
            command: owned(&[
                "cargo",
                "test",
                "-p",
                "acacia-import-cli",
                "--no-default-features",
                "--features",
                &expected_import_cli_csv,
                "--lib",
                "--locked",
            ]),
            lines: vec![owned(&[
                "cargo",
                "test",
                "-p",
                "acacia-import-cli",
                "--no-default-features",
                "--features",
                &expected_import_cli_csv,
                "--lib",
                "--locked",
            ])],
        }
    );
    assert_eq!(
        rewrite_step(&import_cli_default, &inventory, &full),
        RewriteOutcome::Unchanged
    );

    let import_cli_worker = catalog_step(
        "fast.import-cli-worker-imports",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "acacia-import-cli",
            "--features",
            "import-worker-fixtures",
            "--test",
            "integration",
            "--locked",
        ],
    );
    assert_eq!(
        rewrite_step(&import_cli_worker, &inventory, &two_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    assert_eq!(
        rewrite_step(&import_cli_worker, &inventory, &three_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    let model_imports = resolve_editor_engine_packages([
        "acacia-import-fbx",
        "acacia-import-gltf",
        "acacia-import-obj",
        "acacia-ui",
    ])
    .unwrap();
    assert!(matches!(
        rewrite_step(&import_cli_worker, &inventory, &model_imports),
        RewriteOutcome::Rewritten { .. }
    ));
    assert_eq!(
        rewrite_step(&import_cli_worker, &inventory, &full),
        RewriteOutcome::Unchanged
    );

    let test_runner_default = catalog_step(
        "custom.test-runner-default",
        Some("libtest"),
        &["cargo", "test", "-p", "acacia-test-runner", "--lib", "--locked"],
    );
    let expected_runner_csv = scoped_cargo_features(CargoFeatureContext::TestRunner, &two_d).join(",");
    assert_eq!(
        rewrite_step(&test_runner_default, &inventory, &two_d),
        RewriteOutcome::Rewritten {
            command: owned(&[
                "cargo",
                "test",
                "-p",
                "acacia-test-runner",
                "--no-default-features",
                "--features",
                &expected_runner_csv,
                "--lib",
                "--locked",
            ]),
            lines: vec![owned(&[
                "cargo",
                "test",
                "-p",
                "acacia-test-runner",
                "--no-default-features",
                "--features",
                &expected_runner_csv,
                "--lib",
                "--locked",
            ])],
        }
    );
    assert_eq!(
        rewrite_step(&test_runner_default, &inventory, &full),
        RewriteOutcome::Unchanged
    );

    let web_capture = catalog_step(
        "web.project-tests-managed-capture",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "--locked",
            "-p",
            "acacia-test-runner",
            "--no-default-features",
            "--features",
            "build,scripting,acacia-input,acacia-rendering3d,acacia-window",
            "--test",
            "integration",
        ],
    );
    assert_eq!(
        rewrite_step(&web_capture, &inventory, &two_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    assert_eq!(
        rewrite_step(&web_capture, &inventory, &three_d),
        RewriteOutcome::Unchanged
    );

    let audio_managed = catalog_step(
        "coreclr.project-tests-audio-managed",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "--locked",
            "-p",
            "acacia-test-runner",
            "--no-default-features",
            "--features",
            "build,scripting,scripting-rs,acacia-audio,acacia-rendering2d,acacia-rendering3d",
            "--test",
            "integration",
        ],
    );
    assert_eq!(
        rewrite_step(&audio_managed, &inventory, &two_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    assert_eq!(
        rewrite_step(&audio_managed, &inventory, &three_d),
        RewriteOutcome::LeftOut(OUTSIDE_PROFILE_REASON.to_owned())
    );
    let audio_profile = resolve_editor_engine_packages([
        "acacia-script-cs",
        "acacia-script-rs",
        "acacia-audio",
        "acacia-rendering2d",
        "acacia-rendering3d",
    ])
    .unwrap();
    assert_eq!(
        rewrite_step(&audio_managed, &inventory, &audio_profile),
        RewriteOutcome::Unchanged
    );
}
