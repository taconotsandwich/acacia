fn derive_all(steps: Vec<Step>) -> Vec<PrewarmCommand> {
    prewarm_commands(&steps, |_| false)
}

fn args_of(command: &PrewarmCommand) -> Vec<&str> {
    command.args.iter().map(String::as_str).collect()
}

#[test]
fn prewarm_test_step_strips_positional_filter_and_appends_no_run() {
    let commands = derive_all(vec![test_step(
        "tilemap visible range tests",
        "cargo",
        vec!["test", "-p", "acacia-tilemap", "visible_range"],
    )]);

    assert_eq!(commands.len(), 1);
    assert_eq!(
        args_of(&commands[0]),
        ["test", "-p", "acacia-tilemap", "--no-run"]
    );
}

#[test]
fn prewarm_test_step_keeps_value_taking_flags() {
    let commands = derive_all(vec![test_step(
        "tilemap end-to-end viewport tests",
        "cargo",
        vec!["test", "-p", "acacia-tilemap", "--test", "end_to_end"],
    )]);

    assert_eq!(
        args_of(&commands[0]),
        ["test", "-p", "acacia-tilemap", "--test", "end_to_end", "--no-run"]
    );
}

#[test]
fn prewarm_test_step_drops_the_tail_after_the_separator() {
    let commands = derive_all(vec![
        test_step(
            "synthetic libtest separator fixture",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-dev",
                "--lib",
                "--",
                "--exact",
                "synthetic-case",
            ],
        ),
        test_step(
            "acceptance scenarios",
            "cargo",
            vec!["test", "-p", "acacia-acceptance", "--test", "acceptance"],
        )
        .with_env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")
        .with_env("ACACIA_ACCEPTANCE_ENVIRONMENT", "headless"),
    ]);

    assert_eq!(
        args_of(&commands[0]),
        ["test", "-p", "acacia-dev", "--lib", "--no-run"]
    );
    assert_eq!(
        args_of(&commands[1]),
        ["test", "-p", "acacia-acceptance", "--test", "acceptance", "--no-run"]
    );
    assert_eq!(
        commands[1].env,
        vec![
            ("ACACIA_ACCEPTANCE_AUTOMATION", "automated"),
            ("ACACIA_ACCEPTANCE_ENVIRONMENT", "headless"),
        ]
    );
}

#[test]
fn prewarm_test_step_does_not_duplicate_existing_no_run() {
    let commands = derive_all(vec![test_step(
        "CoreCLR scripted play compile",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            "scripted_play",
            "--no-run",
        ],
    )]);

    assert_eq!(
        args_of(&commands[0]),
        [
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            "scripted_play",
            "--no-run"
        ]
    );
}

#[test]
fn prewarm_run_step_becomes_a_package_build() {
    let commands = derive_all(vec![test_step(
        "source line cap check",
        "cargo",
        vec!["run", "-q", "-p", "acacia-dev", "--", "check", "line-cap"],
    )]);

    assert_eq!(args_of(&commands[0]), ["build", "-q", "-p", "acacia-dev"]);
}

#[test]
fn prewarm_run_step_keeps_every_flag_before_the_separator() {
    let commands = derive_all(vec![test_step(
        "featured CLI run",
        "cargo",
        vec![
            "run",
            "--locked",
            "-p",
            "acacia-cli",
            "--no-default-features",
            "--features",
            "acacia-cli/import",
            "--bin",
            "acacia",
            "--",
            "--features",
            "ignored",
        ],
    )]);

    assert_eq!(
        args_of(&commands[0]),
        [
            "build",
            "--locked",
            "-p",
            "acacia-cli",
            "--no-default-features",
            "--features",
            "acacia-cli/import",
            "--bin",
            "acacia",
        ]
    );
}

#[test]
fn prewarm_nextest_step_compiles_its_cargo_flags_as_a_test_build() {
    let commands = derive_all(vec![test_step(
        "CLI command output",
        "cargo",
        vec![
            "nextest",
            "run",
            "--locked",
            "-p",
            "acacia-cli",
            "--no-default-features",
            "--test",
            "command_output",
            "help_output",
            "--",
            "--exact",
        ],
    )]);

    assert_eq!(
        args_of(&commands[0]),
        [
            "test",
            "--locked",
            "-p",
            "acacia-cli",
            "--no-default-features",
            "--test",
            "command_output",
            "--no-run",
        ]
    );
}

