//! Coverage for `camera_render_jobs` guard branches not hit by the tests in
//! the module above: disabled cameras, an empty camera set, and overlay
//! cameras when no `CameraOverlayStack` resource exists. It also covers the
//! exposure each job resolves for the frame.

use super::*;
use acacia_ecs::World;
use acacia_render3d::ProjectionType;

fn make_camera() -> Camera3D {
    Camera3D {
        projection_type: ProjectionType::Perspective {
            fov_y: std::f32::consts::FRAC_PI_2,
            aspect: 1.0,
            near: 0.1,
            far: 100.0,
        },
        ..Default::default()
    }
}

fn setup() -> World {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world
}

/// A disabled base camera is filtered out by the `enabled` guard.
#[test]
fn excludes_disabled_camera() {
    let mut world = setup();

    let enabled = world.spawn();
    world.add_component(
        enabled,
        Camera3D {
            priority: 1,
            ..make_camera()
        },
    );
    world.add_component(enabled, WorldTransform3D::identity());

    let disabled = world.spawn();
    world.add_component(
        disabled,
        Camera3D {
            priority: 2,
            ..make_camera()
        },
    );
    world.add_component(disabled, WorldTransform3D::identity());
    world.set_component_enabled::<Camera3D>(disabled, false);

    let jobs = camera_render_jobs(&world);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].entity, enabled);
}

/// No cameras at all yields no render jobs.
#[test]
fn empty_without_cameras() {
    let world = setup();
    assert!(camera_render_jobs(&world).is_empty());
}

/// An overlay camera produces no job when no `CameraOverlayStack` resource
/// exists (distinct from the empty-stack case).
#[test]
fn excludes_overlay_without_stack_resource() {
    let mut world = setup();

    let overlay = world.spawn();
    world.add_component(
        overlay,
        Camera3D {
            priority: 100,
            render_type: CameraRenderType::Overlay,
            ..make_camera()
        },
    );
    world.add_component(overlay, WorldTransform3D::identity());

    // Deliberately insert no CameraOverlayStack resource.
    assert!(camera_render_jobs(&world).is_empty());
}

/// A disabled overlay is filtered out even when registered in the stack.
#[test]
fn excludes_disabled_overlay_in_stack() {
    let mut world = setup();

    let base = world.spawn();
    world.add_component(
        base,
        Camera3D {
            priority: 5,
            ..make_camera()
        },
    );
    world.add_component(base, WorldTransform3D::identity());

    let overlay = world.spawn();
    world.add_component(
        overlay,
        Camera3D {
            priority: 100,
            render_type: CameraRenderType::Overlay,
            ..make_camera()
        },
    );
    world.add_component(overlay, WorldTransform3D::identity());

    let mut stack = CameraOverlayStack::default();
    stack.add_overlay(base, overlay);
    world.insert_resource(stack);

    world.set_component_enabled::<Camera3D>(overlay, false);
    let jobs = camera_render_jobs(&world);
    assert_eq!(jobs.iter().map(|job| job.entity).collect::<Vec<_>>(), vec![base]);
}

/// Only an exclusive camera renders; the cameras it excludes keep their own
/// enable state, and none of them takes over when it is disabled.
#[test]
fn renders_only_the_exclusive_camera() {
    let mut world = setup();

    let named = world.spawn();
    world.add_component(
        named,
        Camera3D {
            priority: 1,
            ..make_camera()
        },
    );
    world.add_component(named, WorldTransform3D::identity());

    let authored = world.spawn();
    world.add_component(
        authored,
        Camera3D {
            priority: 5,
            clear_mode: CameraClearMode::DontClear,
            ..make_camera()
        },
    );
    world.add_component(authored, WorldTransform3D::identity());
    world.insert_resource(ExclusiveCamera3D(named));

    let jobs = camera_render_jobs(&world);
    assert_eq!(jobs.iter().map(|job| job.entity).collect::<Vec<_>>(), vec![named]);
    assert!(jobs[0].is_main);

    world.set_component_enabled::<Camera3D>(named, false);
    assert!(camera_render_jobs(&world).is_empty());
    assert!(matches!(
        active_camera_settings(&world).clear_mode,
        CameraClearMode::SolidColor
    ));
}

