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
        .with_timeout(Duration::from_secs(600)),
    ]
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
