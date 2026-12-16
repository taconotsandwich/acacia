# GPU particle kernels against the CPU backend, in 3D
[private, group("gpu")]
[metadata("id=gpu.particle-parity", "timeout=600", "host=dev-only-host", "probe=gpu-bindless-textures", "resource=gpu", "kind=libtest", "packages=acacia-particles3d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-particle-parity:
    cargo test -p acacia-vfx-shader-aot --no-default-features --features acacia-particles3d --test integration --locked -- vfx_particles::

# GPU particle kernels against the CPU backend, in 2D
[private, group("gpu")]
[metadata("id=gpu.particle-parity-2d", "timeout=600", "host=dev-only-host", "probe=gpu-bindless-textures", "resource=gpu", "kind=libtest", "packages=acacia-particles2d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-particle-parity-2d:
    cargo test -p acacia-vfx-shader-aot --no-default-features --features acacia-particles2d --test integration --locked -- vfx_particles2d::

# Check VFX collisions against scene depth.
[private, group("gpu")]
[metadata("id=gpu.vfx-depth-collision", "timeout=600", "host=dev-only-host", "probe=gpu-bindless-textures", "resource=gpu", "kind=libtest", "packages=acacia-particles3d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-vfx-depth-collision:
    cargo test -p acacia-vfx-shader-aot --no-default-features --features acacia-particles3d --test integration --locked -- vfx_depth_collision::

# VFX GPU buffer-pool tests
[private, group("gpu")]
[metadata("id=gpu.vfx-buffer-pool", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-vfx-buffer-pool:
    cargo test -p acacia-vfx --lib gpu::buffers::tests:: --locked --

# VFX compute dispatch with a dynamic offset on a real device
[private, group("gpu")]
[metadata("id=gpu.vfx-dispatch", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-vfx-dispatch:
    cargo test -p acacia-vfx --lib render_gpu::tests::dispatch_executes_compute_pipeline_with_dynamic_offset --locked -- --exact

# cloth GPU mesh-output tests: buffer lifetimes and the rebuilt vertices
[private, group("gpu")]
[metadata("id=gpu.cloth-mesh-output", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-cloth")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-cloth-mesh-output:
    cargo test -p acacia-rendering3d-shader-aot --no-default-features --features acacia-cloth --test integration --locked -- cloth_output::

# shader GPU variant-cache tests
[private, group("gpu")]
[metadata("id=gpu.shader-variant-cache", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-shader-variant-cache:
    cargo test -p acacia-shader --lib variant_cache::tests:: --locked --

# tilemap GPU frame-upload and atlas-upload tests
[private, group("gpu")]
[metadata("id=gpu.tilemap-frame-upload", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-tilemap-frame-upload:
    cargo test -p acacia-tilemap --features shader-authoring --lib --locked -- gpu_frame::tests:: atlas_upload::tests::

# Terrain2D painter order and mapped normals
[private, group("gpu")]
[metadata("id=gpu.terrain2d", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-lighting2d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-terrain2d:
    cargo test -p acacia-terrain2d-shader-aot --no-default-features --features acacia-lighting2d --test integration --locked -- terrain2d::

# Light2D plugin GPU bootstrap contract
[private, group("gpu")]
[metadata("id=gpu.light2d-plugin", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-light2d-plugin:
    cargo test -p acacia-light2d --test integration plugin::light2d_plugin_bootstraps_gpu_resources_when_device_present --locked -- --exact

# Tilemap3D chunks drawn as static instance batches
[private, group("gpu")]
[metadata("id=gpu.tilemap3d", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-tilemap3d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-tilemap3d:
    cargo test -p acacia-tilemap2d-shader-aot --no-default-features --features acacia-tilemap3d --test integration --locked -- tilemap3d_frame::

# Water Stockham FFT cascades
[private, group("gpu")]
[metadata("id=gpu.water-cascades", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-water-cascades:
    cargo test --locked -p acacia-water --features runtime-render --lib gpu_cascades:: --

# 3D terrain GPU storage, uploads and shadow view on a real device
[private, group("gpu")]
[metadata("id=gpu.terrain-render3d", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-terrain-render3d:
    cargo test -p acacia-terrain --no-default-features --features render-3d,shader-authoring --lib gpu_tests:: --locked --

# Post-processing GPU passes, warmup, exposure, volumetric shadows and SSR on a real device
[private, group("gpu")]
[metadata("id=gpu.post-passes", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-rendering3d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-post-passes:
    cargo test -p acacia-post --features post3d,shader-authoring --lib gpu_tests:: --locked --
