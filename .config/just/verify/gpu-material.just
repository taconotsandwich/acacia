# Probe-volume atlas texels and table uploaded for indirect lighting
[private, group("gpu")]
[metadata("id=gpu.lighting-indirect", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-lighting-indirect:
    cargo test -p acacia-environment3d-shader-aot --test integration --locked -- lighting::indirect::

# Area, sphere, spot and sun lights on PBR surfaces against their integrated light, and the clusters
[private, group("gpu")]
[metadata("id=gpu.lighting-direct", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-lighting-direct:
    cargo test -p acacia-environment3d-shader-aot --test integration --locked -- lighting::direct::

# material texture instance ownership and reload contract
[private, group("gpu")]
[metadata("id=gpu.material-texture-lifetime", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-texture-lifetime:
    cargo test -p acacia-material --lib draw::material_bind_groups::tests::texture_lifetime::material_slots_keep_distinct_instances_of_the_same_texture_alive --locked -- --exact

# Check material sky cubemap ownership.
[private, group("gpu")]
[metadata("id=gpu.material-sky-cubemap", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-sky-cubemap:
    cargo test -p acacia-material --lib skybox_load::tests::gpu:: --locked

# cloud noise volume upload contract
[private, group("gpu")]
[metadata("id=gpu.environment-cloud-noise", "timeout=900", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-environment-cloud-noise:
    cargo test -p acacia-environment --features runtime-render --lib cloud_noise_upload::tests:: --locked

# atmosphere tables and the physical sky against the CPU model
[private, group("gpu")]
[metadata("id=gpu.environment-luts", "timeout=900", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-environment-luts:
    cargo test -p acacia-environment --features runtime-render --lib gpu_tests:: --locked

# photometric light upload contract
[private, group("gpu")]
[metadata("id=gpu.material-light-upload", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-light-upload:
    cargo test -p acacia-material --lib lit_plugin::tests::prepare_lights_ --locked --

# per-camera renderer choice contract
[private, group("gpu")]
[metadata("id=gpu.material-camera-renderer", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-camera-renderer:
    cargo test -p acacia-material --lib systems::camera_renderer_tests::render3d_pipeline_builds_each_camera_with_its_renderer --locked -- --exact

# material LOD mesh GPU resolution contract
[private, group("gpu")]
[metadata("id=gpu.material-lod-mesh", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-lod-mesh:
    cargo test -p acacia-material --lib --locked -- --exact systems::tests::resolve_lod_gpu_mesh_swaps_to_selected_lod_with_fallbacks systems::tests::lod_crossfade::frame_collection_draws_both_levels_of_a_crossfading_mesh systems::tests::lod_crossfade::camera_collection_draws_both_levels_of_a_crossfading_mesh gpu_driven_lit::tests::crossfading_lit_entity_stays_on_legacy_lit_path pbr_features::tests::draw_pbr_reports_whether_every_draw_was_encoded

# material instance buffer upload dedup contract
[private, group("gpu")]
[metadata("id=gpu.material-instance-upload-dedup", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-instance-upload-dedup:
    cargo test -p acacia-material --lib instance_gpu_buffer::tests::unchanged_instances_do_not_queue_another_upload --locked -- --exact

# batched unlit vertex-override exclusion contract
[private, group("gpu")]
[metadata("id=gpu.material-unlit-vertex-override", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-unlit-vertex-override:
    cargo test -p acacia-material --lib gpu_driven_unlit::live::tests::vertex_overridden_entity_stays_on_legacy_unlit_path --locked -- --exact

# Check light draw resource ownership.
[private, group("gpu")]
[metadata("id=gpu.light-draw-resources", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-light-draw-resources:
    cargo test -p acacia-light2d --lib render_feature::tests::resources:: --locked
