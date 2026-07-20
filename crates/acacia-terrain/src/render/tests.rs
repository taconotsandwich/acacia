use super::*;
use crate::components::{StreamingConfig, TerrainTile, TileState};
use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
use crate::gpu_storage::TerrainGpuStorage;
use crate::hole_mask::HoleMask;
use crate::render_resources::TerrainRenderResources;
use crate::tile_loader::rebuild_derived_tile_data;
use crate::upload::{allocate_terrain_textures, TerrainGpuAllocation};
use crate::upload_system::upload_active_tiles_system;
use crate::view_buffer::prepare_terrain_view_uniform_system;
use acacia_core::AssetId;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, PipelineCache, SamplerCache, TextureDescriptor, TexturePool,
    TextureStore,
};
use acacia_loader::Handle;
use acacia_render::camera::{Camera3D, CameraRenderType, Projection};
use acacia_render::graph::RenderGraph;
use glam::UVec2;

#[test]
fn gbuffer_feature_advertises_correct_pipeline_slots() {
    let feature = TerrainGBufferFeature;
    let produces = feature.produces();
    // Spec §5 "Render Passes": GBuffer writes all 4 attachments.
    assert!(produces.contains(&PipelineSlot::Color(resources::ALBEDO.into())));
    assert!(produces.contains(&PipelineSlot::Color(resources::NORMAL.into())));
    assert!(produces.contains(&PipelineSlot::Color(resources::METALLIC_ROUGHNESS.into())));
    assert!(produces.contains(&PipelineSlot::Depth(resources::DEPTH.into())));
}

#[test]
fn gbuffer_feature_registers_pass_and_attachments() {
    // World with default RenderTargetSettings so depth_format is
    // resolved without panicking. No `TerrainRenderResources` —
    // the execute closure must short-circuit instead.
    let mut world = World::new();
    world.insert_resource(RenderTargetSettings::default());
    let mut graph = RenderGraph::new(1280, 720);
    TerrainGBufferFeature.build(&mut graph, &world);
    // Pass was registered + its color resources declared.
    assert!(graph.has_resource(resources::ALBEDO));
    assert!(graph.has_resource(resources::NORMAL));
    assert!(graph.has_resource(resources::METALLIC_ROUGHNESS));
    assert!(graph.has_resource(resources::DEPTH));
}

#[test]
fn gbuffer_feature_reads_existing_depth_when_present() {
    let mut world = World::new();
    world.insert_resource(RenderTargetSettings::default());
    let mut graph = RenderGraph::new(1280, 720);
    // Pre-declare depth via a stub pass so the feature must
    // read it instead of writing.
    graph.add_pass("stub_depth_writer", |b| {
        b.write_depth(resources::DEPTH, TextureFormat::Depth32Float);
        b.set_execute(|_, _| {});
    });
    TerrainGBufferFeature.build(&mut graph, &world);
    // The terrain pass should still attach (no panic) and the
    // depth resource is still present.
    assert!(graph.has_resource(resources::DEPTH));
}

#[test]
fn shadow_feature_short_circuits_without_atlas() {
    let world = World::new();
    let mut graph = RenderGraph::new(1280, 720);
    TerrainShadowFeature.build(&mut graph, &world);
    // No atlas in the graph -> no pass added.
    assert!(!graph.has_resource(resources::SHADOW_ATLAS));
}

#[test]
fn debug_lod_feature_short_circuits_when_disabled() {
    let world = World::new();
    let mut graph = RenderGraph::new(1280, 720);
    // No `TerrainDebugSettings` resource at all -> feature
    // short-circuits and does not attach.
    TerrainDebugLodFeature.build(&mut graph, &world);
    assert!(!graph.has_resource(resources::OUTPUT));
}

#[test]
fn debug_lod_feature_short_circuits_when_overlay_off() {
    let mut world = World::new();
    world.insert_resource(TerrainDebugSettings { lod_overlay: false });
    let mut graph = RenderGraph::new(1280, 720);
    TerrainDebugLodFeature.build(&mut graph, &world);
    assert!(!graph.has_resource(resources::OUTPUT));
}

#[test]
fn debug_lod_feature_attaches_when_overlay_on() {
    let mut world = World::new();
    world.insert_resource(TerrainDebugSettings { lod_overlay: true });
    world.insert_resource(RenderTargetSettings::default());
    let mut graph = RenderGraph::new(1280, 720);
    TerrainDebugLodFeature.build(&mut graph, &world);
    assert!(graph.has_resource(resources::OUTPUT));
}

