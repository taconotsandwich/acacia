//! Counts what a frame of 3D terrain costs the CPU without a graphics device:
//! streaming the tiles around the camera through `TerrainPlugin3D`.
//!
//! Every cell lists one tile asset that is in memory from the start, so no case
//! waits for a disk.

use acacia_core::engine::ToScript;
use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use std::collections::BTreeMap;
use std::time::Duration;

use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_core::{Asset, AssetId, Entity, HeightmapFormat};
use acacia_ecs::hierarchy::Children;
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, Transform3D};
use acacia_loader::{AssetError, AssetLoader, AssetLoaderPlugin, AssetServer, Handle, LoadContext};
use acacia_node::NodePlugin;
use acacia_terrain::engine::terrain3d::{
    TerrainDataFields, TerrainTileDataFields, new_terrain_data, new_terrain_tile_data,
};
use acacia_terrain::tile_loader::derived::rebuild_derived_tile_data;
use acacia_terrain::{
    HoleMask, StreamingConfig, Terrain3D, TerrainPlugin3D, TerrainStreamingSource, TerrainTile, TerrainTileData,
    TileState,
};
use criterion::measurement::Measurement;
use criterion::{Bencher, Criterion, criterion_main};
use glam::{UVec2, Vec2, Vec3};

const TILE_SIZE: f32 = 128.0;
const RESOLUTION: u32 = 65;
const HEIGHT_RANGE: (f32, f32) = (0.0, 200.0);
const FORMAT: HeightmapFormat = HeightmapFormat::R16Unorm;
/// Frames a scene gets to load what its camera reaches.
const SETTLE_LIMIT: u64 = 200;
/// How far the moving camera flies in a frame: a tile in four frames.
const STEP: f32 = TILE_SIZE / 4.0;
const MOVING_FRAMES: u64 = 16;

fn ready<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

fn game() -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);
    app
}

/// Gives the one content of all tiles, whatever the bytes.
struct TileLoader(TerrainTileData);

impl AssetLoader for TileLoader {
    type Asset = TerrainTileData;

    fn load(&self, _bytes: &[u8], _context: &mut LoadContext) -> Result<TerrainTileData, AssetError> {
        Ok(self.0.clone())
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

/// Load the one tile asset every cell lists. The loader has to be there before
/// the terrain's own: a server keeps the first of a type.
fn load_tile(app: &mut App) -> Handle<TerrainTileData> {
    let mut server = app.world.resource_mut::<AssetServer>();
    server.register_loader(TileLoader(tile_content()));
    let tile = server.load_from_bytes(AssetId::new(), &[]);
    assert!(tile.get().is_some(), "the tile loads at once");
    tile
}

fn frame(app: &mut App) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
        .advance_seconds_before_schedule(DEFAULT_FIXED_DELTA_SECS);
    app.update();
}

fn counted_frame(app: &mut App) {
    Instructions.start();
    frame(app);
    Instructions.end(());
}

/// How many tiles are in each state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tiles {
    unloaded: usize,
    loading: usize,
    loaded: usize,
    active: usize,
}

/// A square terrain and the camera its tiles stream around, with the engine's
/// default reach of 1 km.
struct Landscape {
    app: App,
    terrain: Entity,
    camera: Entity,
    _tile: Handle<TerrainTileData>,
}

