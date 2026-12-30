use std::sync::Arc;

use acacia_core::{Asset, AssetId, HeightmapFormat, ShaderBackend};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::world::World;
use acacia_gpu::{BindGroupStore, BufferPool, BufferStore, PipelineCache, SamplerCache, TexturePool, TextureStore};
use acacia_image::ImageFormat;
use acacia_light3d::ShadowState;
use acacia_light3d::shadow::CascadeData;
use acacia_loader::Handle;
use acacia_render::{RenderTargetSettings, engine::RhiRenderGraph};
use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages};
use acacia_shader::ShaderLibrary;
use glam::{Mat4, UVec2, Vec2};

use crate::components::{StreamingConfig, Terrain3D, TerrainTile, TexelRect, TileState};
use crate::data::{TerrainData, TerrainTileData};
use crate::gpu_storage::{SLOT_MAP_MIP_SHIFT, SLOT_MAP_SLOT_MASK, TerrainGpuStorage, pack_slot_map_entry};
use crate::hole_mask::HoleMask;
use crate::layer::TerrainLayer;
use crate::layer_upload::upload_terrain_layer_textures_system;
use crate::render::{AcaciaTerrainShadowFeature, resources as render_resources};
use crate::render_resources::TerrainRenderResources;
use crate::tile_loader::derived::rebuild_derived_tile_data;
use crate::upload::{
    TerrainGpuAllocation, UploadError, allocate_terrain_textures, upload_tile_heightmap_mip,
    upload_tile_heightmap_rect, upload_tile_normal_map,
};
use crate::upload_system::upload_active_tiles_system;

fn loaded<T: Asset>(id: AssetId, value: T) -> Handle<T> {
    let handle = Handle::new(id);
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

fn terrain_shader_library() -> Arc<ShaderLibrary> {
    let backend = ShaderBackend::native_for_target_os(std::env::consts::OS);
    Arc::new(
        acacia_shader_aot::build_shader_library(&[("acacia-terrain", crate::TERRAIN_SHADER_VARIANTS)], &[backend])
            .expect("build baked terrain shader library"),
    )
}

fn sample_allocation(heightmap_format: HeightmapFormat, layer_resolution: u32) -> TerrainGpuAllocation {
    TerrainGpuAllocation {
        tile_capacity: 2,
        heightmap_resolution: 5,
        splatmap_resolution: 4,
        layer_resolution,
        layer_capacity: 2,
        heightmap_format,
        heightmap_mip_levels: 2,
    }
}

fn sample_terrain_data(layers: Vec<TerrainLayer>) -> TerrainData {
    TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 16.0,
        height_range: (0.0, 10.0),
        heightmap_resolution: 5,
        splatmap_resolution: 4,
        layers,
        heightmap_format: HeightmapFormat::R32Float,
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: acacia_ecs::CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tiles: std::collections::BTreeMap::new(),
    }
}

fn sample_terrain_component(data: Handle<TerrainData>) -> Terrain3D {
    Terrain3D {
        terrain_data: data,
        grid_size: UVec2::new(1, 1),
        tile_world_size: 16.0,
        world_origin_xz: Vec2::ZERO,
        clipmap_levels: 4,
        clipmap_base_resolution: 8,
        collision_resolution: 0,
        streaming_config: StreamingConfig::default(),
    }
}

#[test]
fn rebuild_slot_map_allocates_grid_area_bytes() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut storage = TerrainGpuStorage::new();
    let changed = storage
        .rebuild_slot_map(&gpu, UVec2::new(4, 2))
        .expect("build slot map buffer");
    assert!(changed);
    let buffer = storage.slot_map_buffer().expect("slot map buffer present");
    assert_eq!(buffer.size(), (4 * 2 * std::mem::size_of::<u32>()) as u64);
}