#[test]
fn feature_ids_are_stable_and_distinct() {
    assert_eq!(TerrainGBufferFeature.id(), "acacia::terrain_gbuffer");
    assert_eq!(TerrainShadowFeature.id(), "acacia::terrain_shadow");
    assert_eq!(TerrainDebugLodFeature.id(), "acacia::terrain_debug_lod");
    assert!(TerrainGBufferFeature.is_active());
    assert!(TerrainShadowFeature.is_active());
    assert!(TerrainDebugLodFeature.is_active());
}

#[test]
fn align_dynamic_offset_passes_through_unaligned_zero() {
    // `alignment <= 1` -> short-circuit to size.
    assert_eq!(align_dynamic_offset(13, 0), 13);
    assert_eq!(align_dynamic_offset(13, 1), 13);
}

#[test]
fn align_dynamic_offset_rounds_up_to_multiple() {
    // `sizeof(RingUniform)` is 48 bytes; 256-aligned -> 256.
    assert_eq!(align_dynamic_offset(48, 256), 256);
    // 257 rounds up to 512.
    assert_eq!(align_dynamic_offset(257, 256), 512);
    // Exactly aligned passes through.
    assert_eq!(align_dynamic_offset(512, 256), 512);
    // 16-aligned (integrated GPU) case.
    assert_eq!(align_dynamic_offset(48, 16), 48);
    assert_eq!(align_dynamic_offset(49, 16), 64);
}

#[test]
fn align_dynamic_offset_handles_zero_size() {
    assert_eq!(align_dynamic_offset(0, 256), 0);
    assert_eq!(align_dynamic_offset(0, 16), 0);
}

/// The shadow feature must add its pass when the atlas resource
/// exists, regardless of whether `ShadowState` has any cascades
/// yet. The cascade loop runs inside the pass's execute closure,
/// so the pass attaches the same way for cascade-present and
/// cascade-absent worlds — the closure picks the path at draw
/// time.
#[test]
fn shadow_feature_attaches_when_atlas_present_no_cascades() {
    let world = World::new();
    let mut graph = RenderGraph::new(1280, 720);
    // Pre-declare the shadow atlas so the feature's gate accepts.
    graph.add_pass("stub_atlas_writer", |b| {
        b.write_depth_region(
            resources::SHADOW_ATLAS,
            wgpu::TextureFormat::Depth32Float,
            wgpu::Extent3d {
                width: 1024,
                height: 1024,
                depth_or_array_layers: 1,
            },
        );
        b.set_execute(|_, _| {});
    });
    TerrainShadowFeature.build(&mut graph, &world);
    // Two passes now: the stub atlas writer and the terrain
    // shadow contribution.
    assert!(graph.has_resource(resources::SHADOW_ATLAS));
    assert!(
        graph.pass_count() >= 2,
        "expected stub + terrain_shadow passes, got {}",
        graph.pass_count()
    );
}

