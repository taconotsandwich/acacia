# managed packed browser Player conformance
[group("test-framework"), group("dev-support-environment")]
[metadata("id=web.project-tests-managed", "timeout=7200", "host=dev-support-environment", "probe=chrome-for-testing", "resource=dotnet-output,project-play-build", "kind=libtest")]
[env("CARGO_INCREMENTAL", "0")]
web-project-tests-managed:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_web_project::managed_cases_execute_in_the_browser_player_with_packed_assets -- --ignored --test-threads=1 --exact

# managed browser scheme changes drained through the emitted bridge
[group("test-framework"), group("dev-support-environment")]
[metadata("id=web.project-tests-managed-schemes", "timeout=7200", "host=dev-support-environment", "probe=chrome-for-testing", "resource=dotnet-output,project-play-build", "kind=libtest")]
[env("CARGO_INCREMENTAL", "0")]
web-project-tests-managed-schemes:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_web_project::managed_scheme_changes_drain_in_the_browser_player -- --ignored --test-threads=1 --exact

# managed browser camera readback and retained PNG evidence
[group("test-framework"), group("dev-support-environment")]
[metadata("id=web.project-tests-managed-capture", "timeout=7200", "host=dev-support-environment", "probe=chrome-for-testing", "resource=dotnet-output,gpu,project-play-build", "kind=libtest")]
[env("CARGO_INCREMENTAL", "0")]
web-project-tests-managed-capture:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_web_project::managed_camera_frames_are_captured_in_the_browser_player -- --ignored --test-threads=1 --exact

# WebAudio and AudioWorklet output in pinned Chrome for Testing
[group("dev-support-environment")]
[metadata("id=web.audio-output", "timeout=1800", "host=dev-support-environment", "probe=chrome-for-testing", "kind=libtest", "exclusive=true")]
[env("ACACIA_ACCEPTANCE_WASM_BINDGEN_PATH", justfile_directory() / "target/acacia-dev/acceptance-wasm-bindgen/bin/wasm-bindgen")]
web-audio-output: acceptance-fixture-wasm-bindgen
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-audio --features ffi,dimension-2d,dimension-3d --test integration audio_web_output:: -- --ignored --test-threads=1 --nocapture
