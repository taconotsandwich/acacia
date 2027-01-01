#![cfg(feature = "dimension-3d")]

#[path = "support/outcomes.rs"]
mod outcomes;
use acacia_benchmark_support::{ThreadCountingAllocator, counting_alloc::measure_memory_operations};
use acacia_core::Vector3;
use acacia_ecs::{World, hierarchy::Parent, transform3d::Transform3D};
use acacia_tween::*;
use outcomes::reported_outcome;

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

fn entity(world: &mut World, x: f32) -> acacia_core::Entity {
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity().with_local_position(Vector3::UNIT_X * x));
    entity
}

fn advance(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn deeper_reparenting_reprovisions_once_and_observes_in_place_hierarchy_changes() {
    for depth in [8, 64, 256] {
        let mut world = World::new();
        world.register_component::<Parent>("Parent");
        world.register_component::<Transform3D>("Transform");
        let shallow = entity(&mut world, 1.);
        let mut deep = entity(&mut world, 1.);
        for _ in 1..depth {
            let next = entity(&mut world, 1.);
            world.add_component(next, Parent(deep));
            deep = next;
        }
        let child = entity(&mut world, 0.);
        world.add_component(child, Parent(shallow));
        let handle = acacia_tween::engine::clip_play(
            &TweenClip::to(
                TweenTarget::world_position_3d(child).unwrap(),
                Vector3::UNIT_X * 101.,
                100.,
                Default::default(),
            )
            .unwrap(),
            &mut world,
        )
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
            world.get_component::<Transform3D>(child).unwrap().local_position().x,
            3. - depth as f32
        );
        let settled = measure_memory_operations(|| advance(&mut world, 1.));
        assert_eq!(settled.allocations, 0);
        assert_eq!(
            world.get_component::<Transform3D>(child).unwrap().local_position().x,
            4. - depth as f32
        );
        world.get_component_mut::<Parent>(child).unwrap().0 = shallow;
        let returned = measure_memory_operations(|| advance(&mut world, 1.));
        assert_eq!(returned.allocations, 0);
        assert_eq!(
            world.get_component::<Transform3D>(child).unwrap().local_position().x,
            4.
        );
        world.get_component_mut::<Parent>(child).unwrap().0 = child;
        advance(&mut world, 0.);
        assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::BindingInvalidated);
    }
}