impl Landscape {
    /// `side` by `side` tiles around a camera at `position`, streamed in.
    fn new(side: u32, position: Vec3) -> Self {
        let mut app = game();
        let tile = load_tile(&mut app);
        app.add_plugin(TerrainPlugin3D);
        let cells = (0..side * side).map(|index| ([index % side, index / side], tile.id()));
        let data = new_terrain_data(TerrainDataFields {
            grid_size: UVec2::splat(side),
            tile_world_size: TILE_SIZE,
            height_range: HEIGHT_RANGE,
            heightmap_resolution: RESOLUTION,
            splatmap_resolution: RESOLUTION,
            layers: Vec::new(),
            heightmap_format: FORMAT,
            collision_resolution: 0,
            friction: 0.5,
            restitution: 0.0,
            collision_filter: Default::default(),
            tiles: BTreeMap::from_iter(cells),
        });
        let terrain = app.world.spawn();
        app.world
            .insert(terrain, Terrain3D::default().with_terrain_data_handle(ready(data)));
        app.world.insert(terrain, Transform3D::identity());
        app.world.insert(terrain, Transform3D::identity().to_world());
        let camera = app.world.spawn();
        app.world.insert(camera, TerrainStreamingSource::default());
        let mut landscape = Self {
            app,
            terrain,
            camera,
            _tile: tile,
        };
        landscape.look_from(position);
        // The scene need not wait for the four loads at a time of a game.
        landscape.configure(|config| config.max_concurrent_loads = u32::MAX);
        landscape.settle(frame);
        landscape.configure(|config| *config = StreamingConfig::default());
        landscape
    }

    fn look_from(&mut self, position: Vec3) {
        let transform = Transform3D::identity().with_local_position(position.to_script());
        self.app.world.insert(self.camera, transform);
        self.app.world.insert(self.camera, transform.to_world());
    }

    fn configure(&mut self, change: impl FnOnce(&mut StreamingConfig)) {
        let terrain = self.app.world.get_component_mut::<Terrain3D>(self.terrain);
        let mut terrain = terrain.expect("the terrain");
        let mut config = terrain.streaming_config();
        change(&mut config);
        terrain.set_streaming_config(config).unwrap();
    }

    fn tiles(&self) -> Vec<TerrainTile> {
        let children = self.app.world.get_component::<Children>(self.terrain);
        children
            .iter()
            .flat_map(|children| children.0.iter())
            .map(|&tile| {
                let tile = self.app.world.get_component::<TerrainTile>(tile);
                TerrainTile::clone(&tile.expect("every child is a tile"))
            })
            .collect()
    }

    fn count(&self) -> Tiles {
        let mut count = Tiles::default();
        for tile in self.tiles() {
            *match tile.state {
                TileState::Unloaded => &mut count.unloaded,
                TileState::Loading => &mut count.loading,
                TileState::Loaded => &mut count.loaded,
                TileState::Active => &mut count.active,
            } += 1;
        }
        count
    }

    /// Run `frame` until everything in reach is active and nothing changes.
    /// Returns the frames it took.
    fn settle(&mut self, mut frame: impl FnMut(&mut App)) -> u64 {
        let mut last = Tiles::default();
        for ran in 1..=SETTLE_LIMIT {
            frame(&mut self.app);
            let now = self.count();
            if now == last && now.active > 0 && now.loading + now.loaded == 0 {
                return ran;
            }
            last = now;
        }
        panic!("the terrain did not settle: {last:?}");
    }
}

/// Hills with everything a stored tile holds: the heights and their smaller
/// copies, the normals, one map of layer weights and no holes.
fn tile_content() -> TerrainTileData {
    let texels = (RESOLUTION * RESOLUTION) as usize;
    let heights = (0..RESOLUTION * RESOLUTION).flat_map(|index| {
        let position = Vec2::new((index % RESOLUTION) as f32, (index / RESOLUTION) as f32) / RESOLUTION as f32;
        let height = 0.5 + 0.25 * (position.x * 9.0).sin() + 0.25 * (position.y * 7.0).cos();
        ((height * f32::from(u16::MAX)) as u16).to_le_bytes()
    });
    let mut tile = new_terrain_tile_data(TerrainTileDataFields {
        coord: UVec2::ZERO,
        heightmap: heights.collect(),
        heightmap_mips: Vec::new(),
        splatmaps: vec![vec![64; texels * 4]],
        hole_mask: HoleMask::new(RESOLUTION),
        detail_density: vec![0; texels],
        normal_map: Vec::new(),
    });
    rebuild_derived_tile_data(&mut tile, FORMAT, HEIGHT_RANGE, TILE_SIZE).expect("a valid tile");
    tile
}

fn middle(side: u32) -> Vec3 {
    Vec3::new(1.0, 0.0, 1.0) * (side as f32 * TILE_SIZE / 2.0)
}

