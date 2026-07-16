use std::hint::black_box;

use acacia_core::{AssetId, Entity};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::transform2d::LocalTransform2D;
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_physics2d::{BodyType, Collider2D, Rigidbody2D};
use acacia_render2d::{Rect2, TextureAtlas};
use acacia_tilemap::{
    generate_tilemap_colliders_system, TileCollision, TileData, TileDef, Tilemap,
    TilemapColliderChild, TilemapColliderState, Tileset,
};
use criterion::{criterion_group, criterion_main, BatchSize, BenchmarkId, Criterion, Throughput};
use glam::{UVec2, Vec2};

struct Fixture {
    world: World,
    tilemap: Entity,
    replacement: TileData,
}

fn full_tile() -> TileDef {
    TileDef {
        sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
        anchor: None,
        collision: Some(TileCollision::Full),
        properties: Default::default(),
    }
}

fn no_collision_tile() -> TileDef {
    TileDef::from_rect(Rect2::new(Vec2::ZERO, Vec2::splat(16.0)))
}

fn loaded_tileset() -> Handle<Tileset> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(Tileset {
        atlas: Handle::<TextureAtlas>::new(AssetId::new()),
        tile_size: UVec2::splat(16),
        tiles: vec![full_tile(), no_collision_tile()],
    });
    handle
}

fn fixture(side: u32) -> Fixture {
    let mut world = World::new();
    world.register_component::<Tilemap>("Tilemap");
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<TilemapColliderState>("TilemapColliderState");
    world.register_component::<TilemapColliderChild>("TilemapColliderChild");

    let size = UVec2::splat(side);
    let cells = (side as usize).saturating_mul(side as usize);
    let tilemap = Tilemap::with_tiles(
        loaded_tileset(),
        Handle::new(AssetId::new()),
        size,
        0,
        0,
        vec![Some(0); cells],
    )
    .expect("benchmark tile count matches its dimensions");
    let entity = world.spawn();
    world.add_component(entity, tilemap);
    world.add_component(
        entity,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );

    let mut replacement = vec![Some(0); cells];
    for tile in replacement.iter_mut().step_by(17) {
        *tile = Some(1);
    }

    Fixture {
        world,
        tilemap: entity,
        replacement: TileData { tiles: replacement },
    }
}

fn generated_revision(fixture: &Fixture) -> u64 {
    fixture
        .world
        .get_component::<TilemapColliderState>(fixture.tilemap)
        .expect("collider generation records state")
        .tilemap_revision()
}

fn bench_initial_generation(c: &mut Criterion) {
    let mut group = c.benchmark_group("tilemap_collider/initial_generation");
    for side in [32_u32, 128, 512] {
        group.throughput(Throughput::Elements(u64::from(side) * u64::from(side)));
        group.bench_with_input(BenchmarkId::from_parameter(side), &side, |b, &side| {
            b.iter_batched(
                || fixture(side),
                |mut fixture| {
                    generate_tilemap_colliders_system(&mut fixture.world);
                    black_box(generated_revision(&fixture));
                },
                BatchSize::SmallInput,
            );
        });
    }
    group.finish();
}

fn bench_unchanged_tick(c: &mut Criterion) {
    let mut group = c.benchmark_group("tilemap_collider/unchanged_tick");
    for side in [32_u32, 128, 512] {
        let mut fixture = fixture(side);
        generate_tilemap_colliders_system(&mut fixture.world);
        group.throughput(Throughput::Elements(u64::from(side) * u64::from(side)));
        group.bench_with_input(BenchmarkId::from_parameter(side), &side, |b, _| {
            b.iter(|| {
                generate_tilemap_colliders_system(&mut fixture.world);
                black_box(generated_revision(&fixture));
            });
        });
    }
    group.finish();
}

fn bench_single_cell_edit(c: &mut Criterion) {
    let mut group = c.benchmark_group("tilemap_collider/single_cell_edit");
    for side in [32_u32, 128, 512] {
        group.throughput(Throughput::Elements(1));
        group.bench_with_input(BenchmarkId::from_parameter(side), &side, |b, &side| {
            b.iter_batched(
                || {
                    let mut fixture = fixture(side);
                    generate_tilemap_colliders_system(&mut fixture.world);
                    fixture
                },
                |mut fixture| {
                    let tilemap = fixture
                        .world
                        .get_component_mut::<Tilemap>(fixture.tilemap)
                        .expect("fixture retains its tilemap");
                    tilemap
                        .set_tile(side / 2, side / 2, Some(1))
                        .expect("benchmark edit stays in bounds");
                    generate_tilemap_colliders_system(&mut fixture.world);
                    black_box(generated_revision(&fixture));
                },
                BatchSize::SmallInput,
            );
        });
    }
    group.finish();
}

fn bench_bulk_tile_data(c: &mut Criterion) {
    let mut group = c.benchmark_group("tilemap_collider/bulk_tile_data");
    for side in [32_u32, 128, 512] {
        group.throughput(Throughput::Elements(u64::from(side) * u64::from(side)));
        group.bench_with_input(BenchmarkId::from_parameter(side), &side, |b, &side| {
            b.iter_batched(
                || {
                    let mut fixture = fixture(side);
                    generate_tilemap_colliders_system(&mut fixture.world);
                    fixture
                },
                |mut fixture| {
                    let tilemap = fixture
                        .world
                        .get_component_mut::<Tilemap>(fixture.tilemap)
                        .expect("fixture retains its tilemap");
                    tilemap
                        .apply_tile_data(&fixture.replacement)
                        .expect("replacement keeps the same dimensions");
                    generate_tilemap_colliders_system(&mut fixture.world);
                    black_box(generated_revision(&fixture));
                },
                BatchSize::SmallInput,
            );
        });
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_initial_generation,
    bench_unchanged_tick,
    bench_single_cell_edit,
    bench_bulk_tile_data,
);
criterion_main!(benches);
