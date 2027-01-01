use crate::outcomes::reported_outcome;
use acacia_core::Entity;
use acacia_ecs::World;
#[cfg(feature = "camera-2d")]
use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
#[cfg(feature = "camera-3d")]
use acacia_render3d::{Camera3D, CameraLens, ProjectionType};
use acacia_tween::engine::WorldTween;
#[cfg(feature = "camera-2d")]
use acacia_tween::{TweenBindings, TweenPreview};
use acacia_tween::{
    TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin, TweenSettings, TweenTarget, TweenUpdatePhase, runtime,
};

#[cfg(feature = "camera-2d")]
fn setup_2d() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.insert_resource(ScreenSize::new(800, 600));
    world.insert_resource(PixelsPerUnit::new(100.));
    let two = world.spawn();
    world.add_component(
        two,
        Camera2D::default().with_viewport(acacia_render::CameraViewport {
            x: 0.,
            y: 0.,
            width: 1.,
            height: 0.5,
        }),
    );
    (world, two)
}

#[cfg(feature = "camera-3d")]
fn setup_3d() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let three = world.spawn();
    world.add_component(
        three,
        Camera3D::default()
            .with_projection_type(ProjectionType::Perspective { aspect: 2. })
            .with_lens(CameraLens {
                field_of_view: 1.,
                near_clip: 0.5,
                far_clip: 500.,
                ..CameraLens::default()
            }),
    );
    (world, three)
}

fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
}

fn clip(target: TweenTarget<f32>, to: f32) -> TweenClip {
    TweenClip::to(target, to, 1., Default::default()).unwrap()
}

#[cfg(feature = "camera-3d")]
fn fov(world: &World, entity: Entity) -> f32 {
    let camera = world.get_component::<Camera3D>(entity).unwrap();
    assert!(
        matches!(camera.projection_type(), ProjectionType::Perspective { .. }),
        "perspective expected"
    );
    camera.lens().field_of_view
}

#[cfg(feature = "camera-2d")]
#[test]
fn camera2d_overshoot_saturates_without_invalidating_valid_playback() {
    for small in [false, true] {
        let (mut world, two) = setup_2d();
        let handle = acacia_tween::engine::clip_play(
            &clip(TweenTarget::camera_orthographic_size(two).unwrap(), 0.1)
                .with(TweenSettings {
                    ease: acacia_curve::Ease::out_back(2.).unwrap(),
                    ..Default::default()
                })
                .unwrap(),
            &mut world,
        )
        .unwrap();
        tick(&mut world, 0.5);
        assert!(acacia_tween::engine::handle_is_active(&handle, &world));
        let zoom = world.get_component::<Camera2D>(two).unwrap().zoom();
        assert!(zoom.is_finite() && zoom > 1.);
        if small {
            for _ in 0..4 {
                tick(&mut world, 0.125);
            }
        } else {
            tick(&mut world, 0.5);
        }
        assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Completed);
        assert!((world.get_component::<Camera2D>(two).unwrap().zoom() - 30.).abs() < 1e-4);
    }
}

#[cfg(feature = "camera-3d")]
#[test]
fn camera3d_overshoot_saturates_without_invalidating_valid_playback() {
    for kind in 0..2 {
        for small in [false, true] {
            let (mut world, three) = setup_3d();
            if kind == 1 {
                let mut view = world.get_component_mut::<Camera3D>(three).unwrap();
                view.set_projection_type(ProjectionType::Orthographic {
                    left: -3.,
                    right: 5.,
                    bottom: 2.,
                    top: 6.,
                });
                let lens = view.lens();
                view.set_lens(CameraLens {
                    near_clip: 0.5,
                    far_clip: 500.,
                    ..lens
                });
            }
            let target = match kind {
                0 => TweenTarget::camera_field_of_view(three).unwrap(),
                _ => TweenTarget::camera_orthographic_size(three).unwrap(),
            };
            let end = if kind == 0 { 3. } else { 0.1 };
            let handle = acacia_tween::engine::clip_play(
                &clip(target, end)
                    .with(TweenSettings {
                        ease: acacia_curve::Ease::out_back(2.).unwrap(),
                        ..Default::default()
                    })
                    .unwrap(),
                &mut world,
            )
            .unwrap();
            tick(&mut world, 0.5);
            assert!(
                acacia_tween::engine::handle_is_active(&handle, &world),
                "camera kind {kind}"
            );
            if kind == 0 {
                assert_eq!(fov(&world, three), core::f32::consts::PI.next_down());
            }
            if small {
                for _ in 0..4 {
                    tick(&mut world, 0.125);
                }
            } else {
                tick(&mut world, 0.5);
            }
            assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Completed);
            match kind {
                0 => assert_eq!(fov(&world, three), end),
                _ => {
                    let ProjectionType::Orthographic {
                        left,
                        right,
                        top,
                        bottom,
                    } = world.get_component::<Camera3D>(three).unwrap().projection_type()
                    else {
                        unreachable!()
                    };
                    assert!((top - bottom - end).abs() < 1e-5);
                    assert!(((right - left) / (top - bottom) - 2.).abs() < 1e-4);
                    assert!((top + bottom - 8.).abs() < 1e-5);
                }
            }
        }
    }
}

