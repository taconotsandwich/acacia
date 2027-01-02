use crate::engine::terrain3d::TerrainDataHandle;
use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_core::{AssetId, HeightmapFormat, Vector2Int, Vector3};
use acacia_ecs::Entity;
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_script_host::ctx::ReparentMode;
use acacia_script_host::test_harness::ScriptHarness;
use glam::{UVec2, Vec2, Vec3};

use crate::{
    StreamingConfig, Terrain3D, TerrainData, TerrainGpuReleaseQueue, TerrainHit, TerrainLayer, TerrainStreamingSource,
    TerrainTile, TerrainTileContent, TerrainTileError, TexelRect, TileState,
};

/// Heightmap and splatmap texels per tile edge.
const RESOLUTION: u32 = 5;
const TEXELS: usize = (RESOLUTION * RESOLUTION) as usize;
const TILE_WORLD_SIZE: f32 = 8.0;
const ORIGIN: Vec2 = Vec2::new(10.0, 20.0);

/// The texel the hole tests punch: column 1, row 3 of the tile.
const HOLE_TEXEL: usize = 3 * RESOLUTION as usize + 1;

fn terrain_data() -> TerrainData {
    TerrainData {
        grid_size: UVec2::new(2, 1),
        tile_world_size: TILE_WORLD_SIZE,
        height_range: (0.0, 100.0),
        heightmap_resolution: RESOLUTION,
        heightmap_format: HeightmapFormat::R32Float,
        splatmap_resolution: RESOLUTION,
        layers: ["Grass", "Rock"]
            .into_iter()
            .map(|name| TerrainLayer::new(name, Handle::<Texture>::new(AssetId::new()), Vec2::ONE))
            .collect(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: acacia_ecs::CollisionFilter::new(u32::MAX, u32::MAX),
        tiles: std::collections::BTreeMap::new(),
    }
}

fn terrain_component(terrain_data: Handle<TerrainData>) -> Terrain3D {
    Terrain3D::default()
        .with_terrain_data_handle(terrain_data)
        .with_world_origin_xz(ORIGIN.to_script())
        .unwrap()
}

/// A harness holding a terrain whose data has loaded, with an unloaded tile
/// child at each cell in `cells`.
fn terrain_with_cells(cells: &[UVec2]) -> (ScriptHarness, Entity) {
    let data = Handle::from_loaded(AssetId::new(), Arc::new(terrain_data()));
    terrain_with_data(data, cells)
}

fn terrain_with_data(data: Handle<TerrainData>, cells: &[UVec2]) -> (ScriptHarness, Entity) {
    let mut harness = ScriptHarness::new();
    let terrain = harness.spawn();
    harness.add_component(terrain, terrain_component(data));
    let tiles: Vec<Entity> = cells
        .iter()
        .map(|cell| {
            let tile = harness.spawn();
            harness.add_component(tile, TerrainTile::unloaded(*cell));
            tile
        })
        .collect();
    harness.ctx(terrain, |ctx| {
        for tile in tiles {
            ctx.reparent(tile, Some(terrain), ReparentMode::KeepLocalPose);
        }
    });
    (harness, terrain)
}

/// The world position over texel (`column`, `row`) of cell (`cell_x`, 0).
fn texel_position(cell_x: u32, column: u32, row: u32) -> Vec3 {
    let spacing = TILE_WORLD_SIZE / (RESOLUTION - 1) as f32;
    Vec3::new(
        ORIGIN.x + cell_x as f32 * TILE_WORLD_SIZE + column as f32 * spacing,
        0.0,
        ORIGIN.y + row as f32 * spacing,
    )
}

/// The middle of cell (`cell_x`, 0).
fn cell_middle(cell_x: u32) -> Vec3 {
    texel_position(cell_x, RESOLUTION / 2, RESOLUTION / 2)
}

/// Splatmap bytes with every texel fully on the second layer.
fn rock_splats() -> Vec<u8> {
    [0, 255, 0, 0].repeat(TEXELS)
}

fn holes_at(texel: usize) -> Vec<bool> {
    (0..TEXELS).map(|index| index == texel).collect()
}

/// Content of `heights` alone: no splats and no holes.
fn heights_only(heights: &[f32]) -> TerrainTileContent<'_> {
    TerrainTileContent {
        heights,
        ..TerrainTileContent::default()
    }
}

