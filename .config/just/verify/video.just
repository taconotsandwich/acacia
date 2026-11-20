# video fixture generator, built before the playback core tests: their
# large-fixture test runs it with `cargo run` under a 120 second limit while
# the rest of the suite decodes, so that run must only find it fresh
[group("host")]
[metadata("id=video.fixture-generator", "timeout=900", "host=per-host")]
video-fixture-generator:
    env -u CARGO_BUILD_TARGET cargo build --locked -p acacia-video-fixtures

# video playback core tests
[group("host")]
[metadata("id=video.playback-core", "timeout=900", "host=per-host", "resource=acacia-video-fixtures-bin", "kind=libtest")]
video-playback-core: video-fixture-generator
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video

# video audio synchronization device tests
[group("host")]
[metadata("id=video.audio-sync-device", "timeout=900", "host=per-host", "probe=audio-output-device", "kind=libtest", "exclusive=true")]
video-audio-sync-device:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video --lib ui::tests::audio_sync_device:: -- --ignored --nocapture

# video decode backend conformance
[group("any")]
[metadata("id=video.decode-conformance", "timeout=900", "host=any", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
video-decode-conformance:
    env -u CARGO_BUILD_TARGET cargo nextest run --locked -p acacia-video-fixtures --no-default-features --lib conformance::tests::

# VideoToolbox AV1 hardware decode against rav1d and the declared tolerance
[group("macos")]
[metadata("id=video.videotoolbox-decoder", "timeout=900", "host=macos-aarch64", "probe=apple-hardware-av1-decoder", "kind=libtest", "optional=true")]
video-videotoolbox-decoder:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video-videotoolbox --lib -- --ignored --nocapture

# shipping decode registry choosing an installed VideoToolbox backend
[group("macos")]
[metadata("id=video.videotoolbox-registry", "timeout=900", "host=macos-aarch64", "probe=apple-hardware-av1-decoder", "kind=libtest", "optional=true")]
video-videotoolbox-registry:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video-videotoolbox --test integration a_host_that_installs_this_backend_decodes_through_the_hardware_rather_than_through_rav1d -- --ignored --exact --nocapture

# video importer tests
[group("host")]
[metadata("id=video.importer", "timeout=900", "host=per-host", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
video-importer:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-import --lib video_importer::tests::

# packed video lifecycle (this host)
[group("packed-player"), group("host")]
[metadata("id=video.packed-lifecycle", "timeout=3600", "host=per-host", "probe=packed-player-host", "kind=libtest")]
[env("ACACIA_VIDEO_PACKED_PLATFORM", if os() == "macos" { "macos" } else if os() == "windows" { "windows" } else { "linux" })]
video-packed-lifecycle:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-video --lib packed_lifecycle::packed_catalog_drives_full_player_lifecycle -- --ignored --exact --nocapture

# packaged video Player rendering and native audio (this host)
[group("packed-player"), group("host"), group("release"), group("video-release")]
[metadata("id=video.packaged-player", "timeout=3600", "host=per-host", "probe=packed-player-host,gpu-adapter-any", "resource=gpu", "kind=libtest", "exclusive=true")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
video-packaged-player:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration video_project::packaged_video_renders_streams_and_releases_its_output -- --ignored --exact --nocapture

# Required host/media inputs are checked by the test; missing inputs fail qualification.
[group("release"), group("video-release"), group("dev-only-host")]
[metadata("id=video.release-workload", "timeout=1800", "host=dev-only-host", "kind=libtest", "exclusive=true")]
video-release-workload:
    env -u CARGO_BUILD_TARGET cargo test --locked --release -p acacia-video --lib session::tests::combined_workload::full_hd_video_and_time_stretch_release_soak -- --ignored --exact --nocapture
