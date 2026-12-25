//! CPU instructions of tilemap frame preparation while the camera pans over
//! the map, one frame per iteration.

use std::hint::black_box;
use std::sync::OnceLock;

use acacia_app::{SortLayer, SortOrder};
use acacia_benchmark_support::criterion_parameterized_cases_with_setup;
use acacia_core::{Asset, AssetId, Entity, Rect, RectInt};
use acacia_ecs::World;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_loader::Handle;
use acacia_render::ScreenSize;
use acacia_render2d::{Camera2D, PixelsPerUnit};
use acacia_tilemap::{TileCell2D, TileDef2D, Tilemap2D, TilemapPreparedFrame, prepare_tilemap_frame_system};
use criterion::{BenchmarkGroup, Criterion, Throughput, criterion_main};
use glam::{IVec2, UVec2, Vec2};

static SAMPLE_SEED: OnceLock<u64> = OnceLock::new();

fn sample_seed() -> u64 {
    *SAMPLE_SEED.get().expect("benchmark sample seed is initialized")
}

/// Tiles in the tileset.
const TILES: u32 = 64;
/// Tile side in pixels, and in units at one pixel to a unit.
const TILE: u32 = 16;
/// A 1080p view, 120 by 68 cells of each layer.
const SCREEN: ScreenSize = ScreenSize::new(1920, 1080);
/// Camera travel per frame, in units: never a whole number of cells, so
/// the visible range moves most frames.
const PAN: Vec2 = Vec2::new(23.7, 13.3);

fn loaded<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

struct Fixture {
    world: World,
    camera: Entity,
    side: u32,
    frame: u32,
}

impl Fixture {
    /// Move the camera to the next frame's spot of a diagonal sweep that
    /// keeps the view over the map.
    fn pan(&mut self) {
        self.frame += 1;
        let view = Vec2::new(SCREEN.width() as f32, SCREEN.height() as f32);
        let room = Vec2::splat((self.side * TILE) as f32) - view;
        let travel = PAN * self.frame as f32;
        let position = view * 0.5 + Vec2::new(travel.x % room.x, travel.y % room.y);
        let mut global = self
            .world
            .get_component_mut::<WorldTransform2D>(self.camera)
            .expect("fixture retains its camera");
        *global = acacia_ecs::engine::world_transform_2d(position, global.rotation(), global.scale());
    }

    fn prepare(&mut self) -> usize {
        prepare_tilemap_frame_system(&mut self.world);
        self.world.resource::<TilemapPreparedFrame>().tilemaps.len()
    }
}

/// `layers` tilemaps of `side` by `side` cells, a fifth of them empty, under
/// a camera that has drawn one frame.
fn fixture(side: u32, layers: u32) -> Fixture {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(SCREEN);
    world.insert_resource(PixelsPerUnit(1.0));

    let columns = 8;
    let tileset = loaded(acacia_tilemap::engine::tilemap2d::new_tileset_2d(
        loaded(acacia_render2d::engine::texture_atlas_from_data(
            acacia_render2d::engine::TextureAtlasData {
                width: columns * TILE,
                height: TILES / columns * TILE,
                ..Default::default()
            },
        )),
        UVec2::splat(TILE),
        (0..TILES)
            .map(|tile| {
                let min = (UVec2::new(tile % columns, tile / columns) * TILE).as_vec2();
                TileDef2D::from_rect(Rect::from_min_max(min, min + Vec2::splat(TILE as f32)))
            })
            .collect(),
    ));
    let seed = sample_seed() as u32;
    for layer in 0..layers {
        let cells = (0..side * side)
            .map(|cell| {
                let mixed = (cell ^ seed ^ (layer << 28)).wrapping_mul(2_654_435_761) >> 7;
                if mixed.is_multiple_of(5) {
                    TileCell2D::EMPTY
                } else {
                    TileCell2D::new(mixed % TILES)
                }
            })
            .collect();
        let tilemap = Tilemap2D::with_tiles(
            tileset.clone(),
            Handle::new(AssetId::new()),
            RectInt::new(IVec2::ZERO, IVec2::splat(side as i32)),
            SortLayer::new(0),
            SortOrder::new(layer as i16),
            cells,
        )
        .expect("benchmark tile count matches its dimensions");
        let entity = world.spawn();
        world.add_component(entity, tilemap);
        world.add_component(entity, WorldTransform2D::default());
    }
    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, WorldTransform2D::default());

    let mut fixture = Fixture {
        world,
        camera,
        side,
        frame: 0,
    };
    fixture.pan();
    assert_eq!(fixture.prepare(), layers as usize, "every layer is in view");
    fixture
}

fn bench_panning_camera(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let mut group = c.benchmark_group("tilemap_frame_prep/panning_camera");
    criterion_parameterized_cases_with_setup!(
        group,
        [
            ("tilemap.frame-prep.pan.indie", (256_u32, 1_u32)),
            ("tilemap.frame-prep.pan.aa", (1024_u32, 4_u32)),
            ("tilemap.frame-prep.pan.aaa", (4096_u32, 8_u32)),
        ],
        |case_group: &mut BenchmarkGroup<'_, acacia_benchmark_support::Instructions>, &(_, layers)| {
            case_group.throughput(Throughput::Elements(u64::from(layers)));
        },
        |b, &(side, layers)| {
            let mut fixture = fixture(side, layers);
            b.iter(|| {
                fixture.pan();
                black_box(fixture.prepare());
            });
        },
    );
    group.finish();
}

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-2d-minimal"])
        .expect("sample-2d-minimal sample must be valid before tilemap benchmarks run");
    SAMPLE_SEED
        .set(samples.workload_seed("sample-2d-minimal").unwrap())
        .expect("benchmark sample seed is initialized once");
    bench_panning_camera(c);
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