fn tile_at(harness: &mut ScriptHarness, terrain: Entity, coord: UVec2) -> TerrainTile {
    harness.ctx(terrain, |ctx| {
        ctx.children(terrain)
            .into_iter()
            .find_map(|child| {
                ctx.get_on::<TerrainTile>(child)
                    .filter(|tile| tile.coord == coord)
                    .map(|tile| tile.clone())
            })
            .expect("a tile child at the cell")
    })
}

#[test]
fn of_reaches_the_terrain_and_streaming_source_components() {
    let (mut harness, terrain) = terrain_with_cells(&[]);
    let bare = harness.spawn();
    let source = harness.spawn();
    harness.add_component(source, TerrainStreamingSource::default());

    let found = harness.ctx(terrain, |ctx| {
        (
            Terrain3D::of(ctx, terrain).map(|component| component.grid_size()),
            Terrain3D::of(ctx, bare).is_none(),
            TerrainStreamingSource::of(ctx, source).is_some(),
            TerrainStreamingSource::of(ctx, terrain).is_none(),
        )
    });

    assert_eq!(found, (Some(Vector2Int::new(2, 1)), true, true, true));
}

#[test]
fn of_mut_writes_through_to_the_component() {
    let (mut harness, terrain) = terrain_with_cells(&[]);
    let bare = harness.spawn();
    let streaming = StreamingConfig {
        load_distance: 321.0,
        ..StreamingConfig::default()
    };

    let (written, bare) = harness.ctx(terrain, |ctx| {
        Terrain3D::of_mut(ctx, terrain)
            .expect("the node has a terrain")
            .set_streaming_config(streaming)
            .unwrap();
        let written = ctx
            .get_on::<Terrain3D>(terrain)
            .map(|component| component.streaming_config());
        (written, Terrain3D::of_mut(ctx, bare).is_none())
    });

    assert_eq!(written, Some(streaming));
    assert!(bare, "a node without a terrain has none to change");
}

#[test]
fn a_created_tile_is_sampled_at_once() {
    let (mut harness, terrain) = terrain_with_cells(&[UVec2::new(0, 0), UVec2::new(1, 0)]);
    let heights = vec![25.0; TEXELS];
    let splats = rock_splats();
    let holes = holes_at(HOLE_TEXEL);

    let samples = harness.ctx(terrain, |ctx| {
        let content = TerrainTileContent {
            heights: &heights,
            splats: &splats,
            holes: &holes,
        };
        Terrain3D::create_tile(ctx, terrain, 0, 0, content).expect("the cell is empty");
        (
            Terrain3D::sample_height(ctx, terrain, cell_middle(0).to_script()),
            Terrain3D::sample_normal(ctx, terrain, cell_middle(0).to_script()),
            Terrain3D::sample_splat(ctx, terrain, cell_middle(0).to_script()),
            Terrain3D::is_hole(ctx, terrain, texel_position(0, 1, 3).to_script()),
            Terrain3D::is_hole(ctx, terrain, cell_middle(0).to_script()),
            Terrain3D::raycast(
                ctx,
                terrain,
                (cell_middle(0) + Vec3::Y * 60.0).to_script(),
                -Vector3::UNIT_Y,
                100.0,
            ),
        )
    });

    let (height, normal, splat, hole, solid, hit) = samples;
    assert_eq!(height, Some(25.0));
    assert_eq!(normal, Some(Vec3::Y).to_script());
    assert_eq!(splat, Some(vec![0.0, 1.0]), "one weight per terrain layer");
    assert_eq!(hole, Some(true));
    assert_eq!(solid, Some(false));
    assert_eq!(
        hit,
        Some(TerrainHit {
            point: cell_middle(0).to_script() + Vector3::UNIT_Y * 25.0,
            normal: Vector3::UNIT_Y,
            distance: 35.0,
        }),
        "the ray meets the flat tile straight below its origin"
    );

    let tile = tile_at(&mut harness, terrain, UVec2::new(0, 0));
    assert_eq!(tile.state, TileState::Active);
    assert!(tile.scripted, "a created tile is script-owned");
    assert_eq!(tile.dirty_region, Some(TexelRect::full(RESOLUTION)));
}

