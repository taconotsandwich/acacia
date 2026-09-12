pub(crate) fn macro_diagnostics_steps() -> Vec<Step> {
    [
        (
            "quality.node-component-diagnostics",
            "NodeComponent authored compiler diagnostics",
            "acacia-node",
            "node_component_diagnostics",
            "std",
        ),
        (
            "quality.scripting-diagnostics",
            "Rust scripting authored compiler diagnostics",
            "acacia-script-rs",
            "scripting_diagnostics",
            "std,plugin",
        ),
    ]
    .into_iter()
    .map(|(id, name, package, target, features)| {
        libtest_step(
            id,
            name,
            vec![
                "test",
                "--locked",
                "-p",
                package,
                "--no-default-features",
                "--features",
                features,
                "--test",
                target,
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                package,
                CargoTestTarget::IntegrationTest(target),
            )],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_env("RUSTUP_TOOLCHAIN", "1.94.1")
        .with_env("CARGO_INCREMENTAL", "0")
        .with_env("CARGO_BUILD_JOBS", "2")
        .without_env("TRYBUILD")
        .with_timeout(Duration::from_secs(600))
    })
    .collect()
}