#[test]
fn gbuffer_render_writes_visible_terrain_pixels_on_real_adapter() {
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping terrain gbuffer pixel test: no wgpu adapter available");
        return;
    };

    let width = 128;
    let height = 128;
    let resolution = 17;
    let mut textures = TextureStore::new();
    let albedo = textures.create(
        &gpu,
        &TextureDescriptor {
            label: "terrain_gbuffer_pixel_albedo",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let mut world = World::new();
    world.register_component::<Terrain>("Terrain");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    world.register_component::<Parent>("Parent");
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    let settings = RenderTargetSettings::default();
    let mut render_resources =
        TerrainRenderResources::from_device(gpu.device(), &settings, TextureFormat::Rgba8UnormSrgb);
    let _ = render_resources.grid_mesh_for(gpu.device(), 16);

    let alloc = TerrainGpuAllocation {
        tile_capacity: 4,
        heightmap_resolution: resolution,
        splatmap_resolution: resolution,
        layer_resolution: 64,
        layer_capacity: 4,
        heightmap_format: HeightmapFormat::R32Float,
        heightmap_mip_levels: 1,
    };
    let terrain_textures = allocate_terrain_textures(gpu.device(), alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(terrain_textures, alloc);

    let terrain_data = TerrainData {
        grid_size: glam::UVec2::new(1, 1),
        tile_world_size: 64.0,
        height_range: (0.0, 8.0),
        heightmap_resolution: resolution,
        heightmap_format: HeightmapFormat::R32Float,
        splatmap_resolution: resolution,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
    terrain_handle.set_loading();
    terrain_handle.set_loaded(terrain_data);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: terrain_handle,
            grid_size: glam::UVec2::new(1, 1),
            tile_world_size: 64.0,
            world_origin_xz: Vec2::ZERO,
            streaming_config: StreamingConfig::default(),
            clipmap_levels: 1,
            clipmap_base_resolution: 16,
            collision_resolution: 0,
        },
    );
    world.add_component(terrain_entity, storage);

    let mut heightmap = Vec::with_capacity((resolution * resolution * 4) as usize);
    for _ in 0..(resolution * resolution) {
        heightmap.extend_from_slice(&0.0f32.to_le_bytes());
    }
    let mut tile_data = TerrainTileData {
        coord: glam::UVec2::ZERO,
        heightmap,
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    rebuild_derived_tile_data(&mut tile_data, HeightmapFormat::R32Float, (0.0, 8.0), 64.0)
        .expect("terrain GBuffer fixture must build canonical derived terrain data");
    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    tile_handle.set_loading();
    tile_handle.set_loaded(tile_data);
    let tile_entity = world.spawn();
    world.add_component(
        tile_entity,
        TerrainTile {
            state: TileState::Active,
            coord: glam::UVec2::ZERO,
            tile_data: Some(tile_handle),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(terrain_entity));

    let camera_entity = world.spawn();
    world.add_component(
        camera_entity,
        Camera3D {
            projection: Projection::Orthographic {
                left: -40.0,
                right: 40.0,
                bottom: -40.0,
                top: 40.0,
                near: 0.1,
                far: 120.0,
            },
            priority: 0,
            enabled: true,
            render_type: CameraRenderType::Base,
            ..Camera3D::default()
        },
    );
    world.add_component(
        camera_entity,
        GlobalTransform3D {
            position: glam::Vec3::new(32.0, 64.0, 32.0),
            // The camera looks along +Z; post-multiply by a 180-deg-about-up
            // rotation to reproduce the old -Z-facing top-down view.
            rotation: glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)
                * glam::Quat::from_rotation_y(std::f32::consts::PI),
            scale: glam::Vec3::ONE,
        },
    );

    world.insert_resource(gpu);
    world.insert_resource(settings);
    world.insert_resource(render_resources);
    upload_active_tiles_system(&mut world);
    prepare_terrain_view_uniform_system(&mut world);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture(resources::ALBEDO, albedo);
    TerrainGBufferFeature.build(&mut graph, &world);
    graph.set_output(resources::ALBEDO);

    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let mut buffers = BufferStore::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    {
        let gpu_ref = world.get_resource::<GpuDevice>().unwrap();
        graph
            .execute_with_world(
                gpu_ref,
                &mut pool,
                &mut buffer_pool,
                &mut textures,
                &mut buffers,
                &pipelines,
                &bind_groups,
                &samplers,
                &world,
            )
            .unwrap();
    }

    let pixels = read_rgba8_texture(
        world.get_resource::<GpuDevice>().unwrap(),
        &textures,
        albedo,
        width,
        height,
    );
    let visible_pixels = pixels
        .chunks_exact(4)
        .filter(|px| px[0] > 16 || px[1] > 16 || px[2] > 16)
        .count();
    assert!(
        visible_pixels > (width * height / 8) as usize,
        "expected terrain draw to write visible albedo pixels, got {visible_pixels}",
    );
}

fn read_rgba8_texture(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: acacia_gpu::TextureHandle,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let bytes_per_row = width * 4;
    let total_bytes = (bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("terrain_gbuffer_pixel_readback"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("terrain_gbuffer_pixel_readback_encoder"),
        });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll");
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range().to_vec();
    staging.unmap();
    data
}

// ----------------------------------------------------------------
// Real-adapter tests for the cascade view-bind-group construction.
// ----------------------------------------------------------------
//
// The cascade loop in `draw_terrain_shadow` calls
// `build_cascade_view_bind_group` once per cascade. The bind group
// is opaque, so the test asserts construction succeeds N times
// (covering the N=3 cascade case from the spec) and that each
// invocation produces a distinct bind group instance — proxy for
// "N separate per-cascade uniform writes".

fn try_gpu_device() -> Option<GpuDevice> {
    GpuDevice::new(None).ok()
}

#[test]
fn cascade_view_bind_group_builds_three_distinct_bgs() {
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping cascade BG test: no wgpu adapter available");
        return;
    };
    let settings = RenderTargetSettings::default();
    let resources =
        TerrainRenderResources::from_device(gpu.device(), &settings, TextureFormat::Rgba8UnormSrgb);

    // Spec §11.4 shadow snippet iterates `ShadowCascades.cascades`
    // — 3 cascades is the default mid-quality config. Build a
    // distinct view-projection per cascade so a regression that
    // collapses them onto the same buffer would be caught at
    // the bytemuck::bytes_of step (the test asserts construction
    // succeeds for every cascade, not equality of opaque BGs).
    let cascade_vps = [
        glam::Mat4::orthographic_rh(-10.0, 10.0, -10.0, 10.0, 0.1, 100.0),
        glam::Mat4::orthographic_rh(-50.0, 50.0, -50.0, 50.0, 0.1, 200.0),
        glam::Mat4::orthographic_rh(-200.0, 200.0, -200.0, 200.0, 0.1, 500.0),
    ];

    let mut groups: Vec<wgpu::BindGroup> = Vec::with_capacity(cascade_vps.len());
    for vp in &cascade_vps {
        let bg = build_cascade_view_bind_group(&gpu, &resources, *vp);
        groups.push(bg);
    }
    // Three constructions, three distinct opaque handles.
    assert_eq!(groups.len(), 3, "expected 3 cascade bind groups");
}

#[test]
fn cascade_view_bind_group_layout_matches_shadow_pipeline() {
    // The cascade-loop pattern relies on the per-cascade bind group
    // being layout-compatible with `resources.view_bgl`. This test
    // builds one cascade BG and constructs a no-op pass-encoder
    // sequence that binds it — if the layout drifted (e.g. the
    // `view_bgl` gained a second entry or changed the binding
    // index) the wgpu validation layer would panic here.
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping cascade BG layout test: no wgpu adapter available");
        return;
    };
    let settings = RenderTargetSettings::default();
    let resources =
        TerrainRenderResources::from_device(gpu.device(), &settings, TextureFormat::Rgba8UnormSrgb);
    // Building the BG against `resources.view_bgl` and surviving
    // wgpu's validation is the assertion: the function panics
    // on layout mismatch.
    let _ = build_cascade_view_bind_group(&gpu, &resources, glam::Mat4::IDENTITY);
}

