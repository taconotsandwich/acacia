# CoreCLR sibling import worker fixture
[private, group("coreclr")]
[metadata("id=coreclr.fixture-import-worker", "timeout=1200", "host=dev-only-host", "resource=dotnet-output")]
coreclr-fixture-import-worker: import-fixture-worker
    cargo run -p acacia-dev-fixtures --locked -- coreclr-import-fixture target/acacia-dev/import-fixture-worker/debug/acacia-import-worker

# editor Acacia.Engine build for the CoreCLR rows
[private, group("coreclr")]
[metadata("id=coreclr.engine-build", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
coreclr-engine-build:
    rm -f target/dotnet/bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll
    env -u AcaciaEnginePackageDefines -u AcaciaDotnetOutputRoot dotnet build dotnet/Acacia/Engine/Acacia.Engine.csproj --nologo -p:AcaciaEditor=true
    .config/just/require-produced target/dotnet/bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll

# CoreCLR scripted play compile
[private, group("coreclr")]
[metadata("id=coreclr.scripted-play-compile", "timeout=1650", "host=dev-only-host", "resource=dotnet-output")]
coreclr-scripted-play-compile:
    cargo test -p acacia-editor-runtime --features presentation --test scripted_play --no-run --locked

# CoreCLR scripted play
[private, group("coreclr")]
[metadata("id=coreclr.scripted-play", "timeout=300", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
coreclr-scripted-play: coreclr-engine-build coreclr-fixture-import-worker
    cargo test -p acacia-editor-runtime --features presentation --test scripted_play coreclr_script_executes_and_mutates_transform --locked -- --ignored --exact

# CoreCLR and linked Rust scripts in one project child
[private, group("coreclr")]
[metadata("id=coreclr.mixed-scripted-play", "timeout=3600", "host=dev-only-host", "resource=dotnet-output,project-play-build,acacia-play-child-bin", "kind=libtest", "needs=dotnet")]
coreclr-mixed-scripted-play: coreclr-engine-build coreclr-fixture-import-worker
    cargo test -p acacia-play-child --no-default-features --features play-backend,gamepad,input-maps,node-references,presentation --test integration managed_and_native_scripts_run_in_one_session --locked -- --ignored --exact

# CoreCLR reload preserves native field state
[private, group("coreclr")]
[metadata("id=coreclr.hot-reload-state", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
coreclr-hot-reload-state:
    cargo test -p acacia-script-cs --features test-harness,dimension-3d --test script_lifecycle hot_reload_preserves_state_and_applies_new_speed --locked -- --exact

# CoreCLR managed ABI handshake
[private, group("coreclr")]
[metadata("id=coreclr.managed-abi-handshake", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
coreclr-managed-abi-handshake:
    cargo test -p acacia-script-cs --features test-harness --test script_lifecycle built_editor_engine_reports_the_editor_managed_abi_handshake --locked -- --exact

# managed static discovery, gameplay conformance, and shipping exclusion
[private, group("test-framework")]
[metadata("id=coreclr.project-tests-managed", "timeout=7200", "host=dev-only-host", "resource=dotnet-output,project-play-build", "kind=libtest", "needs=dotnet", "packages=acacia-input")]
[env("CARGO_INCREMENTAL", "0")]
[metadata("fixtures=import-worker")]
coreclr-project-tests-managed: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting,acacia-input,acacia-networking --test integration -- managed_project:: --ignored

# managed authoring routes and rejected startup cleanup
[private, group("test-framework")]
[metadata("id=coreclr.project-tests-managed-editor", "timeout=7200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet", "packages=acacia-ui")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
coreclr-project-tests-managed-editor: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting,acacia-ui --test integration -- managed_editor_project:: --ignored

# managed CoreCLR offline audio matches the native signals, clocks, recordings and cleanup
[private, group("test-framework")]
[metadata("id=coreclr.project-tests-audio-managed", "timeout=7200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet", "packages=every")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
coreclr-project-tests-audio-managed: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting,scripting-rs,acacia-audio,acacia-rendering2d,acacia-rendering3d --test integration audio_project::managed::managed_offline_audio_matches_native_signals_clocks_recordings_and_cleanup -- --ignored --exact

# audio ABI results read back by C# in the production script host
[private, group("test-framework")]
[metadata("id=coreclr.project-tests-audio-abi", "timeout=7200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet", "packages=every")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
coreclr-project-tests-audio-abi: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting,scripting-rs,acacia-audio,acacia-input,acacia-rendering2d,acacia-rendering3d --test integration audio_project::managed::managed_abi::managed_audio_abi_reads_back_through_the_production_runtime -- --ignored --exact

# managed timeline audio through the engine's own TimelinePlayer and the real binder
[private, group("test-framework")]
[metadata("id=coreclr.project-tests-audio-timeline", "timeout=7200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet", "packages=every")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
coreclr-project-tests-audio-timeline: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting,scripting-rs,acacia-audio,acacia-rendering2d,acacia-rendering3d,acacia-timeline --test integration audio_project::managed::managed_timeline_audio_renders_through_the_real_binder -- --ignored --exact

# Authored C# behavior graphs and CoreCLR host lifecycle
[private, group("coreclr")]
[metadata("id=coreclr.editor-behavior-authored", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet", "packages=every")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
coreclr-editor-behavior-authored: coreclr-engine-build
    cargo test -p acacia-editor-integration --features acacia-behavior,acacia-graph,acacia-animation2d,acacia-animation3d --test integration --locked -- behavior_authored:: --test-threads=1

# In-process CoreCLR Play input injection through the editor host
[private, group("coreclr")]
[metadata("id=coreclr.editor-managed-play-input", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet", "packages=every")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
[metadata("fixtures=import-worker")]
coreclr-editor-managed-play-input: coreclr-engine-build import-fixture-worker
    cargo test -p acacia-editor-integration --features acacia-editor,acacia-input,acacia-rendering3d,acacia-window --test integration managed_play::input_injection::injected_keys_reach_a_script_via_the_keyboard_api --locked -- --ignored --exact

# In-process CoreCLR Play window, input, and asset server API probes
[private, group("coreclr")]
[metadata("id=coreclr.editor-managed-play-runtime-api", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet", "packages=every")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
[metadata("fixtures=import-worker")]
coreclr-editor-managed-play-runtime-api: coreclr-engine-build import-fixture-worker
    cargo test -p acacia-editor-integration --features acacia-editor,acacia-input,acacia-rendering3d,acacia-window --test integration managed_play::runtime_api_probe::runtime_window_input_and_asset_server_apis --locked -- --ignored --exact

# Terrain 2D point overlay and shape tool managed extension tests
[private, group("coreclr")]
[metadata("id=coreclr.editor-terrain-extensions", "timeout=1200", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet", "packages=every")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
[env("ACACIA_EDITOR_SOURCE_GENERATOR_PATH", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll")]
[metadata("fixtures=import-worker,editor-dotnet")]
coreclr-editor-terrain-extensions: import-fixture-worker editor-managed-declarations
    cargo test --locked -p acacia-editor-integration --features editor-shell,acacia-terrain2d --test integration -- terrain_point_overlay:: terrain_shape_tool:: --test-threads=1

# Tilemap 3D palette overlay scrolling and brush activation
[private, group("coreclr")]
[metadata("id=coreclr.editor-tilemap-palette", "timeout=1200", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet", "packages=every")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
[env("ACACIA_EDITOR_SOURCE_GENERATOR_PATH", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll")]
[metadata("fixtures=import-worker,editor-dotnet")]
coreclr-editor-tilemap-palette: import-fixture-worker editor-managed-declarations
    cargo test --locked -p acacia-editor-integration --features editor-shell,acacia-tilemap3d --test integration -- tilemap_palette:: --test-threads=1

# 2D and 3D C# auto-tile runtime parity against the Rust solver
[private, group("coreclr")]
[metadata("id=coreclr.editor-tilemap-auto-tile-parity", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu", "kind=libtest", "needs=dotnet", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
[env("ACACIA_EDITOR_SOURCE_GENERATOR_PATH", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll")]
[metadata("fixtures=import-worker,editor-dotnet")]
coreclr-editor-tilemap-auto-tile-parity: coreclr-engine-build import-fixture-worker editor-managed-declarations
    cargo test --locked -p acacia-editor-integration --features editor-shell,acacia-editor,acacia-tilemap,acacia-tilemap3d --test integration -- auto_tile_parity:: --test-threads=1

# Ignored CoreCLR and linked-GPU package window Play-child sessions
[private, group("coreclr")]
[metadata("id=coreclr.editor-package-windows-play", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu", "kind=libtest", "needs=dotnet", "packages=every", "play-packages=acacia-animation2d,acacia-animation3d,acacia-behavior,acacia-graph,acacia-import-gltf,acacia-script-cs")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
[env("ACACIA_EDITOR_SOURCE_GENERATOR_PATH", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll")]
[metadata("fixtures=import-worker,play-child,editor-dotnet")]
coreclr-editor-package-windows-play: coreclr-engine-build import-fixture-worker editor-play-child-fixture editor-managed-declarations
    cargo test --locked -p acacia-editor-integration --features import-worker-fixtures,acacia-graph,acacia-behavior,acacia-animation2d,acacia-animation3d,inspection-test-support --test integration -- package_windows:: --ignored --test-threads=1
