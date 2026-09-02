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
        required_libtest_step(
            "video.audio-sync-device",
            "video audio synchronization device tests",
            vec![
                "test",
                "-p",
                "acacia-video",
                "--lib",
                "ui::tests::audio_sync_device::",
                "--",
                "--ignored",
                "--test-threads=1",
                "--nocapture",
            ],
            RequiredCapabilityKind::AudioOutputDevice,
            LibtestSelection::new(Some("ui::tests::audio_sync_device::"), false, true),
            vec![LibtestSuite::new("acacia-video", CargoTestTarget::Lib)],
        )
        .with_timeout(Duration::from_secs(900)),
        video_conformance_step(),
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

pub(crate) fn video_linux_steps() -> Vec<Step> {
    vec![packed_lifecycle_step(
        "video.packed-lifecycle-linux",
        "Linux packed video lifecycle",
        HostPlatform::LinuxX86_64,
        "linux",
    )]
}

pub(crate) fn video_mac_steps() -> Vec<Step> {
    vec![packed_lifecycle_step(
        "video.packed-lifecycle-macos",
        "macOS packed video lifecycle",
        HostPlatform::MacOsAarch64,
        "macos",
    )]
}

pub(crate) fn video_windows_steps() -> Vec<Step> {
    vec![packed_lifecycle_step(
        "video.packed-lifecycle-windows",
        "Windows packed video lifecycle",
        HostPlatform::WindowsX86_64,
        "windows",
    )]
}

fn packed_lifecycle_step(
    id: &'static str,
    name: &'static str,
    host: HostPlatform,
    platform: &'static str,
) -> Step {
    const TEST: &str = "packed_lifecycle::packed_catalog_drives_full_player_lifecycle";

    libtest_step(
        id,
        name,
        vec![
            "test",
            "--locked",
            "-p",
            "acacia-video",
            "--lib",
            TEST,
            "--",
            "--ignored",
            "--exact",
            "--test-threads=1",
            "--nocapture",
        ],
        LibtestSelection::new(Some(TEST), true, true),
        vec![LibtestSuite::new("acacia-video", CargoTestTarget::Lib)],
    )
    .requiring_host(host)
    .with_env("ACACIA_VIDEO_PACKED_PLATFORM", platform)
    .with_env("RUST_TEST_THREADS", "1")
    .no_cache()
    .with_timeout(Duration::from_secs(3_600))
}

/// The decode conformance suite, as one row rather than one row per backend.
///
/// The suite itself enumerates every backend the decode contract names and
/// reports either a measured row or a named not-run row for each, so a backend
/// added to the registry is judged here without this catalog being edited. A
/// row per backend would have to name them, and a named row for a backend that
/// does not exist yet can only ever be a placeholder that reads as fine.
fn video_conformance_step() -> Step {
    const SELECTION: &str = "conformance::tests::";

    libtest_step(
        "video.decode-conformance",
        "video decode backend conformance",
        vec![
            "test",
            "--locked",
            "-p",
            "acacia-video-fixtures",
            "--no-default-features",
            "--lib",
            SELECTION,
        ],
        LibtestSelection::new(Some(SELECTION), false, false),
        vec![LibtestSuite::new(
            "acacia-video-fixtures",
            CargoTestTarget::Lib,
        )],
    )
    // Cargo may queue behind another verifier row's artifact-directory lock.
    .with_timeout(Duration::from_secs(900))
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
