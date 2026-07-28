fn cargo_step_selects_package(step: &Step, package: &str) -> bool {
    if step.program != "cargo" {
        return false;
    }
    let mut args = step.args.iter().copied();
    while let Some(arg) = args.next() {
        if arg == "--" {
            break;
        }
        match arg {
            "-p" | "--package" => {
                if args.next() == Some(package) {
                    return true;
                }
            }
            _ => {
                if arg.strip_prefix("--package=") == Some(package)
                    || arg.strip_prefix("-p") == Some(package)
                {
                    return true;
                }
            }
        }
    }
    false
}

fn cli_feature_reaches_editor(value: &str) -> bool {
    value
        .split(|character: char| character == ',' || character.is_ascii_whitespace())
        .any(|feature| {
            matches!(
                feature,
                "editor" | "full" | "acacia-cli/editor" | "acacia-cli/full"
            )
        })
}

fn acacia_cli_activates_editor(step: &Step) -> bool {
    if !cargo_step_selects_package(step, "acacia-cli") {
        return false;
    }
    let mut args = step.args.iter().copied();
    while let Some(arg) = args.next() {
        if arg == "--" {
            break;
        }
        match arg {
            "--all-features" => return true,
            "--features" | "-F" => {
                if args.next().is_some_and(cli_feature_reaches_editor) {
                    return true;
                }
            }
            _ => {
                if arg
                    .strip_prefix("--features=")
                    .or_else(|| arg.strip_prefix("-F"))
                    .is_some_and(cli_feature_reaches_editor)
                {
                    return true;
                }
            }
        }
    }
    false
}

fn step_reaches_reviewed_unix_editor_closure(step: &Step) -> bool {
    crate::warnings::EDITOR_PACKAGES
        .iter()
        .any(|package| cargo_step_selects_package(step, package))
        || acacia_cli_activates_editor(step)
        || (step.program == "dotnet"
            && step
                .args
                .contains(&"dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj"))
}

#[test]
fn every_verifier_step_has_a_unique_valid_id_and_valid_policy() {
    let steps = all_steps();
    let mut ids = std::collections::BTreeSet::new();

    for step in &steps {
        assert!(step.id.is_valid(), "{}: {:?}", step.name, step.id);
        assert!(
            ids.insert(step.id.as_str()),
            "duplicate step ID {}",
            step.id.as_str()
        );
        assert_ne!(
            step.id.as_str(),
            step.name,
            "machine identity must be distinct from display text"
        );
        assert!(
            step.configuration_error().is_none(),
            "{} has an invalid qualification configuration: {:?}",
            step.name,
            step.evidence_policy
        );
    }
}

