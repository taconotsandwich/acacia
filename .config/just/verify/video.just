# video playback core tests
[group("general")]
[metadata("id=video.playback-core", "timeout=900", "host=any", "resource=acacia-video-fixtures-bin", "kind=libtest")]
video-playback-core:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video

# video audio synchronization device tests
[group("general")]
[metadata("id=video.audio-sync-device", "timeout=900", "host=any", "probe=audio-output-device", "kind=libtest", "exclusive=true")]
video-audio-sync-device:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video --lib ui::tests::audio_sync_device:: -- --ignored --test-threads=1 --nocapture

# video decode backend conformance
[group("general")]
[metadata("id=video.decode-conformance", "timeout=900", "host=any", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
video-decode-conformance:
    env -u CARGO_BUILD_TARGET cargo nextest run --locked -p acacia-video-fixtures --no-default-features --lib conformance::tests::

# video importer tests
[group("general")]
[metadata("id=video.importer", "timeout=900", "host=any", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
video-importer:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-import --lib video_importer::tests::

# packed video lifecycle (this host)
[group("packed-player"), group("general")]
[metadata("id=video.packed-lifecycle", "timeout=3600", "host=any", "probe=packed-player-host", "kind=libtest")]
[env("RUST_TEST_THREADS", "1")]
[env("ACACIA_VIDEO_PACKED_PLATFORM", if os() == "macos" { "macos" } else { "linux" })]
video-packed-lifecycle:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-video --lib packed_lifecycle::packed_catalog_drives_full_player_lifecycle -- --ignored --exact --test-threads=1 --nocapture
