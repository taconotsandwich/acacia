# Probe-volume atlas texels and table uploaded for indirect lighting
[private, group("gpu")]
[metadata("id=gpu.lighting-indirect", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-lighting-indirect:
    cargo test -p acacia-environment-shader-aot --test integration --locked -- lighting::indirect::

# Area, sphere, spot and sun lights on PBR surfaces against their integrated light, and the clusters
[private, group("gpu")]
[metadata("id=gpu.lighting-direct", "timeout=600", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-lighting-direct:
    cargo test -p acacia-environment-shader-aot --test integration --locked -- lighting::direct::

# material texture instance ownership and reload contract
[private, group("gpu")]
[metadata("id=gpu.material-texture-lifetime", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-texture-lifetime:
    cargo test -p acacia-material --features shader-authoring --lib --locked -- --exact draw::material_bind_groups::tests::texture_lifetime::material_slots_keep_distinct_instances_of_the_same_texture_alive shader_graph::pipeline::tests::graph_pipeline_reuses_gpu_cache_across_cutoffs draw::material_bind_groups::graph::tests::color_space::reflected_textures_upload_and_remain_live_in_their_declared_colour_space surface_programs::tests::pbr_programs_share_instances_and_isolate_generations_and_layouts surface_programs::tests::unlit_programs_share_instances_and_isolate_generations_layouts_and_targets surface_programs::tests::draws_resolve_their_own_program_and_batches_split_between_programs

# per-object material groups: built from the overrides and rebuilt when an input changes
[private, group("gpu")]
[metadata("id=gpu.material-object-groups", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-object-groups:
    cargo test -p acacia-material --lib draw::material_bind_groups::object_materials::tests:: --locked

# Check material sky cubemap ownership.
[private, group("gpu")]
[metadata("id=gpu.material-sky-cubemap", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-sky-cubemap:
    cargo test -p acacia-material --lib skybox_load::tests::gpu:: --locked

# Check that the reflection probe table empties with its last probe.
[private, group("gpu")]
[metadata("id=gpu.material-reflection-table", "timeout=300", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-reflection-table:
    cargo test -p acacia-material --lib reflections::prepare::tests:: --locked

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
    cargo test -p acacia-material --lib --locked -- --exact systems::camera_renderer_tests::render3d_pipeline_builds_each_camera_with_its_renderer systems::camera_renderer_tests::the_camera_3d_frame_steps_run_before_the_outputs_that_read_them

# material LOD mesh GPU resolution contract
[private, group("gpu")]
[metadata("id=gpu.material-lod-mesh", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-material-lod-mesh:
    cargo test -p acacia-material --lib --locked -- --exact systems::tests::resolve_lod_gpu_mesh_swaps_to_selected_lod_with_fallbacks systems::tests::lod_crossfade::frame_collection_draws_both_levels_of_a_crossfading_mesh systems::tests::lod_crossfade::camera_collection_draws_both_levels_of_a_crossfading_mesh pbr_features::tests::draw_pbr_reports_whether_every_draw_was_encoded

# Check light draw resource ownership.
[private, group("gpu")]
[metadata("id=gpu.light-draw-resources", "timeout=600", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-light-draw-resources:
    cargo test -p acacia-light2d --lib render_feature::tests::resources:: --locked

# Material pipeline rebuild through rendering3d-ffi on a real GPU
[private, group("gpu")]
[metadata("id=gpu.rendering3d-ffi-pipeline", "timeout=300", "host=per-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-rendering3d-ffi-pipeline:
    cargo test -p acacia-rendering3d-ffi --lib gpu_tests:: --locked --
