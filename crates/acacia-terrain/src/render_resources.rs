//! `TerrainRenderResources` — lazily-built GPU pipelines + bind group
//! layouts + linear sampler shared by the GBuffer, shadow, and debug
//! render features.
//!
//! Spec the design notes §11 (shaders) and §5 (render passes). The
//! pipelines are constructed once per `(target_format,
//! sample_count)` combination and reused frame to frame; the
//! `prepare_terrain_render_resources_system` checks for staleness
//! and rebuilds whenever the swapchain format or MSAA setting
//! changes (e.g. user toggles MSAA in the inspector).
//!
//! Mirrors `acacia-tilemap::TilemapRenderResources` — same lazy
//! init shape, same `RenderTargetSettings` / `FrameTarget` resource
//! lookups, same `add_exclusive_system(Phase::EarlyUpdate, ...)`
//! registration.

use acacia_app::App;
use acacia_ecs::{Phase, Resource};
use acacia_gpu::GpuDevice;
use acacia_render::target_settings::RenderTargetSettings;
use wgpu::{Device, Sampler, SamplerDescriptor, ShaderModule, TextureFormat};

use crate::pipeline::{
    compile_debug_shader, compile_gbuffer_shader, compile_shadow_shader, create_debug_pipeline,
    create_gbuffer_pipeline, create_shadow_pipeline, frame_ring_bind_group_layout,
    terrain_texture_bind_group_layout, view_bind_group_layout, GBufferTargets,
};

/// GPU resources shared across every terrain draw this frame.
///
/// The struct is lazily constructed by
/// [`prepare_terrain_render_resources_system`]; render features pull
/// it out as a `Resource` and bind the pipelines / BGLs directly.
pub struct TerrainRenderResources {
    pub gbuffer_shader: ShaderModule,
    pub shadow_shader: ShaderModule,
    pub debug_shader: ShaderModule,
    pub view_bgl: wgpu::BindGroupLayout,
    pub frame_ring_bgl: wgpu::BindGroupLayout,
    pub texture_bgl: wgpu::BindGroupLayout,
    pub gbuffer_pipeline: wgpu::RenderPipeline,
    pub shadow_pipeline: wgpu::RenderPipeline,
    pub debug_pipeline: wgpu::RenderPipeline,
    /// Linear sampler bound at every group 2 sampler slot. Per-tile
    /// custom filter modes would land alongside per-layer sampler
    /// overrides in a follow-up; this matches the spec default.
    pub linear_sampler: Sampler,
    pub gbuffer_targets: GBufferTargets,
    /// Format the debug LOD-overlay pipeline writes into. Mirrors
    /// the live `FrameTarget::format` so the overlay composites
    /// directly into the swapchain.
    pub debug_color_format: TextureFormat,
}

impl Resource for TerrainRenderResources {}

impl TerrainRenderResources {
    /// Build a fresh cache, inferring `debug_color_format` from the
    /// LDR fallback in `settings`. Use [`Self::with_debug_format`]
    /// when the swapchain format is already known (the
    /// `FrameTarget` path in the lazy-init system does this).
    pub fn new(gpu: &GpuDevice, settings: &RenderTargetSettings) -> Self {
        Self::with_debug_format(gpu, settings, settings.ldr_format)
    }

    /// Build a fresh cache, overriding the debug overlay's color
    /// attachment format. Constructed directly from `device` + `queue`
    /// so tests bypass the `GpuDevice` Resource wrapper.
    pub fn with_debug_format(
        gpu: &GpuDevice,
        settings: &RenderTargetSettings,
        debug_color_format: TextureFormat,
    ) -> Self {
        Self::from_device(gpu.device(), settings, debug_color_format)
    }

    /// Build a cache from a raw `wgpu::Device`. Test-only path —
    /// avoids needing a `Surface` to construct a `GpuDevice`.
    pub fn from_device(
        device: &Device,
        settings: &RenderTargetSettings,
        debug_color_format: TextureFormat,
    ) -> Self {
        let gbuffer_shader = compile_gbuffer_shader(device);
        let shadow_shader = compile_shadow_shader(device);
        let debug_shader = compile_debug_shader(device);
        let view_bgl = view_bind_group_layout(device);
        let frame_ring_bgl = frame_ring_bind_group_layout(device);
        let texture_bgl = terrain_texture_bind_group_layout(device);
        let gbuffer_targets = GBufferTargets {
            depth_format: settings.depth_format,
            ..GBufferTargets::default()
        };
        let gbuffer_pipeline = create_gbuffer_pipeline(
            device,
            &gbuffer_shader,
            &view_bgl,
            &frame_ring_bgl,
            &texture_bgl,
            gbuffer_targets,
        );
        let shadow_pipeline = create_shadow_pipeline(
            device,
            &shadow_shader,
            &view_bgl,
            &frame_ring_bgl,
            &texture_bgl,
            settings.depth_format,
        );
        let debug_pipeline = create_debug_pipeline(
            device,
            &debug_shader,
            &view_bgl,
            &frame_ring_bgl,
            &texture_bgl,
            debug_color_format,
        );
        let linear_sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("acacia.terrain.linear_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            gbuffer_shader,
            shadow_shader,
            debug_shader,
            view_bgl,
            frame_ring_bgl,
            texture_bgl,
            gbuffer_pipeline,
            shadow_pipeline,
            debug_pipeline,
            linear_sampler,
            gbuffer_targets,
            debug_color_format,
        }
    }

