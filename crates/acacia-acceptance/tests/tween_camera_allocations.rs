#![cfg(all(
    feature = "acacia-tweening",
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d"
))]

use acacia_benchmark_support::{ThreadCountingAllocator, allocations_during};
use acacia_ecs::world::World;
use acacia_tween::{TweenClock, TweenPlugin, TweenUpdatePhase, runtime};

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

#[test]
fn camera_adapter_sampling_and_completion_allocate_nothing() {
    use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
    use acacia_render3d::Camera3D;
    use acacia_tween::{TweenClip, TweenTarget};
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Camera3D>("Camera3D");
    world.insert_resource(ScreenSize {
        width: 800,
        height: 600,
    });
    world.insert_resource(PixelsPerUnit(100.));
    let two = world.spawn();
    let three = world.spawn();
    world.add_component(two, Camera2D::default());
    world.add_component(three, Camera3D::default());
    let handle = TweenClip::to(
        TweenTarget::camera_orthographic_size(two).unwrap(),
        10.,
        1.,
        Default::default(),
    )
    .unwrap()
    .join(
        TweenClip::to(
            TweenTarget::camera_field_of_view(three).unwrap(),
            1.,
            1.,
            Default::default(),
        )
        .unwrap(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    let (_, allocations) = allocations_during(|| {
        for _ in 0..128 {
            runtime::advance(
                &mut world,
                1. / 128.,
                TweenClock::Scaled,
                TweenUpdatePhase::Update,
            )
            .unwrap();
            assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
        }
    });
    assert!(!handle.is_active(&world));
    assert_eq!(allocations, 0);
}
