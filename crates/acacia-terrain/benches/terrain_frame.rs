//! Counts what a frame of terrain costs the CPU without a graphics device:
//! streaming the tiles of a 3D terrain around the camera through
//! `TerrainPlugin3D`, and keeping the meshes of 2D shapes through
//! `TerrainPlugin2D`.
//!
//! The tile contents come from the scene, as for a terrain a game generates,
//! so no case waits for a disk.

use std::time::Duration;

use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_core::{Asset, AssetId, Entity, HeightmapFormat, Rect};
use acacia_ecs::hierarchy::Children;
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, Transform3D};
use acacia_loader::{AssetLoaderPlugin, Handle};
use acacia_node::NodePlugin;
use acacia_render2d::{Sprite, engine::TextureAtlasData, engine::texture_atlas_from_data};
use acacia_spline::{Spline2D, SplineData, SplinePoint2D, SplineTangentMode};
use acacia_terrain::engine::terrain2d::new_shape_profile;
use acacia_terrain::engine::terrain3d::{
    TerrainDataFields, TerrainTileDataFields, new_terrain_data, new_terrain_tile_data,
};
use acacia_terrain::terrain2d::{
    ShapeAngleRange, ShapeFill, ShapeMeshCache, ShapePointStyle, Terrain2D, TerrainPlugin2D,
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

const SHAPES: usize = 100;
const SHAPE_POINTS: usize = 32;

fn fill<T: Asset>(handle: &Handle<T>, value: T) {
    assert!(acacia_loader::engine::handle_set_loaded(handle, value));
}

fn ready<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    fill(&handle, value);
    handle
}

fn game() -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);
    app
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
    content: TerrainTileData,
}

impl Landscape {
    /// `side` by `side` tiles around a camera at `position`, streamed in.
    fn new(side: u32, position: Vec3) -> Self {
        let mut app = game();
        app.add_plugin(TerrainPlugin3D);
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
            tile_path_prefix: String::new(),
        });
        let terrain = app.world.spawn();
        app.world.insert(
            terrain,
            Terrain3D::default()
                .with_terrain_data(ready(data))
                .with_grid_size(UVec2::splat(side))
                .with_tile_world_size(TILE_SIZE),
        );
        app.world.insert(terrain, Transform3D::identity());
        app.world.insert(terrain, Transform3D::identity().to_world());
        let camera = app.world.spawn();
        app.world.insert(camera, TerrainStreamingSource::default());
        let mut landscape = Self {
            app,
            terrain,
            camera,
            content: tile_content(),
        };
        landscape.look_from(position);
        // The scene need not wait for the four loads at a time of a game.
        landscape.configure(|config| config.max_concurrent_loads = u32::MAX);
        landscape.settle(frame);
        landscape.configure(|config| *config = StreamingConfig::default());
        landscape
    }

    fn look_from(&mut self, position: Vec3) {
        let transform = Transform3D::identity().with_local_position(position);
        self.app.world.insert(self.camera, transform);
        self.app.world.insert(self.camera, transform.to_world());
    }

    fn configure(&mut self, change: impl FnOnce(&mut StreamingConfig)) {
        let terrain = self.app.world.get_component_mut::<Terrain3D>(self.terrain);
        let mut terrain = terrain.expect("the terrain");
        let mut config = terrain.streaming_config();
        change(&mut config);
        terrain.set_streaming_config(config);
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

    /// Hand every tile that loads its content, as the loader does between two
    /// frames. Returns how many got theirs.
    fn deliver(&self) -> usize {
        let loading = self.tiles().into_iter().filter(|tile| tile.state == TileState::Loading);
        loading
            .filter_map(|tile| {
                let handle = tile.tile_data.expect("a loading tile has a handle");
                handle.get().is_none().then(|| fill(&handle, self.content.clone()))
            })
            .count()
    }

    /// Run `frame` until everything in reach is active and nothing changes.
    /// Returns the frames it took.
    fn settle(&mut self, mut frame: impl FnMut(&mut App)) -> u64 {
        let mut last = Tiles::default();
        for ran in 1..=SETTLE_LIMIT {
            frame(&mut self.app);
            self.deliver();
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
                landscape.deliver();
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

/// Point `index` of a smooth closed shape about 8 units across.
fn shape_point(index: usize, bump: f32) -> SplinePoint2D {
    let angle = index as f32 / SHAPE_POINTS as f32 * std::f32::consts::TAU;
    SplinePoint2D {
        position: Vec2::from_angle(angle) * (4.0 + 0.5 * (angle * 5.0).sin() + bump),
        mode: SplineTangentMode::Auto,
        ..SplinePoint2D::default()
    }
}

/// [`SHAPES`] filled 2D shapes with an edge sprite along their tops.
fn shapes() -> (App, Vec<Entity>) {
    let mut app = game();
    app.add_plugin(TerrainPlugin2D);
    let atlas = ready(texture_atlas_from_data(TextureAtlasData {
        width: 64,
        height: 64,
        ..Default::default()
    }));
    let edge = Sprite::from_atlas(
        atlas,
        Rect::from_min_max(Vec2::ZERO, Vec2::new(64.0, 16.0)),
        Vec2::splat(0.5),
        32.0,
    );
    let profile = ready(new_shape_profile(
        ShapeFill {
            texture: Some(AssetId::new()),
            ..ShapeFill::default()
        },
        vec![ShapeAngleRange {
            start: -60.0,
            end: 60.0,
            order: 0,
            sprites: vec![ready(edge)],
        }],
        Vec::new(),
    ));
    let points = (0..SHAPE_POINTS).map(|index| shape_point(index, 0.0)).collect();
    let spline = Spline2D::default().with_points(points).expect("valid points");
    let mut terrain = Terrain2D::default().with_profile(profile);
    terrain
        .set_spline(
            spline.with_closed(true),
            SplineData::new(vec![ShapePointStyle::default(); SHAPE_POINTS]),
        )
        .expect("a valid shape");
    let entities = (0..SHAPES)
        .map(|_| {
            let entity = app.world.spawn();
            app.world.insert(entity, terrain.clone());
            entity
        })
        .collect();
    frame(&mut app);
    (app, entities)
}

/// Count a frame of shapes whose meshes are built, `edited` of which have a
/// point moved before it.
fn count_shapes(b: &mut Bencher<'_, Instructions>, edited: usize) {
    let (mut app, entities) = shapes();
    let revisions = |app: &App| -> Vec<u64> {
        let meshes = entities
            .iter()
            .map(|&entity| app.world.get_component::<ShapeMeshCache>(entity));
        meshes
            .map(|mesh| {
                let mesh = mesh.expect("every shape has a mesh");
                assert!(mesh.mesh.bounds.max().x > 3.0, "a shape has an extent");
                mesh.revision
            })
            .collect()
    };
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let before = revisions(&app);
            for &entity in &entities[..edited] {
                let mut terrain = app.world.get_component_mut::<Terrain2D>(entity).expect("a shape");
                terrain
                    .set_point(3, shape_point(3, 0.25), ShapePointStyle::default())
                    .expect("a valid point");
            }
            counted_frame(&mut app);
            let rebuilt = before
                .iter()
                .zip(revisions(&app))
                .filter(|(before, now)| *before != now);
            assert_eq!(
                rebuilt.count(),
                edited,
                "a frame builds the meshes of the edited shapes"
            );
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
    criterion_case!(c, "terrain-frame.shapes-still.100", |b| count_shapes(b, 0));
    criterion_case!(c, "terrain-frame.shapes-edited.1-of-100", |b| count_shapes(b, 1));
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
