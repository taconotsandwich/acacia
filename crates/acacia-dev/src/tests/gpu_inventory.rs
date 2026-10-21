const GPU_PROBE_TEST_SOURCE_INVENTORY: &[&str] = &[
    "crates/acacia-shader-aot/tests/integration/output_sizing.rs",
    "crates/acacia-shader-aot/tests/integration/graph_volumes.rs",
    "crates/acacia-shader-aot/tests/integration/capture_outputs.rs",
    "crates/acacia-shader-aot/tests/integration/static_instances.rs",
    "crates/acacia-environment/src/tests/cloud_noise_upload/mod.rs",
    "crates/acacia-animation3d/src/tests/systems/render_targets.rs",
    "crates/acacia-cloth/src/tests/mesh_output/mod.rs",
    "crates/acacia-editor-runtime/src/tests/full/package_parity.rs",
    "crates/acacia-editor-runtime/src/tests/full/present.rs",
    "crates/acacia-editor-runtime/tests/project_frames/main.rs",
    "crates/acacia-editor-runtime/tests/render_frame.rs",
    "crates/acacia-editor-runtime/tests/render_frame/activity.rs",
    "crates/acacia-editor-runtime/tests/render_frame/game_view.rs",
    "crates/acacia-editor-runtime/tests/render_frame/imported_fbx.rs",
    "crates/acacia-editor-runtime/tests/render_frame/player_parity.rs",
    "crates/acacia-editor-runtime/tests/render_frame/scene_readiness.rs",
    "crates/acacia-editor-runtime/tests/render_frame/shared_frames.rs",
    "crates/acacia-editor-host/src/tests/model_thumbnails.rs",
    "crates/acacia-editor-host/src/tests/viewport_preview.rs",
    "crates/acacia-editor-host/src/tests/timeline_scrub.rs",
    "crates/acacia-editor-host/src/tests/viewport/capture.rs",
    "crates/acacia-editor-host/src/tests/viewport/first_frame.rs",
    "crates/acacia-editor-host/src/tests/viewport/navigation_overlay_tests/mod.rs",
    "crates/acacia-editor-host/src/tests/viewport/scene_view_2d.rs",
    "crates/acacia-editor-host/src/tests/viewport/texture_presentation.rs",
    "crates/acacia-editor-host/src/tests/readback_presentation.rs",
    "crates/acacia-editor-host/src/tests/render_tick.rs",
    "crates/acacia-editor-host/src/tests/startup.rs",
    "crates/acacia-editor-host/src/tests/presented_game_view.rs",
    "crates/acacia-editor-host/src/tests/presented_game_view/shared_frames.rs",
    "crates/acacia-editor-host/src/tests/viewport/world_loading/canonical_fragment_tests/mod.rs",
    "crates/acacia-editor-host/src/tests/viewport_world/app/mod.rs",
    "crates/acacia-editor-app/assets/scripts/rust/examples/editor_perf/tests.rs",
    "crates/acacia-editor-app/src/tests/surfaces/texture_publication.rs",
    "crates/acacia-editor-app/tests/integration/main.rs",
    "crates/acacia-editor-app/tests/integration/photometric_exposure.rs",
    "crates/acacia-editor-app/tests/integration/play_overlay.rs",
    "crates/acacia-editor-app/tests/integration/texture_sources.rs",
    "crates/acacia-gpu-test-support/tests/integration/main.rs",
    "crates/acacia-gpu/src/tests/bind_group_store/mod.rs",
    "crates/acacia-gpu/src/tests/buffer_pool/mod.rs",
    "crates/acacia-gpu/src/tests/buffer_store/mod.rs",
    "crates/acacia-gpu/src/tests/compute_buffer/mod.rs",
    "crates/acacia-gpu/src/tests/compute_shader/dispatch.rs",
    "crates/acacia-gpu/src/tests/compute_shader/registry.rs",
    "crates/acacia-gpu/src/tests/frame_slots/mod.rs",
    "crates/acacia-gpu/src/tests/frame_upload_batch/mod.rs",
    "crates/acacia-gpu/src/tests/plugin/mod.rs",
    "crates/acacia-gpu/src/tests/render_texture/mod.rs",
    "crates/acacia-gpu/src/tests/runtime_texture/mod.rs",
    "crates/acacia-gpu/src/tests/sampler_cache/mod.rs",
    "crates/acacia-gpu/src/tests/streamed_buffer/mod.rs",
    "crates/acacia-gpu/src/tests/shared_texture/mod.rs",
    "crates/acacia-gpu/src/tests/texture_exchange/mod.rs",
    "crates/acacia-gpu/src/tests/texture_pool/mod.rs",
    "crates/acacia-gpu/src/tests/texture_store/mod.rs",
    "crates/acacia-gpu/tests/integration/gpu_phase_gate.rs",
    "crates/acacia-gpu/tests/integration/gpu_stress.rs",
    "crates/acacia-gpu/tests/integration/ordered_backend_recording.rs",
    "crates/acacia-gpu/tests/integration/texture_readback.rs",
    "crates/acacia-gpu/tests/integration/transfer_statistics.rs",
    "crates/acacia-gpu/tests/integration/upload_copies.rs",
    "crates/acacia-light2d/tests/integration/plugin.rs",
    "crates/acacia-material/src/tests/draw/material_bind_groups/texture_lifetime.rs",
    "crates/acacia-material/src/tests/gpu_driven_unlit/live/mod.rs",
    "crates/acacia-material/src/tests/instance_gpu_buffer/mod.rs",
    "crates/acacia-material/src/tests/lit_plugin/mod.rs",
    "crates/acacia-material/src/tests/skybox_load/gpu.rs",
    "crates/acacia-material/src/tests/systems/camera_renderer_tests/mod.rs",
    "crates/acacia-material/src/tests/systems/mod.rs",
    "crates/acacia-render/src/tests/allocator/mod.rs",
    "crates/acacia-render/src/tests/execute/mod.rs",
    "crates/acacia-render/src/tests/gpu_profiler/native.rs",
    "crates/acacia-render/tests/integration/render_graph_phase_gate.rs",
    "crates/acacia-render/tests/integration/render_graph_phase_gate/part_2.rs",
    "crates/acacia-render3d/src/tests/gpu_mesh/lightmap_uv.rs",
    "crates/acacia-rhi-ash/src/tests/vulkan/interop/mod.rs",
    "crates/acacia-rhi-wgpu/src/tests/headless_tests/mod.rs",
    "crates/acacia-rhi-wgpu/src/tests/timestamps/mod.rs",
    "crates/acacia-scripting-ffi/src/tests/ffi/compute/mod.rs",
    "crates/acacia-shader-aot/tests/integration/frame_streaming/gpu_cull.rs",
    "crates/acacia-shader-aot/tests/integration/frame_streaming/immediate.rs",
    "crates/acacia-shader-aot/tests/integration/frame_streaming/light2d.rs",
    "crates/acacia-shader-aot/tests/integration/frame_streaming/line.rs",
    "crates/acacia-shader-aot/tests/integration/frame_streaming/material.rs",
    "crates/acacia-shader-aot/tests/integration/frame_streaming/post.rs",
    "crates/acacia-shader-aot/tests/integration/frame_streaming/terrain.rs",
    "crates/acacia-shader-aot/tests/integration/frame_streaming/vfx.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/decals.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/emissive.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/lighting.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/multisampling.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/rendering_path.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/target_settings.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/target_settings/environment_effects.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/terrain.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/viewports.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_ui.rs",
    "crates/acacia-shader-aot/tests/integration/mixed_camera_ui/formats.rs",
    "crates/acacia-shader-aot/tests/integration/msaa_depth.rs",
    "crates/acacia-shader-aot/tests/integration/render2d_camera_jobs.rs",
    "crates/acacia-shader-aot/tests/integration/render2d_camera_jobs/lighting.rs",
    "crates/acacia-shader-aot/tests/integration/render2d_camera_jobs/post_chain.rs",
    "crates/acacia-shader-aot/tests/integration/render2d_frame.rs",
    "crates/acacia-shader-aot/tests/integration/render3d_bindings.rs",
    "crates/acacia-shader-aot/tests/integration/render3d_lights.rs",
    "crates/acacia-shader-aot/tests/integration/temporal_views.rs",
    "crates/acacia-shader-aot/tests/integration/kept_passes.rs",
    "crates/acacia-shader-aot/tests/integration/frame_passes.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/atlas_growth.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/backdrop.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/canvas_lifecycle.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/canvas_scale.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/colors.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/gallery.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/glyph_alpha.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/glyph_snapping.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/gradients.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/image_mips.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/resize.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/retained_collections.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/shadows.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/small_images.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/streaming.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/target_formats.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/texture_sources.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/world_entries.rs",
    "crates/acacia-shader-aot/tests/integration/ui_pixels/world_text.rs",
    "crates/acacia-shader/src/tests/variant_cache/mod.rs",
    "crates/acacia-tilemap/src/tests/gpu_frame/mod.rs",
    "crates/acacia-ui-paint/src/tests/gpu_buffers/mod.rs",
    "crates/acacia-ui-paint/tests/integration/layer_graph.rs",
    "crates/acacia-vfx/src/tests/gpu/buffers/mod.rs",
    "crates/acacia-video-vulkan/src/tests/backend.rs",
    "crates/acacia-video-vulkan/src/tests/conformance.rs",
    "crates/acacia-winit/src/tests/capture/mod.rs",
    "crates/acacia-shader-aot/tests/integration/vfx_particles.rs",
    "crates/acacia-shader-aot/tests/integration/vfx_particles/conformance.rs",
    "crates/acacia-shader-aot/tests/integration/vfx_particles/draw.rs",
    "crates/acacia-shader-aot/tests/integration/vfx_particles_2d.rs",
    "crates/acacia-shader-aot/tests/integration/vfx_depth_collision.rs",
];

