# project test live renderer frame evidence
[private]
[group("test-framework"), group("gpu"), group("dev-only-host")]
[metadata("id=gpu.project-tests-capture", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-project-tests-capture:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --lib full::testing::tests::rendering_tests --features project-tests,import-worker-fixtures

# project test authoring mutation, undo, and scoped viewport capture
[private]
[group("test-framework"), group("gpu"), group("dev-only-host")]
[metadata("id=gpu.project-tests-editor-capture", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
gpu-project-tests-editor-capture: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --lib full::testing::editor_rendering_tests --features project-tests,import-worker-fixtures

# viewport capture freshness and failed readback rejection
[private]
[group("test-framework"), group("gpu"), group("dev-only-host")]
[metadata("id=gpu.project-tests-viewport-capture", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-project-tests-viewport-capture:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-host --lib viewport::tests::capture

# runtime offscreen render tests
[private]
[group("gpu"), group("gpu-runtime"), group("dev-only-host")]
[metadata("id=gpu.runtime-offscreen-render", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/play-child-fixture/debug/acacia-play-child")]
gpu-runtime-offscreen-render: editor-play-child-fixture
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --test render_frame --locked --

# Play against the CLI-built player of a whole project, frame for frame
[private]
[group("gpu"), group("gpu-runtime"), group("dev-only-host")]
[metadata("id=gpu.project-frames", "timeout=3600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,project-play-build", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/controlled-play-child-fixture/debug/examples/controlled-play-child")]
[env("ACACIA_PROJECT_FRAMES_CLI", justfile_directory() / "target/acacia-dev/acceptance-cli/debug/acacia")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
[env("ACACIA_EDITOR_DOTNET_DIR", justfile_directory() / "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug")]
gpu-project-frames: editor-controlled-play-child-fixture acceptance-fixture-acacia-cli import-fixture-worker editor-managed-declarations
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --features native-play,import-worker-fixtures --test project_frames --locked --

# Check runtime package rendering.
[private]
[group("gpu"), group("gpu-runtime"), group("dev-only-host")]
[metadata("id=gpu.runtime-packages", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-packages:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --lib full::tests::package_parity::

# Check runtime frame presentation.
[private]
[group("gpu"), group("gpu-runtime"), group("dev-only-host")]
[metadata("id=gpu.runtime-present", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-present:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --lib full::tests::present:: --locked

# UI composition, text, and atlas pixel contracts
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.ui-pixels", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ui-pixels:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- ui_pixels::

# UI isolated layer render graph contracts
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.ui-layer-graph", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ui-layer-graph:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-ui-paint --features shader-authoring --test integration --locked -- layer_graph::

# UI view slot upload cache contract
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.ui-view-slots", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ui-view-slots:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-ui-paint --lib gpu_buffers::tests:: --locked --

# window frame capture GPU readback contracts
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.window-frame-capture", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-window-frame-capture:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-winit --features frame-capture --lib capture::tests:: --locked --

# editor host model-thumbnail GPU contracts
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.host-model-thumbnails", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-host-model-thumbnails:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --lib --no-default-features --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-tilemap,editor-package-acacia-timeline,editor-package-acacia-ui,editor-package-acacia-video model_thumbnails::tests::gpu_tests:: --locked --

# scripting FFI GPU readback contract
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.scripting-ffi-readback", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-scripting-ffi-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-scripting-ffi --features acacia-compute --lib ffi::compute::tests::readback_ffi_gpu_path_roundtrips_unaligned_buffer --locked -- --exact

# shell viewport model tests
[private]
[group("gpu"), group("gpu-shell"), group("dev-only-host")]
[metadata("id=gpu.shell-viewport-model", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-shell-viewport-model:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-app --lib --test integration --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui --locked -- --skip reload_world_preserves_editor_camera --skip reload_world_does_not_accumulate_entities --skip play_overlay::resize_changes_readback_dimensions --skip play_overlay::execute_command_runs_builtins_on_preview_world

# host viewport model tests
[private]
[group("gpu"), group("gpu-shell"), group("dev-only-host")]
[metadata("id=gpu.host-viewport-model", "timeout=1410", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "needs=dotnet")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
gpu-host-viewport-model: import-fixture-worker editor-play-child-fixture
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --features import-worker-fixtures --lib --locked -- --skip managed_editor:: --skip model_thumbnails::tests::gpu_tests:: --skip viewport::tests::capture --skip viewport::tests::terrain2d:: --skip viewport::skeleton_preview::tests::bone_weights_colour_each_bone_and_keep_the_selected_one_marked

# Check editor host Play CPU behavior with import fixtures.
[private]
[group("gpu"), group("linux")]
[metadata("id=gpu.host-play-cpu", "timeout=600", "host=linux-x86_64", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
gpu-host-play-cpu: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --features import-worker-fixtures --lib render_coordinator::readback::presented_tests::shared_frames::the_editors_cpu_cost_per_play_tick --locked -- --exact --ignored --nocapture

# editor UI frame cost harness on an offscreen target
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.editor-perf", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-editor-perf:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-ui --test editor_perf

# Check runtime Camera2D render jobs.
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.runtime-camera2d-jobs", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-camera2d-jobs:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-runtime --lib --no-default-features --features acacia-rendering2d -- tests::render_2d::runtime_2d_render_pipeline_draws_every_camera2d --exact
