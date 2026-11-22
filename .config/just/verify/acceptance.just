# acceptance Acacia CLI fixture
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.fixture-acacia-cli", "timeout=1800", "host=dev-only-host", "resource=acacia-dev-test-bin")]
acceptance-fixture-acacia-cli:
    rm -f target/acacia-dev/acceptance-cli/debug/acacia
    cargo run -p acacia-dev-fixtures --locked -- fixture acacia-cli

# acceptance editor UI driver fixture
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.fixture-editor-ui-driver", "timeout=1800", "host=dev-only-host")]
acceptance-fixture-editor-ui-driver:
    rm -f target/acacia-dev/acceptance-editor-driver/debug/examples/hierarchy-driver
    cargo run -p acacia-dev-fixtures --locked -- fixture editor-ui-driver

# acceptance libtest worker fixture
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.fixture-test-worker", "timeout=1800", "host=dev-only-host")]
acceptance-fixture-test-worker:
    rm -f target/acacia-dev/acceptance-test-worker/acacia-acceptance-test
    cargo run -p acacia-dev-fixtures --locked -- fixture test-worker

# acceptance locked wasm-bindgen fixture
[private]
[group("acceptance"), group("web")]
[metadata("id=acceptance.fixture-wasm-bindgen", "timeout=1200", "host=web")]
acceptance-fixture-wasm-bindgen:
    cargo run -p acacia-dev-fixtures --locked -- acceptance-wasm-bindgen

# acceptance feature contract tests
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.feature-contract", "timeout=600", "host=dev-only-host", "resource=acacia-acceptance-bin", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
acceptance-feature-contract:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-acceptance --test integration --locked