#[test]
fn the_queries_answer_nothing_where_no_tile_is_resident() {
    let (mut harness, terrain) = terrain_with_cells(&[UVec2::new(0, 0), UVec2::new(1, 0)]);
    let bare = harness.spawn();

    let samples = harness.ctx(terrain, |ctx| {
        let position = cell_middle(1);
        (
            Terrain3D::sample_height(ctx, terrain, position.to_script()),
            Terrain3D::sample_normal(ctx, terrain, position.to_script()),
            Terrain3D::sample_splat(ctx, terrain, position.to_script()),
            Terrain3D::is_hole(ctx, terrain, position.to_script()),
            Terrain3D::raycast(
                ctx,
                terrain,
                (position + Vec3::Y * 60.0).to_script(),
                -Vector3::UNIT_Y,
                100.0,
            ),
            Terrain3D::sample_height(ctx, bare, position.to_script()),
        )
    });

    assert_eq!(samples, (None, None, None, None, None, None));
}

#[test]
fn the_queries_answer_nothing_before_the_terrain_data_loads() {
    let (mut harness, terrain) = terrain_with_data(Handle::new(AssetId::new()), &[UVec2::ZERO]);

    let samples = harness.ctx(terrain, |ctx| {
        (
            Terrain3D::sample_height(ctx, terrain, cell_middle(0).to_script()),
            Terrain3D::is_hole(ctx, terrain, cell_middle(0).to_script()),
            Terrain3D::create_tile(ctx, terrain, 0, 0, TerrainTileContent::default()),
        )
    });

    assert_eq!(samples, (None, None, Err(TerrainTileError::DataNotLoaded)));
}

#[test]
fn create_tile_rejects_content_that_does_not_fit_the_terrain() {
    let (mut harness, terrain) = terrain_with_cells(&[UVec2::ZERO]);
    let bare = harness.spawn();
    let heights = vec![1.0; TEXELS];
    let short = vec![1.0; TEXELS - 1];
    let mut non_finite = heights.clone();
    non_finite[4] = f32::NAN;
    let splats = vec![0; 3];
    let holes = vec![false; 2];

    let errors = harness.ctx(terrain, |ctx| {
        let with_splats = TerrainTileContent {
            splats: &splats,
            ..heights_only(&heights)
        };
        let with_holes = TerrainTileContent {
            holes: &holes,
            ..heights_only(&heights)
        };
        [
            Terrain3D::create_tile(ctx, bare, 0, 0, heights_only(&heights)),
            Terrain3D::create_tile(ctx, terrain, 2, 0, heights_only(&heights)),
            Terrain3D::create_tile(ctx, terrain, 0, 1, heights_only(&heights)),
            Terrain3D::create_tile(ctx, terrain, 0, 0, heights_only(&short)),
            Terrain3D::create_tile(ctx, terrain, 0, 0, heights_only(&non_finite)),
            Terrain3D::create_tile(ctx, terrain, 0, 0, with_splats),
            Terrain3D::create_tile(ctx, terrain, 0, 0, with_holes),
        ]
    });

    assert_eq!(
        errors,
        [
            Err(TerrainTileError::NotTerrain),
            Err(TerrainTileError::OutsideGrid),
            Err(TerrainTileError::OutsideGrid),
            Err(TerrainTileError::HeightsLength),
            Err(TerrainTileError::NonFiniteHeight),
            Err(TerrainTileError::SplatsLength),
            Err(TerrainTileError::HolesLength),
        ]
    );
    let tile = tile_at(&mut harness, terrain, UVec2::ZERO);
    assert_eq!(
        tile.state,
        TileState::Unloaded,
        "a rejected create leaves the cell empty"
    );
}

#[test]
fn create_tile_needs_an_empty_spawned_cell() {
    let (mut harness, terrain) = terrain_with_cells(&[UVec2::ZERO]);
    let heights = vec![1.0; TEXELS];

    let results = harness.ctx(terrain, |ctx| {
        [
            Terrain3D::create_tile(ctx, terrain, 1, 0, heights_only(&heights)),
            Terrain3D::create_tile(ctx, terrain, 0, 0, heights_only(&heights)),
            Terrain3D::create_tile(ctx, terrain, 0, 0, heights_only(&heights)),
        ]
    });

    assert_eq!(
        results,
        [
            Err(TerrainTileError::NotSpawned),
            Ok(()),
            Err(TerrainTileError::Occupied),
        ]
    );
}

