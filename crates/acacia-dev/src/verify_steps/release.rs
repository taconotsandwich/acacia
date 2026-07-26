pub(crate) fn release_steps() -> Vec<Step> {
    vec![
        Step::command(
            "build target and profile contract tests",
            "cargo",
            vec!["test", "-p", "acacia-build", "--lib", "platform::tests::"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "desktop bundle contract tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-build",
                "--lib",
                "bundle::tests::test_bundle_",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor build route streaming tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "run_streaming_command"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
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
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "release default-feature CLI build",
            "cargo",
            vec!["build", "-p", "acacia-cli", "--release"],
        )
        .with_timeout(Duration::from_secs(600)),
        Step::command(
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
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "release editor shell build",
            "cargo",
            vec!["build", "-p", "acacia-editor-shell", "--release"],
        )
        .with_timeout(Duration::from_secs(600)),
    ]
}

pub(crate) fn build_matrix_steps() -> Vec<Step> {
    Vec::new()
}

pub(crate) fn device_smoke_steps() -> Vec<Step> {
    Vec::new()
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
