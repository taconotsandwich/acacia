# CoreCLR input injection compile
[private]
[group("input"), group("coreclr"), group("dev-only-host")]
[metadata("id=coreclr.input-injection-compile", "timeout=1200", "host=dev-only-host", "resource=dotnet-output")]
coreclr-input-injection-compile:
    cargo test -p acacia-editor-runtime --test input_injection --no-run --locked

# CoreCLR sibling import worker fixture
[private]
[group("coreclr"), group("dogfood-runtime"), group("dev-only-host")]
[metadata("id=coreclr.fixture-import-worker", "timeout=1200", "host=dev-only-host", "resource=dotnet-output")]
coreclr-fixture-import-worker: import-fixture-worker
    cargo run -p acacia-dev-fixtures --locked -- coreclr-import-fixture target/acacia-dev/import-fixture-worker/debug/acacia-import-worker

# editor Acacia.Engine build for the CoreCLR rows
[private]
[group("coreclr"), group("dogfood-runtime"), group("dev-only-host")]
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
[private]
[group("coreclr"), group("dev-only-host")]
[metadata("id=coreclr.scripted-play-compile", "timeout=1650", "host=dev-only-host", "resource=dotnet-output")]
coreclr-scripted-play-compile:
    cargo test -p acacia-editor-runtime --test scripted_play --no-run --locked

# CoreCLR scripted play
[private]
[group("coreclr"), group("dev-only-host")]
[metadata("id=coreclr.scripted-play", "timeout=300", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
coreclr-scripted-play: coreclr-engine-build coreclr-fixture-import-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --test scripted_play coreclr_script_executes_and_mutates_transform --locked -- --ignored --exact

# CoreCLR and linked Rust scripts in one project child
[private]
[group("coreclr"), group("dev-only-host")]
[metadata("id=coreclr.mixed-scripted-play", "timeout=3600", "host=dev-only-host", "resource=dotnet-output,project-play-build,acacia-play-child-bin", "kind=libtest", "needs=dotnet")]
coreclr-mixed-scripted-play: coreclr-engine-build coreclr-fixture-import-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-play-child --test integration managed_and_native_scripts_run_in_one_session --locked -- --ignored --exact

# An imported character's blend, behavior and interrupted montage, inspected in CoreCLR Play
[private]
[group("coreclr"), group("dev-only-host")]
[metadata("id=coreclr.skeletal-milestone", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu", "kind=libtest", "needs=dotnet")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/play-child-fixture/debug/acacia-play-child")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
coreclr-skeletal-milestone: coreclr-engine-build coreclr-fixture-import-worker editor-play-child-fixture
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::skeletal_milestone_tests::an_imported_character_blends_runs_its_behavior_and_shows_an_interrupted_montage --locked -- --ignored --exact --test-threads=1

# Behavior inspection in a running CoreCLR Play session
[private]
[group("behavior"), group("coreclr"), group("dev-only-host")]
[metadata("id=coreclr.behavior-inspection", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu", "kind=libtest", "needs=dotnet")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/play-child-fixture/debug/acacia-play-child")]
coreclr-behavior-inspection: coreclr-engine-build coreclr-fixture-import-worker editor-play-child-fixture
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::behavior_inspection_tests::a_running_session_answers_for_the_authored_parallel_graph --locked -- --ignored --exact --test-threads=1

# Sprite behavior workflow in a running CoreCLR Play session
[private]
[group("coreclr"), group("dev-only-host")]
[metadata("id=coreclr.sprite-milestone", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu", "kind=libtest", "needs=dotnet")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/play-child-fixture/debug/acacia-play-child")]
[env("ACACIA_EDITOR_DOTNET_DIR", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug")]
coreclr-sprite-milestone: coreclr-engine-build coreclr-fixture-import-worker editor-play-child-fixture editor-managed-declarations
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::sprite_milestone_tests::play::an_authored_machine_plays_a_sprite_clip_in_the_child_and_is_kept_across_a_reopen --locked -- --ignored --exact --test-threads=1

# CoreCLR input injection
[private]
[group("coreclr"), group("dev-only-host")]
[metadata("id=coreclr.input-injection", "timeout=300", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
coreclr-input-injection: coreclr-engine-build coreclr-fixture-import-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --test input_injection injected_keys_reach_a_script_via_the_keyboard_api --locked -- --ignored --exact

# CoreCLR reload preserves native field state
[private]
[group("coreclr"), group("dev-only-host")]
[metadata("id=coreclr.hot-reload-state", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
coreclr-hot-reload-state:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-script-cs --features dotnet,dimension-3d --test script_lifecycle hot_reload_preserves_state_and_applies_new_speed --locked -- --exact

# CoreCLR managed ABI handshake
[private]
[group("coreclr"), group("dev-only-host")]
[metadata("id=coreclr.managed-abi-handshake", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
coreclr-managed-abi-handshake:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-script-cs --features dotnet --test script_lifecycle built_editor_engine_reports_the_editor_managed_abi_handshake --locked -- --exact

# CoreCLR runtime API probe compile
[private]
[group("dogfood-runtime"), group("dev-only-host")]
[metadata("id=coreclr.runtime-api-probe-compile", "timeout=1470", "host=dev-only-host", "resource=dotnet-output")]
coreclr-runtime-api-probe-compile:
    cargo test -p acacia-editor-runtime --test runtime_api_probe --no-run --locked

# CoreCLR runtime API probe
[private]
[group("dogfood-runtime"), group("dev-only-host")]
[metadata("id=coreclr.runtime-api-probe", "timeout=300", "host=dev-only-host", "resource=dotnet-output", "kind=libtest", "needs=dotnet")]
[env("ACACIA_VERIFY_STRICT_CORECLR", "1")]
coreclr-runtime-api-probe: coreclr-engine-build coreclr-fixture-import-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --test runtime_api_probe runtime_window_input_and_asset_server_apis --locked -- --ignored --exact

# managed static discovery, gameplay conformance, and shipping exclusion
[private]
[group("test-framework"), group("dev-only-host")]
[metadata("id=coreclr.project-tests-managed", "timeout=7200", "host=dev-only-host", "resource=dotnet-output,project-play-build", "kind=libtest", "needs=dotnet")]
[env("CARGO_INCREMENTAL", "0")]
coreclr-project-tests-managed:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration -- managed_project:: --ignored

# managed authoring routes and rejected startup cleanup
[private]
[group("test-framework"), group("dev-only-host")]
[metadata("id=coreclr.project-tests-managed-editor", "timeout=7200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
coreclr-project-tests-managed-editor:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration -- managed_editor_project:: --ignored

# managed CoreCLR audio parity with the native acceptance probes
[private]
[group("test-framework"), group("dev-only-host")]
[metadata("id=coreclr.project-tests-audio-managed", "timeout=7200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
coreclr-project-tests-audio-managed:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration audio_project::managed::managed_offline_audio_matches_native_signals_clocks_recordings_and_cleanup -- --ignored --exact

# managed timeline audio through the engine's own TimelinePlayer and the real binder
[private]
[group("test-framework"), group("dev-only-host")]
[metadata("id=coreclr.project-tests-audio-timeline", "timeout=7200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet")]
[env("CARGO_INCREMENTAL", "0")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
coreclr-project-tests-audio-timeline:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration audio_project::managed::managed_timeline_audio_renders_through_the_real_binder -- --ignored --exact
