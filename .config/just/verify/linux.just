# Local CI source isolation, worker lifecycle and retained artifact contracts.
[private, metadata("id=linux.local-ci-tests", "timeout=600", "host=linux")]
linux-local-ci-tests:
    just ci::test

# Export a desktop Linux game through the shipped CLI, launch it, and verify clean exit.
[private, group("gpu")]
[metadata("id=linux.cli-export", "timeout=1800", "host=linux-x86_64", "probe=gpu-adapter-any", "resource=gpu,acacia-cli-bin", "kind=libtest", "packages=acacia-rendering2d,acacia-window")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
linux-cli-export: import-fixture-worker
    cargo test --no-fail-fast --locked -p acacia-cli --no-default-features --features build,acacia-rendering2d,acacia-window --test integration -- linux_export:: --ignored --nocapture

# Drag and reorder hierarchy nodes in the shipped windowed editor under virtual Wayland.
[private, group("gpu")]
[metadata("id=linux.editor-hierarchy", "timeout=1800", "host=linux-x86_64", "probe=gpu-adapter-any", "resource=gpu,acacia-cli-bin,acacia-play-child-bin", "kind=libtest", "packages=acacia-editor")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
linux-editor-hierarchy: import-fixture-worker
    cargo test --no-fail-fast --locked -p acacia-cli --no-default-features --features build,editor,acacia-ui,scripting-rs --test integration -- linux_editor_hierarchy:: --ignored --nocapture
