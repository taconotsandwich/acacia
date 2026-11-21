# project test live renderer frame evidence
[group("test-framework"), group("gpu"), group("dev-only-host")]
[metadata("id=gpu.project-tests-capture", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-project-tests-capture:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --lib full::testing::tests::rendering_tests --features project-tests,import-worker-fixtures

# project test authoring mutation, undo, and scoped viewport capture
[group("test-framework"), group("gpu"), group("dev-only-host")]
[metadata("id=gpu.project-tests-editor-capture", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
gpu-project-tests-editor-capture: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --lib full::testing::editor_rendering_tests --features project-tests,import-worker-fixtures

# viewport capture freshness and failed readback rejection
[group("test-framework"), group("gpu"), group("dev-only-host")]
[metadata("id=gpu.project-tests-viewport-capture", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-project-tests-viewport-capture:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-host --lib viewport::tests::capture

# runtime offscreen render tests
[group("gpu"), group("gpu-runtime"), group("dev-only-host")]
[metadata("id=gpu.runtime-offscreen-render", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/play-child-fixture/debug/acacia-play-child")]
gpu-runtime-offscreen-render: editor-play-child-fixture
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --test render_frame --

# Play against the CLI-built player of a whole project, frame for frame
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
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --features native-play,import-worker-fixtures --test project_frames --

[group("gpu"), group("gpu-runtime"), group("dev-only-host")]
[metadata("id=gpu.runtime-packages", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-packages:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --lib full::tests::package_parity::

[group("gpu"), group("gpu-runtime"), group("dev-only-host")]
[metadata("id=gpu.runtime-present", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-present:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --lib full::tests::present::

# GPU texture readback tests
[group("gpu"), group("gpu-readback"), group("host")]
[metadata("id=gpu.texture-readback", "timeout=450", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-texture-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration -- texture_readback::

# GPU transfer statistics
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.transfer-statistics", "timeout=450", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-transfer-statistics:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration -- transfer_statistics::

# GPU texture uploads copy their bytes once
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.upload-copies", "timeout=450", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-upload-copies:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration -- upload_copies::

# GPU ordered compute-copy-readback contract
[group("gpu"), group("gpu-readback"), group("macos")]
[metadata("id=gpu.ordered-compute-readback", "timeout=300", "host=macos-aarch64", "probe=gpu-adapter-hardware", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
gpu-ordered-compute-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-rhi-wgpu --lib headless_tests::ordered_compute_copy_readback_matches_independent_oracle_and_negative_control -- --exact --nocapture

# video surface presentation readback
[group("gpu"), group("gpu-readback"), group("dev-only-host")]
[metadata("id=gpu.video-presentation", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_VIDEO_PRESENTATION_ARTIFACT_DIR", justfile_directory() / "target/acacia-dev/video-presentation-readback")]
gpu-video-presentation:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-runtime --test integration -- --ignored --nocapture

# GPU phase-gate integration tests
[group("gpu"), group("host")]
[metadata("id=gpu.phase-gate", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-phase-gate:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration -- gpu_phase_gate::

# GPU particle kernels against the CPU backend, in 3D and 2D
[group("gpu"), group("host")]
[metadata("id=gpu.particle-parity", "timeout=600", "host=per-host", "probe=gpu-bindless-textures", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-particle-parity:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- vfx_particles

[group("gpu"), group("host")]
[metadata("id=gpu.vfx-depth-collision", "timeout=600", "host=per-host", "probe=gpu-bindless-textures", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-vfx-depth-collision:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- vfx_depth_collision::

# GPU resource stress tests
[group("gpu"), group("host")]
[metadata("id=gpu.stress", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-stress:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration -- gpu_stress::

# render GPU allocation tests
[group("gpu"), group("host")]
[metadata("id=gpu.render-allocator", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-allocator:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render --lib allocator::tests:: --

# render graph GPU execution tests
[group("gpu"), group("host")]
[metadata("id=gpu.render-execute", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-execute:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render --lib execute::tests:: --

# render graph GPU phase-gate tests
[group("gpu"), group("host")]
[metadata("id=gpu.render-phase-gate", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-phase-gate:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render --test integration -- render_graph_phase_gate::

# native timestamp collector and optional Tracy reporting
[group("gpu"), group("host")]
[metadata("id=gpu.render-timestamps", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-timestamps:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-render --lib --features profiler-tracy-gpu,parallel -j2 gpu_profiler::native_tests:: --

# wgpu timestamp readback and cleanup
[group("gpu"), group("macos")]
[metadata("id=gpu.wgpu-timestamps", "timeout=600", "host=macos-aarch64", "probe=gpu-adapter-hardware", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
gpu-wgpu-timestamps:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-rhi-wgpu --lib timestamps::tests:: --

# VFX GPU buffer-pool tests
[group("gpu"), group("host")]
[metadata("id=gpu.vfx-buffer-pool", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-vfx-buffer-pool:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-vfx --lib gpu::buffers::tests:: --

# cloth GPU mesh-output tests
[group("gpu"), group("host")]
[metadata("id=gpu.cloth-mesh-output", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-cloth-mesh-output:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-cloth --features runtime-render --lib mesh_output::tests::gpu_ --

# shader GPU variant-cache tests
[group("gpu"), group("host")]
[metadata("id=gpu.shader-variant-cache", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-shader-variant-cache:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader --lib variant_cache::tests:: --

# tilemap GPU frame-upload tests
[group("gpu"), group("host")]
[metadata("id=gpu.tilemap-frame-upload", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-tilemap-frame-upload:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-tilemap --lib gpu_frame::tests:: --

# four-storage-buffer downlevel pipeline contract
[group("gpu"), group("macos")]
[metadata("id=gpu.downlevel-storage-buffer-contract", "timeout=600", "host=macos-aarch64", "probe=gpu-adapter-hardware", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
gpu-downlevel-storage-buffer-contract:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu-test-support --test integration four_storage_buffer_limit_accepts_every_shaped_pipeline_and_rejects_five -- --exact --nocapture

# Engine passes drawing still frames write no per-frame data
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.frame-streaming", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-frame-streaming:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- frame_streaming::

# Camera2D and Camera3D jobs sharing one frame
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.mixed-camera-jobs", "timeout=5400", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-mixed-camera-jobs:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- mixed_camera_jobs::

# UI canvases drawn in the jobs of the cameras that show them
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.mixed-camera-ui", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-mixed-camera-ui:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- mixed_camera_ui::

# Passes sampling the depth a multisampled pass drew
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.msaa-depth", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-msaa-depth:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- msaa_depth::

# The motion of the objects that moved, written for the passes that sample it
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.motion-vectors", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-motion-vectors:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- motion_vectors::

# Each 3D view's scene colour resolved over its jittered frames
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.temporal-aa", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-temporal-aa:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- temporal_aa::

# Kept textures reaching the next frame of their camera view
[group("gpu"), group("host")]
[metadata("id=gpu.temporal-views", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-temporal-views:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- temporal_views::

# Luminance each camera view measures for automatic exposure
[group("gpu"), group("host")]
[metadata("id=gpu.auto-exposure", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-auto-exposure:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- auto_exposure::

# Volumetric fog applied to the lit scene by each pixel's depth
[group("gpu"), group("host")]
[metadata("id=gpu.volumetric-fog", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-volumetric-fog:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- volumetric_fog::

# Volumetric fog builds its pipelines on the first frame only, run alone
[group("gpu"), group("host")]
[metadata("id=gpu.volumetric-fog-builds", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-volumetric-fog-builds:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- volumetric_fog::builds:: --ignored

# per-Camera2D job pixel contracts
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.render2d-camera-jobs", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render2d-camera-jobs:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- render2d_camera_jobs::

# 2D frame preparation and viewport pixel contracts
[group("gpu"), group("host")]
[metadata("id=gpu.render2d-frame", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render2d-frame:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- render2d_frame::

# Terrain2D painter order and mapped normals
[group("gpu"), group("host")]
[metadata("id=gpu.terrain2d", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-terrain2d:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- terrain2d::

# 3D geometry and lighting pixel contracts on wgpu and the native backend
[group("gpu"), group("host")]
[metadata("id=gpu.render3d-bindings", "timeout=1200", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render3d-bindings:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- render3d_bindings::

# Pipeline ownership, device reuse and scene warm-up
[group("gpu"), group("host")]
[metadata("id=gpu.pipeline-cache", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-pipeline-cache:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- pipeline_cache::

# 3D scene lights uploaded with and without shadows
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.render3d-lights", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render3d-lights:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- render3d_lights::

# Probe-volume atlas texels and table uploaded for indirect lighting
[group("gpu"), group("host")]
[metadata("id=gpu.lighting-indirect", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-lighting-indirect:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- lighting::indirect::

# Area, sphere, spot and sun lights on PBR surfaces against their integrated light, and the clusters
[group("gpu"), group("host")]
[metadata("id=gpu.lighting-direct", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-lighting-direct:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- lighting::direct::

# UI composition, text, and atlas pixel contracts
[group("gpu"), group("host")]
[metadata("id=gpu.ui-pixels", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ui-pixels:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- ui_pixels::

# UI isolated layer render graph contracts
[group("gpu"), group("host")]
[metadata("id=gpu.ui-layer-graph", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ui-layer-graph:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-ui-paint --features shader-authoring --test integration -- layer_graph::

# UI view slot upload cache contract
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.ui-view-slots", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ui-view-slots:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-ui-paint --lib gpu_buffers::tests:: --

# window frame capture GPU readback contracts
[group("gpu"), group("host")]
[metadata("id=gpu.window-frame-capture", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-window-frame-capture:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-winit --features frame-capture --lib capture::tests:: --

# GPU ordered backend recording contract
[group("gpu"), group("host")]
[metadata("id=gpu.ordered-backend-recording", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-ordered-backend-recording:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --test integration ordered_backend_recording::linked_backend_preserves_concurrently_recorded_packet_order -- --exact

# acacia-gpu library adapter contracts
[group("gpu"), group("host")]
[metadata("id=gpu.acacia-gpu-library", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-acacia-gpu-library:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-gpu --features compute --lib --

# animation morph-target GPU ownership contract
[group("gpu"), group("host")]
[metadata("id=gpu.animation-morph-target", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-animation-morph-target:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-animation3d --features runtime-render,acacia-loader/authoring --lib systems::tests::static_morph_override_replaces_and_destroys_previous_gpu_buffer -- --exact

# material texture instance ownership and reload contract
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.material-texture-lifetime", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-texture-lifetime:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib draw::material_bind_groups::tests::texture_lifetime::material_slots_keep_distinct_instances_of_the_same_texture_alive -- --exact

[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.material-sky-cubemap", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-sky-cubemap:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib skybox_load::tests::gpu::

# cloud noise volume upload contract
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.environment-cloud-noise", "timeout=900", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-environment-cloud-noise:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-environment --features runtime-render --lib cloud_noise_upload::tests::

# atmosphere tables and the physical sky against the CPU model
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.environment-luts", "timeout=900", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-environment-luts:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-environment --features runtime-render --lib gpu_tests::

# photometric light upload contract
[group("gpu"), group("host")]
[metadata("id=gpu.material-light-upload", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-light-upload:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib lit_plugin::tests::prepare_lights_ --

# per-camera renderer choice contract
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.material-camera-renderer", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-camera-renderer:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib systems::camera_renderer_tests::render3d_pipeline_builds_each_camera_with_its_renderer -- --exact

# material LOD mesh GPU resolution contract
[group("gpu"), group("host")]
[metadata("id=gpu.material-lod-mesh", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-lod-mesh:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib systems::tests::resolve_lod_gpu_mesh_swaps_to_selected_lod_with_fallbacks -- --exact

# mesh lightmap UV stream upload contract
[group("gpu"), group("host")]
[metadata("id=gpu.render3d-mesh-lightmap-uv", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render3d-mesh-lightmap-uv:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render3d --lib gpu_mesh::tests::lightmap_uv::lightmap_uvs_upload_in_the_canonical_surface_stream -- --exact

# material instance buffer upload dedup contract
[group("gpu"), group("host")]
[metadata("id=gpu.material-instance-upload-dedup", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-instance-upload-dedup:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib instance_gpu_buffer::tests::unchanged_instances_do_not_queue_another_upload -- --exact

# batched unlit vertex-override exclusion contract
[group("gpu"), group("host")]
[metadata("id=gpu.material-unlit-vertex-override", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-unlit-vertex-override:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib gpu_driven_unlit::live::tests::vertex_overridden_entity_stays_on_legacy_unlit_path -- --exact

# Light2D plugin GPU bootstrap contract
[group("gpu"), group("host")]
[metadata("id=gpu.light2d-plugin", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-light2d-plugin:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-light2d --test integration plugin::light2d_plugin_bootstraps_gpu_resources_when_device_present -- --exact

# editor host model-thumbnail GPU contracts
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.host-model-thumbnails", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-host-model-thumbnails:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --lib --no-default-features --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-tilemap,editor-package-acacia-timeline,editor-package-acacia-ui,editor-package-acacia-video model_thumbnails::tests::gpu_tests:: --

# scripting FFI GPU readback contract
[group("gpu"), group("host")]
[metadata("id=gpu.scripting-ffi-readback", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-scripting-ffi-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-scripting-ffi --features acacia-compute --lib ffi::compute::tests::readback_ffi_gpu_path_roundtrips_unaligned_buffer -- --exact

# shell viewport model tests
[group("gpu"), group("gpu-shell"), group("dev-only-host")]
[metadata("id=gpu.shell-viewport-model", "timeout=1800", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-shell-viewport-model:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-app --lib --test integration --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui -- --skip reload_world_preserves_editor_camera --skip reload_world_does_not_accumulate_entities --skip play_overlay::resize_changes_readback_dimensions --skip play_overlay::execute_command_runs_builtins_on_preview_world

# host viewport model tests
[group("gpu"), group("gpu-shell"), group("dev-only-host")]
[metadata("id=gpu.host-viewport-model", "timeout=1410", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "needs=dotnet")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
gpu-host-viewport-model: import-fixture-worker editor-play-child-fixture
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --features import-worker-fixtures --lib -- --skip managed_editor:: --skip model_thumbnails::tests::gpu_tests:: --skip viewport::tests::capture --skip viewport::tests::terrain2d:: --skip viewport::skeleton_preview::tests::bone_weights_colour_each_bone_and_keep_the_selected_one_marked

[group("gpu"), group("linux")]
[metadata("id=gpu.host-play-cpu", "timeout=600", "host=linux-x86_64", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
gpu-host-play-cpu: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --features import-worker-fixtures --lib render_coordinator::readback::presented_tests::shared_frames::the_editors_cpu_cost_per_play_tick -- --exact --ignored --nocapture


[group("gpu"), group("host")]
[metadata("id=gpu.frame-passes", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-frame-passes:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- frame_passes::

[group("gpu"), group("host")]
[metadata("id=gpu.kept-passes", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-kept-passes:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- kept_passes::

[group("gpu"), group("host")]
[metadata("id=gpu.capture-outputs", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-capture-outputs:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- capture_outputs::

[group("gpu"), group("host")]
[metadata("id=gpu.graph-volumes", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-graph-volumes:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- graph_volumes::

[group("gpu"), group("host")]
[metadata("id=gpu.output-sizing", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-output-sizing:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- output_sizing::
# Resident static instance rendering contracts
[group("gpu"), group("host")]
[metadata("id=gpu.static-instances", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-static-instances:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- static_instances::

# Tilemap3D chunks drawn as static instance batches
[group("gpu"), group("host")]
[metadata("id=gpu.tilemap3d", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-tilemap3d:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- tilemap3d_frame::

# Native Vulkan RHI tests enumerate both adapter classes themselves.
[group("gpu"), group("linux")]
[metadata("id=gpu.rhi-ash-library", "timeout=900", "host=linux-x86_64", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-rhi-ash-library:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-rhi-ash --lib --tests

# Vulkan Video decode or explicit decline on the native Vulkan device.
[group("gpu"), group("linux")]
[metadata("id=gpu.video-vulkan-decode", "timeout=900", "host=linux-x86_64", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-video-vulkan-decode:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video-vulkan --lib --tests -- --nocapture

# Vulkan Video AV1 decode on the hardware adapter, where the decoder accepts it
[group("gpu"), group("linux")]
[metadata("id=gpu.video-vulkan-av1-hardware", "timeout=900", "host=linux-x86_64", "probe=vulkan-av1-decoder", "resource=gpu", "kind=libtest", "optional=true")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
gpu-video-vulkan-av1-hardware:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-video-vulkan --lib -- --ignored --nocapture

# editor UI frame cost harness on an offscreen target
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.editor-perf", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-editor-perf:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-ui --test editor_perf

[group("gpu"), group("gpu-runtime"), group("dev-only-host")]
[metadata("id=gpu.render-frame-outcomes", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-frame-outcomes:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --lib full::offscreen_render::tests::render_errors::

[group("gpu"), group("host")]
[metadata("id=gpu.light-draw-resources", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-light-draw-resources:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-light2d --lib render_feature::tests::resources::

# Water Stockham FFT cascades
[group("gpu"), group("host")]
[metadata("id=gpu.water-cascades", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-water-cascades:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-water --features runtime-render --lib gpu_cascades:: --

# Terrain2D imported profile in the editor viewport
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.terrain2d-viewport", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-terrain2d-viewport:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --lib -- viewport::tests::terrain2d::

[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.runtime-camera2d-jobs", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-runtime-camera2d-jobs:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-runtime --lib --no-default-features --features acacia-rendering2d -- tests::render_2d::runtime_2d_render_pipeline_draws_every_camera2d --exact

[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.motion-blur", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-motion-blur:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration -- motion_blur::


[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.render-pass-scenes", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-pass-scenes:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-shader-aot --features gpu-timings --test integration -- render_pass_scenes::
