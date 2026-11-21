use core::alloc::Layout;
use core::mem::ManuallyDrop;

use acacia_benchmark_support::criterion_case;
use acacia_core::{CloneFn, ComponentTypeId, DropFn};
use acacia_ecs::world::World;
use criterion::{BatchSize, Criterion};

use super::helpers::{Blob, Health, Position, Team, Velocity};

fn bench_structural_spawning(
    c: &mut Criterion<acacia_benchmark_support::Instructions>,
    sample_bias: u32,
) {
    let mut group = c.benchmark_group("structural_spawn_10k");
    group.sample_size(20);

    criterion_case!(group, "ecs.structural-spawn.one-transition-bundle", |b| {
        b.iter_batched(
            World::new,
            |mut world| {
                for i in 0..10_000u32 {
                    world.spawn_bundle((
                        Position {
                            x: (i + sample_bias) as f32,
                            y: 0.0,
                            z: 0.0,
                        },
                        Velocity {
                            x: 1.0 + sample_bias as f32,
                            y: 0.0,
                            z: 0.0,
                        },
                        Health(i + sample_bias),
                        Team((i + sample_bias) % 4),
                    ));
                }
                std::hint::black_box(world)
            },
            BatchSize::LargeInput,
        );
    });

    criterion_case!(group, "ecs.structural-spawn.sequential-components", |b| {
        b.iter_batched(
            World::new,
            |mut world| {
                for i in 0..10_000u32 {
                    let entity = world.spawn();
                    world.insert(
                        entity,
                        Position {
                            x: (i + sample_bias) as f32,
                            y: 0.0,
                            z: 0.0,
                        },
                    );
                    world.insert(
                        entity,
                        Velocity {
                            x: 1.0 + sample_bias as f32,
                            y: 0.0,
                            z: 0.0,
                        },
                    );
                    world.insert(entity, Health(i + sample_bias));
                    world.insert(entity, Team((i + sample_bias) % 4));
                }
                std::hint::black_box(world)
            },
            BatchSize::LargeInput,
        );
    });
    group.finish();
}

fn bench_dynamic_component(
    c: &mut Criterion<acacia_benchmark_support::Instructions>,
    sample_bias: u32,
) {
    let mut group = c.benchmark_group("dynamic_component_10k");
    group.sample_size(20);
    let layout = Layout::from_size_align(32, 8).unwrap();

    let insert_id = ComponentTypeId::next_dynamic();
    criterion_case!(group, "ecs.dynamic-component.insert-10k", |b| {
        b.iter_batched(
            || {
                let mut world = World::new();
                world.register_component::<Position>("Position");
                world.component_registry_mut().register_by_id(
                    insert_id,
                    layout,
                    None,
                    None,
                    "DynamicBlob",
                );
                let mut entities = Vec::with_capacity(10_000);
                for index in 0..10_000u32 {
                    let entity = world.spawn();
                    world.insert(
                        entity,
                        Position {
                            x: (index + sample_bias) as f32,
                            y: 0.0,
                            z: 0.0,
                        },
                    );
                    entities.push(entity);
                }
                (world, entities)
            },
            |(mut world, entities)| {
                for (index, entity) in entities.into_iter().enumerate() {
                    let byte = (u32::try_from(index).unwrap() + sample_bias) as u8;
                    let blob = Blob([byte; 32]);
                    world
                        .add_component_by_id(entity, insert_id, &blob.0)
                        .unwrap();
                }
                std::hint::black_box(world)
            },
            BatchSize::LargeInput,
        );
    });

    let read_id = ComponentTypeId::next_dynamic();
    let mut read_world = World::new();
    read_world.register_component::<Position>("Position");
    read_world
        .component_registry_mut()
        .register_by_id(read_id, layout, None, None, "DynamicBlob");
    let mut read_entities = Vec::with_capacity(10_000);
    for index in 0..10_000u32 {
        let entity = read_world.spawn();
        read_world.insert(
            entity,
            Position {
                x: (index + sample_bias) as f32,
                y: 0.0,
                z: 0.0,
            },
        );
        let blob = Blob([(index + sample_bias) as u8; 32]);
        read_world
            .add_component_by_id(entity, read_id, &blob.0)
            .unwrap();
        read_entities.push(entity);
    }
    criterion_case!(group, "ecs.dynamic-component.read-10k", |b| {
        b.iter(|| {
            let mut sum = 0u64;
            for &entity in &read_entities {
                let mut buf = [0u8; 32];
                let bytes = read_world
                    .get_component_bytes_by_id(entity, read_id)
                    .expect("dynamic component");
                buf.copy_from_slice(&bytes);
                sum += u64::from(buf[0]);
            }
            std::hint::black_box(sum)
        });
    });

    let despawn_id = ComponentTypeId::next_dynamic();
    criterion_case!(group, "ecs.dynamic-component.despawn-10k", |b| {
        b.iter_batched(
            || {
                let mut world = World::new();
                world.register_component::<Position>("Position");
                world.component_registry_mut().register_by_id(
                    despawn_id,
                    layout,
                    Some(DropFn::new(layout, |bytes| {
                        std::hint::black_box(bytes);
                    })),
                    None,
                    "DynamicBlob",
                );
                let mut entities = Vec::with_capacity(10_000);
                for index in 0..10_000u32 {
                    let entity = world.spawn();
                    world.insert(
                        entity,
                        Position {
                            x: (index + sample_bias) as f32,
                            y: 0.0,
                            z: 0.0,
                        },
                    );
                    let blob = ManuallyDrop::new(Blob([(index + sample_bias) as u8; 32]));
                    world
                        .add_component_by_id(entity, despawn_id, &blob.0)
                        .unwrap();
                    entities.push(entity);
                }
                (world, entities)
            },
            |(mut world, entities)| {
                for entity in entities {
                    world.despawn(entity);
                }
                std::hint::black_box(world)
            },
            BatchSize::LargeInput,
        );
    });

    let snapshot_id = ComponentTypeId::next_dynamic();
    let mut snapshot_world = World::new();
    snapshot_world.register_clonable_component::<Position>("Position");
    let clone_fn = Some(CloneFn::new(layout, |source, destination| {
        destination.copy_from_slice(source);
    }));
    snapshot_world.component_registry_mut().register_by_id(
        snapshot_id,
        layout,
        None,
        clone_fn,
        "DynamicBlob",
    );
    for index in 0..10_000u32 {
        let entity = snapshot_world.spawn();
        snapshot_world.insert(
            entity,
            Position {
                x: (index + sample_bias) as f32,
                y: 0.0,
                z: 0.0,
            },
        );
        let blob = Blob([(index + sample_bias) as u8; 32]);
        snapshot_world
            .add_component_by_id(entity, snapshot_id, &blob.0)
            .unwrap();
    }
    criterion_case!(group, "ecs.dynamic-component.snapshot-10k", |b| {
        b.iter(|| std::hint::black_box(snapshot_world.snapshot()));
    });

    group.finish();
}

pub(crate) fn run(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    bench_structural_spawning(c, sample_bias);
    bench_dynamic_component(c, sample_bias);
}
