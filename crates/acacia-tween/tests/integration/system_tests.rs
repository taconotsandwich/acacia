use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_tween::{
    Tween, TweenClip, TweenClock, TweenCompleted, TweenCycleMode, TweenSettings, TweenTarget,
    TweenUpdatePhase, runtime,
};
use glam::Vec3;
mod advancement;

fn make_world(capacity: u32) -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    acacia_tween::TweenPlugin::initialize(&mut world, capacity).unwrap();
    world
}
fn tick(world: &mut World, dt: f64) {
    runtime::advance(world, dt, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
}
fn completed_count(world: &mut World) -> usize {
    world.swap_events();
    world.read_events::<TweenCompleted>().unwrap().len()
}

#[test]
fn mass_convergence_and_completion_events_cover_500_native_playbacks() {
    let mut world = make_world(512);
    let mut entities = Vec::new();
    for _ in 0..500 {
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::identity());
        entities.push(entity);
        Tween::position(&mut world, entity, Vec3::ONE, 1.0, TweenSettings::default()).unwrap();
    }
    tick(&mut world, 0.5);
    for &entity in &entities {
        assert_eq!(
            world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position,
            Vec3::splat(0.5)
        );
    }
    tick(&mut world, 0.5);
    for &entity in &entities {
        assert_eq!(
            world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position,
            Vec3::ONE
        );
    }
    assert_eq!(runtime::active_count(&world), 0);
    assert_eq!(completed_count(&mut world), 500);
}
