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
            video_playback_core_suites(),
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
        nextest_step(
            "video.importer",
            "video importer tests",
            vec![
                "nextest",
                "run",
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
    vec![packed_lifecycle_platform_step(
        PackedLifecyclePlatform::Linux,
        true,
    )]
}

pub(crate) fn video_mac_steps() -> Vec<Step> {
    vec![packed_lifecycle_platform_step(
        PackedLifecyclePlatform::MacOs,
        true,
    )]
}

/// The focused tier that runs the packed player row on whichever host asks for
/// it.
///
/// The platform aggregates above each pin one claimed host, so reaching the row
/// through them means knowing which one you are on. This tier reads that off
/// the host itself and emits that host's row; a host claiming neither triple
/// gets a row whose `packed-player-host` capability is unavailable, naming both
/// wanted triples, rather than a silently absent step.
pub(crate) fn packed_player_steps() -> Vec<Step> {
    let step = match PackedLifecyclePlatform::current() {
        Some(platform) => packed_lifecycle_platform_step(platform, false),
        None => packed_lifecycle_command(
            "video.packed-lifecycle-host",
            "packed video lifecycle (requires aarch64-apple-darwin or x86_64-unknown-linux-gnu)",
        ),
    };
    vec![step]
}

#[derive(Clone, Copy)]
enum PackedLifecyclePlatform {
    Linux,
    MacOs,
}

impl PackedLifecyclePlatform {
    fn current() -> Option<Self> {
        if cfg!(all(
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        )) {
            Some(Self::Linux)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Self::MacOs)
        } else {
            None
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::Linux => "video.packed-lifecycle-linux",
            Self::MacOs => "video.packed-lifecycle-macos",
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Linux => "packed video lifecycle (x86_64-unknown-linux-gnu)",
            Self::MacOs => "packed video lifecycle (aarch64-apple-darwin)",
        }
    }

    const fn host(self) -> HostPlatform {
        match self {
            Self::Linux => HostPlatform::LinuxX86_64,
            Self::MacOs => HostPlatform::MacOsAarch64,
        }
    }

    const fn token(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::MacOs => "macos",
        }
    }
}

fn packed_lifecycle_platform_step(
    platform: PackedLifecyclePlatform,
    require_exact_host: bool,
) -> Step {
    let step = packed_lifecycle_command(platform.id(), platform.name())
        .with_env("ACACIA_VIDEO_PACKED_PLATFORM", platform.token());
    if require_exact_host {
        step.requiring_host(platform.host())
    } else {
        step
    }
}

/// The lifecycle test stays `#[ignore]`d so that a plain `cargo test -p
/// acacia-video` does not spend ten minutes building a native package; naming
/// `--ignored` here is what makes this row, rather than a remembered incantation,
/// the way it runs.
fn packed_lifecycle_command(id: &'static str, name: &'static str) -> Step {
    const TEST: &str = "packed_lifecycle::packed_catalog_drives_full_player_lifecycle";

    required_libtest_step(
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
        RequiredCapabilityKind::PackedPlayerHost,
        LibtestSelection::new(Some(TEST), true, true),
        vec![LibtestSuite::new("acacia-video", CargoTestTarget::Lib)],
    )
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

    nextest_step(
        "video.decode-conformance",
        "video decode backend conformance",
        vec![
            "nextest",
            "run",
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

/// Every test target of `acacia-video`, since the playback-core row selects
/// the whole package: the library, its doctests, and the two integration
/// tests that install decode backends process-wide and therefore cannot live
/// in the library test binary.
fn video_playback_core_suites() -> Vec<LibtestSuite> {
    let mut suites = library_and_docs_suites("acacia-video", "acacia_video");
    suites.push(LibtestSuite::new(
        "acacia-video",
        CargoTestTarget::IntegrationTest("installed_backends"),
    ));
    suites.push(LibtestSuite::new(
        "acacia-video",
        CargoTestTarget::IntegrationTest("late_backend_install"),
    ));
    suites
}