// Each GPU source and the required steps that run it: one step for a test
// of the abstraction, which takes an adapter of either class, or a mac and a
// linux step for a backend test that picks its adapter class itself.
const GPU_SOURCE_BINDINGS: &[(&str, &[&str])] = &[
    ("crates/acacia-shader-aot/tests/integration/output_sizing.rs", &["gpu.output-sizing"]),
    ("crates/acacia-shader-aot/tests/integration/graph_volumes.rs", &["gpu.graph-volumes"]),
    ("crates/acacia-shader-aot/tests/integration/capture_outputs.rs", &["gpu.capture-outputs"]),
    ("crates/acacia-shader-aot/tests/integration/kept_passes.rs", &["gpu.kept-passes"]),
    ("crates/acacia-shader-aot/tests/integration/frame_passes.rs", &["gpu.frame-passes"]),
    ("crates/acacia-shader-aot/tests/integration/temporal_views.rs", &["gpu.temporal-views"]),
    ("crates/acacia-shader-aot/tests/integration/static_instances.rs", &["gpu.static-instances"]),
    ("crates/acacia-environment/src/tests/cloud_noise_upload/mod.rs", &["gpu.environment-cloud-noise"]),
    ("crates/acacia-animation3d/src/tests/systems/render_targets.rs", &["gpu.animation-morph-target"]),
    ("crates/acacia-cloth/src/tests/mesh_output/mod.rs", &["gpu.cloth-mesh-output"]),
    ("crates/acacia-editor-runtime/src/tests/full/package_parity.rs", &["gpu.runtime-packages"]),
    ("crates/acacia-editor-runtime/src/tests/full/present.rs", &["gpu.runtime-present"]),
    ("crates/acacia-editor-runtime/tests/project_frames/main.rs", &["gpu.project-frames"]),
    ("crates/acacia-editor-runtime/tests/render_frame.rs", &["gpu.runtime-offscreen-render"]),
    ("crates/acacia-editor-runtime/tests/render_frame/activity.rs", &["gpu.runtime-offscreen-render"]),
    ("crates/acacia-editor-runtime/tests/render_frame/game_view.rs", &["gpu.runtime-offscreen-render"]),
    ("crates/acacia-editor-runtime/tests/render_frame/imported_fbx.rs", &["gpu.runtime-offscreen-render"]),
    ("crates/acacia-editor-runtime/tests/render_frame/player_parity.rs", &["gpu.runtime-offscreen-render"]),
    ("crates/acacia-editor-runtime/tests/render_frame/scene_readiness.rs", &["gpu.runtime-offscreen-render"]),
    ("crates/acacia-editor-runtime/tests/render_frame/shared_frames.rs", &["gpu.runtime-offscreen-render"]),
    ("crates/acacia-editor-host/src/tests/model_thumbnails.rs", &["gpu.host-model-thumbnails"]),
    ("crates/acacia-editor-host/src/tests/viewport_preview.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/timeline_scrub.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/viewport/capture.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/viewport/first_frame.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/viewport/navigation_overlay_tests/mod.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/viewport/scene_view_2d.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/viewport/texture_presentation.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/readback_presentation.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/render_tick.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/startup.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/presented_game_view.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/presented_game_view/shared_frames.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/viewport/world_loading/canonical_fragment_tests/mod.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-host/src/tests/viewport_world/app/mod.rs", &["gpu.host-viewport-model"]),
    ("crates/acacia-editor-app/assets/scripts/rust/examples/editor_perf/tests.rs", &["gpu.editor-perf"]),
    ("crates/acacia-editor-app/src/tests/surfaces/texture_publication.rs", &["gpu.shell-viewport-model"]),
    ("crates/acacia-editor-app/tests/integration/main.rs", &["gpu.shell-viewport-model"]),
    ("crates/acacia-editor-app/tests/integration/photometric_exposure.rs", &["gpu.shell-viewport-model"]),
    ("crates/acacia-editor-app/tests/integration/play_overlay.rs", &["gpu.shell-viewport-model"]),
    ("crates/acacia-editor-app/tests/integration/texture_sources.rs", &["gpu.shell-viewport-model"]),
    ("crates/acacia-gpu-test-support/tests/integration/main.rs", &["gpu.downlevel-storage-buffer-contract", "gpu-software.downlevel-storage-buffer-contract"]),
    ("crates/acacia-gpu/src/tests/bind_group_store/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/buffer_pool/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/buffer_store/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/compute_buffer/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/compute_shader/dispatch.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/compute_shader/registry.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/frame_slots/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/frame_upload_batch/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/plugin/mod.rs", &["gpu.acacia-gpu-library"]),
    ("crates/acacia-gpu/src/tests/render_texture/mod.rs", &["gpu.acacia-gpu-library"]),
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
    ("crates/acacia-light2d/tests/integration/plugin.rs", &["gpu.light2d-plugin"]),
    ("crates/acacia-material/src/tests/draw/material_bind_groups/texture_lifetime.rs", &["gpu.material-texture-lifetime"]),
    ("crates/acacia-material/src/tests/gpu_driven_unlit/live/mod.rs", &["gpu.material-unlit-vertex-override"]),
    ("crates/acacia-material/src/tests/instance_gpu_buffer/mod.rs", &["gpu.material-instance-upload-dedup"]),
    ("crates/acacia-material/src/tests/lit_plugin/mod.rs", &["gpu.material-light-upload"]),
    ("crates/acacia-material/src/tests/skybox_load/gpu.rs", &["gpu.material-sky-cubemap"]),
    ("crates/acacia-material/src/tests/systems/camera_renderer_tests/mod.rs", &["gpu.material-camera-renderer"]),
    ("crates/acacia-material/src/tests/systems/mod.rs", &["gpu.material-lod-mesh"]),
    ("crates/acacia-render/src/tests/allocator/mod.rs", &["gpu.render-allocator"]),
    ("crates/acacia-render/src/tests/execute/mod.rs", &["gpu.render-execute"]),
    ("crates/acacia-render/src/tests/gpu_profiler/native.rs", &["gpu.render-timestamps"]),
    ("crates/acacia-render/tests/integration/render_graph_phase_gate.rs", &["gpu.render-phase-gate"]),
    ("crates/acacia-render/tests/integration/render_graph_phase_gate/part_2.rs", &["gpu.render-phase-gate"]),
    ("crates/acacia-render3d/src/tests/gpu_mesh/lightmap_uv.rs", &["gpu.render3d-mesh-lightmap-uv"]),
    ("crates/acacia-rhi-ash/src/tests/vulkan/interop/mod.rs", &["gpu.rhi-ash-library"]),
    ("crates/acacia-rhi-wgpu/src/tests/headless_tests/mod.rs", &["gpu.ordered-compute-readback", "gpu-software.ordered-compute-readback"]),
    ("crates/acacia-rhi-wgpu/src/tests/timestamps/mod.rs", &["gpu.wgpu-timestamps", "gpu-software.wgpu-timestamps"]),
    ("crates/acacia-scripting-ffi/src/tests/ffi/compute/mod.rs", &["gpu.scripting-ffi-readback"]),
    ("crates/acacia-shader-aot/tests/integration/frame_streaming/gpu_cull.rs", &["gpu.frame-streaming"]),
    ("crates/acacia-shader-aot/tests/integration/frame_streaming/immediate.rs", &["gpu.frame-streaming"]),
    ("crates/acacia-shader-aot/tests/integration/frame_streaming/light2d.rs", &["gpu.frame-streaming"]),
    ("crates/acacia-shader-aot/tests/integration/frame_streaming/line.rs", &["gpu.frame-streaming"]),
    ("crates/acacia-shader-aot/tests/integration/frame_streaming/material.rs", &["gpu.frame-streaming"]),
    ("crates/acacia-shader-aot/tests/integration/frame_streaming/post.rs", &["gpu.frame-streaming"]),
    ("crates/acacia-shader-aot/tests/integration/frame_streaming/terrain.rs", &["gpu.frame-streaming"]),
    ("crates/acacia-shader-aot/tests/integration/frame_streaming/vfx.rs", &["gpu.frame-streaming"]),
    ("crates/acacia-shader-aot/tests/integration/mixed_camera_jobs.rs", &["gpu.mixed-camera-jobs"]),
    (
        "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/decals.rs",
        &["gpu.mixed-camera-jobs"],
    ),
    (
        "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/emissive.rs",
        &["gpu.mixed-camera-jobs"],
    ),
    (
        "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/lighting.rs",
        &["gpu.mixed-camera-jobs"],
    ),
    (
        "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/multisampling.rs",
        &["gpu.mixed-camera-jobs"],
    ),
    (
        "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/rendering_path.rs",
        &["gpu.mixed-camera-jobs"],
    ),
    (
        "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/target_settings.rs",
        &["gpu.mixed-camera-jobs"],
    ),
    (
        "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/target_settings/environment_effects.rs",
        &["gpu.mixed-camera-jobs"],
    ),
    (
        "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/terrain.rs",
        &["gpu.mixed-camera-jobs"],
    ),
    (
        "crates/acacia-shader-aot/tests/integration/mixed_camera_jobs/viewports.rs",
        &["gpu.mixed-camera-jobs"],
    ),
    ("crates/acacia-shader-aot/tests/integration/mixed_camera_ui.rs", &["gpu.mixed-camera-ui"]),
    ("crates/acacia-shader-aot/tests/integration/mixed_camera_ui/formats.rs", &["gpu.mixed-camera-ui"]),
    ("crates/acacia-shader-aot/tests/integration/msaa_depth.rs", &["gpu.msaa-depth"]),
    ("crates/acacia-shader-aot/tests/integration/render2d_camera_jobs.rs", &["gpu.render2d-camera-jobs"]),
    (
        "crates/acacia-shader-aot/tests/integration/render2d_camera_jobs/lighting.rs",
        &["gpu.render2d-camera-jobs"],
    ),
    (
        "crates/acacia-shader-aot/tests/integration/render2d_camera_jobs/post_chain.rs",
        &["gpu.render2d-camera-jobs"],
    ),
    ("crates/acacia-shader-aot/tests/integration/render2d_frame.rs", &["gpu.render2d-frame"]),
    ("crates/acacia-shader-aot/tests/integration/render3d_bindings.rs", &["gpu.render3d-bindings"]),
    ("crates/acacia-shader-aot/tests/integration/render3d_lights.rs", &["gpu.render3d-lights"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/atlas_growth.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/backdrop.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/canvas_lifecycle.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/canvas_scale.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/colors.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/gallery.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/glyph_alpha.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/gradients.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/glyph_snapping.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/image_mips.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/resize.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/retained_collections.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/shadows.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/small_images.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/streaming.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/target_formats.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/texture_sources.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/world_entries.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/ui_pixels/world_text.rs", &["gpu.ui-pixels"]),
    ("crates/acacia-shader-aot/tests/integration/vfx_particles.rs", &["gpu.particle-parity"]),
    ("crates/acacia-shader-aot/tests/integration/vfx_particles/conformance.rs", &["gpu.particle-parity"]),
    ("crates/acacia-shader-aot/tests/integration/vfx_particles/draw.rs", &["gpu.particle-parity"]),
    ("crates/acacia-shader-aot/tests/integration/vfx_particles_2d.rs", &["gpu.particle-parity"]),
    ("crates/acacia-shader-aot/tests/integration/vfx_depth_collision.rs", &["gpu.vfx-depth-collision"]),
    ("crates/acacia-shader/src/tests/variant_cache/mod.rs", &["gpu.shader-variant-cache"]),
    ("crates/acacia-tilemap/src/tests/gpu_frame/mod.rs", &["gpu.tilemap-frame-upload"]),
    ("crates/acacia-ui-paint/src/tests/gpu_buffers/mod.rs", &["gpu.ui-view-slots"]),
    ("crates/acacia-ui-paint/tests/integration/layer_graph.rs", &["gpu.ui-layer-graph"]),
    ("crates/acacia-vfx/src/tests/gpu/buffers/mod.rs", &["gpu.vfx-buffer-pool"]),
    ("crates/acacia-video-vulkan/src/tests/backend.rs", &["gpu.video-vulkan-decode"]),
    ("crates/acacia-video-vulkan/src/tests/conformance.rs", &["gpu.video-vulkan-decode"]),
    ("crates/acacia-winit/src/tests/capture/mod.rs", &["gpu.window-frame-capture"]),
];

#[path = "gpu_inventory/hosts.rs"]
mod gpu_hosts;

#[test]
fn gpu_probe_test_source_inventory_is_derived_and_exact() {
    let root = gpu_workspace_root();
    let rust_sources = collect_rust_sources(&root);
    let companions = redirect_companions(&root);
    let discovered = rust_sources
        .iter()
        .filter(|path| source_contains_gpu_probe_test(path, &companions))
        .map(|path| {
            path.strip_prefix(&root)
                .expect("crate source is beneath workspace root")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect::<std::collections::BTreeSet<_>>();
    let expected = GPU_PROBE_TEST_SOURCE_INVENTORY
        .iter()
        .map(|path| (*path).to_owned())
        .collect::<std::collections::BTreeSet<_>>();

    assert_eq!(
        discovered, expected,
        "real-GPU test source inventory drifted; add required-mode execution in the same change"
    );
}

#[test]
fn every_discovered_gpu_source_has_one_required_step() {
    let expected = GPU_PROBE_TEST_SOURCE_INVENTORY
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let dispositions = GPU_SOURCE_BINDINGS
        .iter()
        .map(|(source, _)| *source)
        .collect::<Vec<_>>();
    let bound = dispositions
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        dispositions.len(),
        bound.len(),
        "duplicate GPU source binding"
    );
    assert_eq!(
        bound, expected,
        "every discovered GPU source needs a required GPU step"
    );

    // The GPU gates: the libtest steps that pin a GPU adapter.
    let steps = crate::step_catalog::live_catalog_steps()
        .into_iter()
        .filter(|step| {
            step.probe
                .as_deref()
                .is_some_and(|probe| probe.starts_with("gpu-adapter-"))
                && step.kind.as_deref() == Some("libtest")
        })
        .collect::<Vec<_>>();
    let inventory = crate::cargo_inventory::CargoInventory::workspace(&gpu_workspace_root())
        .expect("workspace Cargo target inventory");
    let tests =
        crate::step_catalog::cargo_tests(&inventory, &steps).expect("the GPU cargo test steps");
    let bindings = GPU_SOURCE_BINDINGS
        .iter()
        .flat_map(|(source, ids)| ids.iter().map(move |id| (source, id)));
    for (source, id) in bindings {
        let step = steps
            .iter()
            .find(|step| step.id == *id)
            .unwrap_or_else(|| panic!("{source} maps to missing GPU step {id}"));
        let package = owning_package(&gpu_workspace_root(), source);
        let package = package.as_str();
        let test = tests
            .get(id)
            .filter(|test| test.package == package)
            .unwrap_or_else(|| {
                panic!("{source} maps to {id}, but that step does not execute {package}")
            });
        // The parse the classification used: a step that names no target runs
        // whatever its package's defaults are, which is inexact.
        let args = step.args();
        let selection = if test.custom {
            crate::cargo_selection::custom_harness_command_selection(&args)
        } else {
            crate::cargo_selection::command_selection(&args)
        }
        .expect("a classified cargo test command parses");
        assert!(
            !selection.cargo.targets.is_empty(),
            "{source} maps to an inexact Cargo target in {id}"
        );
        // One integration test binary holds all of a package's integration
        // tests, so the target alone does not pin the source: the step must
        // also run a test of the source's part of that binary.
        if let Some(part) = integration_test_part(source) {
            let metadata = inventory
                .packages
                .get(package)
                .expect("a GPU step's package is in the Cargo inventory");
            let enabled =
                crate::cargo_selection::enabled_features(package, metadata, &selection.cargo)
                    .expect("a classified cargo test command's features resolve");
            let integration = metadata
                .targets
                .iter()
                .find(|target| target.name == "integration")
                .expect("a source under tests/integration has an integration target");
            // Whether the step runs a test of the binary that the source
            // part holds: one at the crate root for the root, one whose
            // path starts with the module's name for a module.
            let reached = integration
                .ungated_tests
                .iter()
                .map(|test| (None, test))
                .chain(
                    integration
                        .module_feature_gates
                        .values()
                        .flat_map(|module| {
                            module
                                .tests
                                .iter()
                                .map(|test| (Some(&module.predicate), test))
                        }),
                )
                .any(|(gate, test)| {
                    gate.is_none_or(|gate| gate.matches(&enabled))
                        && crate::cargo_selection::runs_test(&selection, &enabled, test)
                        && match part {
                            BinaryPart::Root => !test.name.contains("::"),
                            BinaryPart::Module(module) => test
                                .name
                                .strip_prefix(module)
                                .is_some_and(|rest| rest.starts_with("::")),
                        }
                });
            assert!(
                reached,
                "{source} maps to {id}, which runs none of its tests"
            );
        }
    }
    // Exactly one step runs on each source's supported host.
    for (source, ids) in GPU_SOURCE_BINDINGS {
        if !source.starts_with("crates/acacia-rhi-wgpu/")
            && !source.starts_with("crates/acacia-gpu-test-support/")
        {
            assert_eq!(ids.len(), 1, "{source} needs one adapter-neutral GPU step");
            let step = steps.iter().find(|step| step.id == ids[0]).unwrap();
            assert_eq!(
                step.probe.as_deref(),
                Some("gpu-adapter-any"),
                "{source} must accept either adapter class"
            );
        }
        let here = steps
            .iter()
            .filter(|step| {
                ids.contains(&step.id.as_str())
                    && gpu_hosts::gate_holds(step.host.as_deref())
            })
            .count();
        let expected_here = usize::from(gpu_hosts::source_runs_here(source));
        assert_eq!(
            here, expected_here,
            "{source} needs one of {ids:?} gated to its supported host"
        );
    }
}

/// The part of its package's integration test binary that a source is.
enum BinaryPart<'a> {
    /// `crates/<package>/tests/integration/main.rs`, the crate root.
    Root,
    /// `<m>` for `crates/<package>/tests/integration/<m>.rs` and for every
    /// file under `crates/<package>/tests/integration/<m>/`.
    Module(&'a str),
}

fn integration_test_part(source: &str) -> Option<BinaryPart<'_>> {
    let (_, path) = source.strip_prefix("crates/")?.split_once('/')?;
    let file = path.strip_prefix("tests/integration/")?;
    if file == "main.rs" {
        return Some(BinaryPart::Root);
    }
    let module = file
        .split_once('/')
        .map_or(file, |(directory, _)| directory);
    Some(BinaryPart::Module(
        module.strip_suffix(".rs").unwrap_or(module),
    ))
}

/// The package whose manifest is the nearest above `source`, which a
/// source nested in another package's folder belongs to.
fn owning_package(root: &std::path::Path, source: &str) -> String {
    root.join(source)
        .ancestors()
        .skip(1)
        .find_map(|dir| {
            let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
            let manifest = manifest.parse::<toml::Table>().ok()?;
            Some(manifest.get("package")?.get("name")?.as_str()?.to_owned())
        })
        .unwrap_or_else(|| panic!("{source} lies in no Cargo package"))
}

fn gpu_workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn collect_rust_sources(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    crate::git_source_files::enumerate(
        root,
        ["crates"],
        "list workspace files",
        "git returned a non-UTF-8 workspace path",
        |command| command.output(),
        |relative| {
            let relative = std::path::PathBuf::from(relative);
            (root.join(&relative).is_file()
                && relative.extension() == Some(std::ffi::OsStr::new("rs")))
            .then_some(relative)
        },
    )
    .unwrap_or_else(|error| panic!("{error}"))
    .into_iter()
    .map(|relative| root.join(relative))
    .collect()
}

fn source_contains_gpu_probe_test(path: &std::path::Path, companions: &RedirectCompanions) -> bool {
    let functions = gpu_probe_functions(path);
    let probes = probe_names_across_redirect(path, &functions, companions);
    functions.iter().any(|function| {
        function.is_test
            && (function.direct_probe
                || function.calls.iter().any(|called| probes.contains(called)))
    })
}

type RedirectCompanions =
    std::collections::BTreeMap<std::path::PathBuf, std::collections::BTreeSet<std::path::PathBuf>>;

// A `#[cfg(test)] #[path = "..."] mod tests;` redirect splits what used to be one file in two:
// the `#[cfg(test)]` probe helpers stay beside the engine code while the tests move under
// `src/tests/`. Probe propagation is per file, so pair the halves back up before propagating,
// with each `#[path]` resolved where rustc resolves it.
fn redirect_companions(root: &std::path::Path) -> RedirectCompanions {
    let roots = crate::source_modules::workspace_roots(root).expect("workspace crate roots");
    let tree =
        crate::source_modules::walk(&roots, |path| std::fs::read_to_string(root.join(path)).ok());
    assert!(
        tree.errors.is_empty(),
        "module wiring the walk cannot place: {:?}",
        tree.errors
    );
    let mut companions = RedirectCompanions::new();
    for wiring in tree.wiring.iter().filter(|wiring| !wiring.spliced) {
        let (source, target) = (root.join(&wiring.file), root.join(&wiring.resolved));
        if !target.is_file() {
            continue;
        }
        companions
            .entry(source.clone())
            .or_default()
            .insert(target.clone());
        companions.entry(target).or_default().insert(source);
    }
    companions
}

fn probe_names_across_redirect(
    path: &std::path::Path,
    functions: &[GpuProbeFunction],
    companions: &RedirectCompanions,
) -> std::collections::BTreeSet<String> {
    let mut unit = functions.to_vec();
    for companion in companions.get(path).into_iter().flatten() {
        unit.extend(gpu_probe_functions(companion));
    }
    propagated_probe_functions(&unit)
}

fn gpu_probe_functions(path: &std::path::Path) -> Vec<GpuProbeFunction> {
    let source = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let syntax = syn::parse_file(&source)
        .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()));
    let mut visitor = GpuProbeTestVisitor {
        functions: Vec::new(),
    };
    syn::visit::Visit::visit_file(&mut visitor, &syntax);
    visitor.functions
}

