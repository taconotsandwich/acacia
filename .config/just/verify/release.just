# build target and profile contract tests
[private]
[group("release"), group("host")]
[metadata("id=release.build-target-profile-contracts", "timeout=1500", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
release-build-target-profile-contracts:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-build --lib platform::tests:: --locked

# desktop bundle contract tests
[private]
[group("release"), group("host")]
[metadata("id=release.desktop-bundle-contracts", "timeout=180", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
release-desktop-bundle-contracts:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-build --lib bundle::tests::test_bundle_ --locked

# real macOS signing and DMG verification
[private]
[group("release"), group("macos")]
[metadata("id=release.real-macos-signing-dmg", "timeout=900", "host=macos-aarch64", "kind=libtest")]
release-real-macos-signing-dmg:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-bundle --lib dev_bundle::package::tests::ad_hoc_packaging_deep_signs_real_files_and_builds_a_verifiable_dmg --locked -- --exact

# real Unix tarball production and verification
[private]
[group("release"), group("dev-only-host")]
[metadata("id=release.real-unix-tarball", "timeout=300", "host=dev-only-host", "kind=libtest")]
release-real-unix-tarball:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-bundle --lib dev_bundle::package::tests::tarball_has_versioned_dir_real_exec_files_and_no_symlinks --locked -- --exact

# editor build route streaming tests
[private]
[group("release"), group("dev-only-host")]
[metadata("id=release.editor-build-streaming", "timeout=450", "host=dev-only-host", "kind=libtest")]
release-editor-build-streaming:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor run_streaming_command --locked

# release minimal CLI build
[private]
[group("release"), group("host")]
[metadata("id=release.cli-minimal-build", "timeout=600", "host=per-host")]
release-cli-minimal-build:
    cargo build -p acacia-cli --release --no-default-features --locked

# release default-feature CLI build
[private]
[group("release"), group("host")]
[metadata("id=release.cli-default-build", "timeout=600", "host=per-host")]
release-cli-default-build:
    cargo build -p acacia-cli --release --locked

# release full CLI build
[private]
[group("release"), group("dev-only-host")]
[metadata("id=release.cli-full-build", "timeout=600", "host=dev-only-host")]
release-cli-full-build:
    cargo build -p acacia-cli --release --no-default-features --features full --locked

# release editor shell build
[private]
[group("release"), group("dev-only-host")]
[metadata("id=release.editor-shell-build", "timeout=1800", "host=dev-only-host")]
release-editor-shell-build:
    cargo build -p acacia-editor-app --release --locked
