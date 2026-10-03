const DEFAULT_FEATURE_PACKAGES: [(&str, &str); 4] = [
    ("isolation.import-cli-default-check", "acacia-import-cli"),
    ("isolation.import-default-check", "acacia-import"),
    ("isolation.editor-default-check", "acacia-editor"),
    (
        "isolation.editor-shell-default-check",
        "acacia-editor-shell",
    ),
];

#[test]
fn feature_isolation_proves_both_nostd_host_outputs() {
    let steps = feature_isolation_steps();
    let nostd = steps
        .iter()
        .filter(|step| step.id.as_str().starts_with("isolation.nostd-host-"))
        .collect::<Vec<_>>();
    assert_eq!(nostd.len(), 6);
    assert_eq!(
        nostd
            .iter()
            .map(|step| step.id.as_str())
            .collect::<Vec<_>>(),
        [
            "isolation.nostd-host-desktop-reset",
            "isolation.nostd-host-desktop-build",
            "isolation.nostd-host-desktop-tripwire",
            "isolation.nostd-host-bare-reset",
            "isolation.nostd-host-bare-build",
            "isolation.nostd-host-bare-tripwire",
        ]
    );
    for step in &nostd {
        assert_eq!(
            step.kind,
            StepKind::HostRequired(HostPlatform::UnixDesktop)
        );
        assert!(step.env.contains(&("CARGO_BUILD_JOBS", "4")));
        assert!(step
            .scheduling_resources()
            .contains(&StepResource::NoStdHost));
    }

    for reset in nostd.iter().filter(|step| step.program == "rm") {
        let removed = reset.args.last().copied().unwrap();
        assert!(
            !std::path::Path::new(crate::nostd_host_probe::CLI_TARGET).starts_with(removed),
            "{} deletes the probes' shared CLI build",
            reset.id.as_str()
        );
    }

    let desktop_build = steps
        .iter()
        .find(|step| step.id.as_str() == "isolation.nostd-host-desktop-build")
        .unwrap();
    assert_eq!(desktop_build.timeout, Duration::from_secs(1_800));
    assert!(desktop_build
        .produced_artifacts
        .iter()
        .any(|artifact| artifact.path == "target/acacia-dev/nostd-host/desktop/receipt.txt"));

    let bare_tripwire = steps
        .iter()
        .find(|step| step.id.as_str() == "isolation.nostd-host-bare-tripwire")
        .unwrap();
    assert_eq!(
        bare_tripwire.args,
        [
            "-q",
            "-a",
            "acacia_host_init",
            "target/acacia-dev/nostd-host/bare/staged/libacacia_host.a",
        ]
    );
}

#[test]
fn default_feature_checks_are_single_package_cargo_invocations() {
    let steps = feature_isolation_steps();

    for (id, package) in DEFAULT_FEATURE_PACKAGES {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == id)
            .unwrap_or_else(|| panic!("feature isolation is missing `{id}`"));
        assert_eq!(step.program, "cargo");
        assert_eq!(
            step.args,
            vec!["check", "--all-targets", "-p", package],
            "`{id}` must preserve the package's default features in an independent Cargo invocation"
        );
        assert_eq!(
            step.args.iter().filter(|argument| **argument == "-p").count(),
            1,
            "`{id}` must select exactly one package"
        );
        for forbidden in [
            "--workspace",
            "--all",
            "--no-default-features",
            "--features",
        ] {
            assert!(
                !step.args.contains(&forbidden),
                "`{id}` must not use `{forbidden}` because that can change or unify the package's default feature surface"
            );
        }
        assert_eq!(step.evidence_policy, EvidencePolicy::CompileOnly);
    }
}

#[test]
fn default_feature_check_catalog_contains_exactly_the_four_reviewed_packages() {
    let steps = feature_isolation_steps();
    let mut actual = steps
        .iter()
        .filter(|step| step.id.as_str().ends_with("-default-check"))
        .map(|step| {
            (
                step.id.as_str(),
                step.args
                    .iter()
                    .skip_while(|argument| **argument != "-p")
                    .nth(1)
                    .copied()
                    .expect("default-feature check must have a package after `-p`"),
            )
        })
        .collect::<Vec<_>>();
    actual.sort_unstable();

    let mut expected = DEFAULT_FEATURE_PACKAGES.to_vec();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

#[test]
fn import_cli_default_surface_executes_the_unsupported_format_negative_test() {
    const TEST: &str =
        "import_model::tests::stage_external_model_rejects_unsupported_extension";
    let step = feature_isolation_steps()
        .into_iter()
        .find(|step| step.id.as_str() == "isolation.import-cli-default-negative-test")
        .expect("feature isolation must execute the import CLI default-feature negative test");

    assert_eq!(step.program, "cargo");
    assert_eq!(
        step.args,
        vec![
            "test",
            "-p",
            "acacia-import-cli",
            "--lib",
            TEST,
            "--",
            "--exact",
        ]
    );
    assert!(!step.args.contains(&"--no-default-features"));
    assert!(!step.args.contains(&"--features"));

    let EvidencePolicy::LibtestTarget(evidence) = &step.evidence_policy else {
        panic!("import CLI negative test must use qualified libtest evidence");
    };
    assert_eq!(evidence.selection.filter, Some(TEST));
    assert!(evidence.selection.exact);
    assert_eq!(evidence.required_suites.len(), 1);
    assert_eq!(
        evidence.required_suites[0].target,
        CargoTestTarget::Lib
    );
    assert!(evidence.required_suites[0].applies_to_current_host());
}

#[test]
fn editor_default_feature_checks_remain_unix_only() {
    let steps = feature_isolation_steps();
    for id in [
        "isolation.editor-default-check",
        "isolation.editor-shell-default-check",
    ] {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == id)
            .unwrap_or_else(|| panic!("feature isolation is missing `{id}`"));
        assert_eq!(
            step.kind,
            StepKind::HostRequired(HostPlatform::UnixDesktop)
        );
    }
}