#[test]
fn update_tile_replaces_the_content_of_a_resident_tile() {
    let (mut harness, terrain) = terrain_with_cells(&[UVec2::new(0, 0), UVec2::new(1, 0)]);
    let low = vec![25.0; TEXELS];
    let high = vec![50.0; TEXELS];

    let (unloaded, outside, updated, height) = harness.ctx(terrain, |ctx| {
        let unloaded = Terrain3D::update_tile(ctx, terrain, 1, 0, heights_only(&high));
        Terrain3D::create_tile(ctx, terrain, 0, 0, heights_only(&low)).expect("the cell is empty");
        let outside = Terrain3D::update_tile(ctx, terrain, 2, 0, heights_only(&high));
        let updated = Terrain3D::update_tile(ctx, terrain, 0, 0, heights_only(&high));
        (
            unloaded,
            outside,
            updated,
            Terrain3D::sample_height(ctx, terrain, cell_middle(0).to_script()),
        )
    });

    assert_eq!(unloaded, Err(TerrainTileError::NotResident));
    assert_eq!(outside, Err(TerrainTileError::OutsideGrid));
    assert_eq!(updated, Ok(()));
    assert_eq!(height, Some(50.0));
}

#[test]
fn update_tile_reports_a_cell_without_a_tile_child() {
    let (mut harness, terrain) = terrain_with_cells(&[UVec2::ZERO]);
    let heights = vec![1.0; TEXELS];

    let result = harness.ctx(terrain, |ctx| {
        Terrain3D::update_tile(ctx, terrain, 1, 0, heights_only(&heights))
    });

    assert_eq!(result, Err(TerrainTileError::NotResident));
}

#[test]
fn release_tile_empties_the_cell_and_queues_its_gpu_slot() {
    let (mut harness, terrain) = terrain_with_cells(&[UVec2::ZERO]);
    harness.insert_resource(TerrainGpuReleaseQueue::default());
    let heights = vec![25.0; TEXELS];

    let (released, height, again, queued) = harness.ctx(terrain, |ctx| {
        Terrain3D::create_tile(ctx, terrain, 0, 0, heights_only(&heights)).expect("the cell is empty");
        let released = Terrain3D::release_tile(ctx, terrain, 0, 0);
        let height = Terrain3D::sample_height(ctx, terrain, cell_middle(0).to_script());
        let again = Terrain3D::release_tile(ctx, terrain, 0, 0);
        let queued = ctx
            .resource_mut::<TerrainGpuReleaseQueue>()
            .expect("the queue is exposed")
            .drain();
        (released, height, again, queued)
    });

    assert_eq!(released, Ok(()));
    assert_eq!(height, None, "a released cell is empty");
    assert_eq!(again, Err(TerrainTileError::NotScripted));
    assert_eq!(queued, vec![(terrain, UVec2::ZERO)]);
    let tile = tile_at(&mut harness, terrain, UVec2::ZERO);
    assert_eq!(tile.state, TileState::Unloaded);
    assert!(tile.tile_data.is_none());
    assert!(!tile.scripted);
}

#[test]
fn release_tile_without_a_release_queue_still_empties_the_cell() {
    let (mut harness, terrain) = terrain_with_cells(&[UVec2::ZERO]);
    let heights = vec![25.0; TEXELS];

    let released = harness.ctx(terrain, |ctx| {
        Terrain3D::create_tile(ctx, terrain, 0, 0, heights_only(&heights)).expect("the cell is empty");
        Terrain3D::release_tile(ctx, terrain, 0, 0)
    });

    assert_eq!(released, Ok(()));
    assert_eq!(tile_at(&mut harness, terrain, UVec2::ZERO).state, TileState::Unloaded);
}