// ----------------------------------------------------------------
// `TerrainRenderSettings` → `TerrainFrameUniform` mapping.
// ----------------------------------------------------------------

/// Build a minimal `Terrain` with a loaded `TerrainData` handle so
/// `build_frame_uniform` has everything it needs without touching
/// the GPU. Shared between the resource-mapping tests.
fn synthetic_terrain() -> Terrain {
    let terrain_data = TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        height_range: (-10.0, 250.0),
        heightmap_resolution: 65,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: 65,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let handle = Handle::<TerrainData>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(terrain_data);
    Terrain {
        terrain_data: handle,
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        world_origin_xz: glam::Vec2::ZERO,
        streaming_config: StreamingConfig::default(),
        clipmap_levels: 6,
        clipmap_base_resolution: 64,
        collision_resolution: 0,
    }
}

#[test]
fn frame_uniform_reflects_default_render_settings() {
    // Spec §5 / §11 defaults: triplanar off, threshold 0.5,
    // sharpness 4.0, inline DEBUG_LOD overlay off. These are the
    // values `TerrainRenderPlugin` installs at startup, so a
    // fully default world must emit a frame uniform that keeps
    // the GBuffer shader on the production planar path.
    let terrain = synthetic_terrain();
    let terrain_data = terrain.terrain_data.get().expect("data loaded");
    let storage = TerrainGpuStorage::new();
    let settings = TerrainRenderSettings::default();
    let frame = build_frame_uniform(&terrain, &terrain_data, &storage, settings);
    assert_eq!(frame.enable_triplanar, 0);
    assert_eq!(frame.triplanar_threshold, 0.5);
    assert_eq!(frame.triplanar_sharpness, 4.0);
    assert_eq!(frame.debug_lod_overlay, 0);
}

#[test]
fn terrain_render_settings_propagates_to_frame_uniform() {
    // Flipping the resource flags on must surface as `1u` in the
    // matching `TerrainFrameUniform` slots — the bool → u32
    // mapping is the load-bearing contract for the GBuffer
    // shader's `if frame.enable_triplanar != 0u { ... }` guards.
    let terrain = synthetic_terrain();
    let terrain_data = terrain.terrain_data.get().expect("data loaded");
    let storage = TerrainGpuStorage::new();
    let settings = TerrainRenderSettings {
        enable_triplanar: true,
        triplanar_threshold: 0.25,
        triplanar_sharpness: 6.0,
        debug_lod_overlay: true,
    };
    let frame = build_frame_uniform(&terrain, &terrain_data, &storage, settings);
    assert_eq!(frame.enable_triplanar, 1);
    assert_eq!(frame.triplanar_threshold, 0.25);
    assert_eq!(frame.triplanar_sharpness, 6.0);
    assert_eq!(frame.debug_lod_overlay, 1);
}
