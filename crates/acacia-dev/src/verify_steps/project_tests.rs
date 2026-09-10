fn project_test_fast_steps() -> Vec<Step> {
    let mut steps = [
        (
            "fast.test-framework-native-sdk",
            "project test native SDK",
            "acacia-test",
            Some("native"),
        ),
        (
            "fast.test-framework-derive",
            "project test static registration macros",
            "acacia-test-derive",
            None,
        ),
        (
            "fast.test-framework-host",
            "project test application host and evidence",
            "acacia-test-host",
            Some("player,input"),
        ),
        (
            "fast.test-framework-process",
            "project test process supervision contracts",
            "acacia-process-supervisor",
            None,
        ),
    ]
    .into_iter()
    .map(|(id, name, package, features)| {
        let mut args = vec!["test", "--locked", "-p", package, "--lib"];
        if let Some(features) = features {
            args.extend(["--features", features]);
        }
        libtest_step(
            id,
            name,
            args,
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(package, CargoTestTarget::Lib)],
        )
        .with_timeout(Duration::from_secs(1_200))
    })
    .collect::<Vec<_>>();
    steps.extend([
        libtest_step(
            "fast.test-framework-runner",
            "project test worker transport, selection, and report contracts",
            vec![
                "test",
                "--locked",
                "-p",
                "acacia-test-runner",
                "--no-default-features",
                "--lib",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-test-runner",
                CargoTestTarget::Lib,
            )],
        )
        .with_timeout(Duration::from_secs(900)),
        libtest_step(
            "fast.test-framework-cli",
            "project test CLI selection, progress, and reports",
            vec![
                "test",
                "--locked",
                "-p",
                "acacia-cli",
                "--no-default-features",
                "--features",
                "test",
                "--lib",
                "--bin",
                "acacia",
            ],
            LibtestSelection::new(None, false, false),
            vec![
                LibtestSuite::new("acacia-cli", CargoTestTarget::Lib).unix_only(),
                LibtestSuite::new("acacia-cli", CargoTestTarget::Bin("acacia")).unix_only(),
            ],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(1_200)),
        dotnet_testing_test_step(),
    ]);
    steps
}
