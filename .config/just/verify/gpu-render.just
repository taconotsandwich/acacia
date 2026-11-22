# render GPU allocation tests
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.render-allocator", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-allocator:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render --lib allocator::tests:: --locked --

# render graph GPU execution tests
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.render-execute", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-execute:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render --lib execute::tests:: --locked --

# render graph GPU phase-gate tests
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.render-phase-gate", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-phase-gate:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render --test integration --locked -- render_graph_phase_gate::

# native timestamp collector and optional Tracy reporting
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.render-timestamps", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-timestamps:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-render --lib --features profiler-tracy-gpu,parallel -j2 gpu_profiler::native_tests:: --

# Engine passes drawing still frames write no per-frame data
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.frame-streaming", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-frame-streaming:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- frame_streaming::

# Camera2D and Camera3D jobs sharing one frame
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.mixed-camera-jobs", "timeout=5400", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-mixed-camera-jobs:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- mixed_camera_jobs::

# UI canvases drawn in the jobs of the cameras that show them
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.mixed-camera-ui", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-mixed-camera-ui:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- mixed_camera_ui::

# Passes sampling the depth a multisampled pass drew
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.msaa-depth", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-msaa-depth:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- msaa_depth::

# The motion of the objects that moved, written for the passes that sample it
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.motion-vectors", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-motion-vectors:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- motion_vectors::

# Each 3D view's scene colour resolved over its jittered frames
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.temporal-aa", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-temporal-aa:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- temporal_aa::

# Kept textures reaching the next frame of their camera view
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.temporal-views", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-temporal-views:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- temporal_views::

# Luminance each camera view measures for automatic exposure
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.auto-exposure", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-auto-exposure:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- auto_exposure::

# Volumetric fog applied to the lit scene by each pixel's depth
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.volumetric-fog", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-volumetric-fog:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- volumetric_fog::

# Volumetric fog builds its pipelines on the first frame only, run alone
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.volumetric-fog-builds", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-volumetric-fog-builds:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- volumetric_fog::builds:: --ignored

# per-Camera2D job pixel contracts
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.render2d-camera-jobs", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render2d-camera-jobs:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- render2d_camera_jobs::

# 2D frame preparation and viewport pixel contracts
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.render2d-frame", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render2d-frame:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- render2d_frame::

# 3D geometry and lighting pixel contracts on wgpu and the native backend
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.render3d-bindings", "timeout=1200", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render3d-bindings:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- render3d_bindings::

# Pipeline ownership, device reuse and scene warm-up
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.pipeline-cache", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-pipeline-cache:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- pipeline_cache::

# 3D scene lights uploaded with and without shadows
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.render3d-lights", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render3d-lights:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- render3d_lights::

# animation morph-target GPU ownership contract
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.animation-morph-target", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-animation-morph-target:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-animation3d --features runtime-render,acacia-loader/authoring --lib systems::tests::static_morph_override_replaces_and_destroys_previous_gpu_buffer --locked -- --exact

# mesh lightmap UV stream upload contract
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.render3d-mesh-lightmap-uv", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render3d-mesh-lightmap-uv:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-render3d --lib gpu_mesh::tests::lightmap_uv::lightmap_uvs_upload_in_the_canonical_surface_stream --locked -- --exact


# Check per-frame render pass contracts.
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.frame-passes", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-frame-passes:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- frame_passes::

# Check retained render pass contracts.
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.kept-passes", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-kept-passes:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- kept_passes::

# Check render output capture contracts.
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.capture-outputs", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-capture-outputs:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- capture_outputs::

# Check render graph volume contracts.
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.graph-volumes", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-graph-volumes:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- graph_volumes::

# Check render output sizing.
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.output-sizing", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-output-sizing:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- output_sizing::
# Resident static instance rendering contracts
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.static-instances", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-static-instances:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- static_instances::

# Check renderer frame outcomes.
[private]
[group("gpu"), group("gpu-runtime"), group("dev-only-host")]
[metadata("id=gpu.render-frame-outcomes", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-frame-outcomes:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-runtime --lib full::offscreen_render::tests::render_errors::

# Check camera motion blur rendering.
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.motion-blur", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-motion-blur:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- motion_blur::


# Check render pass scene composition.
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.render-pass-scenes", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-pass-scenes:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-shader-aot --features gpu-timings --test integration -- render_pass_scenes::
