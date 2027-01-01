#![cfg(any(feature = "camera-2d", feature = "camera-3d"))]

use acacia_benchmark_support::{ThreadCountingAllocator, allocations_during};
use acacia_ecs::world::World;
use acacia_tween::{TweenClock, TweenPlugin, TweenUpdatePhase, runtime};

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

#[cfg(feature = "camera-2d")]
#[test]
fn camera2d_adapter_sampling_and_completion_allocate_nothing() {
    use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
    use acacia_tween::{TweenClip, TweenTarget};
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.insert_resource(ScreenSize::new(800, 600));
    world.insert_resource(PixelsPerUnit::new(100.));
    let two = world.spawn();
    world.add_component(two, Camera2D::default());
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::camera_orthographic_size(two).unwrap(),
            10.,
            1.,
            Default::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    let (_, allocations) = allocations_during(|| {
        for _ in 0..128 {
            runtime::advance(&mut world, 1. / 128., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
            assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
        }
    });
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(allocations, 0);
}

#[cfg(feature = "camera-3d")]
#[test]
fn camera3d_adapter_sampling_and_completion_allocate_nothing() {
    use acacia_render3d::Camera3D;
    use acacia_tween::{TweenClip, TweenTarget};
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let three = world.spawn();
    world.add_component(three, Camera3D::default());
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::camera_field_of_view(three).unwrap(),
            1.,
            1.,
            Default::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    let (_, allocations) = allocations_during(|| {
        for _ in 0..128 {
            runtime::advance(&mut world, 1. / 128., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
            assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
        }
    });
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(allocations, 0);
}
