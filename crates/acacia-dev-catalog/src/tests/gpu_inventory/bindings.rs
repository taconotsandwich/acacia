// Each GPU source and the required steps that run it: one step for a test
// of the abstraction, which takes an adapter of either class, or a mac and a
// linux step for a backend test that picks its adapter class itself.
#[cfg(test)]
#[rustfmt::skip]
pub(crate) const GPU_SOURCE_BINDINGS: &[(&str, &[&str])] = &[
    ("crates/acacia-rendering-shader-aot/tests/integration/msaa_depth/nearest_sample.rs", &["gpu.msaa-depth"]),
    ("crates/acacia-tilemap2d-shader-aot/tests/integration/tilemap3d_frame.rs", &["gpu.tilemap3d"]),
    ("crates/acacia-runtime/src/tests/render2d.rs", &["gpu.runtime-camera2d-jobs"]),
    ("crates/acacia-post-shader-aot/tests/integration/output_sizing.rs", &["gpu.output-sizing"]),
    ("crates/acacia-rendering-shader-aot/tests/integration/graph_volumes.rs", &["gpu.graph-volumes"]),
    ("crates/acacia-rendering-shader-aot/tests/integration/compute_storage.rs", &["gpu.compute-storage-textures"]),
    ("crates/acacia-post-shader-aot/tests/integration/capture_outputs.rs", &["gpu.capture-outputs"]),
    ("crates/acacia-post-shader-aot/tests/integration/capture_outputs/post_filters.rs", &["gpu.capture-outputs"]),
    ("crates/acacia-rendering-shader-aot/tests/integration/kept_passes.rs", &["gpu.kept-passes"]),
    ("crates/acacia-rendering-shader-aot/tests/integration/frame_passes.rs", &["gpu.frame-passes"]),
    ("crates/acacia-rendering-shader-aot/tests/integration/frame_passes/filters.rs", &["gpu.frame-passes"]),
    ("crates/acacia-rendering-shader-aot/tests/integration/frame_passes/keyed_sort.rs", &["gpu.frame-passes"]),
    ("crates/acacia-rendering-shader-aot/tests/integration/frame_passes/selection_outline.rs", &["gpu.frame-passes"]),
    ("crates/acacia-rendering-shader-aot/tests/integration/frame_passes/world_text.rs", &["gpu.frame-passes"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/temporal_views.rs", &["gpu.temporal-views"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/temporal_views/cut.rs", &["gpu.temporal-views"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/auto_exposure.rs", &["gpu.auto-exposure"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/volumetric_fog.rs", &["gpu.volumetric-fog"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/volumetric_fog/builds.rs", &["gpu.volumetric-fog-builds"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/volumetric_fog/shadows.rs", &["gpu.volumetric-fog"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/volumetric_fog/lighting.rs", &["gpu.volumetric-fog"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/static_instances.rs", &["gpu.static-instances"]),
    ("crates/acacia-environment/src/tests/cloud_noise_upload/mod.rs", &["gpu.environment-cloud-noise"]),
    ("crates/acacia-environment/src/tests/gpu/mod.rs", &["gpu.environment-luts"]),
    ("crates/acacia-environment/src/tests/gpu/cloud_temporal/zones.rs", &["gpu.environment-luts"]),
    ("crates/acacia-environment/src/tests/gpu/cloud_temporal/lifecycle.rs", &["gpu.environment-luts"]),
    ("crates/acacia-environment/src/tests/gpu/cloud_temporal/convergence.rs", &["gpu.environment-luts"]),
    ("crates/acacia-environment/src/tests/gpu/cloud_temporal/support.rs", &["gpu.environment-luts"]),
    ("crates/acacia-environment/src/tests/cloud_shadows/volume.rs", &["gpu.environment-luts"]),
    ("crates/acacia-environment/src/tests/cloud_shadows/heights.rs", &["gpu.environment-luts"]),
    ("crates/acacia-environment/src/tests/cloud_shadows/filter.rs", &["gpu.environment-luts"]),
    ("crates/acacia-environment/src/tests/cloud_shadows/gpu.rs", &["gpu.environment-luts"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/mesh_deform.rs", &["gpu.animation-morph-target"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/cloth_output.rs", &["gpu.cloth-mesh-output"]),
    ("crates/acacia-rendering-editor/src/tests/offscreen_render/render_errors.rs", &["gpu.render-frame-outcomes"]),
    ("crates/acacia-editor-app/examples/editor_perf/tests.rs", &["gpu.editor-perf"]),
    ("crates/acacia-editor-app/src/tests/surfaces/texture_publication.rs", &["gpu.shell-viewport-model"]),
    ("crates/acacia-editor-app/tests/integration/main.rs", &["gpu.shell-viewport-model"]),
    ("crates/acacia-editor-app/tests/integration/photometric_exposure.rs", &["gpu.shell-viewport-model"]),
    ("crates/acacia-editor-app/tests/integration/play_overlay.rs", &["gpu.shell-viewport-model"]),
    ("crates/acacia-editor-app/tests/integration/texture_sources.rs", &["gpu.shell-viewport-model"]),
    ("crates/acacia-editor-integration/tests/integration/package_parity.rs", &["gpu.integration-package-parity"]),
    ("crates/acacia-editor-integration/tests/integration/project_frames.rs", &["gpu.integration-project-frames"]),
    ("crates/acacia-editor-integration/tests/integration/render_frame.rs", &["gpu.integration-render-frame"]),
    (
        "crates/acacia-editor-integration/tests/integration/render_frame/game_view.rs",
        &["gpu.integration-render-frame"],
    ),
    (
        "crates/acacia-editor-integration/tests/integration/render_frame/game_view_camera_effects.rs",
        &["gpu.integration-render-frame"],
    ),
    (
        "crates/acacia-editor-integration/tests/integration/render_frame/game_view_sky.rs",
        &["gpu.integration-render-frame"],
    ),
    (
        "crates/acacia-editor-integration/tests/integration/render_frame/game_view_water.rs",
        &["gpu.integration-render-frame"],
    ),
    (
        "crates/acacia-editor-integration/tests/integration/render_frame/player_parity.rs",
        &["gpu.integration-render-frame"],
    ),
    (
        "crates/acacia-editor-integration/tests/integration/render_frame/scene_readiness.rs",
        &["gpu.integration-render-frame"],
    ),
    (
        "crates/acacia-editor-integration/tests/integration/render_frame/shared_frames.rs",
        &["gpu.integration-render-frame"],
    ),
    (
        "crates/acacia-editor-integration/tests/integration/rendered_geometry.rs",
        &["gpu.integration-rendered-geometry"],
    ),
    (
        "crates/acacia-editor-integration/tests/integration/rendered_geometry/activity.rs",
        &["gpu.integration-rendered-geometry"],
    ),
    (
        "crates/acacia-editor-integration/tests/integration/rendered_geometry/imported_fbx.rs",
        &["gpu.integration-rendered-geometry"],
    ),
    ("crates/acacia-gpu/src/tests/bind_group_store/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/buffer_pool/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/buffer_store/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/compute_buffer/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/compute_shader/dispatch.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/compute_shader/registry.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/compute_shader/reload.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/frame_slots/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/frame_upload_batch/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/plugin/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/readback/registry/texture.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/runtime_render_texture/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/runtime_texture/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/sampler_cache/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/streamed_buffer/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/shared_texture/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/texture_exchange/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/texture_pool/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/texture_store/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/tests/integration/gpu_phase_gate.rs", &["gpu.phase-gate"]),
    ("crates/acacia-gpu/tests/integration/gpu_stress.rs", &["gpu.stress"]),
    ("crates/acacia-gpu/tests/integration/ordered_backend_recording.rs", &["gpu.ordered-backend-recording"]),
    ("crates/acacia-gpu/tests/integration/texture_readback.rs", &["gpu.texture-readback"]),
    ("crates/acacia-gpu/tests/integration/transfer_statistics.rs", &["gpu.transfer-statistics"]),
    ("crates/acacia-gpu/tests/integration/upload_copies.rs", &["gpu.upload-copies"]),
    ("crates/acacia-gpu-test-support/src/tests/lib/probe.rs", &["gpu.gpu-test-support-library"]),
    ("crates/acacia-light2d/tests/integration/plugin.rs", &["gpu.light2d-plugin"]),
    ("crates/acacia-light2d/src/tests/render_feature/resources.rs", &["gpu.light-draw-resources"]),
    ("crates/acacia-light2d/src/tests/render_feature/resources/cookies.rs", &["gpu.light-draw-resources"]),
    ("crates/acacia-material/src/tests/draw/material_bind_groups/object_materials.rs", &["gpu.material-object-groups"]),
    (
        "crates/acacia-material/src/tests/draw/material_bind_groups/texture_lifetime.rs",
        &["gpu.material-texture-lifetime"],
    ),
    (
        "crates/acacia-material/src/tests/draw/material_bind_groups/authored_color_space.rs",
        &["gpu.material-texture-lifetime"],
    ),
    ("crates/acacia-material/src/tests/surface_programs/mod.rs", &["gpu.material-texture-lifetime"]),
    ("crates/acacia-material/src/tests/lit_plugin/mod.rs", &["gpu.material-light-upload"]),
    ("crates/acacia-material/src/tests/lit_plugin/cloud_cookie.rs", &["gpu.material-light-upload"]),
    ("crates/acacia-material/src/tests/lit_plugin/cookies.rs", &["gpu.material-light-upload"]),
    ("crates/acacia-material/src/tests/pbr_features/mod.rs", &["gpu.material-lod-mesh"]),
    ("crates/acacia-material/src/tests/reflections/prepare.rs", &["gpu.material-reflection-table"]),
    ("crates/acacia-material/src/tests/skybox_load/gpu.rs", &["gpu.material-sky-cubemap"]),
    ("crates/acacia-material/src/tests/systems/camera_renderer_tests/mod.rs", &["gpu.material-camera-renderer"]),
    ("crates/acacia-material/src/tests/systems/lod_crossfade.rs", &["gpu.material-lod-mesh"]),
    ("crates/acacia-material/src/tests/systems/mod.rs", &["gpu.material-lod-mesh"]),
    ("crates/acacia-post/src/tests/gpu/mod.rs", &["gpu.post-passes"]),
    ("crates/acacia-post/src/tests/gpu/composite.rs", &["gpu.post-passes"]),
    ("crates/acacia-post/src/tests/gpu/ssr.rs", &["gpu.post-passes"]),
    ("crates/acacia-post/src/tests/gpu/volumetric.rs", &["gpu.post-passes"]),
    (
        "crates/acacia-render-integration/tests/integration/particle_dimensions.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/particle_dimensions/downlevel_storage_buffers.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/compute_bridge.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/frame_streaming/gpu_cull.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/frame_streaming/immediate.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/frame_streaming/light2d.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/frame_streaming/line.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/frame_streaming/material.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/frame_streaming/post.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/frame_streaming/terrain.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/frame_streaming/vfx.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/camera_effects.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/decals.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/depth_precision.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/emissive.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/gizmos2d.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/jitter.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/lighting.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/material_colors.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/multisampling.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/output_preparation.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/project_lighting.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/rendering_path.rs",
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/area_shadows.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/area_shadows/bias.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/area_shadows/lifetime.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/contact_shadows.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/rendering_path/lobes.rs",
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/light_bake_mode.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/light_cookies.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/local_shadow_bias.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/occlusion.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/occlusion/casters.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/shadow_casting_mode.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/shadow_casting_mode/point_winding.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/shadow_casting_mode/receive.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/shadow_clearing.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/sun_shadow_bias.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/rendering_path/terrain_shadows.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/authored_surface.rs",
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/authored_surface/composition.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/shader_graph.rs",
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/shader_graph/lobes.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/shader_graph/normals.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/shader_graph/parameters.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/shader_graph/sampling.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/shader_graph/screen_position.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/target_settings.rs",
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_jobs/target_settings/environment_effects.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/terrain.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/terrain/lighting.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/terrain/views.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/vfx_depth.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/viewports.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/window_main_camera.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/world_sprites.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_jobs/zones.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_ui.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_ui/camera_frame.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_ui/formats.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/mixed_camera_ui/ui_particles.rs",
        &["gpu.render-integration"],
    ),
    (
        concat!(
            "crates/acacia-render-integration/tests/integration/",
            "shader_scenes/mixed_camera_ui/ui_sort_interleaving.rs",
        ),
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_camera_jobs.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_camera_jobs/lighting.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_camera_jobs/output_stage.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_camera_jobs/output_stage/upscale.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_camera_jobs/post_chain.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_camera_jobs/shadows.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_camera_jobs/sort_layers.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_camera_jobs/sort_layers/special.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_camera_jobs/spot_lights.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_camera_jobs/vfx.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_frame.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_frame/sprite_gpu_sort.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render2d_frame/tilemap_cells.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render3d_bindings.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/render_pass_scenes.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/skeleton2d.rs",
        &["gpu.render-integration"],
    ),
    (
        "crates/acacia-render-integration/tests/integration/shader_scenes/skeleton2d/grouped.rs",
        &["gpu.render-integration"],
    ),
    ("crates/acacia-render/src/tests/allocator/mod.rs", &["gpu.render-allocator"]),
    ("crates/acacia-render/src/tests/allocator/reuse.rs", &["gpu.render-allocator"]),
    ("crates/acacia-render/src/tests/execute/mod.rs", &["gpu.render-execute"]),
    ("crates/acacia-render/src/tests/execute/depth_array.rs", &["gpu.render-execute"]),
    ("crates/acacia-render/src/tests/gpu_profiler/native.rs", &["gpu.render-timestamps"]),
    ("crates/acacia-render/src/tests/screen_capture/mod.rs", &["gpu.render-execute"]),
    ("crates/acacia-render/src/tests/texture_resolve.rs", &["gpu.render-texture-resolve"]),
    ("crates/acacia-render/tests/integration/render_graph_phase_gate.rs", &["gpu.render-phase-gate"]),
    ("crates/acacia-render/tests/integration/render_graph_phase_gate/part_2.rs", &["gpu.render-phase-gate"]),
    ("crates/acacia-render2d/src/tests/gpu/filter_mode.rs", &["gpu.render2d-resources"]),
    ("crates/acacia-render2d/src/tests/gpu/mod.rs", &["gpu.render2d-resources"]),
    ("crates/acacia-render2d/src/tests/gpu/pixel_perfect.rs", &["gpu.render2d-resources"]),
    ("crates/acacia-render2d/src/tests/gpu/sorting_group.rs", &["gpu.render2d-resources"]),
    ("crates/acacia-render2d/src/tests/gpu/sprite_mask.rs", &["gpu.render2d-resources"]),
    ("crates/acacia-render3d/src/tests/gpu_cull/mod.rs", &["gpu.render3d-resources"]),
    ("crates/acacia-render3d/src/tests/gpu_mesh/lightmap_uv.rs", &["gpu.render3d-mesh-lightmap-uv"]),
    ("crates/acacia-render3d/src/tests/instance_table/mod.rs", &["gpu.render3d-resources"]),
    ("crates/acacia-render3d/src/tests/mesh_pool/mod.rs", &["gpu.render3d-resources"]),
    ("crates/acacia-render3d/src/tests/object_uniforms/mod.rs", &["gpu.render3d-resources"]),
    ("crates/acacia-rhi-ash/src/tests/vulkan/interop/mod.rs", &["gpu.rhi-ash-library"]),
    ("crates/acacia-rhi-wgpu/src/tests/factory/mod.rs", &["gpu.wgpu-timestamps", "gpu-software.wgpu-timestamps"]),
    (
        "crates/acacia-rhi-wgpu/src/tests/headless_tests/mod.rs",
        &["gpu.ordered-compute-readback", "gpu-software.ordered-compute-readback"],
    ),
    ("crates/acacia-rhi-wgpu/src/tests/timestamps/mod.rs", &["gpu.wgpu-timestamps", "gpu-software.wgpu-timestamps"]),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/direct/area.rs",
        &["gpu.lighting-direct"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/direct/cloud_shadows.rs",
        &["gpu.lighting-direct"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/direct/layers.rs",
        &["gpu.lighting-direct"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/direct/lookup.rs",
        &["gpu.lighting-direct"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/direct/clusters.rs",
        &["gpu.lighting-direct"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/direct/sources.rs",
        &["gpu.lighting-direct"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/probe_atlas.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/lightmaps.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/lightmaps_subsurface.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/probe_volumes.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/probe_volumes/behavior.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/realtime.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/realtime/bake.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/realtime/cloud_shadows.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/realtime/geometry.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/realtime/controls.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/realtime/controls/gpu_driven.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/realtime/controls/hdr_copy.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/reflections.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/ssr.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/ssr/history.rs",
        &["gpu.lighting-indirect"],
    ),
    (
        "crates/acacia-environment-shader-aot/tests/integration/lighting/indirect/sky.rs",
        &["gpu.lighting-indirect"],
    ),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/motion_blur.rs", &["gpu.motion-blur"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/motion_vectors.rs", &["gpu.motion-vectors"]),
    (
        "crates/acacia-rendering3d-shader-aot/tests/integration/motion_vectors/shader_graph.rs",
        &["gpu.motion-vectors-graph"],
    ),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/motion_vectors/cut.rs", &["gpu.motion-vectors"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/motion_vectors/skinned.rs", &["gpu.motion-vectors"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/motion_vectors/table.rs", &["gpu.motion-vectors"]),
    (
        "crates/acacia-rendering3d-shader-aot/tests/integration/motion_vectors/sprites.rs",
        &["gpu.motion-vectors-sprites"],
    ),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/motion_vectors/teleport.rs", &["gpu.motion-vectors"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/motion_vectors/water.rs", &["gpu.motion-vectors"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/temporal_aa.rs", &["gpu.temporal-aa"]),
    ("crates/acacia-rendering-shader-aot/tests/integration/msaa_depth.rs", &["gpu.msaa-depth"]),
    (
        "crates/acacia-rendering3d-shader-aot/tests/integration/pipeline_cache/pipeline_lifetime.rs",
        &["gpu.pipeline-cache"],
    ),
    (
        "crates/acacia-rendering3d-shader-aot/tests/integration/pipeline_cache/pipeline_warmup.rs",
        &["gpu.pipeline-cache"],
    ),
    (
        "crates/acacia-rendering3d-shader-aot/tests/integration/render3d_billboards.rs",
        &["gpu.render3d-lights"],
    ),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/render3d_bindings.rs", &["gpu.render3d-lights"]),
    (
        "crates/acacia-rendering3d-shader-aot/tests/integration/render3d_bindings/render3d/line_ribbons.rs",
        &["gpu.render3d-lights"],
    ),
    (
        "crates/acacia-rendering3d-shader-aot/tests/integration/render3d_bindings/render3d/water.rs",
        &["gpu.render3d-lights"],
    ),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/render3d_instanced_mesh.rs", &["gpu.render3d-lights"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/render3d_lights.rs", &["gpu.render3d-lights"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/render3d_material_overrides.rs", &["gpu.render3d-lights"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/render3d_opaque_batches.rs", &["gpu.render3d-lights"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/render3d_runtime_mesh.rs", &["gpu.render3d-lights"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/render3d_transparent.rs", &["gpu.render3d-lights"]),
    ("crates/acacia-rendering3d-shader-aot/tests/integration/render3d_view_cull.rs", &["gpu.render3d-lights"]),
    ("crates/acacia-terrain/src/tests/gpu/mod.rs", &["gpu.terrain-render3d"]),
    ("crates/acacia-terrain2d-shader-aot/tests/integration/terrain2d.rs", &["gpu.terrain2d"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/atlas_growth.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/backdrop.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/blend.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/canvas_lifecycle.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/canvas_scale.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/colors.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/custom_material.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/drop_shadow.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/gallery.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/glyph_alpha.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/gradients.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/glyph_snapping.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/image_mips.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/multi_window.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/render_textures.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/resize.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/retained_collections.rs", &["gpu.ui-pixels"]),
    (
        "crates/acacia-ui-shader-aot/tests/integration/ui_pixels/rounded_clips_and_borders.rs",
        &["gpu.ui-pixels"],
    ),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/shadows.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/small_images.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/streaming.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/target_formats.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/text_paint.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/texture_sources.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/transform3d.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/world_entries.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-ui-shader-aot/tests/integration/ui_pixels/world_text.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-vfx-shader-aot/tests/integration/vfx_particles.rs", &["gpu.particle-parity"]),
    ("crates/acacia-vfx-shader-aot/tests/integration/vfx_particles/conformance.rs", &["gpu.particle-parity"]),
    ("crates/acacia-vfx-shader-aot/tests/integration/vfx_particles/draw.rs", &["gpu.particle-parity"]),
    ("crates/acacia-vfx-shader-aot/tests/integration/vfx_particles2d.rs", &["gpu.particle-parity-2d"]),
    ("crates/acacia-vfx-shader-aot/tests/integration/vfx_depth_collision.rs", &["gpu.vfx-depth-collision"]),
    ("crates/acacia-shader/src/tests/variant_cache/mod.rs", &["gpu.shader-variant-cache"]),
    ("crates/acacia-tilemap/src/tests/atlas_upload/mod.rs", &["gpu.tilemap-frame-upload"]),
    ("crates/acacia-tilemap/src/tests/gpu_frame/mod.rs", &["gpu.tilemap-frame-upload"]),
    ("crates/acacia-ui-paint/src/tests/gpu_buffers/mod.rs", &["gpu.ui-view-slots"]),
    ("crates/acacia-ui-paint/tests/integration/layer_graph.rs", &["gpu.ui-layer-graph"]),
    ("crates/acacia-ui/tests/integration/scripting_ffi/render_texture.rs", &["gpu.ui-scripting-ffi-images"]),
    ("crates/acacia-vfx/src/tests/gpu/buffers/mod.rs", &["gpu.vfx-buffer-pool"]),
    ("crates/acacia-vfx/src/tests/render_gpu/mod.rs", &["gpu.vfx-dispatch"]),
    ("crates/acacia-video-vulkan/src/tests/backend.rs", &["gpu.video-vulkan-decode"]),
    ("crates/acacia-video-vulkan/src/tests/conformance.rs", &["gpu.video-vulkan-decode"]),
    ("crates/acacia-video-vulkan/src/tests/session/resources.rs", &["gpu.video-vulkan-decode"]),
    ("crates/acacia-video-vulkan/src/tests/session/ring.rs", &["gpu.video-vulkan-decode"]),
    ("crates/acacia-water/src/tests/gpu_cascades.rs", &["gpu.water-cascades"]),
    ("crates/acacia-winit/src/tests/capture/mod.rs", &["gpu.window-frame-capture"]),
    ("crates/acacia-rendering-editor/src/tests/present.rs", &["gpu.host-play-cpu"]),
    (
        "crates/acacia-rendering-editor/src/tests/authored_material_gpu_tests/surfaces.rs",
        &["gpu.host-play-cpu"],
    ),
    ("crates/acacia-rendering-editor/src/tests/presented_game_view.rs", &["gpu.host-play-cpu"]),
    ("crates/acacia-rendering-editor/src/tests/presented_game_view/shared_frames.rs", &["gpu.host-play-cpu"]),
    ("crates/acacia-rendering-editor/src/tests/render_tick_gpu.rs", &["gpu.host-play-child"]),
    (
        "crates/acacia-rendering-editor/src/tests/viewport/capture/convergence.rs",
        &["gpu.project-tests-viewport-capture"],
    ),
    (
        "crates/acacia-world-view-integration/tests/integration/world_view_rendering2d_environment3d/scene_sky.rs",
        &["gpu.world-view-rendering2d-environment3d"],
    ),
    (
        "crates/acacia-world-view-integration/tests/integration/world_view_rendering2d_ui/import_catalog.rs",
        &["gpu.world-view-rendering2d-ui"],
    ),
    (
        "crates/acacia-world-view-integration/tests/integration/world_view_rendering_dimensions/capture.rs",
        &["gpu.world-view-rendering-dimensions"],
    ),
    (
        "crates/acacia-world-view-integration/tests/integration/world_view_rendering_dimensions/scene_view2d.rs",
        &["gpu.world-view-rendering-dimensions"],
    ),
    (
        concat!(
            "crates/acacia-world-view-integration/tests/integration/",
            "world_view_rendering_navigation3d/navigation_overlay_tests.rs",
        ),
        &["gpu.world-view-rendering-navigation3d"],
    ),
    (
        "crates/acacia-world-view-integration/tests/integration/world_view_rendering_rendering2d/capture.rs",
        &["gpu.world-view-rendering2d"],
    ),
    (
        "crates/acacia-world-view-integration/tests/integration/world_view_rendering_rendering2d/first_frame.rs",
        &["gpu.world-view-rendering2d"],
    ),
    (
        "crates/acacia-world-view-integration/tests/integration/world_view_rendering_terrain2d/terrain2d.rs",
        &["gpu.world-view-rendering-terrain2d"],
    ),
    (
        "crates/acacia-world-view-integration/tests/integration/world_view_rendering_terrain3d/terrain3d.rs",
        &["gpu.world-view-rendering-terrain3d"],
    ),
    (
        "crates/acacia-world-view-integration/tests/integration/world_view_rendering_tilemap3d/tilemap3d.rs",
        &["gpu.world-view-rendering-tilemap3d"],
    ),
    (
        "crates/acacia-world-view-integration/tests/integration/world_view_rendering_ui/import_catalog.rs",
        &["gpu.world-view-rendering-ui"],
    ),
    (
        "crates/acacia-world-view-integration/tests/integration/world_view_tilemap_rendering3d/capture.rs",
        &["gpu.world-view-tilemap-rendering3d"],
    ),
    (
        "crates/acacia-compute-ffi/tests/integration/readback.rs",
        &["gpu.compute-ffi-readback"],
    ),
    (
        "crates/acacia-environment-editor/tests/integration/capture_convergence.rs",
        &["gpu.environment3d-viewport"],
    ),
    (
        "crates/acacia-rendering-editor/tests/integration/runtime_present.rs",
        &["gpu.runtime-present"],
    ),
    (
        "crates/acacia-ui-editor/tests/integration/runtime_ui.rs",
        &["gpu.runtime-ui"],
    ),
    (
        "crates/acacia-rendering-ffi/tests/integration/readback.rs",
        &["gpu.rendering-ffi-readback"],
    ),
    (
        "crates/acacia-rendering3d-ffi/src/tests/gpu.rs",
        &["gpu.rendering3d-ffi-pipeline"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_post/capture_convergence.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_post/coordinator.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/agentic_offscreen.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/authoring_overlay.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/capture.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/model_thumbnails.rs",
        &["gpu.host-model-thumbnails"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/preview_markers.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/readback_presentation.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/render_tick_gpu.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/selection_outline.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/startup.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/texture_presentation.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/tool_drawing.rs",
        &["gpu.rendering3d-viewport"],
    ),
    (
        concat!(
            "crates/acacia-rendering3d-editor/tests/integration/world_view_rendering_rendering3d/",
            "world_loading_canonical_fragment_tests.rs",
        ),
        &["gpu.rendering3d-viewport"],
    ),
    (
        "crates/acacia-rendering3d-editor/tests/integration/world_view_tweening_rendering3d.rs",
        &["gpu.rendering3d-viewport-tweening"],
    ),
    ("crates/acacia-cli/tests/integration/linux_export.rs", &["linux.cli-export"]),
    ("crates/acacia-cli/tests/integration/linux_editor_hierarchy.rs", &["linux.editor-hierarchy"]),
];