#[test]
fn upload_terrain_layer_textures_writes_albedo_with_row_stride() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    // Resolution 5 is not a multiple of 4: 5 * 4 = 20 is valid, while 5 + 4 = 9 fails row stride checks.
    let res = 5u32;
    let alloc = sample_allocation(HeightmapFormat::R32Float, res);
    let textures = allocate_terrain_textures(&gpu, alloc).expect("allocate terrain textures");
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);

    let albedo_id = AssetId::new();
    let albedo = loaded(
        albedo_id,
        acacia_image::engine::texture_new(
            res,
            res,
            ImageFormat::Rgba8,
            vec![128u8; (res * res * 4) as usize],
            Vec::new(),
        ),
    );
    let layer = TerrainLayer::new("grass", albedo, Vec2::ONE);
    let data = loaded(AssetId::new(), sample_terrain_data(vec![layer]));

    let mut world = World::new();
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    world.insert_resource(gpu);

    let entity = world.spawn();
    world.add_component(entity, sample_terrain_component(data));
    world.add_component(entity, storage);

    upload_terrain_layer_textures_system(&mut world);

    let storage = world
        .get_component::<TerrainGpuStorage>(entity)
        .expect("storage component present");
    assert_eq!(storage.uploaded_layer_texture(0, 0), Some(albedo_id.value()));
}

#[test]
fn upload_tile_heightmap_mip_validates_bounds_and_uploads() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let alloc = sample_allocation(HeightmapFormat::R32Float, 4);
    let textures = allocate_terrain_textures(&gpu, alloc).expect("allocate terrain textures");

    let err = upload_tile_heightmap_mip(&gpu, &textures, textures.tile_capacity, 0, &[]);
    assert!(matches!(err, Err(UploadError::SlotOutOfRange { .. })));

    let mip0 = vec![0u8; (5 * 5 * 4) as usize];
    upload_tile_heightmap_mip(&gpu, &textures, 0, 0, &mip0).expect("valid mip 0 upload succeeds");
}

#[test]
fn upload_tile_heightmap_rect_uploads_partial_region_with_row_stride() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let alloc = sample_allocation(HeightmapFormat::R32Float, 4);
    let textures = allocate_terrain_textures(&gpu, alloc).expect("allocate terrain textures");
    let full_bytes = vec![0u8; (5 * 5 * 4) as usize];
    // Width 3 with R32Float (4 bpt): 3 * 4 = 12 is valid, while 3 + 4 = 7 is rejected.
    let rect = TexelRect {
        x: 1,
        y: 1,
        width: 3,
        height: 2,
    };
    upload_tile_heightmap_rect(&gpu, &textures, 0, rect, &full_bytes).expect("partial heightmap upload succeeds");
}

#[test]
fn upload_tile_normal_map_validates_bounds_and_uploads_with_row_stride() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    // Resolution 5 with RGBA8 (4 bpt): 5 * 4 = 20 is valid, while 5 + 4 = 9 and 5 / 4 = 1 are rejected.
    let alloc = sample_allocation(HeightmapFormat::R32Float, 4);
    let textures = allocate_terrain_textures(&gpu, alloc).expect("allocate terrain textures");

    let err = upload_tile_normal_map(&gpu, &textures, textures.tile_capacity, &[]);
    assert!(matches!(err, Err(UploadError::SlotOutOfRange { .. })));

    let normal_bytes = vec![128u8; (5 * 5 * 4) as usize];
    upload_tile_normal_map(&gpu, &textures, 0, &normal_bytes).expect("valid normal map upload succeeds");
}

#[test]
fn upload_active_tiles_system_schedules_and_uploads_active_tile() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let alloc = sample_allocation(HeightmapFormat::R32Float, 4);
    let textures = allocate_terrain_textures(&gpu, alloc).expect("allocate terrain textures");
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);

    let data = sample_terrain_data(Vec::new());
    let mut tile_data = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: vec![0u8; data.heightmap_blob_len()],
        heightmap_mips: Vec::new(),
        splatmaps: vec![vec![255u8; data.splatmap_blob_len()]],
        hole_mask: HoleMask::new(data.heightmap_resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    rebuild_derived_tile_data(
        &mut tile_data,
        data.heightmap_format,
        data.height_range,
        data.tile_world_size,
    )
    .expect("build derived terrain tile data");

    let terrain_handle = loaded(AssetId::new(), data);
    let tile_handle = loaded(AssetId::new(), tile_data);

    let mut world = World::new();
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    world.register_component::<Parent>("Parent");
    world.insert_resource(gpu);

    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, sample_terrain_component(terrain_handle));
    world.add_component(terrain_entity, storage);

    let tile_entity = world.spawn();
    let mut tile = TerrainTile::unloaded(UVec2::ZERO);
    tile.state = TileState::Active;
    tile.tile_data = Some(tile_handle);
    world.add_component(tile_entity, tile);
    world.add_component(tile_entity, Parent(terrain_entity));

    upload_active_tiles_system(&mut world);

    let storage = world
        .get_component::<TerrainGpuStorage>(terrain_entity)
        .expect("storage component present");
    assert!(storage.slot_for(UVec2::ZERO).is_some());
}

