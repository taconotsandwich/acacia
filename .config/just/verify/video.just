# video playback core tests
[group("mac"), group("linux"), group("all")]
[metadata("id=video.playback-core", "timeout=900", "kind=libtest")]
video-playback-core:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video

# video audio synchronization device tests
[group("mac"), group("linux"), group("all")]
[metadata("id=video.audio-sync-device", "timeout=900", "probe=audio-output-device", "kind=libtest")]
video-audio-sync-device:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video --lib ui::tests::audio_sync_device:: -- --ignored --test-threads=1 --nocapture

# video decode backend conformance
[group("mac"), group("linux"), group("all")]
[metadata("id=video.decode-conformance", "timeout=900", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
video-decode-conformance:
    env -u CARGO_BUILD_TARGET cargo nextest run --locked -p acacia-video-fixtures --no-default-features --lib conformance::tests::

# video importer tests
[group("mac"), group("linux"), group("all")]
[metadata("id=video.importer", "timeout=900", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
video-importer:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-import --lib video_importer::tests::

# packed video lifecycle (x86_64-unknown-linux-gnu)
[group("linux"), group("all")]
[metadata("id=video.packed-lifecycle-linux", "timeout=3600", "host=linux-x86_64", "probe=packed-player-host", "kind=libtest")]
[env("RUST_TEST_THREADS", "1")]
[env("ACACIA_VIDEO_PACKED_PLATFORM", "linux")]
video-packed-lifecycle-linux:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-video --lib packed_lifecycle::packed_catalog_drives_full_player_lifecycle -- --ignored --exact --test-threads=1 --nocapture

# packed video lifecycle (this host)
[group("packed-player")]
[metadata("id=video.packed-lifecycle", "timeout=3600", "probe=packed-player-host", "kind=libtest")]
[env("RUST_TEST_THREADS", "1")]
[env("ACACIA_VIDEO_PACKED_PLATFORM", if os() == "macos" { "macos" } else { "linux" })]
video-packed-lifecycle:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-video --lib packed_lifecycle::packed_catalog_drives_full_player_lifecycle -- --ignored --exact --test-threads=1 --nocapture

# packed video lifecycle (aarch64-apple-darwin)
[group("mac"), group("all")]
[metadata("id=video.packed-lifecycle-macos", "timeout=3600", "host=macos-aarch64", "probe=packed-player-host", "kind=libtest")]
[env("RUST_TEST_THREADS", "1")]
[env("ACACIA_VIDEO_PACKED_PLATFORM", "macos")]
video-packed-lifecycle-macos:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-video --lib packed_lifecycle::packed_catalog_drives_full_player_lifecycle -- --ignored --exact --test-threads=1 --nocapture
