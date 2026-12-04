# project test live renderer frame evidence
[private, group("test-framework"), group("gpu")]
[metadata("id=gpu.project-tests-capture", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-project-tests-capture:
    cargo test --locked -p acacia-acceptance --test integration --features project-tests,import-worker-fixtures -- runtime_capture::

# project test authoring mutation, undo, and scoped viewport capture
[private, group("test-framework"), group("gpu")]
[metadata("id=gpu.project-tests-editor-capture", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
gpu-project-tests-editor-capture: import-fixture-worker
    cargo test --locked -p acacia-acceptance --test integration --features project-tests,import-worker-fixtures -- runtime_editor_capture::

# viewport capture freshness and failed readback rejection
[private, group("test-framework"), group("gpu")]
[metadata("id=gpu.project-tests-viewport-capture", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-project-tests-viewport-capture:
    cargo test --locked -p acacia-rendering-editor --no-default-features --features host,test-support,test-control --lib viewport::test_support::capture

# runtime offscreen render tests
[private, group("gpu"), group("gpu-runtime")]
[metadata("id=gpu.runtime-offscreen-render", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-hardware", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=play-child")]
gpu-runtime-offscreen-render: editor-play-child-fixture
    cargo test -p acacia-acceptance --test integration --features package-parity --locked -- render_frame::

# Play against the CLI-built player of a whole project, frame for frame
[private, group("gpu"), group("gpu-runtime")]
[metadata("id=gpu.project-frames", "timeout=3600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/controlled-play-child-fixture/debug/examples/controlled-play-child")]
[env("ACACIA_PROJECT_FRAMES_CLI", justfile_directory() / "target/acacia-dev/acceptance-cli/debug/acacia")]
[metadata("fixtures=import-worker,editor-dotnet")]
gpu-project-frames: editor-controlled-play-child-fixture acceptance-fixture-acacia-cli import-fixture-worker editor-managed-declarations
    cargo test -p acacia-acceptance --features package-parity,import-worker-fixtures --test integration --locked -- project_frames::

# Check runtime package rendering.
[private, group("gpu"), group("gpu-runtime")]
[metadata("id=gpu.runtime-packages", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-packages:
    cargo test --locked -p acacia-acceptance --features package-parity --test integration -- package_parity:: rendered_geometry:: runtime_hydration::

# Check runtime frame presentation.
[private, group("gpu"), group("gpu-runtime")]
[metadata("id=gpu.runtime-present", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-present:
    cargo test -p acacia-acceptance --features package-parity --test integration --locked -- runtime_present:: runtime_configuration:: runtime_ui::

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

# editor host model-thumbnail GPU contracts
[private, group("gpu")]
[metadata("id=gpu.host-model-thumbnails", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=acacia-editor,acacia-rendering3d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-host-model-thumbnails:
    cargo test -p acacia-acceptance --no-default-features --features acacia-rendering,acacia-rendering3d,world-view-tests --test integration --locked -- world_view_rendering_rendering3d::model_thumbnails::

# scripting FFI GPU readback and texture contracts
[private, group("gpu")]
[metadata("id=gpu.scripting-ffi-readback", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=acacia-acceptance-bin,gpu", "kind=libtest", "packages=acacia-compute")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-scripting-ffi-readback:
    cargo test -p acacia-acceptance --no-default-features --features acacia-compute --test integration --locked -- scripting_ffi_readback::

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

# host viewport model tests
[private, group("gpu"), group("gpu-shell")]
[metadata("id=gpu.host-viewport-model", "timeout=1410", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "needs=dotnet")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker")]
[metadata("packages=every")]
gpu-host-viewport-model: import-fixture-worker editor-play-child-fixture
    cargo test -p acacia-acceptance --features package-parity,world-view-tests,world-view-rendering2d-tests,world-view-tilemap-tests,world-view-tilemap3d-tests,world-view-terrain2d-tests,world-view-navigation3d-tests,world-view-animation3d-tests,world-view-environment3d-tests,world-view-post-tests,import-worker-fixtures --test integration --locked -- world_view_ --skip world_view_rendering_rendering3d::model_thumbnails:: --skip world_view_rendering_terrain2d::

# Check shared-texture and idle/new-frame Play presentation with import fixtures.
[private, group("gpu")]
[metadata("id=gpu.host-play-cpu", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[metadata("fixtures=import-worker,play-child")]
gpu-host-play-cpu: import-fixture-worker editor-play-child-fixture
    cargo test -p acacia-rendering-editor --no-default-features --features host,test-support,test-control,import-worker-fixtures --lib --locked -- --skip viewport::test_support::capture --skip tests::render_errors:: --nocapture

# editor UI frame cost harness on an offscreen target
[private, group("gpu")]
[metadata("id=gpu.editor-perf", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-editor-perf:
    cargo test --locked -p acacia-editor-ui --test editor_perf

# Check runtime Camera2D render jobs.
[private, group("gpu")]
[metadata("id=gpu.runtime-camera2d-jobs", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-rendering2d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-camera2d-jobs:
    cargo test --locked -p acacia-runtime --lib --no-default-features --features acacia-rendering2d -- tests::render_2d::runtime_2d_render_pipeline_draws_every_camera2d --exact