#[test]
fn terrain_shadow_feature_draws_nonzero_cascade_viewport() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = terrain_shader_library();
    let resources = TerrainRenderResources::new(&gpu, &shaders, &RenderTargetSettings::default())
        .expect("build terrain render resources");

    let mut world = World::new();
    world.insert_resource(resources);
    world.insert_resource(ShadowState {
        cascades: vec![CascadeData {
            view_proj: Mat4::IDENTITY,
            split_depth: 50.0,
            viewport: [0, 0, 16, 16],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
        }],
        ..Default::default()
    });

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipeline_cache = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let shadow_atlas = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Depth32Float,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        )
        .with_label("terrain.gpu_test.shadow_atlas"),
    );

    let mut graph = RhiRenderGraph::new(16, 16);
    graph.import_texture(render_resources::SHADOW_ATLAS, shadow_atlas);
    acacia_render::engine::run_feature_passes(&AcaciaTerrainShadowFeature, &mut graph, &world);
    graph.set_output(render_resources::SHADOW_ATLAS);

    let before = gpu.transfer_statistics();
    let writes_before = before.staged_buffer_bytes + before.direct_buffer_bytes;
    graph
        .execute_with_world(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipeline_cache,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("execute terrain shadow pass");

    let after = gpu.transfer_statistics();
    let writes_after = after.staged_buffer_bytes + after.direct_buffer_bytes;
    assert!(
        writes_after > writes_before,
        "non-zero shadow viewport must upload the cascade view uniform"
    );
}

#[test]
fn a_debug_pipeline_still_compiling_is_asked_for_again() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let background = gpu.clone().with_pipeline_waiting(false);
    let resources =
        TerrainRenderResources::new(&gpu, &terrain_shader_library(), &RenderTargetSettings::default()).unwrap();
    let format = TextureFormat::Rgba8Unorm;

    let compiler = acacia_gpu_test_support::CompilerBlock::new();
    let pending = {
        let _rendering = PipelineCache::rendering();
        resources.debug_pipeline_for(&background, format)
    };
    assert!(pending.is_none(), "the pipeline compiles in the background");
    compiler.release();
    assert!(resources.debug_pipeline_for(&gpu, format).is_some());
}

#[test]
fn rebuild_slot_map_packs_resident_mip_and_updates_when_mip_changes() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let alloc = sample_allocation(HeightmapFormat::R32Float, 4);
    let textures = allocate_terrain_textures(&gpu, alloc).expect("allocate terrain textures");
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    let slot = storage.assign_slot(UVec2::new(1, 0)).expect("assign tile slot");
    storage.mark_heightmap_mip_uploaded(slot, 1);

    assert!(
        storage
            .rebuild_slot_map(&gpu, UVec2::new(2, 1))
            .expect("initial rebuild")
    );
    assert_eq!(storage.slot_map_entries()[1], pack_slot_map_entry(slot, 1));
    assert_eq!(storage.slot_map_entries()[1] & SLOT_MAP_SLOT_MASK, slot);
    assert_eq!(storage.slot_map_entries()[1] >> SLOT_MAP_MIP_SHIFT, 1);

    assert!(
        !storage
            .rebuild_slot_map(&gpu, UVec2::new(2, 1))
            .expect("unchanged rebuild is a no-op")
    );

    storage.mark_heightmap_mip_uploaded(slot, 0);
    assert!(
        storage
            .rebuild_slot_map(&gpu, UVec2::new(2, 1))
            .expect("mip refinement rewrites slot map")
    );
    assert_eq!(storage.slot_map_entries()[1], pack_slot_map_entry(slot, 0));
}

