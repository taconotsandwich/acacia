use super::*;
use std::mem::size_of;

#[test]
fn terrain_frame_uniform_size_matches_wgsl_layout() {
    // origin (8) + 4 scalars (16) + 2 u32 (8) + grid_size (8)
    // + hole_mask_words_per_slot (4) + triplanar trio
    // (enable + threshold + sharpness = 12) +
    // debug_lod_overlay (4) + lod_transition_width (4) +
    // use_precomputed_normals (4) + pad (12) = 80 bytes.
    // Multiple of 16 keeps the uniform-buffer std140-compliant
    // on every backend.
    assert_eq!(size_of::<TerrainFrameUniform>(), 80);
}

#[test]
fn ring_uniform_is_dynamic_offset_aligned() {
    // wgpu requires dynamic uniform offsets to be aligned to
    // `Limits::min_uniform_buffer_offset_alignment` (commonly 256).
    // The struct itself is 16-byte aligned (Pod requires this for
    // vec2/vec4 fields); the alignment-to-256 padding happens at
    // the bind-group descriptor layer, not the type itself.
    assert!(size_of::<RingUniform>() >= 36);
    assert_eq!(size_of::<RingUniform>() % 16, 0);
}

#[test]
fn view_uniform_matches_shared_layout() {
    // 4x4 matrix + vec4 = 64 + 16 = 80 bytes.
    assert_eq!(size_of::<ViewUniform>(), 80);
}

#[test]
fn layer_params_size_matches_wgsl_layout() {
    // tiling (vec2<f32> = 8) + roughness (4) + height_scale (4) = 16.
    // Exactly the std140 minimum alignment for an array element so
    // `array<LayerParams, 16>` packs with no per-entry padding.
    assert_eq!(size_of::<LayerParams>(), 16);
}

#[test]
fn layer_params_uniform_size_matches_max_layers() {
    // 16 layers * 16 bytes = 256 bytes; the whole uniform buffer
    // is exactly one std140 alignment unit, so no trailing pad
    // is required.
    assert_eq!(size_of::<LayerParamsUniform>(), 16 * MAX_LAYERS);
    assert_eq!(size_of::<LayerParamsUniform>() % 16, 0);
}

#[test]
fn gbuffer_targets_default_matches_spec() {
    let t = GBufferTargets::default();
    assert_eq!(t.albedo_format, TextureFormat::Rgba8UnormSrgb);
    assert_eq!(t.normal_format, TextureFormat::Rgba16Float);
    assert_eq!(t.depth_format, TextureFormat::Depth32Float);
}

// -----------------------------------------------------------------
// Real-adapter tests (skip-on-no-adapter)
// -----------------------------------------------------------------
//
// These actually instantiate a wgpu Device, compile every shader,
// build every BGL, and create every pipeline. If wgpu picks a
// hardware adapter, this verifies the WGSL bindings match the BGLs
// bit-for-bit. If no adapter is available the test prints a notice
// and returns Ok — non-GPU CI must not fail.

fn try_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::PRIMARY,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok()?;
    if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
        return None;
    }
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("acacia.terrain.test.device"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    }))
    .ok()?;
    Some((device, queue))
}

#[test]
fn gbuffer_pipeline_builds_on_real_adapter() {
    let Some((device, _queue)) = try_device() else {
        eprintln!("skipping terrain GPU pipeline test: no adapter available");
        return;
    };
    let shader = compile_gbuffer_shader(&device);
    let view_bgl = view_bind_group_layout(&device);
    let frame_ring_bgl = frame_ring_bind_group_layout(&device);
    let texture_bgl = terrain_texture_bind_group_layout(&device);
    let _pipeline = create_gbuffer_pipeline(
        &device,
        &shader,
        &view_bgl,
        &frame_ring_bgl,
        &texture_bgl,
        GBufferTargets::default(),
    );
}

#[test]
fn shadow_pipeline_builds_on_real_adapter() {
    let Some((device, _queue)) = try_device() else {
        eprintln!("skipping terrain GPU pipeline test: no adapter available");
        return;
    };
    let shader = compile_shadow_shader(&device);
    let view_bgl = view_bind_group_layout(&device);
    let frame_ring_bgl = frame_ring_bind_group_layout(&device);
    let texture_bgl = terrain_texture_bind_group_layout(&device);
    let _pipeline = create_shadow_pipeline(
        &device,
        &shader,
        &view_bgl,
        &frame_ring_bgl,
        &texture_bgl,
        TextureFormat::Depth32Float,
    );
}

#[test]
fn debug_pipeline_builds_on_real_adapter() {
    let Some((device, _queue)) = try_device() else {
        eprintln!("skipping terrain GPU pipeline test: no adapter available");
        return;
    };
    let shader = compile_debug_shader(&device);
    let view_bgl = view_bind_group_layout(&device);
    let frame_ring_bgl = frame_ring_bind_group_layout(&device);
    let texture_bgl = terrain_texture_bind_group_layout(&device);
    let _pipeline = create_debug_pipeline(
        &device,
        &shader,
        &view_bgl,
        &frame_ring_bgl,
        &texture_bgl,
        TextureFormat::Rgba8UnormSrgb,
    );
}
