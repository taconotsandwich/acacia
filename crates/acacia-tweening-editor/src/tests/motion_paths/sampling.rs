use super::*;
use acacia_app::App;
use acacia_core::Vector3;
use acacia_ecs::{Parent, Transform3D};
use acacia_tween::TweenTarget;

fn world_with_node() -> (App, Entity) {
    let mut app = App::new();
    app.world.register_component::<Transform3D>("Transform3D");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<Parent>("Parent");
    let entity = app.world.spawn();
    app.world.add_component(entity, Transform3D::default());
    app.world.add_component(entity, WorldTransform3D::default());
    (app, entity)
}

fn move_to_x(distance: f32, duration: f64) -> (TweenClip, TweenBindings) {
    let clip = TweenClip::to(
        TweenTarget::<acacia_core::Vector3>::named("position").unwrap(),
        Vector3::new(distance, 0.0, 0.0),
        duration,
        Default::default(),
    )
    .unwrap();
    (clip, TweenBindings::new())
}

#[test]
fn a_path_has_sixty_four_samples_a_second_and_never_fewer_than_thirty_two() {
    assert_eq!(sample_count(0.0), 32);
    assert_eq!(sample_count(0.25), 32);
    assert_eq!(sample_count(0.5), 32);
    assert_eq!(sample_count(0.5 + 1.0 / 64.0), 33);
    assert_eq!(sample_count(1.0), 64);
    assert_eq!(sample_count(2.5), 160);
}

#[test]
fn sampling_evaluates_the_clip_at_evenly_spaced_times_and_restores_the_node() {
    let (mut app, entity) = world_with_node();
    // 65 samples: an even number of intervals, so one sample lands on the
    // middle of the clip.
    let duration = 65.0 / 64.0;
    let (clip, mut bindings) = move_to_x(10.0, duration);
    bindings
        .bind_target("position", TweenTarget::local_position_3d(entity).unwrap())
        .unwrap();
    let probe = PositionProbe {
        entity,
        dimension: Dimension::D3,
        local: true,
    };
    let paths = sample_paths(&mut app.world, &clip, &bindings, &[probe], clip.duration()).unwrap();
    assert_eq!(paths.len(), 1);
    let path = &paths[0];
    assert_eq!(path.len(), 65);
    assert_eq!(path[0], Vec3::ZERO);
    assert_eq!(path[32], Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(path[64], Vec3::new(10.0, 0.0, 0.0));
    assert!(path.windows(2).all(|pair| pair[0].x < pair[1].x));
    assert_eq!(
        app.world.get_component::<Transform3D>(entity).unwrap().local_position(),
        Vector3::ZERO
    );
    assert_eq!(
        app.world.get_component::<WorldTransform3D>(entity).unwrap().position(),
        Vector3::ZERO
    );
}

#[test]
fn a_target_the_world_cannot_bind_fails_the_sampling() {
    let (mut app, _) = world_with_node();
    let (clip, bindings) = move_to_x(1.0, 1.0);
    assert!(sample_paths(&mut app.world, &clip, &bindings, &[], 1.0).is_err());
}

#[test]
fn a_local_frame_carries_a_value_into_the_world_through_the_parent_and_back() {
    let (mut app, child) = world_with_node();
    let parent = app.world.spawn();
    app.world.add_component(
        parent,
        Transform3D::identity()
            .with_local_position(Vector3::new(5.0, 0.0, 0.0))
            .with_local_scale(Vector3::splat(2.0)),
    );
    app.world.add_component(parent, WorldTransform3D::default());
    app.world.add_component(child, Parent(parent));
    app.world.propagate_transforms_3d();
    let local = PositionProbe {
        entity: child,
        dimension: Dimension::D3,
        local: true,
    };
    let frame = Frame::of(&app.world, local);
    assert_eq!(frame.to_world(Vec3::new(10.0, 1.0, -2.0)), Vec3::new(25.0, 2.0, -4.0));
    assert_eq!(
        frame.to_local(Vec3::new(25.0, 2.0, -4.0)),
        Some(Vec3::new(10.0, 1.0, -2.0))
    );
    let world = PositionProbe { local: false, ..local };
    assert_eq!(Frame::of(&app.world, world), Frame::IDENTITY);
}

#[test]
fn a_frame_that_flattens_an_axis_has_no_local_value() {
    let flat = Frame {
        scale: Vec3::new(1.0, 0.0, 1.0),
        ..Frame::IDENTITY
    };
    assert_eq!(flat.to_local(Vec3::ONE), None);
}
