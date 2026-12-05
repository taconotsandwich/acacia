# CoreCLR input injection compile
[private, group("input"), group("coreclr")]
[metadata("id=coreclr.input-injection-compile", "timeout=1200", "host=dev-only-host", "resource=dotnet-output,acacia-acceptance-bin")]
[metadata("packages=every")]
coreclr-input-injection-compile:
    cargo test --locked -p acacia-acceptance --no-default-features --features acacia-editor,acacia-input,acacia-rendering3d,acacia-window --test integration --no-run

# CoreCLR sibling import worker fixture
[private, group("coreclr"), group("dogfood-runtime")]
[metadata("id=coreclr.fixture-import-worker", "timeout=1200", "host=dev-only-host", "resource=dotnet-output")]
coreclr-fixture-import-worker: import-fixture-worker
    cargo run -p acacia-dev-fixtures --locked -- coreclr-import-fixture target/acacia-dev/import-fixture-worker/debug/acacia-import-worker

# editor Acacia.Engine build for the CoreCLR rows
[private, group("coreclr"), group("dogfood-runtime")]
[metadata("id=coreclr.engine-build", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
coreclr-engine-build:
    rm -f target/dotnet/bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll
    dotnet build dotnet/Acacia/Engine/Acacia.Engine.csproj --nologo -p:AcaciaEditor=true
    .config/just/require-produced target/dotnet/bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll

# CoreCLR scripted play compile
[private, group("coreclr")]
[metadata("id=coreclr.scripted-play-compile", "timeout=1650", "host=dev-only-host", "resource=dotnet-output")]
coreclr-scripted-play-compile:
    cargo test -p acacia-editor-runtime --test scripted_play --no-run --locked

# CoreCLR scripted play
[private, group("coreclr")]
[metadata("id=coreclr.scripted-play", "timeout=300", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
coreclr-scripted-play: coreclr-engine-build coreclr-fixture-import-worker
    cargo test -p acacia-editor-runtime --test scripted_play coreclr_script_executes_and_mutates_transform --locked -- --ignored --exact

# CoreCLR and linked Rust scripts in one project child
[private, group("coreclr")]
[metadata("id=coreclr.mixed-scripted-play", "timeout=3600", "host=dev-only-host", "resource=dotnet-output,project-play-build,acacia-play-child-bin", "kind=libtest", "needs=dotnet")]
coreclr-mixed-scripted-play: coreclr-engine-build coreclr-fixture-import-worker
    cargo test -p acacia-play-child --no-default-features --features play-backend --test integration managed_and_native_scripts_run_in_one_session --locked -- --ignored --exact

# An imported character's blend, behavior and interrupted montage, inspected in CoreCLR Play
[private, group("coreclr")]
[metadata("id=coreclr.skeletal-milestone", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,acacia-acceptance-bin", "kind=libtest", "needs=dotnet")]
[metadata("packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=play-child,import-worker")]
coreclr-skeletal-milestone: coreclr-engine-build coreclr-fixture-import-worker editor-play-child-fixture
    cargo test --locked -p acacia-acceptance --no-default-features --features acacia-graph,acacia-behavior,acacia-animation2d,acacia-animation3d,import-worker-fixtures --test integration package_windows::skeletal_milestone::an_imported_character_blends_runs_its_behavior_and_shows_an_interrupted_montage -- --ignored --exact --test-threads=1

# Behavior inspection in a running CoreCLR Play session
[private, group("behavior"), group("coreclr")]
[metadata("id=coreclr.behavior-inspection", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,acacia-acceptance-bin", "kind=libtest", "needs=dotnet")]
[metadata("packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=play-child,import-worker")]
coreclr-behavior-inspection: coreclr-engine-build coreclr-fixture-import-worker editor-play-child-fixture
    cargo test --locked -p acacia-acceptance --no-default-features --features acacia-graph,acacia-behavior,acacia-animation2d,acacia-animation3d,import-worker-fixtures --test integration package_windows::behavior_inspection::a_running_session_answers_for_the_authored_parallel_graph -- --ignored --exact --test-threads=1

# Sprite behavior workflow in a running CoreCLR Play session
[private, group("coreclr")]
[metadata("id=coreclr.sprite-milestone", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,acacia-acceptance-bin", "kind=libtest", "needs=dotnet")]
[metadata("packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=play-child,editor-dotnet,import-worker")]
coreclr-sprite-milestone: coreclr-engine-build coreclr-fixture-import-worker editor-play-child-fixture editor-managed-declarations
    cargo test --locked -p acacia-acceptance --no-default-features --features acacia-graph,acacia-behavior,acacia-animation2d,acacia-animation3d,import-worker-fixtures --test integration package_windows::sprite_milestone::play::an_authored_machine_plays_a_sprite_clip_in_the_child_and_is_kept_across_a_reopen -- --ignored --exact --test-threads=1

# CoreCLR input injection
[private, group("coreclr")]
[metadata("id=coreclr.input-injection", "timeout=300", "host=dev-only-host", "resource=dotnet-output,acacia-acceptance-bin", "kind=libtest", "needs=dotnet")]
[metadata("packages=every")]
[metadata("fixtures=import-worker")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
coreclr-input-injection: coreclr-engine-build coreclr-fixture-import-worker
    cargo test --locked -p acacia-acceptance --no-default-features --features acacia-editor,acacia-input,acacia-rendering3d,acacia-window --test integration managed_play::input_injection::injected_keys_reach_a_script_via_the_keyboard_api -- --ignored --exact --test-threads=1

# CoreCLR reload preserves native field state
[private, group("coreclr")]
[metadata("id=coreclr.hot-reload-state", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
coreclr-hot-reload-state:
    cargo test -p acacia-script-cs --features dotnet,dimension-3d --test script_lifecycle hot_reload_preserves_state_and_applies_new_speed --locked -- --exact

# CoreCLR managed ABI handshake
[private, group("coreclr")]
[metadata("id=coreclr.managed-abi-handshake", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
coreclr-managed-abi-handshake:
    cargo test -p acacia-script-cs --features dotnet --test script_lifecycle built_editor_engine_reports_the_editor_managed_abi_handshake --locked -- --exact

# CoreCLR runtime API probe compile
[private, group("dogfood-runtime")]
[metadata("id=coreclr.runtime-api-probe-compile", "timeout=1470", "host=dev-only-host", "resource=dotnet-output,acacia-acceptance-bin")]
[metadata("packages=every")]
coreclr-runtime-api-probe-compile:
    cargo test --locked -p acacia-acceptance --no-default-features --features acacia-editor,acacia-input,acacia-rendering3d,acacia-window --test integration --no-run

# CoreCLR runtime API probe
[private, group("dogfood-runtime")]
[metadata("id=coreclr.runtime-api-probe", "timeout=300", "host=dev-only-host", "resource=dotnet-output,acacia-acceptance-bin", "kind=libtest", "needs=dotnet")]
[metadata("packages=every")]
[metadata("fixtures=import-worker")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
coreclr-runtime-api-probe: coreclr-engine-build coreclr-fixture-import-worker
    cargo test --locked -p acacia-acceptance --no-default-features --features acacia-editor,acacia-input,acacia-rendering3d,acacia-window --test integration managed_play::runtime_api_probe::runtime_window_input_and_asset_server_apis -- --ignored --exact --test-threads=1

# managed static discovery, gameplay conformance, and shipping exclusion
[private, group("test-framework")]
[metadata("id=coreclr.project-tests-managed", "timeout=7200", "host=dev-only-host", "resource=dotnet-output,project-play-build", "kind=libtest", "needs=dotnet", "packages=acacia-input")]
[env("CARGO_INCREMENTAL", "0")]
coreclr-project-tests-managed:
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting,acacia-input --test integration -- managed_project:: --ignored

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

# managed CoreCLR audio parity with the native acceptance probes
[private, group("test-framework")]
[metadata("id=coreclr.project-tests-audio-managed", "timeout=7200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet", "packages=every")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
coreclr-project-tests-audio-managed: import-fixture-worker
    cargo test --locked -p acacia-test-runner --features build --test integration audio_project::managed::managed_offline_audio_matches_native_signals_clocks_recordings_and_cleanup -- --ignored --exact

# managed timeline audio through the engine's own TimelinePlayer and the real binder
[private, group("test-framework")]
[metadata("id=coreclr.project-tests-audio-timeline", "timeout=7200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet", "packages=every")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
coreclr-project-tests-audio-timeline: import-fixture-worker
    cargo test --locked -p acacia-test-runner --features build --test integration audio_project::managed::managed_timeline_audio_renders_through_the_real_binder -- --ignored --exact