#[test]
fn prewarm_keeps_value_flags_in_separate_and_attached_forms() {
    let commands = derive_all(vec![test_step(
        "flag forms",
        "cargo",
        vec![
            "test",
            "-F",
            "a",
            "--features=b",
            "--target-dir",
            "target/flags",
            "-j4",
            "--profile",
            "dev",
            "--config",
            "net.offline=true",
            "-Z",
            "unstable-options",
            "filter",
        ],
    )]);

    assert_eq!(
        args_of(&commands[0]),
        [
            "test",
            "-F",
            "a",
            "--features=b",
            "--target-dir",
            "target/flags",
            "-j4",
            "--profile",
            "dev",
            "--config",
            "net.offline=true",
            "-Z",
            "unstable-options",
            "--no-run",
        ]
    );
}

#[test]
fn prewarm_does_not_warm_a_step_with_an_unknown_flag() {
    let commands = derive_all(vec![
        test_step(
            "unknown value flag",
            "cargo",
            vec!["test", "-p", "acacia-dev", "--unknown", "value"],
        ),
        test_step("unknown run flag", "cargo", vec!["run", "-x", "--", "check"]),
        test_step(
            "unknown attached flag",
            "cargo",
            vec!["build", "--unknown=value"],
        ),
        test_step("value flag without its value", "cargo", vec!["check", "-p"]),
    ]);

    assert!(commands.is_empty());
}

#[test]
fn prewarm_knows_every_flag_of_every_compiling_catalog_step() {
    let mut unwarmed = Vec::new();
    for tier in VerifyTier::ALL {
        for step in tier.steps() {
            let compiles = step.program == "cargo"
                && !step.args.contains(&"--doc")
                && match step.args.as_slice() {
                    ["nextest", "run", ..] => true,
                    [subcommand, ..] => {
                        matches!(*subcommand, "test" | "run" | "build" | "check" | "clippy")
                    }
                    [] => false,
                };
            if compiles && prewarm_commands(std::slice::from_ref(&step), |_| false).is_empty() {
                unwarmed.push(format!("{}: {:?}", step.id.as_str(), step.args));
            }
        }
    }

    assert!(
        unwarmed.is_empty(),
        "prewarm does not know a flag of:\n{}",
        unwarmed.join("\n")
    );
}

#[test]
fn prewarm_run_step_preserves_its_explicit_target_directory() {
    let commands = derive_all(vec![test_step(
        "synthetic producer with a private build folder",
        "cargo",
        vec![
            "run",
            "-p",
            "acacia-dev",
            "--target-dir",
            "target/synthetic-producer",
            "--",
            "synthetic-producer",
        ],
    )]);

    assert_eq!(
        args_of(&commands[0]),
        [
            "build",
            "-p",
            "acacia-dev",
            "--target-dir",
            "target/synthetic-producer",
        ]
    );
}

#[test]
fn prewarm_builds_the_row_a_fixture_step_stages() {
    let fixture = &crate::fixtures::PLAY_CHILD;
    let commands = derive_all(vec![test_step(
        "a fixture step",
        "cargo",
        fixture.step_args(),
    )
    .without_env("CARGO_BUILD_TARGET")]);

    assert_eq!(commands.len(), 2);
    assert_eq!(args_of(&commands[0]), ["build", "-p", "acacia-dev"]);
    assert!(commands[0].env.is_empty());
    assert_eq!(
        args_of(&commands[1]),
        [
            "build",
            "-p",
            "acacia-play-child",
            "--bin",
            "acacia-play-child",
            "--target-dir",
            "target/acacia-dev/fixtures",
        ]
    );
    assert_eq!(commands[1].env, [("CARGO_PROFILE_DEV_DEBUG", "0")]);
    assert_eq!(commands[1].removed_env, ["CARGO_BUILD_TARGET"]);
}

#[test]
fn prewarm_build_and_check_steps_pass_through_unchanged() {
    let commands = derive_all(vec![
        test_step(
            "a build",
            "cargo",
            vec!["build", "-p", "acacia-dev", "--locked"],
        ),
        test_step(
            "a check",
            "cargo",
            vec!["check", "-p", "acacia-dev", "--all-targets"],
        ),
    ]);

    assert_eq!(commands.len(), 2);
    assert_eq!(args_of(&commands[0]), ["build", "-p", "acacia-dev", "--locked"]);
    assert_eq!(
        args_of(&commands[1]),
        ["check", "-p", "acacia-dev", "--all-targets"]
    );
}

