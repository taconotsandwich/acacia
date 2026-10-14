use acacia_benchmark_support::{ThreadCountingAllocator, allocations_during};
use acacia_ecs::world::World;
use acacia_tween::{TweenPool, tween_system_tick};

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

#[test]
fn empty_ticks_preserve_resource_allocations() {
    let mut world = World::new();
    world.insert_resource(TweenPool::new(4096));
    let (_, allocations) = allocations_during(|| {
        for _ in 0..100 {
            tween_system_tick(&mut world, 0.016);
        }
    });
    assert_eq!(allocations, 0, "empty updates must not re-box resources");
}
