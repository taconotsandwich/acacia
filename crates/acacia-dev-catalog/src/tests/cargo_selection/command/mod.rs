use super::*;

#[test]
fn command_specific_grammar_rejects_invalid_commands() {
    let cases: &[(CargoSelectionCommand, &[&str])] = &[
        (
            CargoSelectionCommand::Build,
            &["build", "-p", "fixture", "--no-run"],
        ),
        (
            CargoSelectionCommand::Check,
            &["check", "-p", "fixture", "--no-fail-fast"],
        ),
        (
            CargoSelectionCommand::Build,
            &["build", "-p", "fixture", "--doc"],
        ),
        (
            CargoSelectionCommand::Check,
            &["check", "-p", "fixture", "--no-deps"],
        ),
        (
            CargoSelectionCommand::Clippy,
            &["clippy", "-p", "fixture", "--allow-dirty"],
        ),
        (
            CargoSelectionCommand::Test,
            &["test", "-p", "fixture", "--keep-going"],
        ),
        (
            CargoSelectionCommand::Build,
            &["build", "-p", "fixture", "stray"],
        ),
        (
            CargoSelectionCommand::Check,
            &["check", "-p", "fixture", "stray"],
        ),
        (
            CargoSelectionCommand::Clippy,
            &["clippy", "-p", "fixture", "stray"],
        ),
    ];

    for (command, args) in cases {
        assert!(
            cargo_command_selection(*command, args).is_err(),
            "{args:?} unexpectedly parsed"
        );
    }
}

#[test]
fn harness_grammar_rejects_unknown_or_unconsumed_arguments() {
    let cases: &[&[&str]] = &[
        &["test", "-p", "fixture", "--", "--unknown"],
        &["test", "-p", "fixture", "--", "--nocapture=true"],
        &["test", "-p", "fixture", "--", "--test-threads"],
        &["test", "-p", "fixture", "--", "--test-threads", "--exact"],
    ];

    for args in cases {
        assert!(
            command_selection(args).is_err(),
            "{args:?} unexpectedly parsed"
        );
    }
}

#[test]
fn separators_and_package_scope_fail_closed() {
    let cases: &[&[&str]] = &[
        &["test", "-p", "fixture", "--", "--exact", "--"],
        &["test", "-p", "fixture", "--workspace"],
        &["test", "-p", "fixture", "--all"],
        &["test", "-p", "fixture", "--exclude", "other"],
        &["test", "--exclude", "other"],
        &["test", "--workspace", "--all"],
        &[
            "test",
            "-p",
            "fixture",
            "--no-default-features",
            "--all-features",
        ],
    ];

    for args in cases {
        assert!(
            command_selection(args).is_err(),
            "{args:?} unexpectedly parsed"
        );
    }
}

#[test]
fn duplicate_cargo_boolean_flags_fail_closed() {
    let cases: &[(CargoSelectionCommand, &[&str])] = &[
        (
            CargoSelectionCommand::Test,
            &["test", "-p", "fixture", "--no-run", "--no-run"],
        ),
        (
            CargoSelectionCommand::Test,
            &["test", "-p", "fixture", "--no-fail-fast", "--no-fail-fast"],
        ),
        (
            CargoSelectionCommand::Clippy,
            &["clippy", "-p", "fixture", "--no-deps", "--no-deps"],
        ),
        (
            CargoSelectionCommand::Clippy,
            &["clippy", "-p", "fixture", "--fix", "--fix"],
        ),
        (
            CargoSelectionCommand::Build,
            &["build", "-p", "fixture", "--locked", "--locked"],
        ),
    ];

    for (command, args) in cases {
        assert!(
            cargo_command_selection(*command, args).is_err(),
            "{args:?} unexpectedly parsed"
        );
    }
}

#[test]
fn doc_selection_is_exclusive_with_every_other_target_selector() {
    let other_selectors: &[&[&str]] = &[
        &["--lib"],
        &["--bins"],
        &["--tests"],
        &["--examples"],
        &["--benches"],
        &["--all-targets"],
        &["--bin", "fixture-bin"],
        &["--test", "fixture-test"],
        &["--example", "fixture-example"],
        &["--bench", "fixture-bench"],
    ];

    for other in other_selectors {
        let mut args = vec!["test", "-p", "fixture", "--doc"];
        args.extend_from_slice(other);
        assert!(
            command_selection(&args).is_err(),
            "{args:?} unexpectedly parsed"
        );
    }
    assert!(command_selection(&["test", "-p", "fixture", "--doc", "--no-run"]).is_err());
}

