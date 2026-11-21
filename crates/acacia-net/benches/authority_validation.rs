#[cfg(not(target_arch = "wasm32"))]
use std::hint::black_box;

#[cfg(not(target_arch = "wasm32"))]
use acacia_ecs::World;
#[cfg(not(target_arch = "wasm32"))]
use acacia_net::authority::{
    Health, NetworkOwner, ValidationBaseline, ValidationStats, ValidatorRegistry, Velocity,
    register_default_validators, run_validation_once,
};
#[cfg(not(target_arch = "wasm32"))]
use acacia_net::core::net::ConnectionId;
#[cfg(not(target_arch = "wasm32"))]
use criterion::{Criterion, criterion_main};
#[cfg(not(target_arch = "wasm32"))]
use glam::Vec3;

#[cfg(not(target_arch = "wasm32"))]
const ENTITY_COUNT: usize = 16_384;
#[cfg(not(target_arch = "wasm32"))]
const CONNECTION_COUNT: u64 = 64;
#[cfg(not(target_arch = "wasm32"))]
const DT: f32 = 1.0 / 60.0;

#[cfg(not(target_arch = "wasm32"))]
fn owned_world(sample_seed: u64) -> World {
    let mut world = World::new();
    world.register_component::<NetworkOwner>("NetworkOwner");
    world.register_component::<Velocity>("Velocity");
    world.register_component::<Health>("Health");
    world.insert_resource({
        let mut registry = ValidatorRegistry::new();
        register_default_validators(&mut registry);
        registry
    });
    world.insert_resource(ValidationBaseline::new());
    world.insert_resource(ValidationStats::default());

    for index in 0..ENTITY_COUNT {
        let entity = world.spawn();
        world.add_component(
            entity,
            NetworkOwner(ConnectionId(
                sample_seed.wrapping_add(index as u64) % CONNECTION_COUNT,
            )),
        );
        world.add_component(entity, Velocity::new(Vec3::new(1.0, 0.0, 0.0)));
        world.add_component(entity, Health::full(100.0));
    }
    world
}

#[cfg(not(target_arch = "wasm32"))]
fn bench_authority_validation(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-core"])
        .expect("core sample must be valid before network benchmarks run");
    let sample_seed = samples.workload_seed("sample-core").unwrap();

    let mut world = owned_world(sample_seed);
    // First pass seeds every per-entity baseline so the measured passes run
    // the steady-state accepted path.
    run_validation_once(&mut world, DT);

    acacia_benchmark_support::criterion_case!(c, "network.authority-validation.16k-owned", |b| {
        b.iter(|| {
            run_validation_once(&mut world, DT);
            black_box(world.resource::<ValidationStats>().passes);
        });
    });
}

#[cfg(not(target_arch = "wasm32"))]
acacia_benchmark_support::instruction_group!(benches, bench_authority_validation);
#[cfg(not(target_arch = "wasm32"))]
criterion_main!(benches);

#[cfg(target_arch = "wasm32")]
fn main() {}
