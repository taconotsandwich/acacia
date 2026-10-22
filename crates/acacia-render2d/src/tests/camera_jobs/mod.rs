use acacia_core::{AssetId, Entity};
use acacia_ecs::{GlobalTransform2D, World};
use acacia_gpu::api::Color;
use acacia_render::camera::Renderer2DId;
use acacia_render::{
    CameraClearMode, CameraSourceKind, CameraViewport, CameraViewportPixels, CurrentRenderCamera,
    CurrentRenderView, InterleavedCameraJobs, RenderOutputDescriptor, RenderViewSpace,
};
use glam::{Mat4, Quat, Vec2, Vec3};

use super::*;
use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize};
use crate::camera_selection::{
    active_camera2d, active_render_camera2d, camera2d_job, render2d_view, ExclusiveCamera2D,
    Render2DView, RenderCamera2D,
};
use crate::view_uniform::sprite_view_data;

const BACKGROUND: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

fn world() -> World {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world.insert_resource(ScreenSize {
        width: 64,
        height: 64,
    });
    world.insert_resource(PixelsPerUnit(1.0));
    world
}

fn spawn_camera(world: &mut World, camera: Camera2D, position: Vec2) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, camera);
    world.add_component(
        entity,
        GlobalTransform2D {
            position,
            ..Default::default()
        },
    );
    entity
}

fn camera(priority: i32, mode: CameraClearMode) -> Camera2D {
    Camera2D {
        priority,
        clear_mode: mode as u8,
        background_color: BACKGROUND,
        viewport: [0.5, 0.0, 0.5, 1.0],
        ..Default::default()
    }
}

fn render_camera(entity: Entity, camera: Camera2D) -> RenderCamera2D {
    RenderCamera2D {
        entity,
        camera,
        transform: GlobalTransform2D::default(),
    }
}

fn output(camera: &RenderCamera2D, is_main: bool, first: bool) -> RenderOutputDescriptor {
    let view = sprite_view_data(
        camera,
        &ScreenSize {
            width: 64,
            height: 64,
        },
        &PixelsPerUnit(1.0),
    )
    .0;
    camera2d_render_output(camera, is_main, first, view)
}

fn background() -> Color {
    Color {
        r: 0.25,
        g: 0.5,
        b: 0.75,
        a: 1.0,
    }
}

#[test]
fn camera2d_jobs_run_in_ascending_priority_with_the_active_camera_last() {
    let mut world = world();
    let mut spawn = |priority| {
        spawn_camera(
            &mut world,
            camera(priority, CameraClearMode::SolidColor),
            Vec2::ZERO,
        )
    };
    let high = spawn(1);
    let low_first = spawn(0);
    let low_second = spawn(0);
    let high_second = spawn(1);

    let jobs: Vec<Entity> = camera2d_render_jobs(&world)
        .iter()
        .map(|job| job.entity)
        .collect();

    assert_eq!(jobs, vec![low_second, low_first, high_second, high]);
    assert_eq!(
        active_render_camera2d(&world).map(|camera| camera.entity),
        Some(high)
    );
}

#[test]
fn camera2d_jobs_skip_disabled_inactive_and_untransformed_cameras() {
    let mut world = world();
    let drawn = spawn_camera(&mut world, Camera2D::default(), Vec2::ZERO);
    let disabled = spawn_camera(&mut world, Camera2D::default(), Vec2::ZERO);
    world.set_component_enabled::<Camera2D>(disabled, false);
    let inactive = spawn_camera(&mut world, Camera2D::default(), Vec2::ZERO);
    world.set_active(inactive, false);
    let untransformed = world.spawn();
    world.add_component(untransformed, Camera2D::default());

    let jobs: Vec<Entity> = camera2d_render_jobs(&world)
        .iter()
        .map(|job| job.entity)
        .collect();

    assert_eq!(jobs, vec![drawn]);
}

