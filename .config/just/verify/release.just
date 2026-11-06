# build target and profile contract tests
[group("release"), group("general")]
[metadata("id=release.build-target-profile-contracts", "timeout=1500", "host=any", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
release-build-target-profile-contracts:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-build --lib platform::tests::

# desktop bundle contract tests
[group("release"), group("general")]
[metadata("id=release.desktop-bundle-contracts", "timeout=180", "host=any", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
release-desktop-bundle-contracts:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-build --lib bundle::tests::test_bundle_

# real macOS signing and DMG verification
[group("release"), group("host")]
[metadata("id=release.real-macos-signing-dmg", "timeout=900", "host=macos-aarch64", "kind=libtest")]
[env("RUST_TEST_THREADS", "1")]
release-real-macos-signing-dmg:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-bundle --lib dev_bundle::package::tests::ad_hoc_packaging_deep_signs_real_files_and_builds_a_verifiable_dmg -- --exact --test-threads=1

# real Unix tarball production and verification
[group("release"), group("dev-support-environment")]
[metadata("id=release.real-unix-tarball", "timeout=300", "host=dev-support-environment", "kind=libtest")]
[env("RUST_TEST_THREADS", "1")]
release-real-unix-tarball:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-bundle --lib dev_bundle::package::tests::tarball_has_versioned_dir_real_exec_files_and_no_symlinks -- --exact --test-threads=1

# editor build route streaming tests
[group("release"), group("dev-support-environment")]
[metadata("id=release.editor-build-streaming", "timeout=450", "host=dev-support-environment", "kind=libtest")]
release-editor-build-streaming:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor run_streaming_command

# release minimal CLI build
[group("release"), group("general")]
[metadata("id=release.cli-minimal-build", "timeout=600", "host=any")]
release-cli-minimal-build:
    cargo build -p acacia-cli --release --no-default-features

# release default-feature CLI build
[group("release"), group("general")]
[metadata("id=release.cli-default-build", "timeout=600", "host=any")]
release-cli-default-build:
    cargo build -p acacia-cli --release

# release full CLI build
[group("release"), group("dev-support-environment")]
[metadata("id=release.cli-full-build", "timeout=600", "host=dev-support-environment")]
release-cli-full-build:
    cargo build -p acacia-cli --release --no-default-features --features full

# release editor shell build
[group("release"), group("dev-support-environment")]
[metadata("id=release.editor-shell-build", "timeout=1800", "host=dev-support-environment")]
release-editor-shell-build:
    cargo build -p acacia-editor-app --release
