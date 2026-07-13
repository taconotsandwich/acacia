use std::time::{Duration, Instant};

use acacia_core::Entity;
use acacia_ecs::{
    Children, GlobalTransform2D, GlobalTransform3D, LocalTransform2D, LocalTransform3D, Parent,
    World,
};
use glam::{Quat, Vec2, Vec3};
use smallvec::smallvec;

const NODE_COUNT: usize = 8_192;
const MAX_PROPAGATION_TIME: Duration = Duration::from_secs(2);

#[test]
#[ignore = "8,192-node all-dirty transform hierarchy stress test"]
fn all_dirty_deep_chain_propagates_within_non_quadratic_scale_budget() {
    let elapsed_2d = stress_2d();
    let elapsed_3d = stress_3d();
    eprintln!(
        "all-dirty transform chain: nodes={NODE_COUNT}, 2d={elapsed_2d:?}, 3d={elapsed_3d:?}"
    );

    assert!(
        elapsed_2d < MAX_PROPAGATION_TIME,
        "2D deep-chain propagation took {elapsed_2d:?}"
    );
    assert!(
        elapsed_3d < MAX_PROPAGATION_TIME,
        "3D deep-chain propagation took {elapsed_3d:?}"
    );
}

fn stress_2d() -> Duration {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let entities: Vec<_> = (0..NODE_COUNT)
        .map(|_| {
            world.spawn_bundle((LocalTransform2D {
                position: Vec2::X,
                rotation: 0.0,
                scale: Vec2::ONE,
            },))
        })
        .collect();
    link_chain(&mut world, &entities);
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world.propagate_transforms_2d();

    world.query_each_mut::<&mut LocalTransform2D, ()>(|local| local.position.x += 1.0);
    let started = Instant::now();
    world.propagate_transforms_2d();
    let elapsed = started.elapsed();

    let leaf = entities[NODE_COUNT - 1];
    assert_eq!(
        world
            .get_component::<GlobalTransform2D>(leaf)
            .expect("2D leaf global transform")
            .position
            .x,
        (NODE_COUNT * 2) as f32
    );
    elapsed
}

fn stress_3d() -> Duration {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let entities: Vec<_> = (0..NODE_COUNT)
        .map(|_| {
            world.spawn_bundle((LocalTransform3D {
                position: Vec3::X,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },))
        })
        .collect();
    link_chain(&mut world, &entities);
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.propagate_transforms_3d();

    world.query_each_mut::<&mut LocalTransform3D, ()>(|local| local.position.x += 1.0);
    let started = Instant::now();
    world.propagate_transforms_3d();
    let elapsed = started.elapsed();

    let leaf = entities[NODE_COUNT - 1];
    assert_eq!(
        world
            .get_component::<GlobalTransform3D>(leaf)
            .expect("3D leaf global transform")
            .position
            .x,
        (NODE_COUNT * 2) as f32
    );
    elapsed
}

fn link_chain(world: &mut World, entities: &[Entity]) {
    for pair in entities.windows(2) {
        let parent = pair[0];
        let child = pair[1];
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(smallvec![child]));
    }
}
