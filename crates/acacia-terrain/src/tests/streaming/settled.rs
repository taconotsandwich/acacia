//! A terrain nothing changes is left alone, and anything a streaming pass
//! reads wakes it.

use super::*;
use crate::streaming::settled::is_settled;

const NEAR: Vec3 = Vec3::new(50.0, 0.0, 50.0);
const RESOLUTION: u32 = 9;

/// Two tiles in a row, the first one in reach of [`NEAR`], settled around it.
struct Settled {
    world: World,
    terrain: Entity,
}

impl Settled {
    fn new() -> Self {
        let mut world = World::new();
        register(&mut world);
        let terrain = spawn_terrain(&mut world);
        let mut settled = Self { world, terrain };
        settled.run();
        settled.finish_loads();
        settled.settle();
        assert_eq!(settled.states(), [TileState::Active, TileState::Unloaded]);
        settled
    }

    fn run(&mut self) {
        terrain_streaming_system(&mut self.world, NEAR);
    }

    fn settle(&mut self) {
        for _ in 0..8 {
            self.run();
            if self.is_settled() {
                return;
            }
        }
        panic!("the terrain never settles");
    }

    fn is_settled(&self) -> bool {
        is_settled(&self.world, self.terrain, &[NEAR])
    }

    fn tile_entity(&self, column: u32) -> Entity {
        let children = self.world.get_component::<Children>(self.terrain).unwrap();
        let found = children.0.iter().copied().find(|&child| {
            let tile = self.world.get_component::<TerrainTile>(child);
            tile.is_some_and(|tile| tile.coord.x == column)
        });
        found.expect("a tile in the column")
    }

    fn tile(&self, column: u32) -> TerrainTile {
        let tile = self.world.get_component::<TerrainTile>(self.tile_entity(column));
        TerrainTile::clone(&tile.unwrap())
    }

    fn states(&self) -> [TileState; 2] {
        [0, 1].map(|column| self.tile(column).state)
    }

    fn finish_loads(&self) {
        for tile in [0, 1].map(|column| self.tile(column)) {
            if let Some(handle) = tile.tile_data {
                acacia_loader::engine::handle_set_loaded(&handle, fitting_tile_data(tile.coord));
            }
        }
    }
}

/// A tile as the terrain of [`spawn_terrain`] stores it.
fn fitting_tile_data(coord: UVec2) -> TerrainTileData {
    let texels = (RESOLUTION * RESOLUTION) as usize;
    TerrainTileData {
        heightmap: vec![0; texels * HeightmapFormat::R16Unorm.bytes_per_texel()],
        hole_mask: crate::hole_mask::HoleMask::new(RESOLUTION),
        ..stub_tile_data(coord)
    }
}

fn spawn_terrain(world: &mut World) -> Entity {
    let mut terrain = terrain_with_loaded_data(UVec2::new(2, 1), 100.0, 512, RESOLUTION, 1);
    terrain.streaming_config = config_at(60.0, 10.0);
    let entity = world.spawn();
    world.add_component(entity, terrain);
    entity
}

#[test]
fn a_settled_terrain_wakes_for_a_moved_source_alone() {
    let settled = Settled::new();
    let (world, terrain) = (&settled.world, settled.terrain);
    assert!(!is_settled(world, terrain, &[NEAR + Vec3::X]));
    assert!(!is_settled(world, terrain, &[NEAR, NEAR]));
    assert!(!is_settled(world, terrain, &[]));
    assert!(settled.is_settled());
}

#[test]
fn an_asset_that_finishes_loading_wakes_its_terrain() {
    let mut settled = Settled::new();
    let mut config = config_at(1_000.0, 10.0);
    config.max_concurrent_loads = 1;
    settled
        .world
        .get_component_mut::<Terrain3D>(settled.terrain)
        .unwrap()
        .streaming_config = config;
    assert!(!settled.is_settled(), "a wider reach has another tile to load");
    settled.settle();
    assert_eq!(settled.states()[1], TileState::Loading, "its load is still going");

    settled.finish_loads();
    settled.settle();
    assert_eq!(settled.states(), [TileState::Active; 2]);
}

#[test]
fn a_reloaded_tile_and_a_reloaded_terrain_wake_it() {
    let mut settled = Settled::new();
    let handle = settled.tile(0).tile_data.unwrap();
    acacia_loader::engine::handle_reload_with(&handle, fitting_tile_data(UVec2::ZERO));
    assert!(!settled.is_settled());
    settled.settle();

    let data = settled
        .world
        .get_component::<Terrain3D>(settled.terrain)
        .unwrap()
        .terrain_data
        .clone();
    let mut wider = TerrainData::clone(&data.get().unwrap());
    wider.grid_size = UVec2::new(3, 1);
    acacia_loader::engine::handle_reload_with(&data, wider);
    settled.settle();
    assert_eq!(
        settled.tile(2).state,
        TileState::Unloaded,
        "the new column has its tile"
    );
}

#[test]
fn a_written_tile_wakes_its_own_terrain_only() {
    let mut settled = Settled::new();
    let other = spawn_terrain(&mut settled.world);
    // The first pass gives the new terrain its tiles, the next changes nothing.
    settled.run();
    settled.settle();
    settled.run();
    assert!(is_settled(&settled.world, other, &[NEAR]));

    let tile = settled.tile_entity(0);
    settled.world.get_component_mut::<TerrainTile>(tile).unwrap().target_mip = 7;
    assert!(!settled.is_settled());
    assert!(is_settled(&settled.world, other, &[NEAR]));
    settled.run();
    assert_eq!(settled.tile(0).target_mip, 0);
}

#[test]
fn a_missing_tile_is_spawned_again() {
    let mut settled = Settled::new();
    let despawned = settled.tile_entity(1);
    settled.world.despawn(despawned);
    settled.settle();
    assert_ne!(settled.tile_entity(1), despawned);

    let bare = settled.tile_entity(1);
    settled.world.remove_component::<TerrainTile>(bare);
    settled.settle();
    assert_ne!(settled.tile_entity(1), bare);
}

#[test]
fn a_despawned_terrain_is_forgotten() {
    let mut settled = Settled::new();
    settled.world.despawn(settled.terrain);
    settled.run();
    assert!(
        settled
            .world
            .resource::<crate::streaming::settled::StreamedTerrains>()
            .is_empty()
    );
}
