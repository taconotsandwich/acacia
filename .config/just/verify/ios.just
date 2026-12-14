# Export iOS and iOS Simulator projects through the shipped CLI, assemble the Simulator .app, and verify render logs.
[private]
[metadata("id=ios.cli-export", "timeout=1800", "host=ios", "probe=ios-device", "resource=target-device,acacia-cli-bin", "kind=libtest", "optional=true", "packages=acacia-rendering2d,acacia-window")]
[metadata("fixtures=import-worker,target-device-runner")]
ios-cli-export: import-fixture-worker export-fixture-target-device-runner
    cargo test --no-fail-fast --locked -p acacia-cli --no-default-features --features build,acacia-rendering2d,acacia-window --test integration -- ios_export:: --ignored --nocapture
