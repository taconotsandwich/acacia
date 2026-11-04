#![cfg(all(feature = "camera-2d", feature = "camera-3d"))]
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
use acacia_render3d::{Camera3D, Projection};
use acacia_tween::{
    TweenBinding, TweenBindings, TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin,
    TweenPreview, TweenSettings, TweenTarget, TweenUpdatePhase, runtime,
};

fn setup() -> (World, Entity, Entity) {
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
    world.add_component(
        two,
        Camera2D {
            viewport: [0., 0., 1., 0.5],
            ..Default::default()
        },
    );
    world.add_component(
        three,
        Camera3D {
            projection: Projection::Perspective {
                fov_y: 1.,
                aspect: 2.,
                near: 0.5,
                far: 500.,
            },
            ..Default::default()
        },
    );
    (world, two, three)
}
fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
}
fn clip(target: TweenTarget<f32>, to: f32) -> TweenClip {
    TweenClip::to(target, to, 1., Default::default()).unwrap()
}
fn fov(world: &World, entity: Entity) -> f32 {
    match world.get_component::<Camera3D>(entity).unwrap().projection {
        Projection::Perspective { fov_y, .. } => fov_y,
        _ => panic!("perspective expected"),
    }
}

#[test]
fn camera_overshoot_saturates_without_invalidating_valid_playback() {
    for kind in 0..3 {
        for small in [false, true] {
            let (mut world, two, three) = setup();
            if kind == 1 {
                world
                    .get_component_mut::<Camera3D>(three)
                    .unwrap()
                    .projection = Projection::Orthographic {
                    left: -3.,
                    right: 5.,
                    bottom: 2.,
                    top: 6.,
                    near: 0.5,
                    far: 500.,
                };
            }
            let target = match kind {
                0 => TweenTarget::camera_field_of_view(three).unwrap(),
                1 => TweenTarget::camera_orthographic_size(three).unwrap(),
                _ => TweenTarget::camera_orthographic_size(two).unwrap(),
            };
            let end = if kind == 0 { 3. } else { 0.1 };
            let handle = clip(target, end)
                .with(TweenSettings {
                    ease: acacia_tween::TweenEase::out_back(2.).unwrap(),
                    ..Default::default()
                })
                .unwrap()
                .play(&mut world)
                .unwrap();
            tick(&mut world, 0.5);
            assert!(handle.is_active(&world), "camera kind {kind}");
            if kind == 0 {
                assert_eq!(fov(&world, three), core::f32::consts::PI.next_down());
            } else if kind == 2 {
                let zoom = world.get_component::<Camera2D>(two).unwrap().zoom;
                assert!(zoom.is_finite() && zoom > 1.);
            }
            if small {
                for _ in 0..4 {
                    tick(&mut world, 0.125);
                }
            } else {
                tick(&mut world, 0.5);
            }
            assert_eq!(
                handle.get_snapshot(&world).unwrap().result.unwrap().outcome,
                TweenOutcome::Completed
            );
            match kind {
                0 => assert_eq!(fov(&world, three), end),
                1 => {
                    let Projection::Orthographic {
                        left,
                        right,
                        top,
                        bottom,
                        ..
                    } = world.get_component::<Camera3D>(three).unwrap().projection
                    else {
                        unreachable!()
                    };
                    assert!((top - bottom - end).abs() < 1e-5);
                    assert!(((right - left) / (top - bottom) - 2.).abs() < 1e-4);
                    assert!((top + bottom - 8.).abs() < 1e-5);
                }
                _ => {
                    assert!((world.get_component::<Camera2D>(two).unwrap().zoom - 30.).abs() < 1e-4)
                }
            }
        }
    }
}

#[test]
fn camera_fov_sequences_use_radians_and_capture_at_activation() {
    for small in [false, true] {
        let (mut world, _, entity) = setup();
        let target = TweenTarget::camera_field_of_view(entity).unwrap();
        let handle = clip(target.clone(), 2.)
            .append(clip(target, 1.))
            .unwrap()
            .play(&mut world)
            .unwrap();
        if small {
            for _ in 0..6 {
                tick(&mut world, 0.25);
            }
        } else {
            tick(&mut world, 1.5);
        }
        assert_eq!(fov(&world, entity), 1.5);
        tick(&mut world, 0.5);
        assert!(!handle.is_active(&world));
        assert_eq!(fov(&world, entity), 1.);
    }
}

#[test]
fn orthographic_size_is_full_height_and_preserves_center_aspect_and_depth() {
    let (mut world, _, entity) = setup();
    world
        .get_component_mut::<Camera3D>(entity)
        .unwrap()
        .projection = Projection::Orthographic {
        left: -3.,
        right: 5.,
        bottom: 2.,
        top: 6.,
        near: 0.5,
        far: 500.,
    };
    clip(TweenTarget::camera_orthographic_size(entity).unwrap(), 8.)
        .play(&mut world)
        .unwrap();
    tick(&mut world, 0.5);
    assert_eq!(
        world.get_component::<Camera3D>(entity).unwrap().projection,
        Projection::Orthographic {
            left: -5.,
            right: 7.,
            bottom: 1.,
            top: 7.,
            near: 0.5,
            far: 500.,
        }
    );
}

