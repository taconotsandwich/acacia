fn write_compiled_verifier_tree(root: &Path) {
    for (relative, source) in compiled_verifier_sources() {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
}

fn verifier_json_failure(root: &Path) -> (Result<(), String>, serde_json::Value) {
    let mut output = Vec::new();
    let result = run_with_root_output(
        vec!["--json".to_string(), "--only=rustfmt".to_string()],
        VerifyMode::Check,
        root,
        &mut output,
    );
    let text = String::from_utf8(output).unwrap();
    let lines = text.lines().collect::<Vec<_>>();
    assert_eq!(
        lines.len(),
        1,
        "initialization failure must emit one JSON document: {text}"
    );
    (result, serde_json::from_str(lines[0]).unwrap())
}

#[test]
fn verifier_identity_length_frames_paths_and_source_bytes() {
    let left = identity_for_test(&[("a", b"bc")]);
    let right = identity_for_test(&[("ab", b"c")]);

    assert_ne!(
        left, right,
        "field boundaries must not collapse the same concatenated bytes"
    );
    assert_eq!(left.len(), 64);
    assert!(left.bytes().all(|byte| byte.is_ascii_hexdigit()));
}

#[test]
fn compiled_verifier_identity_matches_the_current_workspace() {
    let root = workspace_root().unwrap();
    assert_eq!(verifier_source_identity_error(&root), None);
}

#[test]
fn verifier_identity_rejects_changed_and_missing_runtime_sources() {
    let changed = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(changed.path());
    std::fs::write(
        changed
            .path()
            .join("crates/acacia-dev/src/verify/report.rs"),
        b"changed report implementation\n",
    )
    .unwrap();
    let error = verifier_source_identity_error(changed.path()).unwrap();
    assert!(error.contains("verify/report.rs"), "{error}");
    assert!(error.contains("compiled="), "{error}");
    assert!(error.contains("current="), "{error}");

    let missing = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(missing.path());
    std::fs::remove_file(
        missing
            .path()
            .join("crates/acacia-dev/src/verify_steps/quality.rs"),
    )
    .unwrap();
    let error = verifier_source_identity_error(missing.path()).unwrap();
    assert!(error.contains("verify_steps/quality.rs"), "{error}");

    let changed_deferrals = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(changed_deferrals.path());
    std::fs::write(
        changed_deferrals.path().join(
            "crates/acacia-dev/src/step_catalog/deferred_targets.tsv",
        ),
        b"changed deferred target ledger\n",
    )
    .unwrap();
    let error = verifier_source_identity_error(changed_deferrals.path()).unwrap();
    assert!(error.contains("deferred_targets.tsv"), "{error}");

    let changed_lock = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(changed_lock.path());
    std::fs::write(
        changed_lock.path().join("Cargo.lock"),
        b"changed lockfile\n",
    )
    .unwrap();
    let error = verifier_source_identity_error(changed_lock.path()).unwrap();
    assert!(error.contains("Cargo.lock"), "{error}");
    let (result, json) = verifier_json_failure(changed_lock.path());
    assert!(result.is_err());
    assert_eq!(json["steps"][0]["id"], "verify.implementation-identity");
    assert!(json["steps"][0]["detail"]
        .as_str()
        .is_some_and(|detail| detail.contains("Cargo.lock")));
}

#[test]
fn verifier_identity_rejects_changed_acacia_validation_production_source() {
    let changed = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(changed.path());
    let relative = "crates/acacia-validation/src/projection/error.rs";
    std::fs::write(
        changed.path().join(relative),
        b"changed validation projection error implementation\n",
    )
    .unwrap();

    let error = verifier_source_identity_error(changed.path()).unwrap();

    assert!(
        error.contains(&format!("differing=[\"{relative}\"]")),
        "{error}"
    );
}

#[test]
fn verifier_identity_rejects_changed_validation_cli_semantics() {
    let changed = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(changed.path());
    let relative = "crates/acacia-validation/src/bin/validation_cli/commands.rs";
    std::fs::write(
        changed.path().join(relative),
        b"changed formal verdict command implementation\n",
    )
    .unwrap();

    let error = verifier_source_identity_error(changed.path()).unwrap();

    assert!(
        error.contains(&format!("differing=[\"{relative}\"]")),
        "{error}"
    );
}

#[test]
fn verifier_identity_rejects_changed_acacia_acceptance_production_source() {
    let changed = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(changed.path());
    let relative = "crates/acacia-acceptance/src/evidence/format/wire/document.rs";
    std::fs::write(
        changed.path().join(relative),
        b"changed canonical acceptance document implementation\n",
    )
    .unwrap();

    let error = verifier_source_identity_error(changed.path()).unwrap();

    assert!(
        error.contains(&format!("differing=[\"{relative}\"]")),
        "{error}"
    );
}

#[test]
fn verifier_identity_rejects_changed_acacia_acceptance_manifest_and_build_script() {
    for relative in [
        "crates/acacia-acceptance/Cargo.toml",
        "crates/acacia-acceptance/build.rs",
    ] {
        let changed = tempfile::tempdir().unwrap();
        write_compiled_verifier_tree(changed.path());
        std::fs::write(
            changed.path().join(relative),
            b"changed acceptance build input\n",
        )
        .unwrap();

        let error = verifier_source_identity_error(changed.path()).unwrap();

        assert!(
            error.contains(&format!("differing=[\"{relative}\"]")),
            "{error}"
        );
    }
}

#[test]
fn verifier_identity_inventory_covers_build_inputs_runtime_modules_and_catalog_shards() {
    let root = workspace_root().unwrap();
    let compiled = compiled_verifier_sources();
    let actual = compiled
        .iter()
        .map(|(path, _)| path.clone())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        compiled.len(),
        actual.len(),
        "compiled identity inventory cannot duplicate a source path"
    );
    let mut expected = std::collections::BTreeSet::new();
    collect_runtime_rust_sources(
        &root,
        &root.join("crates/acacia-dev/src/verify"),
        &mut expected,
    );
    collect_runtime_rust_sources(
        &root,
        &root.join("crates/acacia-dev/src/verify_steps"),
        &mut expected,
    );
    collect_runtime_rust_sources(
        &root,
        &root.join("crates/acacia-dev/src/cargo_hack"),
        &mut expected,
    );
    collect_runtime_rust_sources(
        &root,
        &root.join("crates/acacia-dev/src/rows"),
        &mut expected,
    );
    collect_runtime_rust_sources(
        &root,
        &root.join("crates/acacia-dev/src/step_catalog"),
        &mut expected,
    );
    collect_production_rust_sources(
        &root,
        &root.join("crates/acacia-engine-identity/src"),
        &mut expected,
    );
    collect_production_rust_sources(
        &root,
        &root.join("crates/acacia-validation/src"),
        &mut expected,
    );
    collect_production_rust_sources(
        &root,
        &root.join("crates/acacia-engine-packages/src"),
        &mut expected,
    );
    collect_production_rust_sources(
        &root,
        &root.join("crates/acacia-dev-bundle/src"),
        &mut expected,
    );
    collect_production_rust_sources(
        &root,
        &root.join("crates/acacia-process-supervisor/src"),
        &mut expected,
    );
    collect_acceptance_production_rust_sources(
        &root,
        &root.join("crates/acacia-acceptance/src"),
        &mut expected,
    );
    for relative in [
        ".cargo/config.toml",
        "Cargo.lock",
        "Cargo.toml",
        "crates/acacia-acceptance/Cargo.toml",
        "crates/acacia-acceptance/build.rs",
        "crates/acacia-dev/build.rs",
        "crates/acacia-dev/src/acceptance_artifacts.rs",
        "crates/acacia-dev/src/acceptance_catalog.rs",
        "crates/acacia-dev/src/acceptance_partition.rs",
        "crates/acacia-dev/Cargo.toml",
        "crates/acacia-validation/Cargo.toml",
        "crates/acacia-dev/src/actions.rs",
        "crates/acacia-dev/src/actions/catalog.rs",
        "crates/acacia-dev/src/actions/catalog/first.rs",
        "crates/acacia-dev/src/actions/catalog/second.rs",
        "crates/acacia-dev/src/cargo_hack.rs",
        "crates/acacia-dev/src/cargo_inventory.rs",
        "crates/acacia-dev/src/cargo_inventory/feature_gate.rs",
        "crates/acacia-dev/src/cargo_selection.rs",
        "crates/acacia-dev/src/cargo_selection/command.rs",
        "crates/acacia-dev/src/cargo_selection/command/harness.rs",
        "crates/acacia-dev/src/cargo_target.rs",
        "crates/acacia-dev/src/complexity.rs",
        "crates/acacia-dev/src/dev_tools.rs",
        "crates/acacia-dev/src/dotnet_trx.rs",
        "crates/acacia-dev/src/managed_contract.rs",
        "dotnet/Acacia/PackageContract/Acacia.PackageContract.csproj",
        "dotnet/Acacia/PackageContract/CompilerContext.cs",
        "dotnet/Acacia/PackageContract/Conditions.cs",
        "dotnet/Acacia/PackageContract/ContractCheck.cs",
        "dotnet/Acacia/PackageContract/ContractTests.cs",
        "dotnet/Acacia/PackageContract/Program.cs",
        "dotnet/Acacia/PackageContract/SourceConditions.cs",
        "crates/acacia-dev/src/engine_packages.rs",
        "crates/acacia-dev/src/fixtures.rs",
        "crates/acacia-dev/src/tasks.rs",
        "crates/acacia-engine-identity/Cargo.toml",
        "crates/acacia-engine-identity/build.rs",
        "crates/acacia-engine-packages/Cargo.toml",
        "crates/acacia-engine-packages/catalog/managed-sources.toml",
        "crates/acacia-engine-packages/catalog/packages.toml",
        "crates/acacia-engine-packages/profiles/editor/2d.toml",
        "crates/acacia-engine-packages/profiles/editor/3d.toml",
        "crates/acacia-engine-packages/profiles/editor/core.toml",
        "crates/acacia-engine-packages/profiles/editor/editor-core.toml",
        "crates/acacia-engine-packages/profiles/editor/full.toml",
        "crates/acacia-engine-packages/profiles/editor/headless.toml",
        "crates/acacia-dev/src/formal.rs",
        "crates/acacia-dev/src/formal/artifacts.rs",
        "crates/acacia-dev/src/formal/bindings.rs",
        "crates/acacia-dev/src/formal/catalog.rs",
        "crates/acacia-dev/src/formal/engine.rs",
        "crates/acacia-dev/src/formal/inventory.rs",
        "crates/acacia-dev/src/formal/inventory/coverage.rs",
        "crates/acacia-dev/src/formal/inventory/evidence.rs",
        "crates/acacia-dev/src/formal/inventory/exclusions.rs",
        "crates/acacia-dev/src/formal/inventory/reachability.rs",
        "crates/acacia-dev/src/formal/materialize.rs",
        "crates/acacia-dev/src/formal/projection.rs",
        "crates/acacia-dev/src/formal/registry/action_bindings.tsv",
        "crates/acacia-dev/src/git_source_files.rs",
        "crates/acacia-dev/src/import_artifacts.rs",
        "crates/acacia-dev/src/kani.rs",
        "crates/acacia-dev/src/kani/export.rs",
        "crates/acacia-dev/src/kani/registry.rs",
        "crates/acacia-dev/src/kani/report.rs",
        "crates/acacia-dev/src/kani/source.rs",
        "crates/acacia-dev/src/main.rs",
        "crates/acacia-dev/src/managed_artifacts.rs",
        "crates/acacia-dev/src/nostd_host_probe.rs",
        "crates/acacia-dev/src/probe.rs",
        "crates/acacia-dev/src/process.rs",
        "crates/acacia-dev/src/process/supervisor.rs",
        "crates/acacia-dev/src/process_helpers.rs",
        "crates/acacia-dev/src/process_unix.rs",
        "crates/acacia-dev/src/rows.rs",
        "crates/acacia-dev/src/rows/breadth/policy.tsv",
        "crates/acacia-dev-bundle/Cargo.toml",
        "crates/acacia-process-supervisor/Cargo.toml",
        "crates/acacia-dev/src/target_device_artifacts.rs",
        "crates/acacia-dev/src/test_artifacts.rs",
        "crates/acacia-dev/src/tests/complexity/mod.rs",
        "crates/acacia-dev/src/ui_session.rs",
        "crates/acacia-dev/src/step_catalog.rs",
        "crates/acacia-dev/src/step_catalog/deferred_targets.tsv",
        "crates/acacia-dev/src/verify/identity/verifier_sources.txt",
        "crates/acacia-dev/src/verify.rs",
        "crates/acacia-dev/src/verify_steps.rs",
        "crates/acacia-dev/src/workspace_artifacts.rs",
        ".config/dev-tools.toml",
        ".config/just/maintenance.just",
        ".config/just/coverage.just",
        ".config/nextest.toml",
        "justfile",
    ] {
        expected.insert(PathBuf::from(relative));
    }
    let missing = expected.difference(&actual).collect::<Vec<_>>();
    let extra = actual.difference(&expected).collect::<Vec<_>>();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "compiled identity inventory must cover every runtime verifier source; missing={missing:?}, extra={extra:?}"
    );
}

