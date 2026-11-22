# GPU particle kernels against the CPU backend, in 3D and 2D
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.particle-parity", "timeout=600", "host=per-host", "probe=gpu-bindless-textures", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-particle-parity:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- vfx_particles

# Check VFX collisions against scene depth.
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.vfx-depth-collision", "timeout=600", "host=per-host", "probe=gpu-bindless-textures", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-vfx-depth-collision:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- vfx_depth_collision::

# VFX GPU buffer-pool tests
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.vfx-buffer-pool", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-vfx-buffer-pool:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-vfx --lib gpu::buffers::tests:: --locked --

# cloth GPU mesh-output tests
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.cloth-mesh-output", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-cloth-mesh-output:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-cloth --features runtime-render --lib mesh_output::tests::gpu_ --locked --

# shader GPU variant-cache tests
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.shader-variant-cache", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-shader-variant-cache:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader --lib variant_cache::tests:: --locked --

# tilemap GPU frame-upload tests
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.tilemap-frame-upload", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-tilemap-frame-upload:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-tilemap --lib gpu_frame::tests:: --locked --

# Terrain2D painter order and mapped normals
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.terrain2d", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-terrain2d:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- terrain2d::

# Light2D plugin GPU bootstrap contract
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.light2d-plugin", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-light2d-plugin:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-light2d --test integration plugin::light2d_plugin_bootstraps_gpu_resources_when_device_present --locked -- --exact

# Tilemap3D chunks drawn as static instance batches
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.tilemap3d", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-tilemap3d:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- tilemap3d_frame::

# Water Stockham FFT cascades
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.water-cascades", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-water-cascades:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-water --features runtime-render --lib gpu_cascades:: --

# Terrain2D imported profile in the editor viewport
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.terrain2d-viewport", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-terrain2d-viewport:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-host --lib --locked -- viewport::tests::terrain2d::
