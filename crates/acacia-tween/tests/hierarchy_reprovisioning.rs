#![cfg(feature = "dimension-3d")]

#[path = "support/outcomes.rs"]
mod outcomes;
use acacia_benchmark_support::{
    ThreadCountingAllocator, counting_alloc::measure_memory_operations,
};
use acacia_ecs::{World, hierarchy::Parent, transform3d::LocalTransform3D};
use acacia_tween::*;
use glam::Vec3;
use outcomes::reported_outcome;

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

fn entity(world: &mut World, x: f32) -> acacia_core::Entity {
    let entity = world.spawn();
    world.add_component(
        entity,
        LocalTransform3D {
            position: Vec3::X * x,
            ..Default::default()
        },
    );
    entity
}

fn advance(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn deeper_reparenting_reprovisions_once_and_observes_in_place_hierarchy_changes() {
    for depth in [8, 64, 256] {
        let mut world = World::new();
        world.register_component::<Parent>("Parent");
        world.register_component::<LocalTransform3D>("Transform");
        let shallow = entity(&mut world, 1.);
        let mut deep = entity(&mut world, 1.);
        for _ in 1..depth {
            let next = entity(&mut world, 1.);
            world.add_component(next, Parent(deep));
            deep = next;
        }
        let child = entity(&mut world, 0.);
        world.add_component(child, Parent(shallow));
        let handle = TweenClip::to(
            TweenTarget::world_position_3d(child).unwrap(),
            Vec3::X * 101.,
            100.,
            Default::default(),
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
        advance(&mut world, 0.);
        let warm = measure_memory_operations(|| advance(&mut world, 1.));
        assert_eq!(warm.allocations, 0);
        let epoch = world.structural_epoch();
        world.get_component_mut::<Parent>(child).unwrap().0 = deep;
        assert_eq!(world.structural_epoch(), epoch);
        let reprovision = measure_memory_operations(|| advance(&mut world, 1.));
        assert!(reprovision.allocated_bytes <= 16_384);
        assert_eq!(
            world
                .get_component::<LocalTransform3D>(child)
                .unwrap()
                .position
                .x,
            3. - depth as f32
        );
        let settled = measure_memory_operations(|| advance(&mut world, 1.));
        assert_eq!(settled.allocations, 0);
        assert_eq!(
            world
                .get_component::<LocalTransform3D>(child)
                .unwrap()
                .position
                .x,
            4. - depth as f32
        );
        world.get_component_mut::<Parent>(child).unwrap().0 = shallow;
        let returned = measure_memory_operations(|| advance(&mut world, 1.));
        assert_eq!(returned.allocations, 0);
        assert_eq!(
            world
                .get_component::<LocalTransform3D>(child)
                .unwrap()
                .position
                .x,
            4.
        );
        world.get_component_mut::<Parent>(child).unwrap().0 = child;
        advance(&mut world, 0.);
        assert_eq!(
            reported_outcome(&mut world, &handle),
            TweenOutcome::BindingInvalidated
        );
    }
}
