# Probe-volume atlas texels and table uploaded for indirect lighting
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.lighting-indirect", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-lighting-indirect:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- lighting::indirect::

# Area, sphere, spot and sun lights on PBR surfaces against their integrated light, and the clusters
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.lighting-direct", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-lighting-direct:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-shader-aot --test integration --locked -- lighting::direct::

# material texture instance ownership and reload contract
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.material-texture-lifetime", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-texture-lifetime:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib draw::material_bind_groups::tests::texture_lifetime::material_slots_keep_distinct_instances_of_the_same_texture_alive --locked -- --exact

# Check material sky cubemap ownership.
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.material-sky-cubemap", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-sky-cubemap:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib skybox_load::tests::gpu:: --locked

# cloud noise volume upload contract
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.environment-cloud-noise", "timeout=900", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-environment-cloud-noise:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-environment --features runtime-render --lib cloud_noise_upload::tests:: --locked

# atmosphere tables and the physical sky against the CPU model
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.environment-luts", "timeout=900", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-environment-luts:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-environment --features runtime-render --lib gpu_tests:: --locked

# photometric light upload contract
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.material-light-upload", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-light-upload:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib lit_plugin::tests::prepare_lights_ --locked --

# per-camera renderer choice contract
[private]
[group("gpu"), group("dev-only-host")]
[metadata("id=gpu.material-camera-renderer", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-camera-renderer:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib systems::camera_renderer_tests::render3d_pipeline_builds_each_camera_with_its_renderer --locked -- --exact

# material LOD mesh GPU resolution contract
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.material-lod-mesh", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-lod-mesh:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib systems::tests::resolve_lod_gpu_mesh_swaps_to_selected_lod_with_fallbacks --locked -- --exact

# material instance buffer upload dedup contract
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.material-instance-upload-dedup", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-instance-upload-dedup:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib instance_gpu_buffer::tests::unchanged_instances_do_not_queue_another_upload --locked -- --exact

# batched unlit vertex-override exclusion contract
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.material-unlit-vertex-override", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-unlit-vertex-override:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-material --lib gpu_driven_unlit::live::tests::vertex_overridden_entity_stays_on_legacy_unlit_path --locked -- --exact

# Check light draw resource ownership.
[private]
[group("gpu"), group("host")]
[metadata("id=gpu.light-draw-resources", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-light-draw-resources:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-light2d --lib render_feature::tests::resources:: --locked