fn propagated_probe_functions(
    functions: &[GpuProbeFunction],
) -> std::collections::BTreeSet<String> {
    let mut probes = functions
        .iter()
        .filter(|function| function.direct_probe)
        .map(|function| function.name.clone())
        .collect::<std::collections::BTreeSet<_>>();
    loop {
        let previous_len = probes.len();
        let discovered = functions
            .iter()
            .filter(|function| function.calls.iter().any(|called| probes.contains(called)))
            .map(|function| function.name.clone())
            .collect::<Vec<_>>();
        probes.extend(discovered);
        if probes.len() == previous_len {
            return probes;
        }
    }
}

#[derive(Clone)]
struct GpuProbeFunction {
    name: String,
    is_test: bool,
    direct_probe: bool,
    calls: std::collections::BTreeSet<String>,
}

struct GpuProbeTestVisitor {
    functions: Vec<GpuProbeFunction>,
}

impl<'ast> syn::visit::Visit<'ast> for GpuProbeTestVisitor {
    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        let mut calls = GpuProbeCallVisitor::default();
        syn::visit::Visit::visit_block(&mut calls, &function.block);
        self.functions.push(GpuProbeFunction {
            name: function.sig.ident.to_string(),
            is_test: function
                .attrs
                .iter()
                .any(|attribute| attribute.path().is_ident("test")),
            direct_probe: calls.direct_probe,
            calls: calls.calls,
        });
        syn::visit::visit_item_fn(self, function);
    }
}

#[derive(Default)]
struct GpuProbeCallVisitor {
    direct_probe: bool,
    calls: std::collections::BTreeSet<String>,
}

impl<'ast> syn::visit::Visit<'ast> for GpuProbeCallVisitor {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = call.func.as_ref() {
            if let Some(segment) = path.path.segments.last() {
                let called = segment.ident.to_string();
                self.direct_probe |= matches!(
                    called.as_str(),
                    "try_init_gpu"
                        | "linked_gpu"
                        | "shared_test_gpu"
                        | "gpu_or_skip"
                        | "gpu_action_or_skip"
                        | "gpu_probe_or_skip"
                        | "gpu_ready_or_skip"
                        | "skip_if_no_gpu"
                );
                self.calls.insert(called);
            }
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.direct_probe |= matches!(
            call.method.to_string().as_str(),
            "get_or_probe" | "enumerate_adapters" | "gpu_ready"
        );
        syn::visit::visit_expr_method_call(self, call);
    }
}