#[test]
fn every_cargo_test_step_declares_nontrivial_evidence() {
    for step in all_steps()
        .into_iter()
        .filter(|step| step.program == "cargo" && step.args.first().copied() == Some("test"))
    {
        match &step.evidence_policy {
            EvidencePolicy::LibtestTarget(_) => {}
            EvidencePolicy::RequiredCapability(required)
                if matches!(required.oracle.as_ref(), EvidencePolicy::LibtestTarget(_)) => {}
            EvidencePolicy::CompileOnly if step.args.contains(&"--no-run") => {}
            EvidencePolicy::CustomHarness(_)
                if step.id.as_str() == "acceptance.deterministic-scenarios" => {}
            policy => panic!(
                "{} ({}) can pass with non-libtest evidence {policy:?}",
                step.name,
                step.id.as_str()
            ),
        }
    }

    let maintenance = EvidencePolicy::MaintenanceCommand;
    for args in [
        vec!["+stable", "test", "-p", "fixture"],
        vec!["--config", "net.retry=2", "test", "-p", "fixture"],
        vec!["t", "-p", "fixture"],
    ] {
        assert!(
            maintenance
                .configuration_error("cargo", &args, 0, 0)
                .is_some(),
            "Cargo test/alias escaped exact evidence through {args:?}"
        );
    }
    assert!(
        EvidencePolicy::MaintenanceCommand
            .configuration_error("dotnet", &["vstest", "Tests.dll"], 0, 0)
            .is_some(),
        "dotnet vstest escaped exact evidence"
    );
    let custom = EvidencePolicy::custom_harness("HARNESS selected=1", "selected=", 1);
    assert!(custom
        .configuration_error("cargo", &["test", "-p", "fixture"], 0, 0)
        .is_none());
    for args in [
        vec!["+stable", "test", "-p", "fixture"],
        vec!["t", "-p", "fixture"],
    ] {
        assert!(
            custom.configuration_error("cargo", &args, 0, 0).is_some(),
            "Cargo custom harness accepted noncanonical invocation {args:?}"
        );
    }

    for (program, args) in [
        ("cargo", vec!["build", "--help"]),
        ("cargo", vec!["check", "--version"]),
        ("cargo", vec!["test", "--no-run", "--help"]),
        (
            "cargo",
            vec!["check", "-Z", "unstable-options", "--unit-graph"],
        ),
        (
            "cargo",
            vec!["build", "-Z", "unstable-options", "--build-plan"],
        ),
        ("cargo", vec!["build", "-Z", "help"]),
        ("cargo", vec!["-Zhelp", "check"]),
    ] {
        assert!(
            EvidencePolicy::CompileOnly
                .configuration_error(program, &args, 0, 0)
                .is_some(),
            "no-op command qualified as compilation: {program} {args:?}"
        );
    }
    for args in [
        vec!["build", "--help"],
        vec!["build", "Project.csproj", "-?"],
        vec!["build", "Project.csproj", "--getProperty:TargetPath"],
        vec!["build", "Project.csproj", "/getproperty:TargetPath"],
        vec!["build", "Project.csproj", "-pp"],
        vec!["build", "Project.csproj", "-ts"],
        vec!["test", "Tests.csproj", "-t"],
        vec!["test", "Tests.csproj", "--list-tests"],
    ] {
        assert!(
            no_op_mode_error("dotnet", &args).is_some(),
            "dotnet no-op mode escaped generic rejection: {args:?}"
        );
    }
    assert!(
        no_op_mode_error("dotnet", &["test", "Tests.csproj", "-v:minimal"]).is_none(),
        "ordinary dotnet verbosity must not be misclassified as version mode"
    );
    for (program, args) in [
        ("cargo", vec!["t", "-p", "fixture"]),
        ("cargo", vec!["+stable", "test", "-p", "fixture"]),
        ("dotnet", vec!["vstest", "Tests.dll"]),
        (
            "dotnet",
            vec!["run", "--project", "Verifier.csproj", "--no-build"],
        ),
    ] {
        let policy = EvidencePolicy::artifact_inspection(program, args.clone());
        assert!(
            policy.configuration_error(program, &args, 1, 0).is_some(),
            "unmodeled or stale command qualified artifact inspection: {program} {args:?}"
        );
    }
    assert!(
        EvidencePolicy::CompileOnly
            .configuration_error("cargo", &["test", "-p", "fixture", "--", "--no-run"], 0, 0,)
            .is_some(),
        "harness-side --no-run must not qualify a compile-only command"
    );
}

#[test]
fn every_dotnet_test_step_declares_exact_test_evidence() {
    let dotnet_steps = all_steps()
        .into_iter()
        .filter(|step| step.program == "dotnet" && step.args.first().copied() == Some("test"))
        .collect::<Vec<_>>();
    for step in &dotnet_steps {
        let target = match &step.evidence_policy {
            EvidencePolicy::DotnetTestTarget(target) => Some(target),
            EvidencePolicy::RequiredCapability(required) => match required.oracle.as_ref() {
                EvidencePolicy::DotnetTestTarget(target) => Some(target),
                _ => None,
            },
            _ => None,
        };
        assert!(
            target.is_some(),
            "{} ({}) can pass without exact managed test evidence",
            step.name,
            step.id.as_str()
        );
        let expected_filter = match step.id.as_str() {
            "fast.dotnet-browser-network-tests" => Some(
                "FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_",
            ),
            "fast.dotnet-engine-tests"
            | "fast.dotnet-editor-tests"
            | "fast.dotnet-weaver-tests" => None,
            other => panic!("unreviewed dotnet test step `{other}`"),
        };
        assert_eq!(
            target.unwrap().command.filter,
            expected_filter,
            "{} changed its reviewed managed test selection",
            step.id.as_str()
        );
    }
    let localized = dotnet_steps[0]
        .clone()
        .with_env("dotnet_cli_ui_language", "fr-FR");
    assert!(
        localized.configuration_error().is_some(),
        "a later locale override must not detach output from the parser contract"
    );

    let root = workspace_root().unwrap();
    for project in [
        "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
        "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj",
        "dotnet/Acacia/Weaver/Tests/WeaverTests.csproj",
    ] {
        let source = std::fs::read_to_string(root.join(project)).unwrap();
        for exact in [
            r#"<PackageReference Include="Microsoft.NET.Test.Sdk" Version="17.14.1" />"#,
            r#"<PackageReference Include="xunit" Version="2.9.3" />"#,
            r#"<PackageReference Include="xunit.runner.visualstudio" Version="2.8.2" />"#,
            r#"<PackageReference Include="coverlet.collector" Version="6.0.4" />"#,
        ] {
            assert!(
                source.contains(exact),
                "{project} must pin managed evidence formatting through {exact}"
            );
        }
    }
}

