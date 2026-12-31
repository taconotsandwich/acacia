# compiled Play child fixture
[private, group("fast"), group("editor")]
[metadata("id=editor.play-child-fixture", "timeout=1200", "host=dev-only-host", "resource=acacia-dev-test-bin")]
editor-play-child-fixture:
    rm -f target/acacia-dev/play-child-fixture/debug/acacia-play-child
    cargo run -p acacia-dev-fixtures --locked -- fixture play-child

# Project script build, rebuild, and selection, and a server beside its client
[private, group("fast")]
[metadata("id=editor.project-play", "timeout=3600", "host=dev-only-host", "resource=dotnet-output,project-play-build,acacia-play-child-bin", "kind=libtest", "needs=dotnet")]
editor-project-play:
    cargo test -p acacia-play-child --no-default-features --features play-backend,gamepad,input-maps,node-references,presentation --test integration --locked -- --ignored --exact --test-threads=1 multiple_scripts_rebuild_and_project_switch_run_the_selected_code server_plan::a_plan_plays_a_server_beside_its_client

# Play image engine units reused by a second project's cold build
[private, group("editor")]
[metadata("id=editor.play-image-reuse", "timeout=3600", "host=dev-only-host", "resource=project-play-build", "kind=libtest")]
editor-play-image-reuse:
    cargo test -p acacia-project --lib native_plugins::play_image::shared_build_tests::reuse::a_second_project_compiles_no_engine_units --locked -- --ignored --exact --nocapture

