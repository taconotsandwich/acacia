fn coroutine_steps() -> Vec<Step> {
    let mut steps = Vec::new();
    for (executor, runtime_id, registration_id) in [
        (
            "sequential",
            "fast.coroutines-sequential",
            "fast.coroutines-sequential-registration",
        ),
        (
            "parallel",
            "fast.coroutines-parallel",
            "fast.coroutines-parallel-registration",
        ),
    ] {
        let mut args = vec!["test", "-p", "acacia-script-rs"];
        if executor == "parallel" {
            args.extend(["--features", "acacia-ecs/parallel"]);
        }
        let mut runtime_args = args.clone();
        runtime_args.extend(["--lib", "behavior::tests::", "--", "--include-ignored"]);
        steps.push(
            libtest_step(
                runtime_id,
                "coroutine behavior runtime tests",
                runtime_args,
                LibtestSelection::new(Some("behavior::tests::"), false, false)
                    .with_include_ignored(true),
                vec![LibtestSuite::new("acacia-script-rs", CargoTestTarget::Lib)],
            )
            .with_env("ACACIA_TEST_SCRIPT_EXECUTOR", executor)
            .with_timeout(Duration::from_secs(900)),
        );
        args.extend(["--test", "behavior_plugin"]);
        steps.push(
            libtest_step(
                registration_id,
                "coroutine behavior registration test",
                args,
                LibtestSelection::new(None, false, false),
                vec![LibtestSuite::new(
                    "acacia-script-rs",
                    CargoTestTarget::IntegrationTest("behavior_plugin"),
                )],
            )
            .with_env("ACACIA_TEST_SCRIPT_EXECUTOR", executor)
            .with_timeout(Duration::from_secs(900)),
        );
    }
    steps
}