#[cfg(feature = "camera-3d")]
#[test]
fn camera_fov_sequences_use_radians_and_capture_at_activation() {
    for small in [false, true] {
        let (mut world, entity) = setup_3d();
        let target = TweenTarget::camera_field_of_view(entity).unwrap();
        let handle =
            acacia_tween::engine::clip_play(&clip(target.clone(), 2.).append(clip(target, 1.)).unwrap(), &mut world)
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
        assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
        assert_eq!(fov(&world, entity), 1.);
    }
}

#[cfg(feature = "camera-3d")]
#[test]
fn orthographic_size_is_full_height_and_preserves_center_aspect_and_depth() {
    let (mut world, entity) = setup_3d();
    let mut view = world.get_component_mut::<Camera3D>(entity).unwrap();
    view.set_projection_type(ProjectionType::Orthographic {
        left: -3.,
        right: 5.,
        bottom: 2.,
        top: 6.,
    });
    let lens = view.lens();
    view.set_lens(CameraLens {
        near_clip: 0.5,
        far_clip: 500.,
        ..lens
    });
    acacia_tween::engine::clip_play(
        &clip(TweenTarget::camera_orthographic_size(entity).unwrap(), 8.),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.5);
    let camera = world.get_component::<Camera3D>(entity).unwrap();
    assert_eq!(
        camera.projection_type(),
        ProjectionType::Orthographic {
            left: -5.,
            right: 7.,
            bottom: 1.,
            top: 7.,
        }
    );
    assert_eq!((camera.lens().near_clip, camera.lens().far_clip), (0.5, 500.));
}

#[cfg(feature = "camera-2d")]
#[test]
fn camera2d_size_tracks_viewport_pixel_density_and_resized_output() {
    let (mut world, entity) = setup_2d();
    acacia_tween::engine::clip_play(
        &clip(TweenTarget::camera_orthographic_size(entity).unwrap(), 6.),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.5);
    assert!((world.get_component::<Camera2D>(entity).unwrap().zoom() - 2. / 3.).abs() < 1e-6);
    *world.get_resource_mut::<ScreenSize>().unwrap() = ScreenSize::new(800, 1200);
    tick(&mut world, 0.25);
    assert!((world.get_component::<Camera2D>(entity).unwrap().zoom() - 6. / 5.25).abs() < 1e-6);
    *world.get_resource_mut::<PixelsPerUnit>().unwrap() = PixelsPerUnit::new(200.);
    tick(&mut world, 0.25);
    assert_eq!(world.get_component::<Camera2D>(entity).unwrap().zoom(), 0.5);
}

