# managed packed browser Player conformance
[private, group("test-framework")]
[metadata("id=web.project-tests-managed", "timeout=7200", "host=web", "probe=chrome-for-testing,gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=chrome-for-testing,dotnet", "packages=acacia-input,acacia-rendering")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
web-project-tests-managed: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting,acacia-input,acacia-window --test integration managed_web_project::managed_cases_execute_in_the_browser_player_with_packed_assets -- --ignored --exact

# managed browser scheme changes drained through the emitted bridge
[private, group("test-framework")]
[metadata("id=web.project-tests-managed-schemes", "timeout=7200", "host=web", "probe=chrome-for-testing,gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=chrome-for-testing,dotnet", "packages=acacia-input,acacia-rendering")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
web-project-tests-managed-schemes: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting,acacia-input,acacia-window --test integration managed_web_project::managed_scheme_changes_drain_in_the_browser_player -- --ignored --exact

# managed browser saves and options written to the page's storage
[private, group("test-framework")]
[metadata("id=web.project-tests-managed-saves", "timeout=7200", "host=web", "probe=chrome-for-testing,gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=chrome-for-testing,dotnet", "packages=acacia-persistence,acacia-rendering")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
web-project-tests-managed-saves: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting,acacia-window,acacia-persistence --test integration managed_web_project::managed_saves_and_options_are_written_in_the_browser_player -- --ignored --exact

# managed browser camera readback and retained PNG evidence
[private, group("test-framework")]
[metadata("id=web.project-tests-managed-capture", "timeout=7200", "host=web", "probe=chrome-for-testing,gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=chrome-for-testing,dotnet", "packages=every")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
web-project-tests-managed-capture: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting,acacia-input,acacia-rendering3d,acacia-window --test integration managed_web_project::managed_camera_frames_are_captured_in_the_browser_player -- --ignored --exact

# managed browser 2D camera readback and retained PNG evidence
[private, group("test-framework")]
[metadata("id=web.project-tests-managed-capture-2d", "timeout=7200", "host=web", "probe=chrome-for-testing,gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=chrome-for-testing,dotnet", "packages=acacia-input,acacia-rendering2d")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
web-project-tests-managed-capture-2d: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting,acacia-input,acacia-rendering2d,acacia-window --test integration managed_web_project::managed_2d_camera_frames_are_captured_in_the_browser_player -- --ignored --exact

# locked wasm-bindgen CLI fixture
[private]
[metadata("id=web.fixture-wasm-bindgen", "timeout=1200", "host=web")]
web-fixture-wasm-bindgen:
    rm -f target/acacia-dev/wasm-bindgen/bin/wasm-bindgen
    cargo run -p acacia-dev-fixtures --locked -- wasm-bindgen

# WebAudio and AudioWorklet output in pinned Chrome for Testing
[private, metadata("id=web.audio-output-state", "timeout=1800", "host=web", "probe=chrome-for-testing", "kind=libtest", "needs=chrome-for-testing")]
[metadata("fixtures=wasm-bindgen")]
web-audio-output-state: web-fixture-wasm-bindgen
    cargo test --locked -p acacia-audio --features dimension-2d,dimension-3d --test integration audio_web_output:: -- --ignored --nocapture

# Browser capture PCM, permission, and lifecycle correctness
[private, metadata("id=web.audio-input-state", "timeout=3600", "host=web", "probe=chrome-for-testing", "kind=libtest", "needs=chrome-for-testing,node")]
[metadata("fixtures=wasm-bindgen")]
web-audio-input-state: web-fixture-wasm-bindgen
    cargo test --locked -p acacia-audio --features dimension-2d,dimension-3d --test integration audio_web_input:: -- --ignored --nocapture

# Export a Web game through the shipped CLI, validate its bundle contracts, and render a frame in Chrome.
[private, group("gpu")]
[metadata("id=web.cli-export", "timeout=1800", "host=web", "probe=chrome-for-testing,gpu-adapter-any", "resource=gpu,acacia-cli-bin", "kind=libtest", "needs=chrome-for-testing", "packages=acacia-rendering2d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker,wasm-bindgen")]
web-cli-export: import-fixture-worker web-fixture-wasm-bindgen
    cargo test --no-fail-fast --locked -p acacia-cli --no-default-features --features build,acacia-rendering2d,acacia-window --test integration -- web_export:: --ignored --nocapture

# Compile every shader of the engine packages in pinned Chrome for Testing
[private, group("gpu")]
[metadata("id=web.shader-corpus", "timeout=1800", "host=web", "probe=chrome-for-testing,gpu-adapter-any", "resource=gpu", "kind=libtest", "needs=chrome-for-testing", "packages=acacia-animation2d,acacia-environment3d,acacia-lighting2d,acacia-post,acacia-rendering,acacia-rendering2d,acacia-rendering3d,acacia-terrain2d,acacia-terrain3d,acacia-tilemap,acacia-ui,acacia-water")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
web-shader-corpus:
    cargo test --locked -p acacia-render-integration --features acacia-animation2d,acacia-environment3d,acacia-lighting2d,acacia-post,acacia-rendering,acacia-rendering2d,acacia-rendering3d,acacia-terrain2d,acacia-terrain3d,acacia-tilemap,acacia-ui,acacia-water --test integration -- shader_browser:: --ignored --nocapture
