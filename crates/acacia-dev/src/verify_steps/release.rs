pub(crate) fn release_steps() -> Vec<Step> {
    vec![
        nextest_step(
            "release.build-target-profile-contracts",
            "build target and profile contract tests",
            vec!["nextest", "run", "-p", "acacia-build", "--lib", "platform::tests::"],
            LibtestSelection::new(Some("platform::tests::"), false, false),
            vec![LibtestSuite::new(
                "acacia-build",
                CargoTestTarget::Lib)],
        )
        .with_timeout(Duration::from_secs(180)),
        nextest_step(
            "release.desktop-bundle-contracts",
            "desktop bundle contract tests",
            vec![
                "nextest",
                "run",
                "-p",
                "acacia-build",
                "--lib",
                "bundle::tests::test_bundle_",
            ],
            LibtestSelection::new(Some("bundle::tests::test_bundle_"), false, false),
            vec![LibtestSuite::new(
                "acacia-build",
                CargoTestTarget::Lib)],
        )
        .with_timeout(Duration::from_secs(180)),
        real_macos_distribution_step(),
        real_unix_tarball_step(),
        libtest_step(
            "release.editor-build-streaming",
            "editor build route streaming tests",
            vec!["test", "-p", "acacia-editor", "run_streaming_command"],
            LibtestSelection::new(Some("run_streaming_command"), false, false)
                .with_package_wide(true),
            editor_filtered_suites(),
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "release.cli-minimal-build",
            "release minimal CLI build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-cli",
                "--release",
                "--no-default-features",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "release.cli-default-build",
            "release default-feature CLI build",
            "cargo",
            vec!["build", "-p", "acacia-cli", "--release"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "release.cli-full-build",
            "release full CLI build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-cli",
                "--release",
                "--no-default-features",
                "--features",
                "full",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "release.editor-shell-build",
            "release editor shell build",
            "cargo",
            vec!["build", "-p", "acacia-editor-shell", "--release"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .requiring_host(HostPlatform::UnixDesktop)
        // The three release CLI builds above re-unify features on shared crates and
        // invalidate each other's artifacts, so this is structurally a cold release
        // compile of the largest crate graph in the workspace.
        .with_timeout(Duration::from_secs(1_800)),
    ]
}

fn real_macos_distribution_step() -> Step {
    const TEST: &str =
        "dev_bundle::package::tests::ad_hoc_packaging_deep_signs_real_files_and_builds_a_verifiable_dmg";
    required_libtest_step(
        "release.real-macos-signing-dmg",
        "real macOS signing and DMG verification",
        vec![
            "test",
            "-p",
            "acacia-dev-bundle",
            "--lib",
            TEST,
            "--",
            "--exact",
            "--test-threads=1",
        ],
        RequiredCapabilityKind::MacOsCodesignHdiutil,
        LibtestSelection::new(Some(TEST), true, false),
        vec![
            LibtestSuite::new("acacia-dev-bundle", CargoTestTarget::Lib)
                ,
        ],
    )
    .with_env("RUST_TEST_THREADS", "1")
    .requiring_host(HostPlatform::MacOsAarch64)
    .no_cache()
    .with_timeout(Duration::from_secs(900))
}

fn real_unix_tarball_step() -> Step {
    const TEST: &str =
        "dev_bundle::package::tests::tarball_has_versioned_dir_real_exec_files_and_no_symlinks";
    required_libtest_step(
        "release.real-unix-tarball",
        "real Unix tarball production and verification",
        vec![
            "test",
            "-p",
            "acacia-dev-bundle",
            "--lib",
            TEST,
            "--",
            "--exact",
            "--test-threads=1",
        ],
        RequiredCapabilityKind::UnixTar,
        LibtestSelection::new(Some(TEST), true, false),
        vec![
            LibtestSuite::new("acacia-dev-bundle", CargoTestTarget::Lib)
                ,
        ],
    )
    .with_env("RUST_TEST_THREADS", "1")
    .requiring_host(HostPlatform::UnixDesktop)
    .no_cache()
    .with_timeout(Duration::from_secs(300))
}

pub(crate) fn dedup_steps(steps: Vec<Step>) -> Vec<Step> {
    let mut unique = Vec::new();
    for step in steps {
        if !unique.iter().any(|seen| seen == &step) {
            unique.push(step);
        }
    }
    unique
}