#[test]
fn changed_verifier_source_is_an_actual_check_json_failure_before_plan_output() {
    let temp = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(temp.path());
    std::fs::write(
        temp.path()
            .join("crates/acacia-dev/src/verify_steps/baseline.rs"),
        b"obsolete catalog\n",
    )
    .unwrap();

    let (result, json) = verifier_json_failure(temp.path());

    assert!(result.is_err());
    assert_eq!(json["passed"], false);
    assert_eq!(json["steps"][0]["id"], "verify.implementation-identity");
    assert_eq!(json["steps"][0]["status"], "failed");
    assert!(json["steps"][0]["detail"]
        .as_str()
        .is_some_and(|detail| detail.contains("compiled from different source bytes")));
}

#[test]
fn changed_verifier_source_blocks_plan_json_before_catalog_output() {
    let temp = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(temp.path());
    std::fs::write(
        temp.path()
            .join("crates/acacia-dev/src/verify_steps/platform.rs"),
        b"obsolete platform catalog\n",
    )
    .unwrap();
    let mut output = Vec::new();

    let result = run_with_root_output(
        vec!["--json".to_string(), "--only=rustfmt".to_string()],
        VerifyMode::Plan,
        temp.path(),
        &mut output,
    );

    assert!(result.is_err());
    let text = String::from_utf8(output).unwrap();
    let lines = text.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 1, "{text}");
    let json: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(json["passed"], false);
    assert_eq!(json["mode"], "plan");
    assert_eq!(json["steps"][0]["id"], "verify.implementation-identity");
    assert!(result.unwrap_err().starts_with("plan fast failed"));
}