#[test]
fn camera2d_size_tracks_viewport_pixel_density_and_resized_output() {
    let (mut world, entity, _) = setup();
    clip(TweenTarget::camera_orthographic_size(entity).unwrap(), 6.)
        .play(&mut world)
        .unwrap();
    tick(&mut world, 0.5);
    assert!((world.get_component::<Camera2D>(entity).unwrap().zoom - 2. / 3.).abs() < 1e-6);
    world.get_resource_mut::<ScreenSize>().unwrap().height = 1200;
    tick(&mut world, 0.25);
    assert!((world.get_component::<Camera2D>(entity).unwrap().zoom - 6. / 5.25).abs() < 1e-6);
    world.get_resource_mut::<PixelsPerUnit>().unwrap().0 = 200.;
    tick(&mut world, 0.25);
    assert_eq!(world.get_component::<Camera2D>(entity).unwrap().zoom, 0.5);
}

#[test]
fn camera2d_preview_and_backward_seek_restore_physical_zoom_after_resize() {
    let (mut world, entity, _) = setup();
    let clip = clip(TweenTarget::camera_orthographic_size(entity).unwrap(), 6.);
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
        preview.seek(0.5).unwrap();
        preview
            .world_mut()
            .get_resource_mut::<ScreenSize>()
            .unwrap()
            .height = 1200;
    }
    assert_eq!(world.get_component::<Camera2D>(entity).unwrap().zoom, 1.);
    let handle = clip
        .with(TweenSettings {
            delay: 1.,
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
        .unwrap();
    handle.seek(&mut world, 1.5).unwrap();
    world.get_resource_mut::<ScreenSize>().unwrap().height = 600;
    handle.seek(&mut world, 0.).unwrap();
    assert_eq!(world.get_component::<Camera2D>(entity).unwrap().zoom, 1.);
}

#[test]
fn camera_invalidation_applies_to_paused_delayed_and_forced_playback() {
    for state in 0..3 {
        for invalidation in 0..3 {
            for complete in [false, true] {
                let (mut world, _, entity) = setup();
                let handle = clip(TweenTarget::camera_field_of_view(entity).unwrap(), 2.)
                    .with(TweenSettings {
                        delay: if state == 2 { 100. } else { 0. },
                        ..Default::default()
                    })
                    .unwrap()
                    .play(&mut world)
                    .unwrap();
                if state == 1 {
                    handle.pause(&mut world).unwrap();
                }
                match invalidation {
                    0 => {
                        world.despawn(entity);
                    }
                    1 => {
                        world.remove_component::<Camera3D>(entity);
                    }
                    _ => {
                        world
                            .get_component_mut::<Camera3D>(entity)
                            .unwrap()
                            .projection = Projection::Orthographic {
                            left: -1.,
                            right: 1.,
                            bottom: -1.,
                            top: 1.,
                            near: 0.1,
                            far: 100.,
                        };
                    }
                }
                if complete {
                    handle.complete(&mut world).unwrap();
                } else {
                    tick(&mut world, 0.1);
                }
                assert_eq!(
                    handle.get_snapshot(&world).unwrap().result.unwrap().outcome,
                    if invalidation == 0 {
                        TweenOutcome::TargetDestroyed
                    } else {
                        TweenOutcome::BindingInvalidated
                    }
                );
            }
        }
    }
}

#[test]
fn size_adapter_conflicts_with_typed_zoom_and_kill_all_finds_camera_targets() {
    let (mut world, two, three) = setup();
    let binding = TweenBinding::<f32>::register_native::<Camera2D>(
        &mut world,
        "zoom",
        core::mem::offset_of!(Camera2D, zoom) as u32,
        |camera| camera.zoom,
        |camera, value| camera.zoom = value,
    )
    .unwrap();
    let size = clip(TweenTarget::camera_orthographic_size(two).unwrap(), 6.)
        .play(&mut world)
        .unwrap();
    let fov_handle = clip(TweenTarget::camera_field_of_view(three).unwrap(), 2.)
        .play(&mut world)
        .unwrap();
    tick(&mut world, 0.25);
    let zoom = clip(TweenTarget::component(two, binding).unwrap(), 2.)
        .play(&mut world)
        .unwrap();
    tick(&mut world, 0.25);
    assert_eq!(
        size.get_snapshot(&world).unwrap().result.unwrap().outcome,
        TweenOutcome::Replaced
    );
    assert!(zoom.is_active(&world) && fov_handle.is_active(&world));
    runtime::kill_all(&mut world, three);
    assert_eq!(
        fov_handle
            .get_snapshot(&world)
            .unwrap()
            .result
            .unwrap()
            .outcome,
        TweenOutcome::Killed
    );
    assert!(zoom.is_active(&world));
}

#[test]
fn camera_properties_reject_invalid_endpoints_and_incompatible_projection_types() {
    let (mut world, two, three) = setup();
    for value in [0., -1., core::f32::consts::PI, 4.] {
        assert!(matches!(
            clip(TweenTarget::camera_field_of_view(three).unwrap(), value).play(&mut world),
            Err(TweenError::InvalidValue)
        ));
    }
    assert!(matches!(
        clip(TweenTarget::camera_field_of_view(two).unwrap(), 1.).play(&mut world),
        Err(TweenError::MissingBinding)
    ));
    assert!(matches!(
        clip(TweenTarget::camera_orthographic_size(three).unwrap(), 1.).play(&mut world),
        Err(TweenError::MissingBinding)
    ));
    assert!(matches!(
        clip(TweenTarget::camera_orthographic_size(two).unwrap(), 0.).play(&mut world),
        Err(TweenError::InvalidValue)
    ));
    assert_eq!(runtime::active_count(&world), 0);
}
