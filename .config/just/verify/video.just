# video fixture generator, built before the playback core tests: their
# large-fixture test runs it with `cargo run` under a 120 second limit while
# the rest of the suite decodes, so that run must only find it fresh
[private]
[group("host")]
[metadata("id=video.fixture-generator", "timeout=900", "host=per-host")]
video-fixture-generator:
    env -u CARGO_BUILD_TARGET cargo build --locked -p acacia-video-fixtures

# video playback core tests
[private]
[group("host")]
[metadata("id=video.playback-core", "timeout=900", "host=per-host", "resource=acacia-video-fixtures-bin", "kind=libtest")]
video-playback-core: video-fixture-generator
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video --locked

# video decode backend conformance
[private]
[group("any")]
[metadata("id=video.decode-conformance", "timeout=900", "host=any", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
video-decode-conformance:
    env -u CARGO_BUILD_TARGET cargo nextest run --locked -p acacia-video-fixtures --no-default-features --lib conformance::tests::

# VideoToolbox AV1 hardware decode against rav1d and the declared tolerance
[private]
[group("macos")]
[metadata("id=video.videotoolbox-decoder", "timeout=900", "host=macos-aarch64", "probe=apple-hardware-av1-decoder", "kind=libtest", "optional=true")]
video-videotoolbox-decoder:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video-videotoolbox --lib --locked -- --ignored --nocapture

# shipping decode registry choosing an installed VideoToolbox backend
[private]
[group("macos")]
[metadata("id=video.videotoolbox-registry", "timeout=900", "host=macos-aarch64", "probe=apple-hardware-av1-decoder", "kind=libtest", "optional=true")]
video-videotoolbox-registry:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video-videotoolbox --test integration a_host_that_installs_this_backend_decodes_through_the_hardware_rather_than_through_rav1d --locked -- --ignored --exact --nocapture

# video importer tests
[private]
[group("host")]
[metadata("id=video.importer", "timeout=900", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
video-importer:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-import --lib video_importer::tests:: --locked

# packed video lifecycle (this host)
[private]
[group("packed-player"), group("host")]
[metadata("id=video.packed-lifecycle", "timeout=3600", "host=per-host", "probe=packed-player-host", "kind=libtest")]
[env("ACACIA_VIDEO_PACKED_PLATFORM", if os() == "macos" { "macos" } else if os() == "windows" { "windows" } else { "linux" })]
video-packed-lifecycle:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-video --lib packed_lifecycle::packed_catalog_drives_full_player_lifecycle -- --ignored --exact --nocapture

# Packaged fixture identity and captured-frame correctness.
[private]
[group("host")]
[metadata("id=video.packaged-contract", "timeout=3600", "host=per-host", "probe=packed-player-host,gpu-adapter-any,audio-output-device", "resource=gpu,audio-device", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
video-packaged-contract:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration video_project:: -- --include-ignored --nocapture