#[test]
fn stale_verifier_can_still_show_usage() {
    let temp = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(temp.path());
    std::fs::write(
        temp.path()
            .join("crates/acacia-dev/src/verify/runner/presentation.rs"),
        b"stale help implementation\n",
    )
    .unwrap();
    let mut output = Vec::new();

    let result = run_with_root_output(
        vec!["--json".to_string(), "--help".to_string()],
        VerifyMode::Check,
        temp.path(),
        &mut output,
    );

    assert!(result.is_ok(), "{result:?}");
    let text = String::from_utf8(output).unwrap();
    assert!(text.starts_with("Usage: just check"), "{text}");
    assert!(text.contains("Default tier: fast"), "{text}");
}

#[test]
fn empty_filtered_catalog_is_one_mode_correct_initialization_report() {
    let temp = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(temp.path());

    for mode in [VerifyMode::Check, VerifyMode::Plan] {
        let mut output = Vec::new();
        let result = run_with_root_output(
            vec!["--json".to_string(), "--only=does-not-exist".to_string()],
            mode,
            temp.path(),
            &mut output,
        );

        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.lines().count(), 1, "{text}");
        let json: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(json["passed"], false);
        assert_eq!(json["mode"], mode.name());
        assert_eq!(json["steps"][0]["id"], "verify.catalog-selection");
        assert!(result
            .unwrap_err()
            .starts_with(&format!("{} fast failed", mode.name())));
    }
}

