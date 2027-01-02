//! CPU instructions of tilemap frame preparation while the camera pans over
//! the map, one frame per iteration, for square cells and for hexagonal ones
//! in maps of the same size and content.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use std::hint::black_box;
use std::sync::OnceLock;

use acacia_app::SortOrder;
use acacia_benchmark_support::criterion_parameterized_cases_with_setup;
use acacia_core::{Asset, AssetId, Entity, Rect, RectInt, Vector2Int};
use acacia_ecs::World;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_loader::Handle;
use acacia_render::ScreenSize;
use acacia_render2d::{Camera2D, PixelsPerUnit};
use acacia_tilemap::{
    TileCell2D, TileData2D, TileDef2D, Tilemap2D, TilemapPreparedFrame, TilemapProjection, prepare_tilemap_frame_system,
};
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
/// A hexagon's flat side in pixels, half its height, so that its rows lie
/// three quarters of a tile apart.
const HEX_SIDE: u32 = TILE / 2;
const SQUARE: TilemapProjection = TilemapProjection::Orthogonal;
const HEX: TilemapProjection = TilemapProjection::Hexagonal;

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
    projection: TilemapProjection,
    frame: u32,
}

impl Fixture {
    /// Move the camera to the next frame's spot of a diagonal sweep that
    /// keeps the view over the map.
    fn pan(&mut self) {
        self.frame += 1;
        let view = Vec2::new(SCREEN.width() as f32, SCREEN.height() as f32);
        // Rows of squares grow up from the origin, rows of hexagons down.
        let (row, up) = if self.projection == HEX {
            ((TILE + HEX_SIDE) / 2, -1.0)
        } else {
            (TILE, 1.0)
        };
        let room = Vec2::new((self.side * TILE) as f32, (self.side * row) as f32) - view;
        let travel = PAN * self.frame as f32;
        let position = (view * 0.5 + Vec2::new(travel.x % room.x, travel.y % room.y)) * Vec2::new(1.0, up);
        let mut global = self
            .world
            .get_component_mut::<WorldTransform2D>(self.camera)
            .expect("fixture retains its camera");
        *global = acacia_ecs::engine::world_transform_2d(position, global.rotation(), global.scale().to_glam());
    }

    fn prepare(&mut self) -> usize {
        prepare_tilemap_frame_system(&mut self.world);
        self.world.resource::<TilemapPreparedFrame>().tilemaps.len()
    }
}

/// `layers` tilemaps of `side` by `side` cells, a fifth of them empty, under
/// a camera that has drawn one frame.
fn fixture(side: u32, layers: u32, projection: TilemapProjection) -> Fixture {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(SCREEN);
    world.insert_resource(PixelsPerUnit::new(1.0));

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
                TileDef2D::from_rect(Rect::from_min_max(
                    min.to_script(),
                    (min + Vec2::splat(TILE as f32)).to_script(),
                ))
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
        let mut tilemap = Tilemap2D::default()
            .with_tileset_handle(tileset.clone())
            .with_tile_data_handle(Handle::new(AssetId::new()))
            .with_cells(
                TileData2D::new(
                    RectInt::new(Vector2Int::ZERO, IVec2::splat(side as i32).to_script()),
                    cells,
                )
                .expect("benchmark tile count matches its dimensions"),
            )
            .with_sort_order(SortOrder::new(layer as i16));
        if projection == HEX {
            tilemap = tilemap.with_projection(HEX).with_hex_side_length(HEX_SIDE);
        }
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
        projection,
        frame: 0,
    };
    fixture.pan();
    assert_eq!(fixture.prepare(), layers as usize, "every layer is in view");
    for tilemap in &fixture.world.resource::<TilemapPreparedFrame>().tilemaps {
        assert_eq!(tilemap.info.projection_kind, projection as u32);
        assert!(tilemap.visible_cell_count() > 120 * 60, "the map fills the view");
    }
    fixture
}

fn bench_panning_camera(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let mut group = c.benchmark_group("tilemap_frame_prep/panning_camera");
    criterion_parameterized_cases_with_setup!(
        group,
        [
            ("tilemap.frame-prep.pan.indie", (256_u32, 1_u32, SQUARE)),
            ("tilemap.frame-prep.pan.aa", (1024_u32, 4_u32, SQUARE)),
            ("tilemap.frame-prep.pan.aaa", (4096_u32, 8_u32, SQUARE)),
            ("tilemap.frame-prep.pan.hex.indie", (256_u32, 1_u32, HEX)),
            ("tilemap.frame-prep.pan.hex.aa", (1024_u32, 4_u32, HEX)),
            ("tilemap.frame-prep.pan.hex.aaa", (4096_u32, 8_u32, HEX)),
        ],
        |case_group: &mut BenchmarkGroup<'_, acacia_benchmark_support::Instructions>, &(_, layers, _)| {
            case_group.throughput(Throughput::Elements(u64::from(layers)));
        },
        |b, &(side, layers, projection)| {
            let mut fixture = fixture(side, layers, projection);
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
