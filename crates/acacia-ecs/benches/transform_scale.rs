use acacia_benchmark_support::criterion_case;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector2, Vector3};
use acacia_ecs::{
    Children, IncludeInactive, Parent, Transform2D, Transform3D, World, WorldTransform2D, WorldTransform3D,
};
use criterion::{BatchSize, Criterion, criterion_main};
use glam::{Vec2, Vec3};
use smallvec::smallvec;

const NODE_COUNT: usize = 8_192;

struct Fixture2D {
    world: World,
    leaf: Entity,
}

struct Fixture3D {
    world: World,
    leaf: Entity,
}

fn fixture_2d(sample_offset: f32) -> Fixture2D {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let entities: Vec<_> = (0..NODE_COUNT)
        .map(|_| {
            world.spawn_bundle((
                Transform2D::identity().with_local_position(Vector2::new(1.0 + sample_offset, sample_offset)),
            ))
        })
        .collect();
    link_chain(&mut world, &entities);
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.propagate_transforms_2d();
    world.query_each_mut::<&mut Transform2D, IncludeInactive, ()>(|(_, mut local)| {
        let moved = local.local_position().to_glam() + Vec2::X;
        local.set_local_position(moved.to_script());
    });
    Fixture2D {
        world,
        leaf: entities[NODE_COUNT - 1],
    }
}

fn fixture_3d(sample_offset: f32) -> Fixture3D {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let entities: Vec<_> = (0..NODE_COUNT)
        .map(|_| {
            world.spawn_bundle((Transform3D::identity().with_local_position(Vector3::new(
                1.0 + sample_offset,
                sample_offset,
                sample_offset,
            )),))
        })
        .collect();
    link_chain(&mut world, &entities);
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.propagate_transforms_3d();
    world.query_each_mut::<&mut Transform3D, IncludeInactive, ()>(|(_, mut local)| {
        let moved = local.local_position().to_glam() + Vec3::X;
        local.set_local_position(moved.to_script());
    });
    Fixture3D {
        world,
        leaf: entities[NODE_COUNT - 1],
    }
}

/// Unparented bodies, one in five moved since the last propagation, the
/// shape a physics scene writes back every step.
fn flat_roots_3d(sample_offset: f32) -> Fixture3D {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let entities: Vec<_> = (0..NODE_COUNT)
        .map(|index| {
            world.spawn_bundle((Transform3D::identity().with_local_position(Vector3::new(
                index as f32,
                sample_offset,
                sample_offset,
            )),))
        })
        .collect();
    world.propagate_transforms_3d();
    for entity in entities.iter().step_by(5) {
        let mut local = world
            .get_component_mut::<Transform3D>(*entity)
            .expect("root local transform");
        let position = local.local_position().to_glam() + Vec3::Y;
        local.set_local_position(position.to_script());
    }
    Fixture3D {
        world,
        leaf: entities[NODE_COUNT - 1],
    }
}

/// Bodies under one scene root, as an instantiated scene holds them, one in
/// five moved since the last propagation, and the root itself when
/// `root_moves` is set.
fn scene_root_3d(sample_offset: f32, root_moves: bool) -> Fixture3D {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let root = world.spawn_bundle((Transform3D::identity(),));
    let bodies: Vec<_> = (0..NODE_COUNT)
        .map(|index| {
            world.spawn_bundle((Transform3D::identity().with_local_position(Vector3::new(
                index as f32,
                sample_offset,
                sample_offset,
            )),))
        })
        .collect();
    for body in &bodies {
        world.set_parent(*body, root);
    }
    world.propagate_transforms_3d();
    for entity in bodies.iter().step_by(5) {
        let mut local = world
            .get_component_mut::<Transform3D>(*entity)
            .expect("body local transform");
        let position = local.local_position().to_glam() + Vec3::Y;
        local.set_local_position(position.to_script());
    }
    if root_moves {
        let mut local = world
            .get_component_mut::<Transform3D>(root)
            .expect("root local transform");
        let position = local.local_position().to_glam() + Vec3::X;
        local.set_local_position(position.to_script());
    }
    Fixture3D {
        world,
        leaf: bodies[NODE_COUNT - 1],
    }
}

fn link_chain(world: &mut World, entities: &[Entity]) {
    for pair in entities.windows(2) {
        let parent = pair[0];
        let child = pair[1];
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(smallvec![child]));
    }
}

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-2d-minimal", "sample-3d-minimal"])
        .expect("minimal transform samples must be valid before benchmarks run");
    let offset_2d = (samples.workload_seed("sample-2d-minimal").unwrap() % 31) as f32 / 31.0;
    let offset_3d = (samples.workload_seed("sample-3d-minimal").unwrap() % 31) as f32 / 31.0;
    let mut group = c.benchmark_group("transform_deep_chain_8192");
    group.sample_size(10);
    criterion_case!(group, "transform.deep-chain-8192.2d", |b| {
        b.iter_batched(
            || fixture_2d(offset_2d),
            |mut fixture| {
                fixture.world.propagate_transforms_2d();
                std::hint::black_box(
                    fixture
                        .world
                        .get_component::<WorldTransform2D>(fixture.leaf)
                        .expect("2D leaf global transform")
                        .position(),
                );
            },
            BatchSize::LargeInput,
        );
    });
    criterion_case!(group, "transform.deep-chain-8192.3d", |b| {
        b.iter_batched(
            || fixture_3d(offset_3d),
            |mut fixture| {
                fixture.world.propagate_transforms_3d();
                std::hint::black_box(
                    fixture
                        .world
                        .get_component::<WorldTransform3D>(fixture.leaf)
                        .expect("3D leaf global transform")
                        .position(),
                );
            },
            BatchSize::LargeInput,
        );
    });
    criterion_case!(group, "transform.flat-roots-8192.3d", |b| {
        b.iter_batched(
            || flat_roots_3d(offset_3d),
            |mut fixture| {
                fixture.world.propagate_transforms_3d();
                std::hint::black_box(
                    fixture
                        .world
                        .get_component::<WorldTransform3D>(fixture.leaf)
                        .expect("3D root global transform")
                        .position(),
                );
            },
            BatchSize::LargeInput,
        );
    });
    criterion_case!(group, "transform.scene-root-8192.3d", |b| {
        b.iter_batched(
            || scene_root_3d(offset_3d, false),
            |mut fixture| {
                fixture.world.propagate_transforms_3d();
                std::hint::black_box(
                    fixture
                        .world
                        .get_component::<WorldTransform3D>(fixture.leaf)
                        .expect("3D body global transform")
                        .position(),
                );
            },
            BatchSize::LargeInput,
        );
    });
    criterion_case!(group, "transform.moved-root-8192.3d", |b| {
        b.iter_batched(
            || scene_root_3d(offset_3d, true),
            |mut fixture| {
                fixture.world.propagate_transforms_3d();
                std::hint::black_box(
                    fixture
                        .world
                        .get_component::<WorldTransform3D>(fixture.leaf)
                        .expect("3D body global transform")
                        .position(),
                );
            },
            BatchSize::LargeInput,
        );
    });
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
