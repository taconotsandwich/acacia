pub(crate) fn release_steps() -> Vec<Step> {
    vec![
        libtest_step(
            "release.build-target-profile-contracts",
            "build target and profile contract tests",
            vec!["test", "-p", "acacia-build", "--lib", "platform::tests::"],
            LibtestSelection::new(Some("platform::tests::"), false, false),
            vec![LibtestSuite::new(
                "acacia-build",
                CargoTestTarget::Lib,
                vec![
                    "platform::tests::parse_all_valid_platforms",
                    "platform::tests::rejects_noncanonical_platform_tokens",
                    "platform::tests::server_builds_are_limited_to_desktop_targets",
                    "platform::tests::native_host_identity_requires_platform_and_architecture",
                    "platform::tests::native_host_detection_matches_compiling_architecture",
                    "platform::tests::unknown_target_errors_with_valid_list",
                    "platform::tests::detect_host_returns_valid_platform",
                    "platform::tests::rust_target_mappings",
                    "platform::tests::player_backend_is_fixed_by_target_platform",
                    "platform::tests::windows_target_uses_one_gnu_abi_for_native_and_cross_builds",
                    "platform::tests::dotnet_rid_mappings",
                    "platform::tests::device_targets_require_nativeaot",
                    "platform::tests::profile_flags",
                    "platform::tests::parse_profiles",
                    "platform::tests::dist_profile_is_gone",
                    "platform::tests::unknown_profile_lists_valid_profiles",
                    "platform::tests::desktop_platforms_produce_exact_targets",
                    "platform::tests::mobile_platform_produces_exact_target",
                    "platform::tests::web_platform_produces_exact_target",
                ],
                19,
            )],
        )
        .with_timeout(Duration::from_secs(180)),
        libtest_step(
            "release.desktop-bundle-contracts",
            "desktop bundle contract tests",
            vec![
                "test",
                "-p",
                "acacia-build",
                "--lib",
                "bundle::tests::test_bundle_",
            ],
            LibtestSelection::new(Some("bundle::tests::test_bundle_"), false, false),
            vec![LibtestSuite::new(
                "acacia-build",
                CargoTestTarget::Lib,
                vec![
                    "bundle::tests::test_bundle_macos",
                    "bundle::tests::test_bundle_windows",
                    "bundle::tests::test_bundle_linux",
                    "bundle::tests::test_bundle_ios",
                    "bundle::tests::test_bundle_ios_simulator",
                    "bundle::tests::test_bundle_ios_statically_links_managed_archive",
                    "bundle::tests::test_bundle_android",
                    "bundle::tests::test_bundle_android_missing_runtime_preserves_previous_payload",
                    "bundle::tests::test_bundle_macos_missing_executable",
                    "bundle::tests::test_bundle_windows_missing_executable",
                    "bundle::tests::test_bundle_linux_missing_executable",
                ],
                11,
            )],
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
            editor_filtered_suites(
                vec!["project::tests::run_streaming_command_streams_lines_in_order"],
                3,
            ),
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
            LibtestSuite::new("acacia-dev-bundle", CargoTestTarget::Lib, vec![TEST], 1)
                .with_passed_inventory_digest(
                    "d637ccee73cd70b049f50799cd4009466a95a5cdcf65e61e0a7fb1dfbc9b0650",
                ),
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
            LibtestSuite::new("acacia-dev-bundle", CargoTestTarget::Lib, vec![TEST], 1)
                .with_passed_inventory_digest(
                    "bbc6bf3809fa8098cd5c12099d96b86203c79f6d58007dfbadabe92d2cb104ef",
                ),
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
