# managed packed browser Player conformance
[private]
[group("test-framework"), group("web")]
[metadata("id=web.project-tests-managed", "timeout=7200", "host=web", "probe=chrome-for-testing,gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=chrome-for-testing,dotnet")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
web-project-tests-managed:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_web_project::managed_cases_execute_in_the_browser_player_with_packed_assets -- --ignored --exact

# managed browser scheme changes drained through the emitted bridge
[private]
[group("test-framework"), group("web")]
[metadata("id=web.project-tests-managed-schemes", "timeout=7200", "host=web", "probe=chrome-for-testing,gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=chrome-for-testing,dotnet")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
web-project-tests-managed-schemes:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_web_project::managed_scheme_changes_drain_in_the_browser_player -- --ignored --exact

# managed browser camera readback and retained PNG evidence
[private]
[group("test-framework"), group("web")]
[metadata("id=web.project-tests-managed-capture", "timeout=7200", "host=web", "probe=chrome-for-testing,gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=chrome-for-testing,dotnet")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
web-project-tests-managed-capture:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_web_project::managed_camera_frames_are_captured_in_the_browser_player -- --ignored --exact

# WebAudio and AudioWorklet output in pinned Chrome for Testing
[private]
[group("web")]
[metadata("id=web.audio-output-state", "timeout=1800", "host=web", "probe=chrome-for-testing", "kind=libtest", "needs=chrome-for-testing")]
[env("ACACIA_ACCEPTANCE_WASM_BINDGEN_PATH", justfile_directory() / "target/acacia-dev/acceptance-wasm-bindgen/bin/wasm-bindgen")]
web-audio-output-state: acceptance-fixture-wasm-bindgen
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-audio --features ffi,dimension-2d,dimension-3d --test integration audio_web_output:: -- --ignored --nocapture

# Browser capture PCM, permission, and lifecycle correctness
[private]
[group("web")]
[metadata("id=web.audio-input-state", "timeout=3600", "host=web", "probe=chrome-for-testing", "kind=libtest", "needs=chrome-for-testing,node")]
[env("ACACIA_ACCEPTANCE_WASM_BINDGEN_PATH", justfile_directory() / "target/acacia-dev/acceptance-wasm-bindgen/bin/wasm-bindgen")]
web-audio-input-state: acceptance-fixture-wasm-bindgen
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-audio --features ffi,dimension-2d,dimension-3d --test integration audio_web_input:: -- --ignored --nocapture
