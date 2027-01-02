//! CPU instructions of tilemap collider generation, for square cells and for
//! hexagonal ones in maps of the same size and content.

use acacia_core::engine::ToScript;
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use std::hint::black_box;
use std::sync::OnceLock;

use acacia_benchmark_support::criterion_parameterized_cases_with_setup;
use acacia_core::{AssetId, BodyType, Entity, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::transform2d::Transform2D;
use acacia_ecs::{Active, World};
use acacia_loader::Handle;
use acacia_physics2d::{Collider2D, Rigidbody2D};
use acacia_render2d::TextureAtlas;
use acacia_tilemap::{
    TileCell2D, TileCollision2D, TileData2D, TileDef2D, Tilemap2D, TilemapColliderChild, TilemapColliderState,
    TilemapProjection, Tileset2D, generate_tilemap_2d_colliders_system,
};
use criterion::{BatchSize, BenchmarkGroup, Criterion, Throughput, criterion_main};
use glam::{IVec2, UVec2};

static SAMPLE_SEED: OnceLock<u64> = OnceLock::new();

fn sample_seed() -> u64 {
    *SAMPLE_SEED.get().expect("benchmark sample seed is initialized")
}

const SQUARE: TilemapProjection = TilemapProjection::Orthogonal;
const HEX: TilemapProjection = TilemapProjection::Hexagonal;

struct Fixture {
    world: World,
    tilemap: Entity,
    replacement: TileData2D,
}

fn full_tile() -> TileDef2D {
    TileDef2D {
        sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        anchor: None,
        collision: Some(TileCollision2D::Full),
        navigation: None,
        occluder: None,
        properties: Default::default(),
        animation: Vec::new(),
        auto_tile: None,
        scene: None,
        draw: true,
    }
}

fn no_collision_tile() -> TileDef2D {
    TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)))
}

fn loaded_tileset() -> Handle<Tileset2D> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_tilemap::engine::tilemap2d::new_tileset_2d(
            Handle::<TextureAtlas>::new(AssetId::new()),
            UVec2::splat(16),
            vec![full_tile(), no_collision_tile()],
        ),
    );
    handle
}

fn fixture(side: u32, projection: TilemapProjection) -> Fixture {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<TilemapColliderState>("TilemapColliderState");
    world.register_component::<TilemapColliderChild>("TilemapColliderChild");

    let bounds = RectInt::new(Vector2Int::ZERO, UVec2::splat(side).as_ivec2().to_script());
    let cells = (side as usize).saturating_mul(side as usize);
    let sample_offset = sample_seed() as usize;
    let mut initial = vec![TileCell2D::new(0); cells];
    for tile in initial.iter_mut().skip(sample_offset % 251).step_by(251) {
        *tile = TileCell2D::new(1);
    }
    let mut tilemap = Tilemap2D::default()
        .with_tileset_handle(loaded_tileset())
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(TileData2D::new(bounds, initial).expect("benchmark tile count matches its dimensions"));
    if projection == HEX {
        tilemap = tilemap.with_projection(HEX).with_hex_side_length(8);
    }
    let entity = world.spawn();
    world.add_component(entity, tilemap);
    world.add_component(entity, Rigidbody2D::default().with_body_type(BodyType::Static));

    let mut replacement = vec![TileCell2D::new(0); cells];
    for tile in replacement.iter_mut().skip(sample_offset % 17).step_by(17) {
        *tile = TileCell2D::new(1);
    }

    Fixture {
        world,
        tilemap: entity,
        replacement: TileData2D::new(bounds, replacement).expect("replacement tile count matches the bounds"),
    }
}

fn generated_revision(fixture: &Fixture) -> u64 {
    fixture
        .world
        .get_component::<TilemapColliderState>(fixture.tilemap)
        .expect("collider generation records state")
        .tilemap_revision()
}

/// Hexagons do not merge as squares do: each solid cell of the map has a
/// collider of its own.
fn assert_hex_colliders(side: u32) {
    let mut fixture = fixture(side, HEX);
    generate_tilemap_2d_colliders_system(&mut fixture.world);
    let mut colliders = 0;
    fixture.world.query_each::<&TilemapColliderChild, Active, ()>(|child| {
        colliders += usize::from(child.tilemap == fixture.tilemap);
    });
    let tilemap = fixture
        .world
        .get_component::<Tilemap2D>(fixture.tilemap)
        .expect("fixture retains its tilemap");
    let solid = tilemap
        .tiles()
        .iter()
        .filter(|cell| **cell == TileCell2D::new(0))
        .count();
    assert_eq!(colliders, solid);
}