# automated headless acceptance scenarios
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.automated-headless-scenarios", "timeout=3600", "host=dev-only-host", "resource=acacia-acceptance-bin,acacia-cli-bin,acacia-play-child-bin")]
[env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")]
[env("ACACIA_ACCEPTANCE_ENVIRONMENT", "headless")]
[env("ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT", "1")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("ACACIA_REQUIRE_BARE_TOOLCHAIN", "1")]
[env("ACACIA_ACCEPTANCE_EVIDENCE", justfile_directory() / "target/acacia-dev/evidence/acceptance-headless.ndjson")]
[env("ACACIA_ACCEPTANCE_ACACIA_PATH", justfile_directory() / "target/acacia-dev/acceptance-cli/debug/acacia")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
[env("ACACIA_ACCEPTANCE_TEST_PATH", justfile_directory() / "target/acacia-dev/acceptance-test-worker/acacia-acceptance-test")]
acceptance-automated-headless-scenarios: import-fixture-worker acceptance-fixture-acacia-cli acceptance-fixture-test-worker
    rm -f target/acacia-dev/evidence/acceptance-headless.ndjson
    env -u CARGO_BUILD_TARGET -u ACACIA_ACCEPTANCE_TARGET cargo test -p acacia-acceptance --test acceptance --locked
    cargo run -p acacia-acceptance --locked -- partition automated/headless target/acacia-dev/evidence/acceptance-headless.ndjson

# automated network acceptance scenarios
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.automated-network-scenarios", "timeout=600", "host=dev-only-host", "resource=acacia-acceptance-bin,acacia-cli-bin,acacia-play-child-bin")]
[env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")]
[env("ACACIA_ACCEPTANCE_ENVIRONMENT", "network")]
[env("ACACIA_ACCEPTANCE_EVIDENCE", justfile_directory() / "target/acacia-dev/evidence/acceptance-network.ndjson")]
acceptance-automated-network-scenarios:
    rm -f target/acacia-dev/evidence/acceptance-network.ndjson
    env -u CARGO_BUILD_TARGET -u ACACIA_ACCEPTANCE_TARGET cargo test -p acacia-acceptance --test acceptance --locked
    cargo run -p acacia-acceptance --locked -- partition automated/network target/acacia-dev/evidence/acceptance-network.ndjson

# automated Unix editor acceptance scenarios
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.automated-editor-scenarios", "timeout=1200", "host=dev-only-host", "resource=acacia-acceptance-bin,acacia-cli-bin,acacia-play-child-bin")]
[env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")]
[env("ACACIA_ACCEPTANCE_ENVIRONMENT", "editor")]
[env("ACACIA_REQUIRE_UNIX_EDITOR_HOST", "1")]
[env("ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT", "1")]
[env("ACACIA_ACCEPTANCE_EVIDENCE", justfile_directory() / "target/acacia-dev/evidence/acceptance-editor.ndjson")]
[env("ACACIA_ACCEPTANCE_ACACIA_PATH", justfile_directory() / "target/acacia-dev/acceptance-cli/debug/acacia")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
[env("ACACIA_ACCEPTANCE_EDITOR_UI_DRIVER_PATH", justfile_directory() / "target/acacia-dev/acceptance-editor-driver/debug/examples/hierarchy-driver")]
acceptance-automated-editor-scenarios: import-fixture-worker acceptance-fixture-acacia-cli acceptance-fixture-editor-ui-driver
    rm -f target/acacia-dev/evidence/acceptance-editor.ndjson
    env -u CARGO_BUILD_TARGET -u ACACIA_ACCEPTANCE_TARGET cargo test -p acacia-acceptance --test acceptance --locked
    cargo run -p acacia-acceptance --locked -- partition automated/editor target/acacia-dev/evidence/acceptance-editor.ndjson

# automated GPU acceptance scenarios
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.automated-gpu-scenarios", "timeout=600", "host=dev-only-host", "resource=gpu,acacia-acceptance-bin,acacia-cli-bin,acacia-play-child-bin")]
[env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")]
[env("ACACIA_ACCEPTANCE_ENVIRONMENT", "gpu")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT", "1")]
[env("ACACIA_ACCEPTANCE_EVIDENCE", justfile_directory() / "target/acacia-dev/evidence/acceptance-gpu.ndjson")]
[env("ACACIA_ACCEPTANCE_TEST_PATH", justfile_directory() / "target/acacia-dev/acceptance-test-worker/acacia-acceptance-test")]
acceptance-automated-gpu-scenarios: acceptance-fixture-test-worker
    rm -f target/acacia-dev/evidence/acceptance-gpu.ndjson
    env -u CARGO_BUILD_TARGET -u ACACIA_ACCEPTANCE_TARGET cargo test -p acacia-acceptance --test acceptance --locked
    cargo run -p acacia-acceptance --locked -- partition automated/gpu target/acacia-dev/evidence/acceptance-gpu.ndjson

# automated managed acceptance scenarios
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.automated-managed-scenarios", "timeout=3600", "host=dev-only-host", "resource=dotnet-output,acacia-acceptance-bin,acacia-cli-bin,acacia-play-child-bin", "needs=dotnet")]
[env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")]
[env("ACACIA_ACCEPTANCE_ENVIRONMENT", "managed")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("ACACIA_REQUIRE_DOTNET", "1")]
[env("ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT", "1")]
[env("ACACIA_ACCEPTANCE_EVIDENCE", justfile_directory() / "target/acacia-dev/evidence/acceptance-managed.ndjson")]
[env("ACACIA_ACCEPTANCE_TEST_PATH", justfile_directory() / "target/acacia-dev/acceptance-test-worker/acacia-acceptance-test")]
acceptance-automated-managed-scenarios: acceptance-fixture-test-worker
    rm -f target/acacia-dev/evidence/acceptance-managed.ndjson
    env -u CARGO_BUILD_TARGET -u ACACIA_ACCEPTANCE_TARGET cargo test -p acacia-acceptance --test acceptance --locked
    cargo run -p acacia-acceptance --locked -- partition automated/managed target/acacia-dev/evidence/acceptance-managed.ndjson

# automated Android arm64 build acceptance scenarios
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.automated-platform-android-arm64-scenarios", "timeout=3600", "host=dev-only-host", "resource=acacia-acceptance-bin,acacia-cli-bin,acacia-play-child-bin")]
[env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")]
[env("ACACIA_ACCEPTANCE_ENVIRONMENT", "platform")]
[env("ACACIA_ACCEPTANCE_TARGET", "android-arm64")]
[env("ACACIA_REQUIRE_ANDROID_TOOLCHAIN", "1")]
[env("ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT", "1")]
[env("ACACIA_ACCEPTANCE_EVIDENCE", justfile_directory() / "target/acacia-dev/evidence/acceptance-platform-android-arm64.ndjson")]
[env("ACACIA_ACCEPTANCE_TEST_PATH", justfile_directory() / "target/acacia-dev/acceptance-test-worker/acacia-acceptance-test")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
acceptance-automated-platform-android-arm64-scenarios: import-fixture-worker acceptance-fixture-test-worker
    rm -f target/acacia-dev/evidence/acceptance-platform-android-arm64.ndjson
    env -u CARGO_BUILD_TARGET cargo test -p acacia-acceptance --test acceptance --locked
    cargo run -p acacia-acceptance --locked -- partition automated/platform/android-arm64 target/acacia-dev/evidence/acceptance-platform-android-arm64.ndjson

# automated Web build acceptance scenarios
[private]
[group("acceptance"), group("web")]
[metadata("id=acceptance.automated-platform-web-wasm32-scenarios", "timeout=3600", "host=web", "resource=acacia-acceptance-bin,acacia-cli-bin,acacia-play-child-bin")]
[env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")]
[env("ACACIA_ACCEPTANCE_ENVIRONMENT", "platform")]
[env("ACACIA_ACCEPTANCE_TARGET", "web-wasm32")]
[env("ACACIA_REQUIRE_WEB_TOOLCHAIN", "1")]
[env("ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT", "1")]
[env("ACACIA_ACCEPTANCE_EVIDENCE", justfile_directory() / "target/acacia-dev/evidence/acceptance-platform-web-wasm32.ndjson")]
[env("ACACIA_ACCEPTANCE_TEST_PATH", justfile_directory() / "target/acacia-dev/acceptance-test-worker/acacia-acceptance-test")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
[env("ACACIA_ACCEPTANCE_WASM_BINDGEN_PATH", justfile_directory() / "target/acacia-dev/acceptance-wasm-bindgen/bin/wasm-bindgen")]
acceptance-automated-platform-web-wasm32-scenarios: import-fixture-worker acceptance-fixture-test-worker acceptance-fixture-wasm-bindgen
    rm -f target/acacia-dev/evidence/acceptance-platform-web-wasm32.ndjson
    env -u CARGO_BUILD_TARGET cargo test -p acacia-acceptance --test acceptance --locked
    cargo run -p acacia-acceptance --locked -- partition automated/platform/web-wasm32 target/acacia-dev/evidence/acceptance-platform-web-wasm32.ndjson

# acceptance target-device runner fixture
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.fixture-target-device-runner", "timeout=1800", "host=dev-only-host")]
acceptance-fixture-target-device-runner:
    rm -f target/acacia-dev/acceptance-target-device-runner/acacia-target-device-runner
    cargo run -p acacia-dev-fixtures --locked -- fixture target-device-runner

# acceptance iOS target-runtime probe fixture
[private]
[group("acceptance"), group("ios")]
[metadata("id=acceptance.fixture-target-runtime-ios", "timeout=3600", "host=ios")]
acceptance-fixture-target-runtime-ios: import-fixture-worker acceptance-fixture-acacia-cli
    rm -f target/acacia-dev/acceptance-target-runtime/ios/targetruntimeprobe.zip target/acacia-dev/acceptance-target-runtime/ios/targetruntimeprobe
    cargo run -p acacia-dev-fixtures --locked -- acceptance-target-runtime-probe ios target/acacia-dev/acceptance-cli/debug/acacia target/acacia-dev/import-fixture-worker/debug/acacia-import-worker

# acceptance Android target-runtime probe fixture
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.fixture-target-runtime-android", "timeout=3600", "host=dev-only-host")]
acceptance-fixture-target-runtime-android: import-fixture-worker acceptance-fixture-acacia-cli
    rm -f target/acacia-dev/acceptance-target-runtime/android/app-debug.apk target/acacia-dev/acceptance-target-runtime/android/libacacia_runtime.so
    cargo run -p acacia-dev-fixtures --locked -- acceptance-target-runtime-probe android target/acacia-dev/acceptance-cli/debug/acacia target/acacia-dev/import-fixture-worker/debug/acacia-import-worker

# automated Windows runtime acceptance scenarios
[private]
[group("acceptance"), group("windows")]
[metadata("id=acceptance.automated-platform-windows-scenarios", "timeout=3600", "host=windows", "probe=windows-device", "resource=target-device", "optional=true")]
[env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")]
[env("ACACIA_ACCEPTANCE_ENVIRONMENT", "platform")]
[env("ACACIA_ACCEPTANCE_TARGET", "windows")]
[env("ACACIA_REQUIRE_TARGET_DEVICE", "1")]
[env("ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT", "1")]
[env("ACACIA_ACCEPTANCE_EVIDENCE", justfile_directory() / "target/acacia-dev/evidence/acceptance-platform-windows.ndjson")]
acceptance-automated-platform-windows-scenarios:
    rm -f target/acacia-dev/evidence/acceptance-platform-windows.ndjson
    env -u CARGO_BUILD_TARGET cargo test -p acacia-acceptance --test acceptance --locked
    cargo run -p acacia-acceptance --locked -- partition automated/platform/windows target/acacia-dev/evidence/acceptance-platform-windows.ndjson

# automated iOS runtime acceptance scenarios
[private]
[group("acceptance"), group("ios")]
[metadata("id=acceptance.automated-platform-ios-scenarios", "timeout=3600", "host=ios", "probe=ios-device", "resource=target-device,acacia-acceptance-bin,acacia-cli-bin,acacia-play-child-bin", "optional=true")]
[env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")]
[env("ACACIA_ACCEPTANCE_ENVIRONMENT", "platform")]
[env("ACACIA_ACCEPTANCE_TARGET", "ios")]
[env("ACACIA_REQUIRE_TARGET_DEVICE", "1")]
[env("ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT", "1")]
[env("ACACIA_ACCEPTANCE_EVIDENCE", justfile_directory() / "target/acacia-dev/evidence/acceptance-platform-ios.ndjson")]
[env("ACACIA_ACCEPTANCE_TARGET_DEVICE_RUNNER_PATH", justfile_directory() / "target/acacia-dev/acceptance-target-device-runner/acacia-target-device-runner")]
[env("ACACIA_ACCEPTANCE_TARGET_RUNTIME_PACKAGE_PATH", justfile_directory() / "target/acacia-dev/acceptance-target-runtime/ios/targetruntimeprobe.zip")]
[env("ACACIA_ACCEPTANCE_TARGET_RUNTIME_EXECUTABLE_PATH", justfile_directory() / "target/acacia-dev/acceptance-target-runtime/ios/targetruntimeprobe")]
acceptance-automated-platform-ios-scenarios: acceptance-fixture-target-device-runner acceptance-fixture-target-runtime-ios
    rm -f target/acacia-dev/evidence/acceptance-platform-ios.ndjson
    env -u CARGO_BUILD_TARGET cargo test -p acacia-acceptance --test acceptance --locked
    cargo run -p acacia-acceptance --locked -- partition automated/platform/ios target/acacia-dev/evidence/acceptance-platform-ios.ndjson

# automated Android runtime acceptance scenarios
[private]
[group("android")]
[metadata("id=acceptance.automated-platform-android-scenarios", "timeout=3600", "host=android", "resource=target-device,acacia-acceptance-bin,acacia-cli-bin,acacia-play-child-bin")]
[env("ACACIA_ACCEPTANCE_AUTOMATION", "automated")]
[env("ACACIA_ACCEPTANCE_ENVIRONMENT", "platform")]
[env("ACACIA_ACCEPTANCE_TARGET", "android")]
[env("ACACIA_REQUIRE_TARGET_DEVICE", "1")]
[env("ACACIA_REQUIRE_COMPLETE_DESCENDANT_CONTAINMENT", "1")]
[env("ACACIA_ACCEPTANCE_EVIDENCE", justfile_directory() / "target/acacia-dev/evidence/acceptance-platform-android.ndjson")]
[env("ACACIA_ACCEPTANCE_TARGET_DEVICE_RUNNER_PATH", justfile_directory() / "target/acacia-dev/acceptance-target-device-runner/acacia-target-device-runner")]
[env("ACACIA_ACCEPTANCE_TARGET_RUNTIME_PACKAGE_PATH", justfile_directory() / "target/acacia-dev/acceptance-target-runtime/android/app-debug.apk")]
[env("ACACIA_ACCEPTANCE_TARGET_RUNTIME_EXECUTABLE_PATH", justfile_directory() / "target/acacia-dev/acceptance-target-runtime/android/libacacia_runtime.so")]
acceptance-automated-platform-android-scenarios: acceptance-fixture-target-device-runner acceptance-fixture-target-runtime-android
    rm -f target/acacia-dev/evidence/acceptance-platform-android.ndjson
    env -u CARGO_BUILD_TARGET cargo test -p acacia-acceptance --test acceptance --locked
    cargo run -p acacia-acceptance --locked -- partition automated/platform/android target/acacia-dev/evidence/acceptance-platform-android.ndjson

# acceptance catalog qualification from one host's scenario rows
[private]
[group("acceptance"), group("dev-only-host")]
[metadata("id=acceptance.host-catalog", "timeout=600", "host=dev-only-host", "resource=acacia-acceptance-bin,acacia-cli-bin,acacia-play-child-bin")]
acceptance-host-catalog: acceptance-automated-headless-scenarios acceptance-automated-network-scenarios acceptance-automated-editor-scenarios acceptance-automated-gpu-scenarios acceptance-automated-managed-scenarios acceptance-automated-platform-android-arm64-scenarios acceptance-automated-platform-web-wasm32-scenarios
    cargo run -p acacia-acceptance --locked -- catalog target/acacia-dev/evidence/acceptance-headless.ndjson target/acacia-dev/evidence/acceptance-network.ndjson target/acacia-dev/evidence/acceptance-editor.ndjson target/acacia-dev/evidence/acceptance-gpu.ndjson target/acacia-dev/evidence/acceptance-managed.ndjson target/acacia-dev/evidence/acceptance-platform-android-arm64.ndjson target/acacia-dev/evidence/acceptance-platform-web-wasm32.ndjson
