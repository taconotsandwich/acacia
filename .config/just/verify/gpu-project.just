# viewport capture freshness and failed readback rejection
[private, group("test-framework"), group("gpu")]
[metadata("id=gpu.project-tests-viewport-capture", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-project-tests-viewport-capture:
    cargo test --locked -p acacia-rendering-editor --no-default-features --features host,test-support,test-control --lib viewport::test_support::capture

# UI composition, text, and atlas pixel contracts
[private, group("gpu")]
[metadata("id=gpu.ui-pixels", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ui-pixels:
    cargo test -p acacia-ui-shader-aot --test integration --locked -- ui_pixels::

# UI isolated layer render graph contracts
[private, group("gpu")]
[metadata("id=gpu.ui-layer-graph", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ui-layer-graph:
    cargo test -p acacia-ui-paint --features shader-authoring --test integration --locked -- layer_graph::

# UI view slot upload cache contract
[private, group("gpu")]
[metadata("id=gpu.ui-view-slots", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ui-view-slots:
    cargo test -p acacia-ui-paint --lib gpu_buffers::tests:: --locked --

# window frame capture GPU readback contracts
[private, group("gpu")]
[metadata("id=gpu.window-frame-capture", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-window-frame-capture:
    cargo test -p acacia-winit --features frame-capture --lib capture::tests:: --locked --

# scripting FFI images shown in UI elements
[private, group("gpu")]
[metadata("id=gpu.ui-scripting-ffi-images", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ui-scripting-ffi-images:
    cargo test -p acacia-ui --test integration --locked -- scripting_ffi::render_texture::

# shell viewport model tests
[private, group("gpu"), group("gpu-shell")]
[metadata("id=gpu.shell-viewport-model", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-shell-viewport-model:
    cargo test -p acacia-editor-app --no-default-features --lib --test integration --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui --locked --no-fail-fast -- --skip reload_world_preserves_editor_camera --skip reload_world_does_not_accumulate_entities --skip play_overlay::resize_changes_readback_dimensions --skip play_overlay::execute_command_runs_builtins_on_preview_world

# Check shared-texture and idle/new-frame Play presentation with import fixtures.
[private, group("gpu")]
[metadata("id=gpu.host-play-cpu", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
gpu-host-play-cpu: import-fixture-worker
    cargo test -p acacia-rendering-editor --no-default-features --features host,test-support,test-control,import-worker-fixtures --lib --locked -- --skip viewport::test_support::capture --skip tests::render_errors:: --skip render_tick_gpu_tests::game_view_sizes_resize_the_compiled_child_and_scale_keeps_its_present_target --nocapture

# Game View sizes the real Play child presents
[private, group("gpu")]
[metadata("id=gpu.host-play-child", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "play-packages=acacia-rendering,acacia-window")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker,play-child")]
gpu-host-play-child: import-fixture-worker editor-play-child-fixture
    cargo test -p acacia-rendering-editor --no-default-features --features host,test-support,test-control,import-worker-fixtures --lib --locked -- --exact render_tick_gpu_tests::game_view_sizes_resize_the_compiled_child_and_scale_keeps_its_present_target --nocapture

# editor UI frame cost harness on an offscreen target
[private, group("gpu")]
[metadata("id=gpu.editor-perf", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-editor-perf:
    cargo test --locked -p acacia-editor-app --no-default-features --features editor-package-acacia-editor,import-worker-fixtures --test editor_perf

# Check runtime Camera2D render jobs.
[private, group("gpu")]
[metadata("id=gpu.runtime-camera2d-jobs", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-rendering2d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-camera2d-jobs:
    cargo test --locked -p acacia-runtime --lib --no-default-features --features acacia-rendering2d -- tests::render2d::runtime_2d_render_pipeline_draws_every_camera2d --exact

# compiled Acacia CLI fixture for project frame capture comparisons
[private, group("gpu")]
[metadata("id=gpu.acacia-cli-fixture", "timeout=1800", "host=dev-only-host")]
gpu-acacia-cli-fixture:
    cargo run -p acacia-dev-fixtures --locked -- fixture acacia-cli

# Player-vs-Play package and dimension descriptor parity across all engine packages
[private, group("gpu")]
[metadata("id=gpu.integration-package-parity", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-integration-package-parity:
    cargo test --locked -p acacia-editor-integration --features package-parity,acacia-core,acacia-script-cs,acacia-script-host,acacia-editor,acacia-input,acacia-rendering,acacia-compute,acacia-window,acacia-rendering2d,acacia-animation2d,acacia-tilemap,acacia-lighting2d,acacia-post,acacia-rendering3d,acacia-import-gltf,acacia-import-fbx,acacia-import-obj,acacia-terrain2d,acacia-terrain3d,acacia-tilemap3d,acacia-ui,acacia-audio,acacia-graph,acacia-video,acacia-physics,acacia-physics2d,acacia-physics3d,acacia-cloth,acacia-environment3d,acacia-animation3d,acacia-timeline,acacia-tweening,acacia-cameras,acacia-navigation,acacia-navigation2d,acacia-navigation3d,acacia-networking,acacia-http,acacia-http-server,acacia-persistence,acacia-behavior,acacia-collections,acacia-particles2d,acacia-particles3d,acacia-water,acacia-platform-build,acacia-platform-macos,acacia-platform-bare,acacia-platform-steamos,acacia-platform-fedora,acacia-platform-ubuntu,acacia-platform-windows,acacia-platform-linux,acacia-platform-android,acacia-platform-ios,acacia-platform-ios-sim,acacia-platform-web --test integration -- package_parity::

# Built player vs Game View frame capture parity
[private, group("gpu")]
[metadata("id=gpu.integration-project-frames", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,project-play-build", "kind=libtest", "packages=every", "play-packages=acacia-rendering2d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_PROJECT_FRAMES_CLI", justfile_directory() / "target/acacia-dev/acceptance-cli/debug/acacia")]
[metadata("fixtures=import-worker,play-child")]
gpu-integration-project-frames: gpu-acacia-cli-fixture import-fixture-worker editor-play-child-fixture
    cargo test --locked -p acacia-editor-integration --features package-parity,acacia-core,acacia-script-cs,acacia-script-host,acacia-editor,acacia-input,acacia-rendering,acacia-compute,acacia-window,acacia-rendering2d,acacia-animation2d,acacia-tilemap,acacia-lighting2d,acacia-post,acacia-rendering3d,acacia-import-gltf,acacia-import-fbx,acacia-import-obj,acacia-terrain2d,acacia-terrain3d,acacia-tilemap3d,acacia-ui,acacia-audio,acacia-graph,acacia-video,acacia-physics,acacia-physics2d,acacia-physics3d,acacia-cloth,acacia-environment3d,acacia-animation3d,acacia-timeline,acacia-tweening,acacia-cameras,acacia-navigation,acacia-navigation2d,acacia-navigation3d,acacia-networking,acacia-http,acacia-http-server,acacia-persistence,acacia-behavior,acacia-collections,acacia-particles2d,acacia-particles3d,acacia-water,acacia-platform-build,acacia-platform-macos,acacia-platform-bare,acacia-platform-steamos,acacia-platform-fedora,acacia-platform-ubuntu,acacia-platform-windows,acacia-platform-linux,acacia-platform-android,acacia-platform-ios,acacia-platform-ios-sim,acacia-platform-web --test integration -- project_frames::

# Offscreen Game View, camera effects, sky, water, readiness, and parity frames
[private, group("gpu")]
[metadata("id=gpu.integration-render-frame", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every", "profile=full")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=play-child")]
gpu-integration-render-frame: editor-play-child-fixture
    cargo test --locked -p acacia-editor-integration --features package-parity,acacia-rendering2d,acacia-rendering3d,acacia-animation3d,acacia-environment3d,acacia-water --test integration -- render_frame::

# Offscreen rendered geometry, activity layers, and FBX import frames
[private, group("gpu")]
[metadata("id=gpu.integration-rendered-geometry", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-integration-rendered-geometry:
    cargo test --locked -p acacia-editor-integration --features package-parity,acacia-rendering3d,acacia-import-fbx,acacia-animation3d --test integration -- rendered_geometry::

# Offscreen project test capture with Rust scripting and adapter policy override
[private, group("gpu")]
[metadata("id=gpu.integration-runtime-capture", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-integration-runtime-capture:
    cargo test --locked -p acacia-editor-integration --features project-tests,acacia-rendering3d --test integration -- runtime_capture::

# Animation panel 3D clip pose and IK asset preview rendering
[private, group("gpu")]
[metadata("id=gpu.integration-animation3d-rendering3d", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
gpu-integration-animation3d-rendering3d: import-fixture-worker
    cargo test --locked -p acacia-editor-integration --features editor-shell,acacia-graph,acacia-animation2d,acacia-animation3d,acacia-rendering3d --test integration -- animation3d_rendering3d::

# Animation inspector Play-child session over linked GPU
[private, group("gpu")]
[metadata("id=gpu.integration-package-windows-play", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every", "play-packages=acacia-animation2d,acacia-animation3d,acacia-graph,acacia-import-gltf")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker,play-child")]
gpu-integration-package-windows-play: import-fixture-worker editor-play-child-fixture
    cargo test --locked -p acacia-editor-integration --features import-worker-fixtures,acacia-graph,acacia-animation2d,acacia-animation3d,inspection-test-support --test integration -- package_windows::animation_inspection::play:: --test-threads=1

# compute FFI GPU readback contracts
[private, group("gpu")]
[metadata("id=gpu.compute-ffi-readback", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-compute-ffi-readback:
    cargo test -p acacia-compute-ffi --test integration --locked -- readback:: --nocapture

# rendering FFI GPU readback and texture upload contracts
[private, group("gpu")]
[metadata("id=gpu.rendering-ffi-readback", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-rendering-ffi-readback:
    cargo test -p acacia-rendering-ffi --test integration --locked -- readback:: --nocapture

# Check runtime frame presentation.
[private, group("gpu"), group("gpu-runtime")]
[metadata("id=gpu.runtime-present", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-present:
    cargo test -p acacia-rendering-editor --no-default-features --features runtime --test integration --locked -- runtime_present:: --nocapture

# Play of imported UI documents.
[private, group("gpu"), group("gpu-runtime")]
[metadata("id=gpu.runtime-ui", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-ui:
    cargo test -p acacia-ui-editor --no-default-features --features host,runtime --test integration --locked -- runtime_ui:: --nocapture

# editor environment3d World View GPU contracts
[private, group("gpu")]
[metadata("id=gpu.environment3d-viewport", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-environment3d-viewport:
    cargo test -p acacia-environment-editor --test integration --locked -- capture_convergence:: --nocapture

# editor host model-thumbnail GPU contracts
[private, group("gpu")]
[metadata("id=gpu.host-model-thumbnails", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-host-model-thumbnails:
    cargo test -p acacia-rendering3d-editor --features runtime,world-view --test integration --locked -- world_view_rendering_rendering3d::model_thumbnails::

# rendering3d World View GPU contracts
[private, group("gpu"), group("gpu-shell")]
[metadata("id=gpu.rendering3d-viewport", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-post")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
gpu-rendering3d-viewport: import-fixture-worker
    cargo test -p acacia-rendering3d-editor --features runtime,world-view --test integration --locked -- world_view_rendering_post:: world_view_rendering_rendering3d:: --skip world_view_rendering_rendering3d::model_thumbnails::

# rendering3d tweening World View preview GPU contracts
[private, group("gpu"), group("gpu-shell")]
[metadata("id=gpu.rendering3d-viewport-tweening", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-tweening")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
gpu-rendering3d-viewport-tweening: import-fixture-worker
    cargo test -p acacia-rendering3d-editor --features runtime,world-view,tweening --test integration --locked -- world_view_tweening_rendering3d::

# project test authoring mutation, undo, and scoped viewport capture
[private, group("test-framework"), group("gpu")]
[metadata("id=gpu.project-tests-editor-capture", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
gpu-project-tests-editor-capture: import-fixture-worker
    cargo test -p acacia-rendering3d-editor --features runtime,project-tests --test integration --locked -- runtime_editor_capture::