# managed editor declaration fixture
[private, group("fast"), group("editor")]
[metadata("id=editor.managed-declarations", "timeout=600", "host=dev-only-host", "resource=dotnet-output", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
editor-managed-declarations:
    rm -f target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Editor.dll target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Engine.dll target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Editor.runtimeconfig.json target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll
    env -u AcaciaEnginePackageDefines -u AcaciaDotnetOutputRoot dotnet build dotnet/Acacia/Editor/Acacia.Editor.csproj --nologo --artifacts-path target/acacia-dev/editor-declarations -p:AcaciaEditor=true
    .config/just/require-produced target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Editor.dll target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Engine.dll target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Editor.runtimeconfig.json target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll

# editor CLI session tests
[private, group("fast"), group("editor")]
[metadata("id=editor.cli-session", "timeout=1200", "host=dev-only-host", "kind=libtest", "packages=every")]
[metadata("fixtures=import-worker,play-child")]
editor-cli-session: import-fixture-worker editor-play-child-fixture
    cargo test -p acacia-editor-cli --features import-worker-fixtures --lib --locked

# A file written during Play reaching the running game, whose Play child needs the UI package
[private, group("editor")]
[metadata("id=editor.host-play-imports", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-hardware", "resource=gpu", "kind=libtest", "profile=full")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
[metadata("fixtures=import-worker,play-child")]
editor-host-play-imports: import-fixture-worker editor-play-child-fixture
    cargo test -p acacia-editor-host --features import-worker-fixtures,test-support --test integration --locked

# Native and managed declaration rebuild completion
[private, group("editor")]
[metadata("id=editor.declaration-reload", "timeout=3600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker,play-child,editor-dotnet")]
editor-declaration-reload: import-fixture-worker editor-play-child-fixture editor-managed-declarations
    env -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --lib --features import-worker-fixtures builds::tests::declaration_reload:: -- --ignored

# one session authoring, playing and shipping audio in the real editor
[private, group("editor")]
[metadata("id=editor.audio-qualification", "timeout=1800", "host=dev-only-host", "kind=libtest")]
[metadata("packages=every")]
[metadata("fixtures=import-worker")]
editor-audio-qualification: import-fixture-worker
    cargo test -p acacia-editor-app --no-default-features --features audio-editor-tests,audio-editor-graph-tests --test audio_editor audio_authoring::audio_qualification --locked

# the editor's live audio client joined to the real Play child
[private, group("editor")]
[metadata("id=editor.audio-live-play", "timeout=1800", "host=dev-only-host", "kind=libtest", "play-packages=acacia-audio")]
[metadata("fixtures=play-child")]
editor-audio-live-play: editor-play-child-fixture
    cargo test -p acacia-audio-session-editor --test integration live_play_child::a_live_edit_reaches_the_audio_of_a_real_play_child --locked -- --ignored --exact

# the plans of networking, whose games connect to each other in real Play children
[private, group("editor")]
[metadata("id=editor.networking-live-play", "timeout=3600", "host=dev-only-host", "resource=dotnet-output,project-play-build", "kind=libtest", "needs=dotnet", "packages=acacia-networking")]
editor-networking-live-play:
    cargo test -p acacia-net-editor --features host --test integration live_play::the_plans_of_networking_connect_their_games --locked -- --ignored --exact --test-threads=1

# native script live field edits during Play
[private, group("editor")]
[metadata("id=editor.native-live-fields", "timeout=1200", "host=dev-only-host", "kind=libtest")]
editor-native-live-fields:
    cargo test -p acacia-editor-runtime --features native-play,presentation --test native_live_fields --locked

# project fixture preparation before gameplay entry
[private, group("test-framework")]
[metadata("id=editor.project-tests-enter-hooks", "timeout=1800", "host=dev-only-host", "kind=libtest")]
editor-project-tests-enter-hooks:
    cargo test --locked -p acacia-editor-runtime --features project-tests,import-worker-fixtures --lib tests::enter_hooks

# project test console evidence and startup diagnostics
[private, group("test-framework")]
[metadata("id=editor.project-tests-logs", "timeout=1800", "host=dev-only-host", "kind=libtest")]
editor-project-tests-logs:
    cargo test --locked -p acacia-editor-runtime --features project-tests,import-worker-fixtures --lib tests::logs

# native plugin loading, replay and script manifests with built fixture plugins
[private, group("test-framework")]
[metadata("id=editor.project-tests-native-plugins", "timeout=1800", "host=dev-only-host", "kind=libtest")]
editor-project-tests-native-plugins:
    cargo test --locked -p acacia-editor-runtime --features project-tests,import-worker-fixtures --lib tests::native_plugins

# project test authoring sessions and production routes
[private, group("test-framework")]
[metadata("id=editor.project-tests-authoring", "timeout=1800", "host=dev-only-host", "kind=libtest")]
[metadata("fixtures=import-worker")]
editor-project-tests-authoring: import-fixture-worker
    cargo test --locked -p acacia-editor-runtime --features editor-project-tests,import-worker-fixtures --lib testing::editor::tests

# native project test isolation, gameplay conformance and the games a test starts beside its own
[private, group("test-framework")]
[metadata("id=editor.project-tests-native", "timeout=7200", "host=dev-only-host", "resource=project-play-build", "kind=libtest", "packages=acacia-input")]
[env("CARGO_INCREMENTAL", "0")]
[metadata("fixtures=import-worker")]
editor-project-tests-native: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting-rs,acacia-input,acacia-networking --test integration -- native_project:: --ignored

# native audio project output, clock, recording and cleanup probes
[private, group("test-framework")]
[metadata("id=editor.project-tests-audio-native", "timeout=7200", "host=dev-only-host", "resource=project-play-build", "kind=libtest", "packages=acacia-audio,acacia-rendering")]
[env("CARGO_INCREMENTAL", "0")]
[metadata("fixtures=import-worker")]
editor-project-tests-audio-native: import-fixture-worker
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting-rs,acacia-audio,acacia-rendering --test integration audio_project::native_offline_audio_preserves_signals_clocks_recordings_and_cleanup -- --ignored --exact

# Test the Rust editor scripting API with every feature.
[private, group("fast")]
[metadata("id=fast.editor-rs-tests", "timeout=900", "host=dev-only-host", "kind=libtest", "packages=acacia-graph")]
fast-editor-rs-tests:
    cargo test --locked -p acacia-editor-rs --all-features --no-fail-fast

# Editor host UX snapshots and editor workflow contracts
[private, group("editor")]
[metadata("id=editor.integration-ux-snapshots", "timeout=1200", "host=dev-only-host", "kind=libtest", "packages=every")]
[metadata("fixtures=import-worker")]
editor-integration-ux-snapshots: import-fixture-worker
    cargo test --locked -p acacia-editor-integration --features import-worker-fixtures,acacia-rendering3d --test integration -- editor_ux_snapshots:: editor_workflows::

# UI document UX snapshots on the editor host
[private, group("editor")]
[metadata("id=editor.integration-ui-ux-snapshots", "timeout=1200", "host=dev-only-host", "kind=libtest", "packages=every")]
[metadata("fixtures=import-worker")]
editor-integration-ui-ux-snapshots: import-fixture-worker
    cargo test --locked -p acacia-editor-integration --features import-worker-fixtures,acacia-ui,acacia-rendering3d --test integration -- ui_ux_snapshots::

# Cross-package runtime inspection sessions and the animation inspector
[private, group("editor")]
[metadata("id=editor.integration-inspection", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
editor-integration-inspection: import-fixture-worker
    cargo test --locked -p acacia-editor-integration --features acacia-editor,acacia-behavior,acacia-graph,acacia-ui,import-worker-fixtures,acacia-animation2d,acacia-animation3d,inspection-test-support,acacia-physics2d,acacia-physics3d,acacia-audio,acacia-networking --test integration -- inspection:: --skip package_windows::animation_inspection::play:: --skip inspection::animation_sessions::a_compiled_play_child_says_what_its_animators_are_doing --skip inspection::ui_sessions::runtime_and_ipc_play_child_ui_inspection_share_full_transport_parity

# Inspection sessions of the real Play child
[private, group("editor")]
[metadata("id=editor.integration-inspection-play", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every", "play-packages=acacia-animation2d,acacia-animation3d,acacia-ui")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker,play-child")]
editor-integration-inspection-play: import-fixture-worker editor-play-child-fixture
    cargo test --locked -p acacia-editor-integration --features acacia-editor,acacia-behavior,acacia-graph,acacia-ui,import-worker-fixtures,acacia-animation2d,acacia-animation3d,inspection-test-support,acacia-physics2d,acacia-physics3d,acacia-audio,acacia-networking --test integration -- --exact inspection::animation_sessions::a_compiled_play_child_says_what_its_animators_are_doing inspection::ui_sessions::runtime_and_ipc_play_child_ui_inspection_share_full_transport_parity

# Graph panel 3D animation authoring and Animation panel preview tests
[private, group("editor")]
[metadata("id=editor.integration-graph-animation3d", "timeout=1200", "host=dev-only-host", "kind=libtest", "packages=every")]
[metadata("fixtures=import-worker")]
editor-integration-graph-animation3d: import-fixture-worker
    cargo test --locked -p acacia-editor-integration --features editor-shell,acacia-graph,acacia-animation2d,acacia-animation3d --test integration -- graph_animation3d::

# Linked package editor windows, milestones, and inspection schemas
[private, group("editor")]
[metadata("id=editor.integration-package-windows", "timeout=1200", "host=dev-only-host", "kind=libtest", "packages=every")]
[metadata("fixtures=import-worker")]
editor-integration-package-windows: import-fixture-worker
    cargo test --locked -p acacia-editor-integration --features import-worker-fixtures,acacia-graph,acacia-behavior,acacia-animation2d,acacia-animation3d,acacia-rendering3d,inspection-test-support --test integration -- package_windows:: --skip animation_inspection::play::

# Timeline selection exclusion and scrub preview rules alongside 3D clips
[private, group("editor")]
[metadata("id=editor.integration-timeline-animation3d", "timeout=1200", "host=dev-only-host", "kind=libtest", "packages=every")]
[metadata("fixtures=import-worker")]
editor-integration-timeline-animation3d: import-fixture-worker
    cargo test --locked -p acacia-editor-integration --features import-worker-fixtures,acacia-timeline,acacia-animation3d --test integration -- timeline_animation3d::