#[test]
fn cargo_value_options_consume_exactly_one_value() {
    let cases: &[(CargoSelectionCommand, &[&str])] = &[
        (
            CargoSelectionCommand::Check,
            &["check", "-p", "--all-targets"],
        ),
        (
            CargoSelectionCommand::Build,
            &["build", "--target", "--release"],
        ),
        (CargoSelectionCommand::Clippy, &["clippy", "--features"]),
        (
            CargoSelectionCommand::Test,
            &["test", "--manifest-path=", "filter"],
        ),
        (
            CargoSelectionCommand::Check,
            &["check", "-Cworkspace", "-p", "fixture"],
        ),
        (
            CargoSelectionCommand::Check,
            &["check", "-p", "fixture", "unconsumed"],
        ),
    ];

    for (command, args) in cases {
        assert!(
            cargo_command_selection(*command, args).is_err(),
            "{args:?} unexpectedly parsed"
        );
    }
}

#[test]
fn package_scope_and_source_overrides_are_retained() {
    let selection = cargo_command_selection(
        CargoSelectionCommand::Build,
        &[
            "build",
            "--workspace",
            "--exclude",
            "fixture-a",
            "--exclude=fixture-b",
            "--manifest-path",
            "workspace/Cargo.toml",
            "--target=aarch64-apple-darwin",
            "--target-dir",
            "target-isolated",
            "--config",
            "build.jobs=1",
            "--lockfile-path=workspace/Cargo.lock",
            "-Zunstable-options",
        ],
    )
    .unwrap();

    assert!(selection.cargo.workspace);
    assert!(!selection.cargo.all_packages);
    assert_eq!(selection.cargo.excludes, ["fixture-a", "fixture-b"]);
    assert_eq!(selection.cargo.manifest_path, Some("workspace/Cargo.toml"));
    assert_eq!(selection.cargo.target, Some("aarch64-apple-darwin"));
    assert_eq!(selection.cargo.target_dir, Some("target-isolated"));
    assert_eq!(selection.cargo.configs, ["build.jobs=1"]);
    assert_eq!(selection.cargo.lockfile_path, Some("workspace/Cargo.lock"));
    assert_eq!(selection.cargo.unstable_options, ["unstable-options"]);

    let all = cargo_command_selection(
        CargoSelectionCommand::Check,
        &["check", "--all", "--exclude", "fixture-c"],
    )
    .unwrap();
    assert!(all.cargo.all_packages);
    assert_eq!(all.cargo.excludes, ["fixture-c"]);
}

#[test]
fn current_catalog_test_shapes_remain_modeled() {
    let cargo_filter =
        command_selection(&["test", "-p", "acacia-editor", "--lib", "protocol::tests::"]).unwrap();
    assert_eq!(cargo_filter.filters, ["protocol::tests::"]);
    assert!(cargo_filter.filter_before_harness);

    let harness_filter = command_selection(&[
        "test",
        "-p",
        "acacia-rhi",
        "--lib",
        "--",
        "gpu_smoke",
        "--ignored",
        "--exact",
        "--test-threads=1",
        "--nocapture",
        "--skip=known_flake",
    ])
    .unwrap();
    assert_eq!(harness_filter.filters, ["gpu_smoke"]);
    assert!(!harness_filter.filter_before_harness);
    assert!(harness_filter.exact);
    assert!(harness_filter.ignored_only);
    assert!(harness_filter.nocapture);
    assert_eq!(harness_filter.test_threads, Some("1"));
    assert_eq!(harness_filter.skips, ["known_flake"]);

    let custom = custom_harness_command_selection(&[
        "test",
        "-p",
        "synthetic-custom-harness",
        "--test",
        "fixture-runner",
        "--",
        "--tags",
        "@fixture-only",
    ])
    .unwrap();
    assert_eq!(custom.tags, Some("@fixture-only"));
}

