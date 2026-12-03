# compiled Play child fixture
[private, group("fast"), group("editor")]
[metadata("id=editor.play-child-fixture", "timeout=1200", "host=dev-only-host", "resource=acacia-dev-test-bin")]
editor-play-child-fixture:
    rm -f target/acacia-dev/play-child-fixture/debug/acacia-play-child
    cargo run -p acacia-dev-fixtures --locked -- fixture play-child

# compiled Play child on a controlled clock
[private, group("gpu"), group("gpu-runtime")]
[metadata("id=editor.controlled-play-child-fixture", "timeout=1200", "host=dev-only-host")]
editor-controlled-play-child-fixture:
    rm -f target/acacia-dev/controlled-play-child-fixture/debug/examples/controlled-play-child
    cargo run -p acacia-dev-fixtures --locked -- fixture controlled-play-child

# Project Rust script build, rebuild, and selection
[private, group("fast")]
[metadata("id=editor.project-play", "timeout=3600", "host=dev-only-host", "resource=project-play-build,acacia-play-child-bin", "kind=libtest")]
editor-project-play:
    cargo test -p acacia-play-child --no-default-features --features play-backend --test integration multiple_scripts_rebuild_and_project_switch_run_the_selected_code --locked -- --ignored --exact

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
    dotnet build dotnet/Acacia/Editor/Acacia.Editor.csproj --nologo --artifacts-path target/acacia-dev/editor-declarations -p:AcaciaEditor=true
    .config/just/require-produced target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Editor.dll target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Engine.dll target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug/Acacia.Editor.runtimeconfig.json target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll

# editor CLI session tests
[private, group("fast"), group("editor")]
[metadata("id=editor.cli-session", "timeout=1200", "host=dev-only-host", "kind=libtest", "packages=every")]
[metadata("fixtures=import-worker,play-child")]
editor-cli-session: import-fixture-worker editor-play-child-fixture
    cargo test -p acacia-editor-cli --features import-worker-fixtures --lib --locked

# Native and managed declaration rebuild completion
[private, group("editor")]
[metadata("id=editor.declaration-reload", "timeout=3600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest", "needs=dotnet")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker,play-child,editor-dotnet")]
editor-declaration-reload: import-fixture-worker editor-play-child-fixture editor-managed-declarations
    env -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --lib --features import-worker-fixtures builds::tests::declaration_reload:: -- --ignored

# editor workflow tests
[private, group("editor")]
[metadata("id=editor.workflows", "timeout=720", "host=dev-only-host", "resource=acacia-acceptance-bin", "kind=libtest", "packages=acacia-editor,acacia-rendering3d")]
[metadata("fixtures=import-worker")]
editor-workflows: import-fixture-worker
    cargo test -p acacia-acceptance --no-default-features --features import-worker-fixtures,acacia-rendering3d --test integration --locked -- editor_workflows::

# one session authoring, playing and shipping audio in the real editor
[private, group("editor")]
[metadata("id=editor.audio-qualification", "timeout=1800", "host=dev-only-host", "kind=libtest")]
[metadata("packages=acacia-graph")]
[metadata("fixtures=import-worker")]
editor-audio-qualification: import-fixture-worker
    cargo test -p acacia-audio-workspace-editor --features graph --test integration audio_authoring::audio_qualification --locked

# the editor's live audio client joined to the real Play child
[private, group("editor")]
[metadata("id=editor.audio-live-play", "timeout=1800", "host=dev-only-host", "kind=libtest")]
[metadata("fixtures=play-child")]
editor-audio-live-play: editor-play-child-fixture
    cargo test -p acacia-audio-session-editor --test integration live_play_child::a_live_edit_reaches_the_audio_of_a_real_play_child --locked -- --ignored --exact

# editor UX snapshot tests
[private, group("editor")]
[metadata("id=editor.ux-snapshots", "timeout=600", "host=dev-only-host", "resource=acacia-acceptance-bin", "kind=libtest", "packages=acacia-editor,acacia-rendering3d")]
[metadata("fixtures=import-worker")]
editor-ux-snapshots: import-fixture-worker
    cargo test -p acacia-acceptance --no-default-features --features import-worker-fixtures,acacia-rendering3d --test integration --locked -- editor_ux_snapshots::

# native script live field edits during Play
[private, group("editor")]
[metadata("id=editor.native-live-fields", "timeout=1200", "host=dev-only-host", "kind=libtest")]
editor-native-live-fields:
    cargo test -p acacia-editor-runtime --features native-play --test native_live_fields --locked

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

# project test authoring sessions and production routes
[private, group("test-framework")]
[metadata("id=editor.project-tests-authoring", "timeout=1800", "host=dev-only-host", "kind=libtest")]
[metadata("fixtures=import-worker")]
editor-project-tests-authoring: import-fixture-worker
    cargo test --locked -p acacia-editor-runtime --features project-tests,import-worker-fixtures --lib testing::editor::tests

# native project test isolation and gameplay conformance
[private, group("test-framework")]
[metadata("id=editor.project-tests-native", "timeout=7200", "host=dev-only-host", "resource=project-play-build", "kind=libtest", "packages=acacia-input")]
[env("CARGO_INCREMENTAL", "0")]
editor-project-tests-native:
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting-rs,acacia-input --test integration -- native_project:: --ignored

# native audio project output, clock, recording and cleanup probes
[private, group("test-framework")]
[metadata("id=editor.project-tests-audio-native", "timeout=7200", "host=dev-only-host", "resource=project-play-build", "kind=libtest", "packages=acacia-audio,acacia-rendering")]
[env("CARGO_INCREMENTAL", "0")]
editor-project-tests-audio-native:
    cargo test --locked -p acacia-test-runner --no-default-features --features build,scripting-rs,acacia-audio,acacia-rendering --test integration audio_project::native_offline_audio_preserves_signals_clocks_recordings_and_cleanup -- --ignored --exact

# Test the Rust editor scripting API with every feature.
[private, group("fast")]
[metadata("id=fast.editor-rs-tests", "timeout=900", "host=dev-only-host", "kind=libtest", "packages=acacia-graph")]
fast-editor-rs-tests:
    cargo test --locked -p acacia-editor-rs --all-features --no-fail-fast