fn bench_initial_generation(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let mut group = c.benchmark_group("tilemap_collider/initial_generation");
    criterion_parameterized_cases_with_setup!(
        group,
        [
            ("tilemap.collider.initial.32", (32_u32, SQUARE)),
            ("tilemap.collider.initial.128", (128_u32, SQUARE)),
            ("tilemap.collider.initial.512", (512_u32, SQUARE)),
            ("tilemap.collider.initial.hex.32", (32_u32, HEX)),
            ("tilemap.collider.initial.hex.128", (128_u32, HEX)),
        ],
        |case_group: &mut BenchmarkGroup<'_, acacia_benchmark_support::Instructions>, &(side, _)| {
            case_group.throughput(Throughput::Elements(u64::from(side) * u64::from(side)));
        },
        |b, &(side, projection)| {
            if projection == HEX {
                assert_hex_colliders(side);
            }
            b.iter_batched(
                || fixture(side, projection),
                |mut fixture| {
                    generate_tilemap_2d_colliders_system(&mut fixture.world);
                    black_box(generated_revision(&fixture));
                },
                BatchSize::SmallInput,
            );
        },
    );
    group.finish();
}

fn bench_unchanged_tick(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let mut group = c.benchmark_group("tilemap_collider/unchanged_tick");
    criterion_parameterized_cases_with_setup!(
        group,
        [
            ("tilemap.collider.unchanged.32", (32_u32, SQUARE)),
            ("tilemap.collider.unchanged.128", (128_u32, SQUARE)),
            ("tilemap.collider.unchanged.512", (512_u32, SQUARE)),
            ("tilemap.collider.unchanged.hex.128", (128_u32, HEX)),
        ],
        |case_group: &mut BenchmarkGroup<'_, acacia_benchmark_support::Instructions>, &(side, _)| {
            case_group.throughput(Throughput::Elements(u64::from(side) * u64::from(side)));
        },
        |b, &(side, projection)| {
            let mut fixture = fixture(side, projection);
            generate_tilemap_2d_colliders_system(&mut fixture.world);
            b.iter(|| {
                generate_tilemap_2d_colliders_system(&mut fixture.world);
                black_box(generated_revision(&fixture));
            });
        },
    );
    group.finish();
}

fn bench_single_cell_edit(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let mut group = c.benchmark_group("tilemap_collider/single_cell_edit");
    criterion_parameterized_cases_with_setup!(
        group,
        [
            ("tilemap.collider.single-cell.32", (32_u32, SQUARE)),
            ("tilemap.collider.single-cell.128", (128_u32, SQUARE)),
            ("tilemap.collider.single-cell.512", (512_u32, SQUARE)),
            ("tilemap.collider.single-cell.hex.32", (32_u32, HEX)),
            ("tilemap.collider.single-cell.hex.128", (128_u32, HEX)),
        ],
        |case_group: &mut BenchmarkGroup<'_, acacia_benchmark_support::Instructions>, _map| {
            case_group.throughput(Throughput::Elements(1));
        },
        |b, &(side, projection)| {
            b.iter_batched(
                || {
                    let mut fixture = fixture(side, projection);
                    generate_tilemap_2d_colliders_system(&mut fixture.world);
                    fixture
                },
                |mut fixture| {
                    let mut tilemap = fixture
                        .world
                        .get_component_mut::<Tilemap2D>(fixture.tilemap)
                        .expect("fixture retains its tilemap");
                    tilemap
                        .set_tile(IVec2::splat((side / 2) as i32).to_script(), TileCell2D::new(1))
                        .expect("benchmark edit stays in bounds");
                    generate_tilemap_2d_colliders_system(&mut fixture.world);
                    black_box(generated_revision(&fixture));
                },
                BatchSize::SmallInput,
            );
        },
    );
    group.finish();
}

fn bench_bulk_tile_data(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let mut group = c.benchmark_group("tilemap_collider/bulk_tile_data");
    criterion_parameterized_cases_with_setup!(
        group,
        [
            ("tilemap.collider.bulk-data.32", (32_u32, SQUARE)),
            ("tilemap.collider.bulk-data.128", (128_u32, SQUARE)),
            ("tilemap.collider.bulk-data.512", (512_u32, SQUARE)),
            ("tilemap.collider.bulk-data.hex.32", (32_u32, HEX)),
            ("tilemap.collider.bulk-data.hex.128", (128_u32, HEX)),
        ],
        |case_group: &mut BenchmarkGroup<'_, acacia_benchmark_support::Instructions>, &(side, _)| {
            case_group.throughput(Throughput::Elements(u64::from(side) * u64::from(side)));
        },
        |b, &(side, projection)| {
            b.iter_batched(
                || {
                    let mut fixture = fixture(side, projection);
                    generate_tilemap_2d_colliders_system(&mut fixture.world);
                    fixture
                },
                |mut fixture| {
                    let mut tilemap = fixture
                        .world
                        .get_component_mut::<Tilemap2D>(fixture.tilemap)
                        .expect("fixture retains its tilemap");
                    acacia_tilemap::engine::tilemap2d::tilemap_2d_apply_tile_data(&mut tilemap, &fixture.replacement);
                    generate_tilemap_2d_colliders_system(&mut fixture.world);
                    black_box(generated_revision(&fixture));
                },
                BatchSize::SmallInput,
            );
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
    bench_initial_generation(c);
    bench_unchanged_tick(c);
    bench_single_cell_edit(c);
    bench_bulk_tile_data(c);
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
