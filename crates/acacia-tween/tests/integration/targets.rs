use super::outcomes::reported_outcome;
use acacia_core::engine::ToGlam;
use acacia_core::{Quaternion, Vector2, Vector3};
use acacia_ecs::{World, hierarchy::Parent, transform2d::Transform2D, transform3d::Transform3D};
use acacia_tween::{
    TweenClip, TweenClock, TweenConflictPolicy, TweenOutcome, TweenSettings, TweenTarget, TweenUpdatePhase, runtime,
};

fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn world_position_tracks_parent_writes_in_the_same_tick_without_propagation() {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Transform3D>("Transform");
    let parent = world.spawn();
    world.add_component(
        parent,
        Transform3D::identity()
            .with_local_position(Vector3::UNIT_X * 10.0)
            .with_local_rotation(Quaternion::create_from_axis_angle(
                Vector3::UNIT_Z,
                core::f32::consts::FRAC_PI_2,
            ))
            .with_local_scale(Vector3::splat(2.0)),
    );
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(child, Transform3D::identity().with_local_position(Vector3::UNIT_X));
    acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::local_position_3d(parent).unwrap(),
            Vector3::UNIT_X * 20.0,
            1.0,
            Default::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::world_position_3d(child).unwrap(),
            Vector3::new(20.0, 10.0, 0.0),
            1.0,
            Default::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.5);
    let local = world.get_component::<Transform3D>(child).unwrap();
    assert!(
        local
            .local_position()
            .to_glam()
            .abs_diff_eq(Vector3::new(3.0, 0.0, 0.0).to_glam(), 1e-5)
    );
    drop(local);
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    let parent = world.get_component::<Transform3D>(parent).unwrap().to_world();
    let child = world.get_component::<Transform3D>(child).unwrap();
    assert!(
        parent
            .combined_with_local(&child)
            .position()
            .to_glam()
            .abs_diff_eq(Vector3::new(20.0, 10.0, 0.0).to_glam(), 1e-5)
    );
}

#[test]
fn world_2d_rotation_uses_radians_and_scale_converts_through_parent() {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Transform2D>("Transform");
    let parent = world.spawn();
    world.add_component(
        parent,
        Transform2D::identity()
            .with_local_rotation(0.5)
            .with_local_scale(Vector2::splat(2.0)),
    );
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(child, Transform2D::identity());
    acacia_tween::engine::handle_complete(
        &acacia_tween::engine::clip_play(
            &TweenClip::to(
                TweenTarget::world_rotation_2d(child).unwrap(),
                1.5,
                1.0,
                Default::default(),
            )
            .unwrap(),
            &mut world,
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    assert!((world.get_component::<Transform2D>(child).unwrap().local_rotation() - 1.0).abs() < 1e-5);
    acacia_tween::engine::handle_complete(
        &acacia_tween::engine::clip_play(
            &TweenClip::to(
                TweenTarget::world_scale_2d(child).unwrap(),
                Vector2::splat(6.0),
                1.0,
                Default::default(),
            )
            .unwrap(),
            &mut world,
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    assert!(
        world
            .get_component::<Transform2D>(child)
            .unwrap()
            .local_scale()
            .to_glam()
            .abs_diff_eq(Vector2::splat(3.0).to_glam(), 1e-5)
    );
}

#[test]
fn local_and_world_targets_share_ownership_independent_of_slot_reuse() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    let first = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            Vector3::ONE,
            1.0,
            Default::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    let second = TweenClip::to(
        TweenTarget::world_position_3d(entity).unwrap(),
        Vector3::splat(2.0),
        1.0,
        Default::default(),
    )
    .unwrap();
    let rejected = acacia_tween::engine::clip_play(
        &second
            .with(TweenSettings {
                conflict: TweenConflictPolicy::Reject,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(reported_outcome(&mut world, &rejected), TweenOutcome::ConflictRejected);
    assert!(acacia_tween::engine::handle_is_active(&first, &world));
    acacia_tween::engine::clip_play(&second, &mut world).unwrap();
    runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(reported_outcome(&mut world, &first), TweenOutcome::Replaced);
}

#[test]
fn extreme_finite_endpoints_interpolate_without_an_overflowing_difference() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::from_to(
            TweenTarget::local_position_3d(entity).unwrap(),
            Vector3::splat(-f32::MAX),
            Vector3::splat(f32::MAX),
            1.0,
            Default::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.5);
    assert!(acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_position(),
        Vector3::ZERO
    );
}

#[test]
fn delayed_world_capture_is_partition_invariant_even_when_the_parent_was_created_later() {
    for steps in [vec![0.75], vec![0.25; 3]] {
        let mut world = World::new();
        world.register_component::<Parent>("Parent");
        world.register_component::<Transform3D>("Transform");
        let parent = world.spawn();
        world.add_component(parent, Transform3D::identity());
        let child = world.spawn();
        world.add_component(child, Parent(parent));
        world.add_component(child, Transform3D::identity());
        acacia_tween::engine::clip_play(
            &TweenClip::to(
                TweenTarget::world_position_3d(child).unwrap(),
                Vector3::UNIT_X * 10.0,
                1.0,
                TweenSettings {
                    delay: 0.5,
                    ..Default::default()
                },
            )
            .unwrap(),
            &mut world,
        )
        .unwrap();
        acacia_tween::engine::clip_play(
            &TweenClip::to(
                TweenTarget::local_position_3d(parent).unwrap(),
                Vector3::UNIT_X * 10.0,
                1.0,
                Default::default(),
            )
            .unwrap(),
            &mut world,
        )
        .unwrap();
        for delta in steps {
            tick(&mut world, delta);
        }
        assert!(
            world
                .get_component::<Transform3D>(child)
                .unwrap()
                .local_position()
                .to_glam()
                .abs_diff_eq((Vector3::UNIT_X * -1.25).to_glam(), 1e-5)
        );
    }
}