#[test]
fn every_executing_cargo_suite_has_exact_host_outcomes_and_a_sentinel() {
    let mut missing = Vec::new();
    let mut missing_sentinels = Vec::new();
    let mut host_scope_mismatches = Vec::new();
    let mut unscoped_editor_consumer_steps = Vec::new();
    let mut package_wide_steps = std::collections::BTreeSet::new();
    let mut doc_suites = std::collections::BTreeSet::new();
    let mut suite_inventories =
        std::collections::BTreeMap::<&'static str, Vec<CargoTestTarget>>::new();
    let steps = all_steps();
    for (id, expected) in [
        ("fast.dev-tests", true),
        ("acceptance.feature-contract", true),
        ("release.cli-full-build", true),
        ("release.cli-default-build", false),
        ("fast.game-cli-clippy", false),
        ("quality.warnings-runtime-clean", false),
    ] {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == id)
            .unwrap_or_else(|| panic!("reviewed editor-closure probe step {id} is missing"));
        assert_eq!(
            step_reaches_reviewed_unix_editor_closure(step),
            expected,
            "{id} changed its reviewed editor consumer/feature closure"
        );
    }
    for step in steps {
        if step_reaches_reviewed_unix_editor_closure(&step)
            && matches!(step.kind, StepKind::Command)
        {
            unscoped_editor_consumer_steps.push(step.id.as_str());
        }

        let policy = match &step.evidence_policy {
            EvidencePolicy::LibtestTarget(target) => Some(target),
            EvidencePolicy::RequiredCapability(required) => match required.oracle.as_ref() {
                EvidencePolicy::LibtestTarget(target) => Some(target),
                _ => None,
            },
            _ => None,
        };
        if policy.is_some_and(|target| target.required_suites.is_empty()) {
            missing.push(step.id.as_str());
        }
        if let Some(target) = policy {
            if target.selection.package_wide {
                package_wide_steps.insert(step.id.as_str());
            }
            let expected_hosts = match step.kind {
                StepKind::Command => Some([true, true, true]),
                StepKind::HostRequired(HostPlatform::UnixDesktop) => Some([true, true, false]),
                StepKind::HostRequired(HostPlatform::LinuxX86_64)
                | StepKind::UiSessionRequired(UiPlatform::LinuxKde) => Some([false, true, false]),
                StepKind::HostRequired(HostPlatform::MacOsAarch64)
                | StepKind::UiSessionRequired(UiPlatform::MacOs) => Some([true, false, false]),
            };
            for suite in &target.required_suites {
                suite_inventories
                    .entry(step.id.as_str())
                    .or_default()
                    .push(suite.target);
                if let CargoTestTarget::DocTests(crate_name) = suite.target {
                    doc_suites.insert((step.id.as_str(), crate_name));
                }
                let actual_hosts = [
                    suite.expectations.macos_aarch64.is_some(),
                    suite.expectations.linux_x86_64.is_some(),
                    suite.expectations.windows_x86_64.is_some(),
                ];
                if expected_hosts.is_some_and(|expected| expected != actual_hosts) {
                    host_scope_mismatches.push((
                        step.id.as_str(),
                        suite.target,
                        expected_hosts,
                        actual_hosts,
                    ));
                }
                for (host, outcome) in [
                    (
                        "aarch64-apple-darwin",
                        suite.expectations.macos_aarch64.as_ref(),
                    ),
                    (
                        "x86_64-unknown-linux-gnu",
                        suite.expectations.linux_x86_64.as_ref(),
                    ),
                    (
                        "x86_64-pc-windows-msvc",
                        suite.expectations.windows_x86_64.as_ref(),
                    ),
                ] {
                    let Some(outcome) = outcome else {
                        continue;
                    };
                    if outcome.expected_executed > 0 && outcome.required_tests.is_empty() {
                        missing_sentinels.push((step.id.as_str(), suite.target, host));
                    }
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "cargo test steps lack exact suite identities: {missing:?}"
    );
    assert!(
        missing_sentinels.is_empty(),
        "executing cargo test suites lack exact named sentinels: {missing_sentinels:?}"
    );
    assert!(
        host_scope_mismatches.is_empty(),
        "libtest host ledgers do not exactly match their Command/host/UI step scope: {host_scope_mismatches:?}"
    );
    assert!(
        unscoped_editor_consumer_steps.is_empty(),
        "reviewed editor consumer/feature closures lack host scoping: {unscoped_editor_consumer_steps:?}"
    );

    let expected_package_wide = std::collections::BTreeSet::from([
        "fast.dev-tests",
        "fast.import-format-contracts",
        "fast.editor-tests",
        "fast.editor-runtime-tests",
        "fast.editor-mcp-tests",
        "tilemap.visible-range",
        "tilemap.frame-prep",
        "tilemap.isometric-picking",
        "physics.3d-api",
        "physics.2d-api",
        "physics.3d-rapier",
        "physics.2d-rapier",
        "isolation.node-featureless-tests",
        "replay.protocol-unit",
        "replay.cli-session-log",
        "viewport.canvas-pointer-mapping",
        "ui-linux.preflight",
        "ui-mac.preflight",
        "ui-mac.native-editor-smoke",
        "release.editor-build-streaming",
    ]);
    assert_eq!(
        package_wide_steps, expected_package_wide,
        "reviewed package-wide Cargo discovery boundaries drifted"
    );

    let expected_doc_suites = std::collections::BTreeSet::from([
        ("fast.import-format-contracts", "acacia_import_cli"),
        ("fast.editor-tests", "acacia_editor"),
        ("fast.editor-runtime-tests", "acacia_editor_runtime"),
        ("physics.3d-api", "acacia_physics3d"),
        ("physics.2d-api", "acacia_physics2d"),
        ("physics.3d-rapier", "acacia_physics3d_rapier"),
        ("physics.2d-rapier", "acacia_physics2d_rapier"),
        ("isolation.node-featureless-tests", "acacia_node"),
    ]);
    assert_eq!(
        doc_suites, expected_doc_suites,
        "package-wide zero/nonzero doctest phases drifted"
    );

    for (id, expected) in [
        (
            "isolation.node-featureless-tests",
            vec![
                CargoTestTarget::Lib,
                CargoTestTarget::IntegrationTest("dimension_boundary"),
                CargoTestTarget::DocTests("acacia_node"),
            ],
        ),
        (
            "tilemap.visible-range",
            vec![
                CargoTestTarget::Lib,
                CargoTestTarget::IntegrationTest("end_to_end"),
                CargoTestTarget::IntegrationTest("headless_asset_server"),
            ],
        ),
        (
            "tilemap.frame-prep",
            vec![
                CargoTestTarget::Lib,
                CargoTestTarget::IntegrationTest("end_to_end"),
                CargoTestTarget::IntegrationTest("headless_asset_server"),
            ],
        ),
        (
            "tilemap.isometric-picking",
            vec![
                CargoTestTarget::Lib,
                CargoTestTarget::IntegrationTest("end_to_end"),
                CargoTestTarget::IntegrationTest("headless_asset_server"),
            ],
        ),
        (
            "replay.protocol-unit",
            vec![
                CargoTestTarget::Lib,
                CargoTestTarget::IntegrationTest("hud_corpus_round_trip"),
            ],
        ),
        (
            "release.editor-build-streaming",
            vec![
                CargoTestTarget::Lib,
                CargoTestTarget::IntegrationTest("hud_corpus_round_trip"),
            ],
        ),
    ] {
        assert_eq!(
            suite_inventories.get(id),
            Some(&expected),
            "{id} no longer matches Cargo's feature-gated package-wide suite inventory"
        );
    }
}