#[test]
fn the_first_clearing_camera2d_clears_the_whole_target_and_names_its_renderer() {
    let mut world = world();
    let renderer = AssetId::from_stable_name("camera_jobs.renderer2d");
    let mut authored = camera(0, CameraClearMode::SolidColor);
    authored.renderer = Renderer2DId(renderer);
    let entity = spawn_camera(&mut world, authored, Vec2::ZERO);
    let job = render_camera(entity, authored);
    let view = sprite_view_data(
        &job,
        &ScreenSize {
            width: 64,
            height: 64,
        },
        &PixelsPerUnit(1.0),
    )
    .0;

    assert_eq!(
        camera2d_render_output(&job, true, true, view),
        RenderOutputDescriptor {
            camera_entity: Some(entity),
            is_main_camera: true,
            viewport: CameraViewport::FULL,
            clear_mode: CameraClearMode::SolidColor,
            color_clear: Some(background()),
            clear_depth: true,
            draws_sky: false,
            environment_effects: acacia_render::camera::EnvironmentEffects::NONE,
            exposure_multiplier: 1.0,
            target_texture: None,
            view: Some(view),
            renderer: Some(renderer),
            kind: Some(CameraSourceKind::Camera2D),
            culling_mask: u32::MAX,
            zone_point: Some(acacia_render::ZonePoint::Point2D(Vec2::ZERO)),
            zone_layers: u32::MAX,
            capture: false,
        }
    );
}

#[test]
fn later_or_non_clearing_camera2ds_render_in_their_own_viewport() {
    let mut world = world();
    for (mode, first, color_clear, clear_depth) in [
        (CameraClearMode::SolidColor, false, Some(background()), true),
        (CameraClearMode::DepthOnly, true, None, true),
        (CameraClearMode::DontClear, true, None, false),
    ] {
        let authored = camera(0, mode);
        let entity = spawn_camera(&mut world, authored, Vec2::ZERO);
        let output = output(&render_camera(entity, authored), false, first);

        assert_eq!(output.viewport, authored.viewport().sanitized(), "{mode:?}");
        assert_eq!(output.clear_mode, mode, "{mode:?}");
        assert_eq!(output.color_clear, color_clear, "{mode:?}");
        assert_eq!(output.clear_depth, clear_depth, "{mode:?}");
        assert!(!output.is_main_camera, "{mode:?}");
        assert_eq!(output.renderer, None, "{mode:?}");
    }
}

#[test]
fn a_skybox_camera2d_clears_with_its_background() {
    let mut world = world();
    let authored = camera(0, CameraClearMode::Sky);
    let entity = spawn_camera(&mut world, authored, Vec2::ZERO);

    let output = output(&render_camera(entity, authored), true, true);

    assert_eq!(output.clear_mode, CameraClearMode::SolidColor);
    assert_eq!(output.color_clear, Some(background()));
    assert_eq!(output.viewport, CameraViewport::FULL);
    assert!(!output.draws_sky);
}

#[test]
fn camera2d_pass_rect_maps_the_camera_viewport_into_the_pass_target() {
    let right_half = CameraViewportPixels {
        x: 32,
        y: 0,
        width: 32,
        height: 64,
    };
    let rect = |x, y, width, height| CameraViewportPixels {
        x,
        y,
        width,
        height,
    };

    assert_eq!(
        camera2d_pass_rect(right_half, (0, 0, 64, 64), None),
        Some(right_half)
    );
    assert_eq!(
        camera2d_pass_rect(right_half, (0, 0, 64, 64), Some((32, 32))),
        Some(rect(16, 0, 16, 32))
    );
    assert_eq!(
        camera2d_pass_rect(right_half, (32, 0, 32, 64), Some((32, 64))),
        Some(rect(0, 0, 32, 64))
    );
    assert_eq!(
        camera2d_pass_rect(rect(0, 0, 16, 16), (32, 0, 32, 64), Some((32, 64))),
        None
    );
}

