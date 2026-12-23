//! FFI-surface tests for the terrain component.
//!
//! Each test installs the thread-local World pointer, exercises the
//! `extern "C"` entry points this crate exports, and clears the pointer on the
//! way out so other tests start clean. One further test holds the domain FFI
//! contract: the export table names every `#[unsafe(no_mangle)]` item this
//! crate declares.
//!
//! The target requires `authoring` because the completeness scan is textual:
//! the `acacia_terrain3d_editor_*` exports are in this crate's sources whether or
//! not they are compiled, so only the configuration that compiles all of them
//! can prove the table complete.

use std::path::Path;

use acacia_core::{AssetId, Entity, HeightmapFormat};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_terrain::engine::terrain3d::{set_terrain_auto_save, terrain_auto_save};
use acacia_terrain::{
    HoleMask, MAX_LAYERS, StreamingConfig, Terrain3D, TerrainData, TerrainGpuReleaseQueue, TerrainTile,
    TerrainTileData, TexelRect, TileState, write_heights_region,
};
use acacia_terrain3d_ffi::ffi_types::FfiTerrainPhysics;
use acacia_terrain3d_ffi::ffi_types::FfiTerrainSettings;
use acacia_terrain3d_ffi::*;
use glam::UVec2;

fn register_components(world: &mut World) {
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<Children>("Children");
    world.register_component::<Parent>("Parent");
}

fn flat_terrain_data() -> TerrainData {
    acacia_terrain::engine::terrain3d::new_terrain_data(acacia_terrain::engine::terrain3d::TerrainDataFields {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 4.0,
        height_range: (0.0, 100.0),
        heightmap_resolution: 4,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: 4,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: acacia_ecs::CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tile_path_prefix: String::new(),
    })
}

fn flat_tile() -> TerrainTileData {
    // 4x4 R16Unorm heightmap, all texels = 32_768 = 0x8000 ->
    // normalised value 0.5 -> world height ~ 50.0 (midpoint of
    // height_range = (0, 100)).
    let mut bytes = Vec::with_capacity(4 * 4 * 2);
    for _ in 0..16 {
        bytes.extend_from_slice(&0x8000u16.to_le_bytes());
    }
    acacia_terrain::engine::terrain3d::new_terrain_tile_data(acacia_terrain::engine::terrain3d::TerrainTileDataFields {
        coord: UVec2::ZERO,
        heightmap: bytes,
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(4),
        detail_density: Vec::new(),
        // Leave the precomputed `normal_map` chunk empty so the test exercises
        // the fragment-shader fallback path.
        normal_map: Vec::new(),
    })
}

fn spawn_terrain(world: &mut World) -> Entity {
    let data_handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&data_handle);
    acacia_loader::engine::handle_set_loaded(&data_handle, flat_terrain_data());
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain3D::default()
            .with_terrain_data(data_handle)
            .with_grid_size(UVec2::new(1, 1))
            .with_tile_world_size(4.0)
            .with_world_origin_xz(glam::Vec2::ZERO)
            .with_streaming_config({
                let mut streaming = StreamingConfig::default();
                streaming.load_distance = 1_000.0;
                streaming.hysteresis_margin = 100.0;
                streaming.memory_budget_mb = 0;
                streaming.max_concurrent_loads = u32::MAX;
                streaming.mip_streaming = true;
                streaming
            })
            .with_clipmap_levels(6)
            .with_clipmap_base_resolution(64)
            .with_collision_resolution(0),
    );
    terrain_entity
}

fn spawn_active_tile(world: &mut World, parent: Entity) {
    let child = world.spawn();
    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tile_handle);
    acacia_loader::engine::handle_set_loaded(&tile_handle, flat_tile());
    world.add_component(
        child,
        TerrainTile {
            coord: UVec2::ZERO,
            state: TileState::Active,
            tile_data: Some(tile_handle),
            dirty_region: None,
            pending_collider_rebuild: false,
            pending_save: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(child, Parent(parent));
    let mut existing_kids: Vec<acacia_core::Entity> = match world.get_component::<Children>(parent) {
        Some(c) => c.0.iter().copied().collect(),
        None => Vec::new(),
    };
    existing_kids.push(child);
    world.add_component(parent, Children(existing_kids.into()));
}

/// One export output that starts initialized, so a test can read it back
/// whether or not the export wrote it.
struct Slot<T>(T);

impl<T: Copy> Slot<T> {
    fn new(value: T) -> Self {
        Self(value)
    }

    fn out(&mut self) -> Out<'_, T> {
        Out::from(&mut self.0)
    }

    fn get(&self) -> T {
        self.0
    }
}