#[cfg(feature = "camera-2d")]
#[test]
fn camera2d_preview_and_backward_seek_restore_physical_zoom_after_resize() {
    let (mut world, entity) = setup_2d();
    let clip = clip(TweenTarget::camera_orthographic_size(entity).unwrap(), 6.);
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
        preview.seek(0.5).unwrap();
        *preview.world_mut().get_resource_mut::<ScreenSize>().unwrap() = ScreenSize::new(800, 1200);
    }
    assert_eq!(world.get_component::<Camera2D>(entity).unwrap().zoom(), 1.);
    let handle = acacia_tween::engine::clip_play(
        &clip
            .with(TweenSettings {
                delay: 1.,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    acacia_tween::engine::handle_seek(&handle, &mut world, 1.5).unwrap();
    *world.get_resource_mut::<ScreenSize>().unwrap() = ScreenSize::new(800, 600);
    acacia_tween::engine::handle_seek(&handle, &mut world, 0.).unwrap();
    assert_eq!(world.get_component::<Camera2D>(entity).unwrap().zoom(), 1.);
}

#[cfg(feature = "camera-3d")]
#[test]
fn camera_invalidation_applies_to_paused_delayed_and_forced_playback() {
    for state in 0..3 {
        for invalidation in 0..3 {
            for complete in [false, true] {
                let (mut world, entity) = setup_3d();
                let handle = acacia_tween::engine::clip_play(
                    &clip(TweenTarget::camera_field_of_view(entity).unwrap(), 2.)
                        .with(TweenSettings {
                            delay: if state == 2 { 100. } else { 0. },
                            ..Default::default()
                        })
                        .unwrap(),
                    &mut world,
                )
                .unwrap();
                if state == 1 {
                    acacia_tween::engine::handle_pause(&handle, &mut world).unwrap();
                }
                match invalidation {
                    0 => {
                        world.despawn(entity);
                    }
                    1 => {
                        world.remove_component::<Camera3D>(entity);
                    }
                    _ => {
                        let mut view = world.get_component_mut::<Camera3D>(entity).unwrap();
                        view.set_projection_type(ProjectionType::Orthographic {
                            left: -1.,
                            right: 1.,
                            bottom: -1.,
                            top: 1.,
                        });
                        let lens = view.lens();
                        view.set_lens(CameraLens {
                            near_clip: 0.1,
                            far_clip: 100.,
                            ..lens
                        });
                    }
                }
                if complete {
                    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
                } else {
                    tick(&mut world, 0.1);
                }
                assert_eq!(
                    reported_outcome(&mut world, &handle),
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

#[cfg(feature = "camera-2d")]
#[test]
fn camera2d_size_adapter_conflicts_with_typed_zoom_and_kill_all() {
    let (mut world, two) = setup_2d();
    let other = world.spawn();
    world.add_component(other, Camera2D::default());
    let binding = acacia_tween::engine::binding_register_native::<f32, Camera2D>(
        &mut world,
        "zoom",
        acacia_render2d::engine::camera_2d_zoom_offset() as u32,
        |camera| camera.zoom(),
        |camera, value| camera.set_zoom(value),
    )
    .unwrap();
    let size = acacia_tween::engine::clip_play(
        &clip(TweenTarget::camera_orthographic_size(two).unwrap(), 6.),
        &mut world,
    )
    .unwrap();
    let other_size = acacia_tween::engine::clip_play(
        &clip(TweenTarget::camera_orthographic_size(other).unwrap(), 6.),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.25);
    let zoom =
        acacia_tween::engine::clip_play(&clip(TweenTarget::component(two, binding).unwrap(), 2.), &mut world).unwrap();
    tick(&mut world, 0.25);
    assert_eq!(reported_outcome(&mut world, &size), TweenOutcome::Replaced);
    assert!(
        acacia_tween::engine::handle_is_active(&zoom, &world)
            && acacia_tween::engine::handle_is_active(&other_size, &world)
    );
    WorldTween::kill_all(&mut world, other);
    assert_eq!(reported_outcome(&mut world, &other_size), TweenOutcome::Killed);
    assert!(acacia_tween::engine::handle_is_active(&zoom, &world));
    WorldTween::kill_all(&mut world, two);
    assert_eq!(reported_outcome(&mut world, &zoom), TweenOutcome::Killed);
}

/// The field of view adapter claims the lens's field of view: a typed tween
/// on it replaces the adapter, while one on another camera field coexists.
#[cfg(feature = "camera-3d")]
#[test]
fn camera3d_field_of_view_adapter_conflicts_only_with_the_lens_field_of_view() {
    let (mut world, three) = setup_3d();
    let typed_fov = acacia_tween::engine::binding_register_native::<f32, Camera3D>(
        &mut world,
        "lens.field_of_view",
        acacia_render3d::engine::camera_3d_lens_field_of_view_offset() as u32,
        |camera| camera.lens().field_of_view,
        |camera, value| {
            camera.set_lens(CameraLens {
                field_of_view: value,
                ..camera.lens()
            })
        },
    )
    .unwrap();
    let clear_red = acacia_tween::engine::binding_register_native::<f32, Camera3D>(
        &mut world,
        "clear_color",
        acacia_render3d::engine::camera_3d_clear_color_offset() as u32,
        |camera| camera.clear_color()[0],
        |camera, value| {
            let [_, g, b, a] = camera.clear_color();
            camera.set_clear_color([value, g, b, a]);
        },
    )
    .unwrap();
    let adapter =
        acacia_tween::engine::clip_play(&clip(TweenTarget::camera_field_of_view(three).unwrap(), 2.), &mut world)
            .unwrap();
    tick(&mut world, 0.25);
    let red = acacia_tween::engine::clip_play(
        &clip(TweenTarget::component(three, clear_red).unwrap(), 0.5),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.25);
    assert!(
        acacia_tween::engine::handle_is_active(&adapter, &world)
            && acacia_tween::engine::handle_is_active(&red, &world)
    );
    let typed = acacia_tween::engine::clip_play(
        &clip(TweenTarget::component(three, typed_fov).unwrap(), 1.5),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.25);
    assert_eq!(reported_outcome(&mut world, &adapter), TweenOutcome::Replaced);
    assert!(
        acacia_tween::engine::handle_is_active(&typed, &world) && acacia_tween::engine::handle_is_active(&red, &world)
    );
}

#[cfg(feature = "camera-3d")]
#[test]
fn camera3d_kill_all_finds_camera_targets() {
    let (mut world, three) = setup_3d();
    let other = world.spawn();
    world.add_component(other, Camera3D::default());
    let fov_handle =
        acacia_tween::engine::clip_play(&clip(TweenTarget::camera_field_of_view(three).unwrap(), 2.), &mut world)
            .unwrap();
    let other_handle =
        acacia_tween::engine::clip_play(&clip(TweenTarget::camera_field_of_view(other).unwrap(), 2.), &mut world)
            .unwrap();
    tick(&mut world, 0.25);
    assert!(
        acacia_tween::engine::handle_is_active(&fov_handle, &world)
            && acacia_tween::engine::handle_is_active(&other_handle, &world)
    );
    WorldTween::kill_all(&mut world, three);
    assert_eq!(reported_outcome(&mut world, &fov_handle), TweenOutcome::Killed);
    assert!(acacia_tween::engine::handle_is_active(&other_handle, &world));
}

#[cfg(feature = "camera-2d")]
#[test]
fn camera2d_properties_reject_invalid_endpoints_and_missing_binding() {
    let (mut world, two) = setup_2d();
    let untyped = world.spawn();
    assert!(matches!(
        acacia_tween::engine::clip_play(
            &clip(TweenTarget::camera_orthographic_size(untyped).unwrap(), 1.),
            &mut world
        ),
        Err(TweenError::MissingBinding)
    ));
    for value in [0., -1.] {
        assert!(matches!(
            acacia_tween::engine::clip_play(
                &clip(TweenTarget::camera_orthographic_size(two).unwrap(), value),
                &mut world
            ),
            Err(TweenError::InvalidValue)
        ));
    }
    assert_eq!(WorldTween::active_count(&world), 0);
}

#[cfg(feature = "camera-3d")]
#[test]
fn camera3d_properties_reject_invalid_endpoints_and_incompatible_projection_types() {
    let (mut world, three) = setup_3d();
    let untyped = world.spawn();
    for value in [0., -1., core::f32::consts::PI, 4.] {
        assert!(matches!(
            acacia_tween::engine::clip_play(
                &clip(TweenTarget::camera_field_of_view(three).unwrap(), value),
                &mut world
            ),
            Err(TweenError::InvalidValue)
        ));
    }
    assert!(matches!(
        acacia_tween::engine::clip_play(
            &clip(TweenTarget::camera_field_of_view(untyped).unwrap(), 1.),
            &mut world
        ),
        Err(TweenError::MissingBinding)
    ));
    assert!(matches!(
        acacia_tween::engine::clip_play(
            &clip(TweenTarget::camera_orthographic_size(three).unwrap(), 1.),
            &mut world
        ),
        Err(TweenError::MissingBinding)
    ));
    assert_eq!(WorldTween::active_count(&world), 0);
}