#[test]
fn release_tile_refuses_cells_it_cannot_release() {
    let (mut harness, terrain) = terrain_with_cells(&[UVec2::ZERO]);
    harness.insert_resource(TerrainGpuReleaseQueue::default());
    let bare = harness.spawn();

    let (results, queued) = harness.ctx(terrain, |ctx| {
        let results = [
            Terrain3D::release_tile(ctx, bare, 0, 0),
            Terrain3D::release_tile(ctx, terrain, 2, 0),
            Terrain3D::release_tile(ctx, terrain, 1, 0),
            Terrain3D::release_tile(ctx, terrain, 0, 0),
        ];
        let queued = ctx
            .resource_mut::<TerrainGpuReleaseQueue>()
            .expect("the queue is exposed")
            .drain();
        (results, queued)
    });

    assert_eq!(
        results,
        [
            Err(TerrainTileError::NotTerrain),
            Err(TerrainTileError::OutsideGrid),
            Err(TerrainTileError::NoTile),
            Err(TerrainTileError::NotScripted),
        ]
    );
    assert!(queued.is_empty(), "a refused release frees no GPU slot");
}

#[test]
fn create_tile_rejects_cell_listed_by_terrain_data() {
    let mut data = terrain_data();
    data.tiles.insert([0, 0], AssetId::new());
    let handle = Handle::from_loaded(AssetId::new(), Arc::new(data));
    let (mut harness, terrain) = terrain_with_data(handle, &[UVec2::new(0, 0), UVec2::new(1, 0)]);
    let heights = vec![12.0; TEXELS];

    let (listed_result, unlisted_result) = harness.ctx(terrain, |ctx| {
        (
            Terrain3D::create_tile(ctx, terrain, 0, 0, heights_only(&heights)),
            Terrain3D::create_tile(ctx, terrain, 1, 0, heights_only(&heights)),
        )
    });

    assert_eq!(
        listed_result,
        Err(TerrainTileError::Occupied),
        "CreateTile must refuse a cell listed by TerrainData even while unloaded"
    );
    assert_eq!(unlisted_result, Ok(()));
    assert_eq!(
        tile_at(&mut harness, terrain, UVec2::new(0, 0)).state,
        TileState::Unloaded
    );
}

#[test]
fn update_tile_on_listed_cell_changes_running_copy_only() {
    let tile_id = AssetId::new();
    let mut data = terrain_data();
    data.tiles.insert([0, 0], tile_id);
    let data_handle = Handle::from_loaded(AssetId::new(), Arc::new(data));
    let (mut harness, terrain) = terrain_with_data(data_handle, &[UVec2::ZERO]);

    // Seed a resident non-scripted tile backed by a shared asset handle (as AssetServer delivers).
    let mut original_bytes = Vec::with_capacity(TEXELS * 4);
    for _ in 0..TEXELS {
        original_bytes.extend_from_slice(&10.0f32.to_le_bytes());
    }
    let shared_tile_handle = Handle::from_loaded(
        tile_id,
        Arc::new(crate::TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: original_bytes,
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: crate::HoleMask::new(RESOLUTION),
            detail_density: vec![0u8; TEXELS],
            normal_map: Vec::new(),
        }),
    );
    harness.ctx(terrain, |ctx| {
        let child = ctx.children(terrain)[0];
        let tile = ctx.get_on_mut::<TerrainTile>(child).expect("tile child");
        tile.state = TileState::Active;
        tile.tile_data = Some(shared_tile_handle.clone());
    });

    let updated_heights = vec![42.0; TEXELS];
    let (updated, running_height) = harness.ctx(terrain, |ctx| {
        let res = Terrain3D::update_tile(ctx, terrain, 0, 0, heights_only(&updated_heights));
        let h = Terrain3D::sample_height(ctx, terrain, cell_middle(0).to_script());
        (res, h)
    });
    assert_eq!(updated, Ok(()));
    assert_eq!(running_height, Some(42.0));

    // The original shared AssetServer handle must remain unmodified (running copy only).
    let original_height = f32::from_le_bytes(shared_tile_handle.get().unwrap().heightmap[0..4].try_into().unwrap());
    assert_eq!(
        original_height, 10.0,
        "UpdateTile on a listed cell must change the running copy only, not the shared asset handle"
    );
    let tile = tile_at(&mut harness, terrain, UVec2::ZERO);
    assert!(!tile.scripted, "UpdateTile on a streamed tile must keep scripted=false");
    assert_eq!(tile.tile_data.as_ref().unwrap().id(), tile_id);
}