#[test]
fn initial_lock_and_source_failures_are_structured_check_reports() {
    let missing_git = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(missing_git.path());
    let (result, json) = verifier_json_failure(missing_git.path());
    assert!(result.is_err());
    assert_eq!(json["passed"], false);
    assert_eq!(json["steps"][0]["id"], "verify.run-lock");
    assert_eq!(json["steps"][0]["status"], "failed");

    let not_a_repo = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(not_a_repo.path());
    std::fs::create_dir(not_a_repo.path().join(".git")).unwrap();
    let (result, json) = verifier_json_failure(not_a_repo.path());
    assert!(result.is_err());
    assert_eq!(json["passed"], false);
    assert_eq!(json["steps"][0]["id"], "verify.source-stability");
    assert_eq!(json["steps"][0]["status"], "failed");
}

#[test]
fn initial_failure_has_a_complete_text_report() {
    let temp = tempfile::tempdir().unwrap();
    write_compiled_verifier_tree(temp.path());
    let mut output = Vec::new();

    let result = run_with_root_output(
        vec!["--only=rustfmt".to_string()],
        VerifyMode::Check,
        temp.path(),
        &mut output,
    );

    assert!(result.is_err());
    let text = String::from_utf8(output).unwrap();
    assert!(
        text.contains("[1/1] failed exclusive verifier run lock"),
        "{text}"
    );
    assert!(text.contains("inspect Git administrative path"), "{text}");
    assert!(text.contains("logs:"), "{text}");
}

