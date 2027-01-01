use super::outcomes::reported_outcome;
use acacia_core::{Quaternion, Vector3};
use acacia_ecs::{World, hierarchy::Parent, transform3d::Transform3D};
use acacia_tween::{
    TweenAxis, TweenBindings, TweenClip, TweenClock, TweenOutcome, TweenSettings, TweenTarget, TweenUpdatePhase,
    runtime,
};

fn world() -> World {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Parent>("Parent");
    world
}
fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

#[cfg(feature = "dimension-2d")]
#[test]
fn two_dimensional_channels_keep_the_other_axis_and_support_uniform_scale() {
    use acacia_core::Vector2;
    use acacia_ecs::transform2d::Transform2D;
    let mut world = world();
    world.register_component::<Transform2D>("Transform2D");
    let entity = world.spawn();
    world.add_component(entity, Transform2D::identity());
    acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::axis(TweenTarget::local_position_2d(entity).unwrap(), TweenAxis::Y).unwrap(),
            6.0,
            1.0,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::uniform_scale_2d(entity).unwrap(),
            3.0,
            1.0,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.5);
    let transform = world.get_component::<Transform2D>(entity).unwrap();
    assert_eq!(transform.local_position(), Vector2::new(0.0, 3.0));
    assert_eq!(transform.local_scale(), Vector2::splat(2.0));
}

#[test]
fn disjoint_axes_coexist_but_whole_scale_replaces_every_overlapping_axis() {
    let mut world = world();
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    let source = TweenTarget::local_scale_3d(entity).unwrap();
    let x = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::axis(source.clone(), TweenAxis::X).unwrap(),
            3.0,
            1.0,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    let y = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::axis(source, TweenAxis::Y).unwrap(),
            5.0,
            1.0,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.5);
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_scale(),
        Vector3::new(2.0, 3.0, 1.0)
    );
    assert!(acacia_tween::engine::handle_is_active(&x, &world) && acacia_tween::engine::handle_is_active(&y, &world));
    let uniform = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::uniform_scale_3d(entity).unwrap(),
            4.0,
            1.0,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.);
    assert_eq!(reported_outcome(&mut world, &x), TweenOutcome::Replaced);
    assert_eq!(reported_outcome(&mut world, &y), TweenOutcome::Replaced);
    tick(&mut world, 0.5);
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_scale(),
        Vector3::splat(3.0)
    );
    acacia_tween::engine::handle_complete(&uniform, &mut world).unwrap();
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_scale(),
        Vector3::splat(4.0)
    );
}

#[test]
fn named_vector_axes_resolve_before_playback_and_reject_invalid_dimensions() {
    let mut world = world();
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    let target = TweenTarget::axis(TweenTarget::<Vector3>::named("position").unwrap(), TweenAxis::Z).unwrap();
    let mut bindings = TweenBindings::new();
    bindings
        .bind_target("position", TweenTarget::local_position_3d(entity).unwrap())
        .unwrap();
    acacia_tween::engine::clip_play_with(
        &TweenClip::to(target, 8.0, 1.0, TweenSettings::default()).unwrap(),
        &mut world,
        &bindings,
    )
    .unwrap();
    tick(&mut world, 0.5);
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_position(),
        Vector3::new(0.0, 0.0, 4.0)
    );
    assert!(TweenTarget::axis(TweenTarget::<acacia_core::Vector2>::named("two").unwrap(), TweenAxis::Z).is_err());
}

#[test]
fn world_axes_preserve_each_other_and_conflict_with_affected_local_fields() {
    let mut world = world();
    let parent = world.spawn();
    let child = world.spawn();
    let mut pose = Transform3D::identity();
    pose.set_local_rotation(Quaternion::create_from_axis_angle(
        Vector3::UNIT_Z,
        core::f32::consts::FRAC_PI_2,
    ));
    world.add_component(parent, pose);
    world.add_component(child, Transform3D::identity());
    world.add_component(child, Parent(parent));
    let source = TweenTarget::world_position_3d(child).unwrap();
    let x = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::axis(source.clone(), TweenAxis::X).unwrap(),
            10.0,
            1.0,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    let y = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::axis(source, TweenAxis::Y).unwrap(),
            20.0,
            1.0,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.5);
    let local = world.get_component::<Transform3D>(child).unwrap().local_position();
    assert!((local - Vector3::new(10.0, -5.0, 0.0)).length() < 1e-4, "{local:?}");
    assert!(acacia_tween::engine::handle_is_active(&x, &world) && acacia_tween::engine::handle_is_active(&y, &world));
    acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::axis(TweenTarget::local_position_3d(child).unwrap(), TweenAxis::Y).unwrap(),
            1.0,
            1.0,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.);
    assert!(!acacia_tween::engine::handle_is_active(&x, &world) && !acacia_tween::engine::handle_is_active(&y, &world));
}