/// Count a frame in which the camera stands still and every tile in its reach
/// is there.
fn count_still(b: &mut Bencher<'_, Instructions>, side: u32) {
    let mut landscape = Landscape::new(side, middle(side));
    let tiles = landscape.count();
    assert_eq!(tiles.active + tiles.unloaded, (side * side) as usize);
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            counted_frame(&mut landscape.app);
        }
        assert_eq!(landscape.count(), tiles, "a still camera changes no tile");
        Duration::ZERO
    });
}

/// Count a frame in which the camera stands still in reach of three times the
/// tiles the terrain's memory budget holds.
fn count_over_budget(b: &mut Bencher<'_, Instructions>) {
    let mut landscape = Landscape::new(32, middle(32));
    let in_reach = landscape.count().active;
    let per_tile = acacia_terrain::streaming::estimated_tile_memory_bytes(RESOLUTION, FORMAT, 1);
    let budget_mb = (in_reach as u64 * per_tile / 3) >> 20;
    landscape.configure(|config| config.memory_budget_mb = budget_mb as u32);
    let held = (budget_mb << 20) / per_tile;
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            frame(&mut landscape.app);
            counted_frame(&mut landscape.app);
            let tiles = landscape.count();
            assert_eq!(tiles.active as u64, held, "the budget must bind");
            assert_eq!(tiles.active + tiles.loaded, in_reach);
        }
        Duration::ZERO
    });
}

/// Count [`MOVING_FRAMES`] of a camera that flies across four tiles, so tiles
/// at the edge of its reach load ahead of it and unload behind it.
fn count_moving(b: &mut Bencher<'_, Instructions>) {
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let mut position = middle(32);
            let mut landscape = Landscape::new(32, position);
            let active = |landscape: &Landscape| -> Vec<UVec2> {
                let tiles = landscape.tiles().into_iter();
                tiles
                    .filter(|tile| tile.state == TileState::Active)
                    .map(|tile| tile.coord)
                    .collect()
            };
            // The first tiles leave the hysteresis margin after a tile's width.
            let before = active(&landscape);
            for _ in 0..MOVING_FRAMES {
                position.x += STEP;
                landscape.look_from(position);
                counted_frame(&mut landscape.app);
            }
            let after = active(&landscape);
            let gone = before.iter().filter(|tile| !after.contains(tile)).count();
            let new = after.iter().filter(|tile| !before.contains(tile)).count();
            assert!(gone >= 16 && new >= 16, "{gone} tiles unloaded and {new} loaded");
        }
        Duration::ZERO
    });
}

/// Count every frame from a jump to a far corner of the terrain, which unloads
/// all the camera reached before, until all it reaches now is there.
fn count_streaming_in(b: &mut Bencher<'_, Instructions>) {
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let corner = TILE_SIZE * 4.0;
            let far = TILE_SIZE * 32.0 - corner;
            let mut landscape = Landscape::new(32, Vec3::new(corner, 0.0, corner));
            let before = landscape.count();
            landscape.look_from(Vec3::new(far, 0.0, far));
            let frames = landscape.settle(counted_frame);
            assert_eq!(landscape.count(), before, "both corners reach the same number of tiles");
            assert!(
                frames as usize > before.active / 4,
                "{} tiles in {frames} frames is more than four at a time",
                before.active
            );
            let first = landscape.tiles().into_iter().find(|tile| tile.coord == UVec2::ZERO);
            assert_eq!(first.expect("the first tile").state, TileState::Unloaded);
        }
        Duration::ZERO
    });
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    criterion_case!(c, "terrain-frame.still.64-tiles", |b| count_still(b, 8));
    criterion_case!(c, "terrain-frame.still.1024-tiles", |b| count_still(b, 32));
    criterion_case!(c, "terrain-frame.still.4096-tiles", |b| count_still(b, 64));
    criterion_case!(c, "terrain-frame.still-over-budget.1024-tiles", count_over_budget);
    criterion_case!(c, "terrain-frame.moving.1024-tiles", count_moving);
    criterion_case!(c, "terrain-frame.stream-in.1024-tiles", count_streaming_in);
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