#[test]
fn positional_filters_after_the_separator_are_kept_in_order() {
    let two = command_selection(&["test", "-p", "fixture", "--", "first::", "second::"]).unwrap();
    assert_eq!(two.filters, ["first::", "second::"]);
    assert!(!two.filter_before_harness);

    let three = command_selection(&[
        "test", "-p", "fixture", "--", "c::", "--exact", "a::", "b::",
    ])
    .unwrap();
    assert_eq!(three.filters, ["c::", "a::", "b::"]);
    assert!(three.exact);

    // Cargo's TESTNAME comes first and counts as one more filter.
    let testname = command_selection(&[
        "test",
        "-p",
        "fixture",
        "cargo::",
        "--",
        "harness::",
        "other::",
    ])
    .unwrap();
    assert_eq!(testname.filters, ["cargo::", "harness::", "other::"]);
    assert!(testname.filter_before_harness);
}

#[test]
fn duplicate_filters_and_a_second_testname_fail_closed() {
    for (args, expected) in [
        (
            &["test", "-p", "fixture", "--", "same", "other", "same"][..],
            "libtest command duplicates positional filter `same`",
        ),
        (
            &["test", "-p", "fixture", "same", "--", "same"],
            "libtest command duplicates positional filter `same`",
        ),
        (
            &["test", "-p", "fixture", "first", "second"],
            "libtest command contains multiple positional filters `first` and `second`",
        ),
    ] {
        assert_eq!(command_selection(args).unwrap_err(), expected, "{args:?}");
    }
}

#[test]
fn standard_libtest_dialect_rejects_custom_harness_tags() {
    assert!(
        command_selection(&[
            "test",
            "-p",
            "synthetic-custom-harness",
            "--test",
            "fixture-runner",
            "--",
            "--tags",
            "@fixture-only",
        ])
        .is_err()
    );
}

#[test]
fn custom_harness_dialect_rejects_libtest_arguments() {
    for argument in ["--exact", "--ignored", "--nocapture", "libtest-filter"] {
        assert!(
            custom_harness_command_selection(&[
                "test",
                "-p",
                "acacia-acceptance",
                "--test",
                "acceptance",
                "--",
                argument,
            ])
            .is_err()
        );
    }
}

#[test]
fn modeled_libtest_value_options_do_not_become_filters() {
    let selection = command_selection(&[
        "test",
        "-p",
        "fixture",
        "--",
        "--include-ignored",
        "--format",
        "pretty",
        "--color=never",
        "--shuffle-seed",
        "42",
    ])
    .unwrap();

    assert!(selection.filters.is_empty());
    assert!(selection.include_ignored);
    assert_eq!(selection.format, Some("pretty"));
    assert_eq!(selection.color, Some("never"));
    assert_eq!(selection.shuffle_seed, Some("42"));
}

#[test]
fn nextest_no_capture_preserves_selection_and_native_cargo_grammar() {
    let args = [
        "nextest",
        "run",
        "--offline",
        "--locked",
        "-p",
        "acacia-editor-ui",
        "--lib",
        "--test",
        "integration",
        "--no-capture",
    ];
    let selected = command_selection(&args).expect("canonical UI nextest command");
    assert_eq!(selected.cargo.packages, ["acacia-editor-ui"]);
    assert_eq!(
        selected.cargo.targets,
        [
            CargoTargetSelector::Lib,
            CargoTargetSelector::IntegrationTest("integration")
        ]
    );
    assert_eq!(
        selected.cargo.execution_flags,
        ["--offline", "--locked", "--no-capture"]
    );
    assert!(selected.filters.is_empty() && selected.skips.is_empty());
    assert!(!selected.exact && !selected.ignored_only && !selected.include_ignored);
    for args in [
        &["test", "-p", "fixture", "--no-capture"][..],
        &["nextest", "run", "-p", "fixture", "--no-capture=true"],
        &[
            "nextest",
            "run",
            "-p",
            "fixture",
            "--no-capture",
            "--no-capture",
        ],
        &[
            "nextest",
            "run",
            "-p",
            "fixture",
            "--no-capture",
            "--unknown",
        ],
        &["nextest", "run", "-p", "fixture", "--", "--no-capture"],
    ] {
        assert!(
            command_selection(args).is_err(),
            "{args:?} unexpectedly parsed"
        );
    }
    for (command, name) in [
        (CargoSelectionCommand::Build, "build"),
        (CargoSelectionCommand::Check, "check"),
        (CargoSelectionCommand::Clippy, "clippy"),
    ] {
        assert!(
            cargo_command_selection(command, &[name, "-p", "fixture", "--no-capture"]).is_err()
        );
    }
    let native = command_selection(&["test", "-p", "fixture", "--", "--nocapture"])
        .expect("native libtest capture spelling stays supported");
    assert!(native.filters.is_empty() && native.skips.is_empty());
}
