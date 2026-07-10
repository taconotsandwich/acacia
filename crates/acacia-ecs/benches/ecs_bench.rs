use criterion::{criterion_group, criterion_main, Criterion};

use acacia_ecs::component::Component;
use acacia_ecs::world::World;

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
struct Position {
    x: f32,
    y: f32,
    z: f32,
}

impl Component for Position {
    fn name() -> &'static str {
        "Position"
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
struct Velocity {
    x: f32,
    y: f32,
    z: f32,
}

impl Component for Velocity {
    fn name() -> &'static str {
        "Velocity"
    }
}

fn bench_archetype_iteration(c: &mut Criterion) {
    let mut world = World::new();
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");

    for i in 0..10_000u32 {
        let e = world.spawn();
        world.insert(
            e,
            Position {
                x: i as f32,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(
            e,
            Velocity {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
    }

    c.bench_function("iterate_10k_entities_position_velocity", |b| {
        b.iter(|| {
            world.query_each::<(&Position, &Velocity), ()>(|(pos, vel)| {
                std::hint::black_box((pos, vel));
            });
        });
    });
}

criterion_group!(benches, bench_archetype_iteration);
criterion_main!(benches);