#[test]
fn the_2d_layer_draws_from_the_view_of_the_output_being_rendered() {
    let mut world = world();
    let rendered = spawn_camera(
        &mut world,
        camera(0, CameraClearMode::SolidColor),
        Vec2::new(10.0, 0.0),
    );
    let active = spawn_camera(
        &mut world,
        camera(1, CameraClearMode::SolidColor),
        Vec2::ZERO,
    );
    let view_projection = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
    world.insert_resource(CurrentRenderView {
        entity: None,
        space: RenderViewSpace::World3D,
        view_projection,
        camera_rotation: Quat::IDENTITY,
        target_texture: None,
    });
    let current = |entity, kind| CurrentRenderCamera {
        entity,
        is_main: false,
        target_texture: None,
        kind,
        culling_mask: 0b10,
    };
    let view = |world: &World| match render2d_view(world) {
        Some(Render2DView::Camera2D(camera)) => {
            Some(Ok((camera.entity, camera.transform.position)))
        }
        Some(Render2DView::World3D {
            culling_mask,
            view_projection,
            ..
        }) => Some(Err((culling_mask, view_projection))),
        None => None,
    };

    let camera3d = world.spawn();
    world.insert_resource(current(Some(rendered), Some(CameraSourceKind::Camera2D)));
    assert_eq!(view(&world), Some(Ok((rendered, Vec2::new(10.0, 0.0)))));
    // No `Camera2D` renders a job of its own, so the active one draws its
    // layer over every output.
    world.insert_resource(current(Some(camera3d), Some(CameraSourceKind::Camera3D)));
    assert_eq!(view(&world), Some(Ok((active, Vec2::ZERO))));
    world.insert_resource(current(None, None));
    assert_eq!(view(&world), Some(Ok((active, Vec2::ZERO))));
    // Each `Camera2D` renders in its own job, so a 3D camera sees the sprites
    // in its world and an output with no camera draws no 2D layer.
    world.insert_resource(InterleavedCameraJobs {
        cameras: |_| Vec::new(),
        render: |_, _, _| {},
        plan: |_, _| None,
    });
    world.insert_resource(current(Some(camera3d), Some(CameraSourceKind::Camera3D)));
    assert_eq!(view(&world), Some(Err((0b10, view_projection))));
    world.insert_resource(current(None, None));
    assert_eq!(view(&world), None);
}

#[test]
fn only_an_exclusive_camera2d_renders_or_is_active() {
    let mut world = world();
    let named = spawn_camera(
        &mut world,
        camera(0, CameraClearMode::SolidColor),
        Vec2::new(10.0, 0.0),
    );
    let outranking = spawn_camera(
        &mut world,
        camera(1, CameraClearMode::SolidColor),
        Vec2::ZERO,
    );
    world.insert_resource(ExclusiveCamera2D(named));

    let jobs: Vec<Entity> = camera2d_render_jobs(&world)
        .iter()
        .map(|job| job.entity)
        .collect();
    assert_eq!(jobs, vec![named]);
    assert_eq!(
        active_camera2d(&world).map(|(entity, _)| entity),
        Some(named)
    );
    assert_eq!(
        active_render_camera2d(&world).map(|camera| camera.entity),
        Some(named)
    );
    assert_eq!(camera2d_job(&world, outranking), None);
}

#[test]
fn a_3d_view_draws_its_world_sprites_when_the_exclusive_camera2d_cannot_render() {
    let mut world = world();
    spawn_camera(
        &mut world,
        camera(1, CameraClearMode::SolidColor),
        Vec2::ZERO,
    );
    let named = spawn_camera(
        &mut world,
        camera(0, CameraClearMode::SolidColor),
        Vec2::ZERO,
    );
    world.set_component_enabled::<Camera2D>(named, false);
    world.insert_resource(ExclusiveCamera2D(named));
    let view_projection = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
    world.insert_resource(CurrentRenderView {
        entity: None,
        space: RenderViewSpace::World3D,
        view_projection,
        camera_rotation: Quat::IDENTITY,
        target_texture: None,
    });
    let camera3d = world.spawn();
    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera3d),
        is_main: true,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: 0b10,
    });

    assert!(camera2d_render_jobs(&world).is_empty());
    assert_eq!(active_render_camera2d(&world), None);
    assert!(matches!(
        render2d_view(&world),
        Some(Render2DView::World3D {
            culling_mask: 0b10,
            view_projection: drawn,
            ..
        }) if drawn == view_projection
    ));
}

#[test]
fn a_camera2d_with_a_target_texture_renders_into_it() {
    let mut world = world();
    let authored = Camera2D {
        target_texture: 7,
        ..camera(0, CameraClearMode::SolidColor)
    };
    let entity = spawn_camera(&mut world, authored, Vec2::ZERO);

    let output = output(&render_camera(entity, authored), true, true);

    assert_eq!(output.target_texture, Some(7));
    assert_eq!(output.view.map(|view| view.target_texture), Some(Some(7)));
}

#[test]
fn each_camera2d_output_carries_its_zone_position_and_layers() {
    let mut world = world();
    let position = Vec2::new(3.0, -4.0);
    let entity = spawn_camera(
        &mut world,
        Camera2D {
            zone_layers: 0b1010,
            ..Default::default()
        },
        position,
    );
    let jobs = camera2d_render_jobs(&world);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].entity, entity);
    let output = output(&jobs[0], true, true);
    assert_eq!(
        output.zone_point,
        Some(acacia_render::ZonePoint::Point2D(position))
    );
    assert_eq!(output.zone_layers, 0b1010);
}