#[test]
fn prewarm_ignores_steps_without_compile_only_commands() {
    let commands = derive_all(vec![
        test_step("rustfmt check", "cargo", vec!["fmt", "--all", "--check"]),
        test_step("C# Engine tests", "dotnet", vec!["test", "dotnet/Acacia"]),
        test_step("scratch cleanup", "rm", vec!["-rf", "target/tmp"]),
        test_step(
            "Rust scripting documentation tests",
            "cargo",
            vec!["test", "-p", "acacia-script-rs", "--doc"],
        ),
    ]);

    assert!(commands.is_empty());
}

#[test]
fn prewarm_clippy_step_passes_through_unchanged() {
    let commands = derive_all(vec![test_step(
        "editor baseline clippy",
        "cargo",
        vec![
            "clippy",
            "--no-deps",
            "-p",
            "acacia-editor",
            "--all-targets",
        ],
    )]);

    assert_eq!(commands.len(), 1);
    assert_eq!(
        args_of(&commands[0]),
        ["clippy", "--no-deps", "-p", "acacia-editor", "--all-targets"]
    );
}

#[test]
fn prewarm_clippy_step_keeps_the_tail_after_the_separator() {
    // The tail reaches the lint driver and enters cargo's fingerprint, so the
    // prewarm only warms what the step reuses when it carries the tail too.
    let commands = derive_all(vec![test_step(
        "editor warnings",
        "cargo",
        vec![
            "clippy",
            "-p",
            "acacia-editor",
            "--all-targets",
            "--locked",
            "--features",
            "acacia-editor/shell",
            "--",
            "-D",
            "warnings",
        ],
    )]);

    assert_eq!(
        args_of(&commands[0]),
        [
            "clippy",
            "-p",
            "acacia-editor",
            "--all-targets",
            "--locked",
            "--features",
            "acacia-editor/shell",
            "--",
            "-D",
            "warnings",
        ]
    );
}

#[test]
fn prewarm_deduplicates_identical_clippy_invocations() {
    let commands = derive_all(vec![
        test_step(
            "runtime and game package warnings",
            "cargo",
            vec!["clippy", "-p", "acacia-core", "--", "-D", "warnings"],
        ),
        test_step(
            "runtime package warnings rerun",
            "cargo",
            vec!["clippy", "-p", "acacia-core", "--", "-D", "warnings"],
        ),
    ]);

    assert_eq!(commands.len(), 1);
    assert_eq!(
        args_of(&commands[0]),
        ["clippy", "-p", "acacia-core", "--", "-D", "warnings"]
    );
}

#[test]
fn prewarm_deduplicates_commands_that_collapse_to_the_same_compile() {
    let commands = derive_all(vec![
        test_step(
            "tilemap visible range tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "visible_range"],
        ),
        test_step(
            "tilemap frame prep tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "frame_prep"],
        ),
    ]);

    assert_eq!(commands.len(), 1);
    assert_eq!(
        args_of(&commands[0]),
        ["test", "-p", "acacia-tilemap", "--no-run"]
    );
}

#[test]
fn prewarm_honors_the_skip_closure() {
    let steps = vec![
        test_step("keep me", "cargo", vec!["test", "-p", "acacia-dev"]),
        test_step("drop me", "cargo", vec!["test", "-p", "acacia-editor"]),
    ];

    let commands = prewarm_commands(&steps, |step| step.name == "drop me");

    assert_eq!(commands.len(), 1);
    assert_eq!(args_of(&commands[0]), ["test", "-p", "acacia-dev", "--no-run"]);
}

#[test]
fn prewarm_preserves_assigned_and_removed_environment_declarations() {
    let commands = derive_all(vec![test_step(
        "fixture-backed tests",
        "cargo",
        vec!["test", "-p", "acacia-editor", "--test", "workflows"],
    )
    .with_workspace_env("WORKER", "target/fixture-worker")
    .without_env("INHERITED_SELECTION")]);

    assert_eq!(
        commands[0].workspace_env,
        vec![("WORKER", "target/fixture-worker")]
    );
    assert_eq!(commands[0].removed_env, vec!["INHERITED_SELECTION"]);
}