/// Each Camera3D job renders at its priority, and an overlay right after its
/// base camera at the base's priority, so another kind's camera of equal
/// priority renders after both.
#[test]
fn camera3d_cameras_carry_each_overlay_at_its_base_priority() {
    let mut world = setup();
    let mut spawn = |priority, render_type| {
        let entity = world.spawn();
        world.add_component(
            entity,
            Camera3D {
                priority,
                render_type,
                ..make_camera()
            },
        );
        world.add_component(entity, WorldTransform3D::identity());
        entity
    };
    let low = spawn(0, CameraRenderType::Base);
    let overlay = spawn(100, CameraRenderType::Overlay);
    let high = spawn(2, CameraRenderType::Base);
    let mut stack = CameraOverlayStack::default();
    stack.add_overlay(low, overlay);
    world.insert_resource(stack);

    let order: Vec<(i32, Option<Entity>, bool)> = frame_plan::camera_3d_cameras(&world)
        .into_iter()
        .map(|(priority, output)| (priority, output.camera_entity(), output.is_main_camera()))
        .collect();
    assert_eq!(
        order,
        vec![(0, Some(low), false), (0, Some(overlay), false), (2, Some(high), true)]
    );
}

/// A Physical camera's job exposes for its shutter as cut to the frame the
/// world measured, not for the shutter as authored.
#[test]
fn physical_camera_job_exposes_for_the_measured_frame() {
    let mut world = setup();
    let mut time = acacia_app::Time::new();
    time.advance_seconds_before_schedule(1.0 / 60.0);
    world.insert_resource(time);

    let mut camera = make_camera();
    camera.exposure.mode = Some(acacia_render::camera::ExposureMode::Physical);
    camera.shutter_time = 1.0 / 50.0;
    let entity = world.spawn();
    world.add_component(entity, camera.clone());
    world.add_component(entity, WorldTransform3D::identity());

    let jobs = camera_render_jobs(&world);
    assert_eq!(jobs.len(), 1);
    let exposure = jobs[0].settings.pre_exposure;
    let at = |frame_interval| {
        let ev100 = camera.physical_ev100(frame_interval).unwrap();
        camera.exposure.exposure_multiplier_at(ev100)
    };
    assert_eq!(exposure, at(Some(1.0 / 60.0)));
    assert_ne!(exposure, at(None));
    assert_eq!(active_camera_settings(&world).pre_exposure, exposure);
}

/// A camera that names no exposure mode follows the project's, and an
/// Automatic one exposes at the EV100 it adapted to.
#[test]
fn camera_jobs_expose_at_the_adapted_ev100() {
    let mut world = setup();
    world.insert_resource(acacia_render::AcaciaRenderPipelineAsset {
        default_camera3d_exposure_mode: acacia_render::camera::ExposureMode::Automatic,
        ..Default::default()
    });
    let camera = make_camera();
    assert_eq!(camera.exposure.mode, None);
    let entity = world.spawn();
    world.add_component(entity, camera.clone());
    world.add_component(entity, WorldTransform3D::identity());
    let authored = camera.exposure.exposure_multiplier_at(camera.exposure.ev100);
    assert_eq!(camera_render_jobs(&world)[0].settings.pre_exposure, authored);

    let mut automatic = acacia_render3d::AutomaticExposure::default();
    automatic.set(entity, 6.0);
    world.insert_resource(automatic);
    let adapted = camera.exposure.exposure_multiplier_at(6.0);
    assert_ne!(adapted, authored);
    assert_eq!(camera_render_jobs(&world)[0].settings.pre_exposure, adapted);
    assert_eq!(active_camera_settings(&world).pre_exposure, adapted);
}

#[test]
fn camera_outputs_keep_their_own_environment_masks() {
    use acacia_render::EnvironmentEffects;
    let mut world = setup();
    let entity = world.spawn();
    for bits in 0..=EnvironmentEffects::ALL.bits() {
        let camera = Camera3D {
            environment_effects: EnvironmentEffects::from_bits(bits).unwrap(),
            ..make_camera()
        };
        let settings = camera_settings(&world, entity, &camera);
        let output = settings.render_output(None, false, None);
        assert_eq!(output.environment_effects(), camera.environment_effects);
        assert_eq!(output.draws_sky(), bits & EnvironmentEffects::SKY.bits() != 0);
        let overlay = overlay_camera_settings(&world, entity, &camera).render_output(None, false, None);
        assert_eq!(overlay.environment_effects(), camera.environment_effects);
        assert!(!overlay.draws_sky());
    }
}
