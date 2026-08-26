/// Video playback and video import.
///
/// The subsystem had no registration in this harness at all: `acacia-video`
/// rode along in the workspace check, and its tests ran only when somebody ran
/// them by hand. These steps put decode, transport, and the importer on the
/// same footing as every other subsystem.
pub(crate) fn video_steps() -> Vec<Step> {
    vec![
        libtest_step(
            "video.playback-core",
            "video playback core tests",
            vec!["test", "-p", "acacia-video"],
            LibtestSelection::new(None, false, false).with_package_wide(true),
            library_and_docs_suites("acacia-video", "acacia_video"),
        )
        // Queues on cargo's artifact-directory lock behind concurrent steps.
        .with_timeout(Duration::from_secs(900)),
        libtest_step(
            "video.importer",
            "video importer tests",
            vec![
                "test",
                "-p",
                "acacia-import",
                "--lib",
                "video_importer::tests::",
            ],
            LibtestSelection::new(Some("video_importer::tests::"), false, false),
            vec![LibtestSuite::new("acacia-import", CargoTestTarget::Lib)],
        )
        // Selects the same package as the other `acacia-import` steps and waits
        // on the same lock.
        .with_timeout(Duration::from_secs(900)),
    ]
}

/// The `ui` and `audio` gates split `acacia-video` four ways, and only the
/// default pair is built anywhere else.
///
/// These run clippy rather than the `cargo check` their neighbours use, because
/// what a broken feature seam actually produces is a warning, not an error: a
/// module that compiles dead once its only callers are gated out, a `mut` that
/// only one arm needs, a discard of a placeholder that is unit-typed in half the
/// builds. `cargo check` is green on every one of those.
pub(crate) fn video_feature_isolation_steps() -> Vec<Step> {
    vec![
        video_feature_lint_step(
            "isolation.video-featureless-lint",
            "video no-default-features lint",
            None,
        ),
        video_feature_lint_step(
            "isolation.video-ui-only-lint",
            "video ui-only lint",
            Some("ui"),
        ),
        video_feature_lint_step(
            "isolation.video-audio-only-lint",
            "video audio-only lint",
            Some("audio"),
        ),
    ]
}

fn video_feature_lint_step(
    id: &'static str,
    name: &'static str,
    features: Option<&'static str>,
) -> Step {
    let mut args = vec![
        "clippy",
        "--no-deps",
        "-p",
        "acacia-video",
        "--all-targets",
        "--no-default-features",
    ];
    if let Some(features) = features {
        args.push("--features");
        args.push(features);
    }
    args.extend(["--", "-D", "warnings"]);
    Step::command(id, name, "cargo", args)
        .no_cache()
        .with_timeout(Duration::from_secs(600))
}