fn collect_runtime_rust_sources(
    root: &Path,
    directory: &Path,
    output: &mut std::collections::BTreeSet<PathBuf>,
) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            collect_runtime_rust_sources(root, &path, output);
        } else if path.extension().and_then(std::ffi::OsStr::to_str) == Some("rs") {
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            output.insert(relative);
        }
    }
}

fn collect_production_rust_sources(
    root: &Path,
    directory: &Path,
    output: &mut std::collections::BTreeSet<PathBuf>,
) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let relative = path.strip_prefix(root).unwrap();
        if path.is_dir() {
            if path.file_name().and_then(std::ffi::OsStr::to_str) != Some("tests") {
                collect_production_rust_sources(root, &path, output);
            }
            continue;
        }
        if path.extension().and_then(std::ffi::OsStr::to_str) != Some("rs") {
            continue;
        }
        let file_stem = path.file_stem().and_then(std::ffi::OsStr::to_str);
        let test_only = path.file_name().and_then(std::ffi::OsStr::to_str) == Some("tests.rs")
            || file_stem.is_some_and(|stem| stem.ends_with("_tests"));
        if !test_only {
            output.insert(relative.to_path_buf());
        }
    }
}

fn collect_acceptance_production_rust_sources(
    root: &Path,
    directory: &Path,
    output: &mut std::collections::BTreeSet<PathBuf>,
) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let relative = path.strip_prefix(root).unwrap();
        if path.is_dir() {
            if path.file_name().and_then(std::ffi::OsStr::to_str) != Some("tests") {
                collect_acceptance_production_rust_sources(root, &path, output);
            }
            continue;
        }
        if path.extension().and_then(std::ffi::OsStr::to_str) != Some("rs") {
            continue;
        }
        let file_name = path.file_name().and_then(std::ffi::OsStr::to_str);
        let file_stem = path.file_stem().and_then(std::ffi::OsStr::to_str);
        let test_only =
            file_name == Some("tests.rs") || file_stem.is_some_and(|stem| stem.ends_with("_tests"));
        if !test_only {
            output.insert(relative.to_path_buf());
        }
    }
}