#[test]
fn upload_active_tiles_packs_streamed_mip_and_skips_clamped_reuploads() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let alloc = sample_allocation(HeightmapFormat::R32Float, 4);
    let textures = allocate_terrain_textures(&gpu, alloc).expect("allocate terrain textures");
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);

    let data = sample_terrain_data(Vec::new());
    let mut tile_data = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: vec![0u8; data.heightmap_blob_len()],
        heightmap_mips: Vec::new(),
        splatmaps: vec![vec![255u8; data.splatmap_blob_len()]],
        hole_mask: HoleMask::new(data.heightmap_resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    rebuild_derived_tile_data(
        &mut tile_data,
        data.heightmap_format,
        data.height_range,
        data.tile_world_size,
    )
    .expect("build derived terrain tile data");

    let terrain_handle = loaded(AssetId::new(), data);
    let tile_handle = loaded(AssetId::new(), tile_data);

    let mut world = World::new();
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    world.register_component::<Parent>("Parent");
    world.insert_resource(gpu.clone());

    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, sample_terrain_component(terrain_handle));
    world.add_component(terrain_entity, storage);

    let tile_entity = world.spawn();
    let mut tile = TerrainTile::unloaded(UVec2::ZERO);
    tile.state = TileState::Active;
    tile.target_mip = 5;
    tile.tile_data = Some(tile_handle);
    world.add_component(tile_entity, tile);
    world.add_component(tile_entity, Parent(terrain_entity));

    upload_active_tiles_system(&mut world);
    {
        let storage = world.get_component::<TerrainGpuStorage>(terrain_entity).unwrap();
        let slot = storage.slot_for(UVec2::ZERO).expect("tile has GPU slot");
        assert_eq!(storage.uploaded_heightmap_mip(slot), Some(1));
        assert_eq!(storage.slot_map_entries()[0], pack_slot_map_entry(slot, 1));
    }

    // A second tick with the same clamped target_mip must not re-upload.
    let before = gpu.transfer_statistics();
    upload_active_tiles_system(&mut world);
    let after = gpu.transfer_statistics();
    assert_eq!(
        after.staged_texture_bytes, before.staged_texture_bytes,
        "clamped target_mip must not trigger repeated texture uploads"
    );

    // Editing a distant tile at mip > 0 must upload its active mip cleanly and clear dirty_region.
    {
        let mut tile = world.get_component_mut::<TerrainTile>(tile_entity).unwrap();
        tile.dirty_region = Some(TexelRect {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        });
    }
    upload_active_tiles_system(&mut world);
    let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
    assert!(tile.dirty_region.is_none());
    let storage = world.get_component::<TerrainGpuStorage>(terrain_entity).unwrap();
    let slot = storage.slot_for(UVec2::ZERO).unwrap();
    assert_eq!(storage.uploaded_heightmap_mip(slot), Some(1));
}

#[test]
fn upload_active_tiles_reuploads_when_tile_handle_reloads_without_dirty_region() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let alloc = sample_allocation(HeightmapFormat::R32Float, 4);
    let textures = allocate_terrain_textures(&gpu, alloc).expect("allocate terrain textures");
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);

    let data = sample_terrain_data(Vec::new());
    let make_tile = |height: f32| {
        let mut bytes = Vec::with_capacity(data.heightmap_blob_len());
        for _ in 0..(data.heightmap_resolution * data.heightmap_resolution) {
            bytes.extend_from_slice(&height.to_le_bytes());
        }
        let mut tile_data = TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: bytes,
            heightmap_mips: Vec::new(),
            splatmaps: vec![vec![255u8; data.splatmap_blob_len()]],
            hole_mask: HoleMask::new(data.heightmap_resolution),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        };
        rebuild_derived_tile_data(
            &mut tile_data,
            data.heightmap_format,
            data.height_range,
            data.tile_world_size,
        )
        .expect("build derived terrain tile data");
        tile_data
    };

    let terrain_handle = loaded(AssetId::new(), data.clone());
    let tile_handle = loaded(AssetId::new(), make_tile(1.0));

    let mut world = World::new();
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    world.register_component::<Parent>("Parent");
    world.insert_resource(gpu.clone());

    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, sample_terrain_component(terrain_handle));
    world.add_component(terrain_entity, storage);

    let tile_entity = world.spawn();
    let mut tile = TerrainTile::unloaded(UVec2::ZERO);
    tile.state = TileState::Active;
    tile.tile_data = Some(tile_handle.clone());
    world.add_component(tile_entity, tile);
    world.add_component(tile_entity, Parent(terrain_entity));

    upload_active_tiles_system(&mut world);
    let steady_before = gpu.transfer_statistics();
    upload_active_tiles_system(&mut world);
    let steady_after = gpu.transfer_statistics();
    assert_eq!(steady_after.staged_texture_bytes, steady_before.staged_texture_bytes);

    assert!(acacia_loader::engine::handle_reload_with(&tile_handle, make_tile(7.0)));
    let reload_before = gpu.transfer_statistics();
    upload_active_tiles_system(&mut world);
    let reload_after = gpu.transfer_statistics();
    assert!(
        reload_after.staged_texture_bytes > reload_before.staged_texture_bytes,
        "reloading a tile handle in place must re-upload tile GPU textures without dirty_region"
    );

    let post_before = gpu.transfer_statistics();
    upload_active_tiles_system(&mut world);
    let post_after = gpu.transfer_statistics();
    assert_eq!(post_after.staged_texture_bytes, post_before.staged_texture_bytes);
}