    /// True when the cached pipelines match the current debug colour
    /// format and the depth format derived from `settings`. The
    /// lazy-init system uses this to detect a stale cache after a
    /// runtime `RenderTargetSettings` change or a `FrameTarget`
    /// swap (MSAA toggle, swapchain reconfigure).
    pub fn matches(
        &self,
        debug_color_format: TextureFormat,
        settings: &RenderTargetSettings,
    ) -> bool {
        self.debug_color_format == debug_color_format
            && self.gbuffer_targets.depth_format == settings.depth_format
    }
}

/// `EarlyUpdate` system: if `TerrainRenderResources` is missing or
/// stale, rebuild it. Idempotent and cheap once the cache is fresh.
///
/// Prefers the active `FrameTarget::format` for the debug overlay
/// so the pipeline matches the swapchain when running standalone;
/// falls back to `RenderTargetSettings.ldr_format` for headless
/// contexts (tests, editor preview without a window).
pub fn prepare_terrain_render_resources_system(world: &mut acacia_ecs::world::World) {
    let Some(settings) = world.get_resource::<RenderTargetSettings>().copied() else {
        return;
    };
    let debug_color_format = world
        .get_resource::<acacia_render::FrameTarget>()
        .map(|ft| ft.format)
        .unwrap_or(settings.ldr_format);

    if let Some(existing) = world.get_resource::<TerrainRenderResources>() {
        if existing.matches(debug_color_format, &settings) {
            return;
        }
    }

    let Some(gpu) = world.get_resource::<GpuDevice>() else {
        return;
    };
    let resources = TerrainRenderResources::with_debug_format(gpu, &settings, debug_color_format);
    world.insert_resource(resources);
}

/// Add the lazy-init system to the app schedule. Called by
/// `TerrainRenderPlugin`.
pub fn register_lazy_init_system(app: &mut App) {
    app.add_exclusive_system(Phase::EarlyUpdate, prepare_terrain_render_resources_system);
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    fn lazy_init_no_op_without_settings() {
        let mut world = World::new();
        prepare_terrain_render_resources_system(&mut world);
        assert!(world.get_resource::<TerrainRenderResources>().is_none());
    }

    #[test]
    fn lazy_init_no_op_when_settings_present_but_gpu_missing() {
        let mut world = World::new();
        world.insert_resource(RenderTargetSettings::default());
        prepare_terrain_render_resources_system(&mut world);
        assert!(world.get_resource::<TerrainRenderResources>().is_none());
    }

    #[test]
    fn matches_detects_depth_format_drift() {
        let device = try_device();
        let Some(device) = device else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let mut settings = RenderTargetSettings::default();
        let resources =
            TerrainRenderResources::from_device(&device, &settings, TextureFormat::Rgba8UnormSrgb);
        assert!(resources.matches(TextureFormat::Rgba8UnormSrgb, &settings));
        // Same color, different depth -> stale.
        settings.depth_format = TextureFormat::Depth24Plus;
        assert!(!resources.matches(TextureFormat::Rgba8UnormSrgb, &settings));
        // Same depth, different color -> stale.
        settings.depth_format = TextureFormat::Depth32Float;
        assert!(!resources.matches(TextureFormat::Bgra8UnormSrgb, &settings));
    }

    #[test]
    fn resources_construct_on_real_adapter() {
        let device = try_device();
        let Some(device) = device else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let settings = RenderTargetSettings::default();
        let resources =
            TerrainRenderResources::from_device(&device, &settings, TextureFormat::Rgba8UnormSrgb);
        // Pipelines are opaque handles; the only easy assertion is
        // that we can probe the matches() invariant immediately.
        assert!(resources.matches(TextureFormat::Rgba8UnormSrgb, &settings));
        assert_eq!(resources.debug_color_format, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(
            resources.gbuffer_targets.depth_format,
            settings.depth_format
        );
    }

    /// Mirror of the `try_device` helper in `pipeline.rs`. Skips
    /// the test when no real adapter is available (CI without GPU,
    /// software rasterizer, etc.).
    fn try_device() -> Option<Device> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))?;
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        let (device, _queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("acacia.terrain.test.render_resources"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            },
            None,
        ))
        .ok()?;
        Some(device)
    }
}
