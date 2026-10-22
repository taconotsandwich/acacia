//! Coverage for `camera_render_jobs` guard branches not hit by the tests in
//! the module above: disabled cameras, an empty camera set, and overlay
//! cameras when no `CameraOverlayStack` resource exists. It also covers the
//! exposure each job resolves for the frame.

use super::*;
use acacia_ecs::World;
use acacia_render3d::Projection;

fn make_camera() -> Camera3D {
    Camera3D {
        projection: Projection::Perspective {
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
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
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
    world.add_component(enabled, GlobalTransform3D::identity());

    let disabled = world.spawn();
    world.add_component(
        disabled,
        Camera3D {
            priority: 2,
            ..make_camera()
        },
    );
    world.add_component(disabled, GlobalTransform3D::identity());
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
    world.add_component(overlay, GlobalTransform3D::identity());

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
    world.add_component(base, GlobalTransform3D::identity());

    let overlay = world.spawn();
    world.add_component(
        overlay,
        Camera3D {
            priority: 100,
            render_type: CameraRenderType::Overlay,
            ..make_camera()
        },
    );
    world.add_component(overlay, GlobalTransform3D::identity());

    let mut stack = CameraOverlayStack::default();
    stack.add_overlay(base, overlay);
    world.insert_resource(stack);

    world.set_component_enabled::<Camera3D>(overlay, false);
    let jobs = camera_render_jobs(&world);
    assert_eq!(
        jobs.iter().map(|job| job.entity).collect::<Vec<_>>(),
        vec![base]
    );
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
    world.add_component(named, GlobalTransform3D::identity());

    let authored = world.spawn();
    world.add_component(
        authored,
        Camera3D {
            priority: 5,
            clear_mode: CameraClearMode::DontClear,
            ..make_camera()
        },
    );
    world.add_component(authored, GlobalTransform3D::identity());
    world.insert_resource(ExclusiveCamera3D(named));

    let jobs = camera_render_jobs(&world);
    assert_eq!(
        jobs.iter().map(|job| job.entity).collect::<Vec<_>>(),
        vec![named]
    );
    assert!(jobs[0].is_main);

    world.set_component_enabled::<Camera3D>(named, false);
    assert!(camera_render_jobs(&world).is_empty());
    assert!(matches!(
        active_camera_settings(&world).clear_mode,
        CameraClearMode::SolidColor
    ));
}

/// Another camera kind's jobs render among the Camera3D jobs by priority:
/// before a base camera of higher priority, and after one of equal priority
/// and its overlays.
#[test]
fn other_kind_jobs_render_among_camera3d_jobs_by_priority() {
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
        world.add_component(entity, GlobalTransform3D::identity());
        entity
    };
    let low = spawn(0, CameraRenderType::Base);
    let overlay = spawn(100, CameraRenderType::Overlay);
    let high = spawn(2, CameraRenderType::Base);
    let mut stack = CameraOverlayStack::default();
    stack.add_overlay(low, overlay);
    world.insert_resource(stack);
    let [before, tied, between, after] = [(); 4].map(|()| world.spawn());

    let jobs = frame_jobs(
        camera_render_jobs(&world),
        vec![(before, -1), (tied, 0), (between, 1), (after, 5)],
    );

    let order: Vec<(Entity, bool)> = jobs
        .iter()
        .map(|job| match job {
            FrameJob::Camera3D(job) => (job.entity, job.is_main),
            FrameJob::Interleaved(entity) => (*entity, false),
        })
        .collect();
    assert_eq!(
        order,
        vec![
            (before, false),
            (low, false),
            (overlay, false),
            (tied, false),
            (between, false),
            (high, true),
            (after, false),
        ]
    );
}

/// With no Camera3D job every other-kind job still renders, in its order.
#[test]
fn other_kind_jobs_render_without_camera3d_jobs() {
    let mut world = setup();
    let [first, second] = [(); 2].map(|()| world.spawn());

    let jobs = frame_jobs(Vec::new(), vec![(first, 1), (second, 3)]);

    let order: Vec<Entity> = jobs
        .iter()
        .filter_map(|job| match job {
            FrameJob::Interleaved(entity) => Some(*entity),
            FrameJob::Camera3D(_) => None,
        })
        .collect();
    assert_eq!(jobs.len(), 2);
    assert_eq!(order, vec![first, second]);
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
    world.add_component(entity, GlobalTransform3D::identity());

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
    world.insert_resource(acacia_render::RenderPipelineSettings {
        default_camera3d_exposure_mode: acacia_render::camera::ExposureMode::Automatic,
        ..Default::default()
    });
    let camera = make_camera();
    assert_eq!(camera.exposure.mode, None);
    let entity = world.spawn();
    world.add_component(entity, camera.clone());
    world.add_component(entity, GlobalTransform3D::identity());
    let authored = camera
        .exposure
        .exposure_multiplier_at(camera.exposure.ev100);
    assert_eq!(
        camera_render_jobs(&world)[0].settings.pre_exposure,
        authored
    );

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
        assert_eq!(output.environment_effects, camera.environment_effects);
        assert_eq!(output.draws_sky, bits & EnvironmentEffects::SKY.bits() != 0);
        let overlay =
            overlay_camera_settings(&world, entity, &camera).render_output(None, false, None);
        assert_eq!(overlay.environment_effects, camera.environment_effects);
        assert!(!overlay.draws_sky);
    }
}
