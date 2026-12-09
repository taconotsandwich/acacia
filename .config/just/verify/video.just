# video fixture generator, built before the playback core tests: their
# large-fixture test runs it with `cargo run` under a 120 second limit while
# the rest of the suite decodes, so that run must only find it fresh
[private, metadata("id=video.fixture-generator", "timeout=900", "host=dev-only-host")]
video-fixture-generator:
    cargo build --locked -p acacia-video-fixtures

# video playback core tests
[private, metadata("id=video.playback-core", "timeout=900", "host=per-host", "resource=acacia-video-fixtures-bin", "kind=libtest")]
video-playback-core: video-fixture-generator
    cargo test -p acacia-video --locked --no-fail-fast

# video decode backend conformance
[private, metadata("id=video.decode-conformance", "timeout=900", "host=any-dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
video-decode-conformance:
    cargo nextest run --no-fail-fast --locked -p acacia-video-fixtures --no-default-features --lib conformance::tests::

# VideoToolbox AV1 hardware decode against rav1d and the declared tolerance
[private, metadata("id=video.videotoolbox-decoder", "timeout=900", "host=macos-aarch64", "probe=apple-hardware-av1-decoder", "kind=libtest", "optional=true")]
video-videotoolbox-decoder:
    cargo test -p acacia-video-videotoolbox --lib --locked -- --ignored --nocapture

# shipping decode registry choosing an installed VideoToolbox backend
[private, metadata("id=video.videotoolbox-registry", "timeout=900", "host=macos-aarch64", "probe=apple-hardware-av1-decoder", "kind=libtest", "optional=true")]
video-videotoolbox-registry:
    cargo test -p acacia-video-videotoolbox --test integration a_host_that_installs_this_backend_decodes_through_the_hardware_rather_than_through_rav1d --locked -- --ignored --exact --nocapture

# video importer tests
[private, metadata("id=video.importer", "timeout=900", "host=any-dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
video-importer:
    cargo nextest run --no-fail-fast -p acacia-video-import --lib video_importer::tests:: --locked

# packed video lifecycle (this host)
[private, group("packed-player")]
[metadata("id=video.packed-lifecycle", "timeout=3600", "host=dev-only-host", "probe=packed-player-host", "kind=libtest")]
[env("ACACIA_VIDEO_PACKED_PLATFORM", if os() == "macos" { "macos" } else if os() == "windows" { "windows" } else { "linux" })]
video-packed-lifecycle:
    cargo test --locked -p acacia-video --lib packed_lifecycle::packed_catalog_drives_full_player_lifecycle -- --ignored --exact --nocapture

# Packaged fixture identity and captured-frame correctness.
[private, metadata("id=video.packaged-contract", "timeout=3600", "host=dev-only-host", "probe=packed-player-host,gpu-adapter-any,audio-output-device", "resource=gpu,audio-device", "kind=libtest", "packages=acacia-video")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
video-packaged-contract: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting-rs,acacia-video --test integration video_project:: -- --include-ignored --nocapture
