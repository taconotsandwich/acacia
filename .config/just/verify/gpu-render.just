# render GPU allocation tests
[private, group("gpu")]
[metadata("id=gpu.render-allocator", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-allocator:
    cargo test -p acacia-render --lib allocator::tests:: --locked --

# render graph GPU execution and screen capture tests
[private, group("gpu")]
[metadata("id=gpu.render-execute", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-execute:
    cargo test -p acacia-render --lib execute::tests:: --locked -- screen_capture::tests::

# render graph GPU phase-gate tests
[private, group("gpu")]
[metadata("id=gpu.render-phase-gate", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-phase-gate:
    cargo test -p acacia-render --test integration --locked -- render_graph_phase_gate::

# native timestamp collector and optional Tracy reporting
[private, group("gpu")]
[metadata("id=gpu.render-timestamps", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-timestamps:
    cargo test --locked -p acacia-render --lib --features profiler-tracy-gpu,parallel -j2 gpu_profiler::native_tests:: --

# Engine passes drawing still frames write no per-frame data
[private, group("gpu")]
[metadata("id=gpu.frame-streaming", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-frame-streaming:
    cargo test -p acacia-acceptance --test integration --locked -- frame_streaming::

# Camera2D and Camera3D jobs sharing one frame
[private, group("gpu")]
[metadata("id=gpu.mixed-camera-jobs", "timeout=5400", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-mixed-camera-jobs:
    cargo test -p acacia-acceptance --test integration --locked -- mixed_camera_jobs::

# UI canvases drawn in the jobs of the cameras that show them
[private, group("gpu")]
[metadata("id=gpu.mixed-camera-ui", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-mixed-camera-ui:
    cargo test -p acacia-acceptance --test integration --locked -- mixed_camera_ui::

# Passes sampling the depth a multisampled pass drew
[private, group("gpu")]
[metadata("id=gpu.msaa-depth", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-msaa-depth:
    cargo test -p acacia-rendering-shader-aot --test integration --locked -- msaa_depth::

# The motion of the objects that moved, written for the passes that sample it
[private, group("gpu")]
[metadata("id=gpu.motion-vectors", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-water")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-motion-vectors:
    cargo test -p acacia-rendering3d-shader-aot --no-default-features --features acacia-water --test integration --locked -- motion_vectors:: --skip motion_vectors::sprites::

# Motion vectors written by 2D sprites in a composed 3D frame
[private, group("gpu")]
[metadata("id=gpu.motion-vectors-sprites", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-lighting2d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-motion-vectors-sprites:
    cargo test -p acacia-rendering3d-shader-aot --no-default-features --features acacia-lighting2d --test integration --locked -- motion_vectors::sprites::

# Each 3D view's scene colour resolved over its jittered frames
[private, group("gpu")]
[metadata("id=gpu.temporal-aa", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-temporal-aa:
    cargo test -p acacia-rendering3d-shader-aot --no-default-features --test integration --locked -- temporal_aa::

# Kept textures reaching the next frame of their camera view
[private, group("gpu")]
[metadata("id=gpu.temporal-views", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-temporal-views:
    cargo test -p acacia-rendering3d-shader-aot --test integration --locked -- temporal_views::

# Luminance each camera view measures for automatic exposure
[private, group("gpu")]
[metadata("id=gpu.auto-exposure", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-auto-exposure:
    cargo test -p acacia-rendering3d-shader-aot --test integration --locked -- auto_exposure::

# Volumetric fog applied to the lit scene by each pixel's depth
[private, group("gpu")]
[metadata("id=gpu.volumetric-fog", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-volumetric-fog:
    cargo test -p acacia-rendering3d-shader-aot --test integration --locked -- volumetric_fog::

# Volumetric fog builds its pipelines on the first frame only, run alone
[private, group("gpu")]
[metadata("id=gpu.volumetric-fog-builds", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-volumetric-fog-builds:
    cargo test -p acacia-rendering3d-shader-aot --test integration --locked -- volumetric_fog::builds:: --ignored

# per-Camera2D job pixel contracts
[private, group("gpu")]
[metadata("id=gpu.render2d-camera-jobs", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render2d-camera-jobs:
    cargo test -p acacia-acceptance --test integration --locked -- render2d_camera_jobs::

# 2D frame preparation and viewport pixel contracts
[private, group("gpu")]
[metadata("id=gpu.render2d-frame", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=acacia-tilemap")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render2d-frame:
    cargo test -p acacia-acceptance --no-default-features --features acacia-tilemap --test integration --locked -- render2d_frame::

# 3D geometry and lighting pixel contracts on wgpu and the native backend
[private, group("gpu")]
[metadata("id=gpu.render3d-bindings", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render3d-bindings:
    cargo test -p acacia-acceptance --test integration --locked -- render3d_bindings::

# Pipeline ownership, device reuse and scene warm-up
[private, group("gpu")]
[metadata("id=gpu.pipeline-cache", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-pipeline-cache:
    cargo test -p acacia-rendering3d-shader-aot --test integration --locked -- pipeline_cache::

# 3D scene lights uploaded with and without shadows
[private, group("gpu")]
[metadata("id=gpu.render3d-lights", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-water")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render3d-lights:
    cargo test -p acacia-rendering3d-shader-aot --no-default-features --features acacia-water --test integration --locked -- render3d

# mesh deformation GPU tests: morph targets, skinning and surface frames
# against the CPU maths, and the static morph override's lifetime
[private, group("gpu")]
[metadata("id=gpu.animation-morph-target", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-animation3d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-animation-morph-target:
    cargo test -p acacia-rendering3d-shader-aot --no-default-features --features acacia-animation3d --test integration --locked -- mesh_deform::

# mesh lightmap UV stream upload contract
[private, group("gpu")]
[metadata("id=gpu.render3d-mesh-lightmap-uv", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render3d-mesh-lightmap-uv:
    cargo test -p acacia-render3d --lib gpu_mesh::tests::lightmap_uv::lightmap_uvs_upload_in_the_canonical_surface_stream --locked -- --exact


# Check per-frame render pass contracts.
[private, group("gpu")]
[metadata("id=gpu.frame-passes", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-frame-passes:
    cargo test -p acacia-rendering-shader-aot --test integration --locked -- frame_passes::

# Check retained render pass contracts.
[private, group("gpu")]
[metadata("id=gpu.kept-passes", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-kept-passes:
    cargo test -p acacia-rendering-shader-aot --test integration --locked -- kept_passes::

# Check render output capture contracts.
[private, group("gpu")]
[metadata("id=gpu.capture-outputs", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-capture-outputs:
    cargo test -p acacia-post-shader-aot --test integration --locked -- capture_outputs::

# Check render graph volume contracts.
[private, group("gpu")]
[metadata("id=gpu.graph-volumes", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-graph-volumes:
    cargo test -p acacia-rendering-shader-aot --test integration --locked -- graph_volumes::

# Check render output sizing.
[private, group("gpu")]
[metadata("id=gpu.output-sizing", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-output-sizing:
    cargo test -p acacia-post-shader-aot --test integration --locked -- output_sizing::
# Resident static instance rendering contracts
[private, group("gpu")]
[metadata("id=gpu.static-instances", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-static-instances:
    cargo test -p acacia-rendering3d-shader-aot --test integration --locked -- static_instances::

# Check renderer frame outcomes.
[private, group("gpu"), group("gpu-runtime")]
[metadata("id=gpu.render-frame-outcomes", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-frame-outcomes:
    cargo test --locked -p acacia-rendering-editor --features runtime,test-support --lib tests::render_errors::

# Check camera motion blur rendering.
[private, group("gpu")]
[metadata("id=gpu.motion-blur", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-motion-blur:
    cargo test -p acacia-rendering3d-shader-aot --no-default-features --test integration --locked -- motion_blur::


# Check render pass scene composition.
[private, group("gpu")]
[metadata("id=gpu.render-pass-scenes", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu,acacia-acceptance-bin", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-render-pass-scenes:
    cargo test --locked -p acacia-acceptance --features gpu-timings --test integration -- render_pass_scenes::