/// Binds `world` as the FFI's current world while `test` runs.
fn with_scoped_world<R>(world: &mut World, test: impl FnOnce() -> R) -> R {
    enter_world(world, |_| test()).expect("no world is bound")
}

fn sample_height_value(entity: FfiEntity, world_x: f32, world_z: f32) -> Result<f32, StatusCode> {
    let mut height = Slot::new(f32::NAN);
    match acacia_terrain3d_try_sample_height(entity, world_x, world_z, height.out()) {
        StatusCode::Ok => Ok(height.get()),
        other => Err(other),
    }
}

// -----------------------------------------------------------------
// Terrain tile content API (CreateTile / UpdateTile / WriteHeights /
// ReadHeights / ReleaseTile / GetTileState)
// -----------------------------------------------------------------

/// 1x1-grid, `resolution`x`resolution` terrain in `format` with an
/// empty cell (no tile entity yet). Returns the parent entity.
fn spawn_empty_terrain(world: &mut World, format: HeightmapFormat, resolution: u32) -> Entity {
    let data =
        acacia_terrain::engine::terrain3d::new_terrain_data(acacia_terrain::engine::terrain3d::TerrainDataFields {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 4.0,
            height_range: (0.0, 100.0),
            heightmap_resolution: resolution,
            heightmap_format: format,
            splatmap_resolution: resolution,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_filter: acacia_ecs::CollisionFilter {
                membership: u32::MAX,
                mask: u32::MAX,
            },
            tile_path_prefix: String::new(),
        });
    let data_handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&data_handle);
    acacia_loader::engine::handle_set_loaded(&data_handle, data);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain3D::default()
            .with_terrain_data(data_handle)
            .with_grid_size(UVec2::new(1, 1))
            .with_tile_world_size(4.0)
            .with_world_origin_xz(glam::Vec2::ZERO)
            .with_streaming_config({
                let mut streaming = StreamingConfig::default();
                streaming.load_distance = 1_000.0;
                streaming.hysteresis_margin = 100.0;
                streaming.memory_budget_mb = 0;
                streaming.max_concurrent_loads = u32::MAX;
                streaming.mip_streaming = true;
                streaming
            })
            .with_clipmap_levels(6)
            .with_clipmap_base_resolution(64)
            .with_collision_resolution(0),
    );
    terrain_entity
}

/// A ramp of distinct world heights, `resolution^2` row-major, so
/// round-trips that silently collapse rows/cols are caught.
fn ramp_heights(resolution: u32, scale: f32) -> Vec<f32> {
    let n = (resolution * resolution) as usize;
    (0..n).map(|i| (i as f32) * scale).collect()
}

fn create_scripted_tile(entity: FfiEntity, resolution: u32) {
    let heights = ramp_heights(resolution, 1.0);
    // SAFETY: `heights` holds the floats the call names; both empty channels
    // are null with a zero length.
    let status = unsafe {
        acacia_terrain3d_create_tile(
            entity,
            0,
            0,
            heights.as_ptr(),
            heights.len() as u32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        )
    };
    assert_eq!(status, StatusCode::Ok);
}

/// Look up the single child tile of `terrain_entity` (panics if
/// absent) and return its (state, scripted, dirty_region) snapshot.
fn tile_snapshot(world: &World, terrain_entity: Entity) -> (TileState, bool, Option<TexelRect>) {
    let child = world
        .get_component::<Children>(terrain_entity)
        .and_then(|c| c.0.first().copied())
        .expect("tile child");
    let tile = world.get_component::<TerrainTile>(child).expect("tile");
    (tile.state, tile.scripted, tile.dirty_region)
}

include!("sampling.rs");
include!("editor.rs");
include!("tiles.rs");
include!("settings.rs");
include!("arguments.rs");

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[unsafe(no_mangle)]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-terrain3d-ffi sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered terrain FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "terrain");
}
