use acacia_core::{Entity, Vector3};
use acacia_ecs::{World, hierarchy::Parent, transform3d::Transform3D};
use acacia_tween::engine::WorldTween;
use acacia_tween::{TweenBindings, TweenClip, TweenError, TweenPlugin, TweenPreview, TweenTarget, runtime};

fn setup() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    world.register_component::<Parent>("Parent");
    let entity = world.spawn();
    world.add_component(
        entity,
        Transform3D::identity().with_local_position(Vector3::UNIT_X * 4.),
    );
    (world, entity)
}
fn move_to(entity: Entity, x: f32) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vector3::UNIT_X * x,
        1.,
        Default::default(),
    )
    .unwrap()
}
fn x(world: &World, entity: Entity) -> f32 {
    world.get_component::<Transform3D>(entity).unwrap().local_position().x
}

#[test]
fn preview_scrubs_reused_graph_silently_and_drop_restores_original_pose() {
    let (mut world, entity) = setup();
    let clip = move_to(entity, 10.)
        .append(move_to(entity, 20.))
        .unwrap()
        .append(acacia_tween::engine::clip_callback(|_| {
            panic!("preview must be silent")
        }))
        .unwrap()
        .append(TweenClip::callback("unbound callback").unwrap())
        .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
        assert_eq!(x(preview.world(), entity), 4.);
        for (time, expected) in [(1.5, 15.), (0.5, 7.), (2., 20.), (0., 4.)] {
            preview.seek(time).unwrap();
            assert_eq!(x(preview.world(), entity), expected);
        }
        preview.seek(1.5).unwrap();
        assert_eq!(WorldTween::active_count(preview.world()), 0);
        assert!(runtime::dispatch(preview.world_mut()).is_empty());
    }
    assert_eq!(x(&world, entity), 4.);
}

#[test]
fn restoration_survives_missing_targets_and_preserves_unrelated_changes() {
    for destroy in [false, true] {
        let (mut world, invalid) = setup();
        let survivor = world.spawn();
        world.add_component(survivor, Transform3D::default());
        let clip = move_to(invalid, 10.).join(move_to(survivor, 20.)).unwrap();
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
        preview.seek(0.5).unwrap();
        if destroy {
            preview.world_mut().despawn(invalid);
        } else {
            preview.world_mut().remove_component::<Transform3D>(invalid);
        }
        preview
            .world_mut()
            .get_component_mut::<Transform3D>(survivor)
            .unwrap()
            .set_local_scale(Vector3::splat(3.));
        assert_eq!(preview.seek(0.75), Err(TweenError::MissingBinding));
        preview.restore().unwrap();
        preview.restore().unwrap();
        assert_eq!(x(preview.world(), survivor), 0.);
        assert_eq!(
            preview
                .world()
                .get_component::<Transform3D>(survivor)
                .unwrap()
                .local_scale(),
            Vector3::splat(3.)
        );
        assert_eq!(preview.seek(0.), Err(TweenError::InvalidHandle));
    }
}

#[test]
fn world_space_preview_orders_parent_writes_and_restores_nonuniform_scale() {
    let (mut world, parent) = setup();
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(
        child,
        Transform3D::identity()
            .with_local_position(Vector3::UNIT_X)
            .with_local_scale(Vector3::new(2., 3., 4.)),
    );
    let child_clip = TweenClip::to(
        TweenTarget::world_position_3d(child).unwrap(),
        Vector3::UNIT_X * 15.,
        1.,
        Default::default(),
    )
    .unwrap();
    // Child intentionally comes first in the graph.
    let clip = child_clip
        .join(move_to(parent, 14.))
        .unwrap()
        .join(
            TweenClip::to(
                TweenTarget::uniform_scale_3d(child).unwrap(),
                8.,
                1.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
        preview.seek(0.5).unwrap();
        assert_eq!(x(preview.world(), parent), 9.);
        assert_eq!(x(preview.world(), child), 1.);
        preview.seek(1.).unwrap();
        assert_eq!(x(preview.world(), child), 1.);
    }
    assert_eq!(x(&world, parent), 4.);
    assert_eq!(x(&world, child), 1.);
    assert_eq!(
        world.get_component::<Transform3D>(child).unwrap().local_scale(),
        Vector3::new(2., 3., 4.)
    );
    // The same direct sampling path serves ordinary seek/complete.
    let playback = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    acacia_tween::engine::handle_seek(&playback, &mut world, 0.5).unwrap();
    assert_eq!(x(&world, child), 1.);
    acacia_tween::engine::handle_complete(&playback, &mut world).unwrap();
    assert_eq!(x(&world, child), 1.);
}

#[test]
fn preview_reserves_its_targets_and_reset_restores_before_new_playback() {
    let (mut world, entity) = setup();
    let clip = move_to(entity, 10.);
    let live = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    assert!(matches!(
        TweenPreview::begin(&mut world, &clip, &TweenBindings::new()),
        Err(TweenError::ConflictingTarget)
    ));
    acacia_tween::engine::handle_kill(&live, &mut world).unwrap();
    let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
    preview.seek(0.5).unwrap();
    assert!(matches!(
        acacia_tween::engine::clip_play(&clip, preview.world_mut()),
        Err(TweenError::ConflictingTarget)
    ));
    assert!(matches!(
        TweenPreview::begin(preview.world_mut(), &clip, &TweenBindings::new()),
        Err(TweenError::ConflictingTarget)
    ));
    TweenPlugin::reset(preview.world_mut());
    assert_eq!(x(preview.world(), entity), 4.);
    preview.dispose().unwrap();
    assert!(acacia_tween::engine::clip_play(&clip, preview.world_mut()).is_ok());
}