#[test]
fn upload_terrain_layer_textures_resolves_bare_handle_and_reuploads_on_reload() {
    struct SolidRgba8Loader(u32);
    impl acacia_loader::AssetLoader for SolidRgba8Loader {
        type Asset = acacia_image::Texture;
        fn extensions(&self) -> &[&str] {
            &["raw"]
        }
        fn load(
            &self,
            bytes: &[u8],
            _ctx: &mut acacia_loader::LoadContext,
        ) -> Result<Self::Asset, acacia_loader::error::AssetError> {
            let fill = bytes.first().copied().unwrap_or(0);
            Ok(acacia_image::engine::texture_new(
                self.0,
                self.0,
                ImageFormat::Rgba8,
                vec![fill; (self.0 * self.0 * 4) as usize],
                Vec::new(),
            ))
        }
    }

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let res = 5u32;
    let alloc = sample_allocation(HeightmapFormat::R32Float, res);
    let textures = allocate_terrain_textures(&gpu, alloc).expect("allocate terrain textures");
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);

    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(SolidRgba8Loader(res));
    let albedo_id = AssetId::new();
    let canonical = server.load_from_bytes::<acacia_image::Texture>(albedo_id, &[64]);
    assert!(canonical.get().is_some());

    // Bare handle mirrors what TerrainDataLoader constructs for layer textures.
    let layer = TerrainLayer::new("grass", Handle::new(albedo_id), Vec2::ONE);
    let data = loaded(AssetId::new(), sample_terrain_data(vec![layer]));

    let mut world = World::new();
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    world.insert_resource(gpu.clone());
    world.insert_resource(server);

    let entity = world.spawn();
    world.add_component(entity, sample_terrain_component(data));
    world.add_component(entity, storage);

    let first_before = gpu.transfer_statistics();
    upload_terrain_layer_textures_system(&mut world);
    let first_after = gpu.transfer_statistics();
    assert!(
        first_after.staged_texture_bytes > first_before.staged_texture_bytes,
        "bare layer handle must resolve via AssetServer::canonical_handle and upload"
    );

    let steady_before = gpu.transfer_statistics();
    upload_terrain_layer_textures_system(&mut world);
    let steady_after = gpu.transfer_statistics();
    assert_eq!(steady_after.staged_texture_bytes, steady_before.staged_texture_bytes);

    let updated = acacia_image::engine::texture_new(
        res,
        res,
        ImageFormat::Rgba8,
        vec![200u8; (res * res * 4) as usize],
        Vec::new(),
    );
    assert!(acacia_loader::engine::handle_reload_with(&canonical, updated));

    let reload_before = gpu.transfer_statistics();
    upload_terrain_layer_textures_system(&mut world);
    let reload_after = gpu.transfer_statistics();
    assert!(
        reload_after.staged_texture_bytes > reload_before.staged_texture_bytes,
        "reloading a layer texture with the same AssetId must re-upload via Arc::ptr_eq"
    );

    let post_before = gpu.transfer_statistics();
    upload_terrain_layer_textures_system(&mut world);
    let post_after = gpu.transfer_statistics();
    assert_eq!(post_after.staged_texture_bytes, post_before.staged_texture_bytes);
}
