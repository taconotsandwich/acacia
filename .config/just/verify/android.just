# Export an Android APK through the shipped CLI and verify Gradle project, ELF runtime, manifest, and assets.
[private]
[metadata("id=android.cli-export", "timeout=1800", "host=android-ndk", "resource=acacia-cli-bin", "kind=libtest", "packages=acacia-rendering2d,acacia-window")]
[metadata("fixtures=import-worker")]
android-cli-export: import-fixture-worker
    cargo test --no-fail-fast --locked -p acacia-cli --no-default-features --features build,acacia-rendering2d,acacia-window --test integration -- android_export::android_export_builds_valid_apk_bundle --ignored --exact --nocapture

# Install and launch an exported Android APK on a connected device or emulator and verify boot and render logs.
[private]
[metadata("id=android.cli-export-device", "timeout=1800", "host=android-ndk", "probe=android-device", "resource=target-device,acacia-cli-bin", "kind=libtest", "optional=true", "packages=acacia-rendering2d,acacia-window")]
[metadata("fixtures=import-worker,target-device-runner")]
android-cli-export-device: import-fixture-worker export-fixture-target-device-runner
    cargo test --no-fail-fast --locked -p acacia-cli --no-default-features --features build,acacia-rendering2d,acacia-window --test integration -- android_export::android_export_device_launches_and_renders --ignored --exact --nocapture

# Build the slimmed target-device runner fixture binary for mobile export verification.
[private]
[metadata("id=export.fixture-target-device-runner", "timeout=600", "host=dev-only-host")]
export-fixture-target-device-runner:
    cargo run -p acacia-dev-fixtures --locked -- fixture target-device-runner
