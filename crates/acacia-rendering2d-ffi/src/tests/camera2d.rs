use super::projection::{camera2d_fit_zoom, camera2d_screen_to_world, camera2d_world_to_screen};
use super::*;
use crate::overlays::{PendingCamera2D, overlay_record_camera_2d};
use acacia_core::Vector2;
use acacia_ecs::World;
use acacia_render2d::{PixelsPerUnit, ScreenSize};
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred};
use acacia_scripting_core::types::FfiVec2;

#[test]
fn fitting_and_projection_observe_pending_camera_settings_without_changing_live_world() {
    crate::register();

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let entity = world.spawn();
    world.add_component(entity, Camera2D::default());
    world.insert_resource(ScreenSize::new(1600, 1200));
    world.insert_resource(PixelsPerUnit::new(100.0));
    enter_deferred();
    begin_script_overlay();
    overlay_record_camera_2d(
        entity,
        PendingCamera2D {
            zoom: 2.0,
            viewport_x: 0.25,
            viewport_y: 0.125,
            viewport_width: 0.5,
            viewport_height: 0.5,
            ..Default::default()
        },
    );
    let center = camera2d_world_to_screen(&world, entity, FfiVec2 { x: 0.0, y: 0.0 }).unwrap();
    let corner = camera2d_screen_to_world(&world, entity, FfiVec2 { x: 400.0, y: 150.0 }).unwrap();
    let zoom = camera2d_fit_zoom(&world, entity, FfiVec2 { x: 8.0, y: 6.0 }).unwrap();
    end_script_overlay();
    exit_deferred();
    assert_eq!((center.x, center.y), (800.0, 450.0));
    assert_eq!((corner.x, corner.y), (-2.0, 1.5));
    assert_eq!(zoom, 1.0);
    assert_eq!(world.get_component::<Camera2D>(entity).unwrap().zoom(), 1.0);
    assert_eq!(
        acacia_render2d::engine::camera_2d_viewport_raw(&world.get_component::<Camera2D>(entity).unwrap()),
        [0.0, 0.0, 1.0, 1.0]
    );
}

#[test]
fn fitting_ffi_rejects_null_invalid_and_dead_entities() {
    use acacia_ffi_abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::types::FfiEntity;
    crate::register();
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_scripting_ffi::ScriptingPlugin);

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let entity = world.spawn();
    let dead = world.spawn();
    world.despawn(dead);
    world.add_component(entity, Camera2D::default());
    world.insert_resource(ScreenSize::new(800, 600));
    let (statuses, zoom) = enter_world(&mut world, |_| {
        let ffi_entity = FfiEntity::from(entity);
        let invalid = FfiVec2 { x: -1.0, y: 1.0 };
        let valid = FfiVec2 { x: 8.0, y: 6.0 };
        let mut zoom = -1.0_f32;
        let statuses = [
            acacia_camera2d_fit_zoom(ffi_entity, None, Out::from(&mut zoom)),
            acacia_camera2d_fit_zoom(ffi_entity, Some(&valid), Out::null()),
            acacia_camera2d_fit_zoom(ffi_entity, Some(&invalid), Out::from(&mut zoom)),
            acacia_camera2d_fit_zoom(dead.into(), Some(&valid), Out::from(&mut zoom)),
            acacia_camera2d_fit_zoom(ffi_entity, Some(&valid), Out::from(&mut zoom)),
        ];
        (statuses, zoom)
    })
    .expect("no world is bound");
    assert_eq!(
        statuses,
        [
            StatusCode::InvalidArgument,
            StatusCode::InvalidArgument,
            StatusCode::InvalidArgument,
            StatusCode::EntityDead,
            StatusCode::Ok
        ]
    );
    assert_eq!(zoom, 1.0);
}

/// A camera whose rig moved since propagation projects from where the rig is
/// now.
#[test]
fn projection_follows_a_rig_moved_since_propagation() {
    use acacia_ecs::{Children, Parent, Transform2D, WorldTransform2D};

    crate::register();
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.insert_resource(ScreenSize::new(1600, 1200));
    world.insert_resource(PixelsPerUnit::new(100.0));
    let at = |x, y| Transform2D::identity().with_local_position(Vector2::new(x, y));
    let rig = world.spawn();
    world.add_component(rig, at(1.0, 0.0));
    let camera = world.spawn();
    world.add_component(camera, at(0.0, 2.0));
    world.add_component(camera, Camera2D::default());
    world.set_parent(camera, rig);
    world.propagate_transforms_2d();

    *world.get_component_mut::<Transform2D>(rig).unwrap() = at(5.0, 0.0);

    let center = camera2d_screen_to_world(&world, camera, FfiVec2 { x: 800.0, y: 600.0 }).unwrap();
    assert_eq!((center.x, center.y), (5.0, 2.0));
    let screen = camera2d_world_to_screen(&world, camera, FfiVec2 { x: 5.0, y: 2.0 }).unwrap();
    assert_eq!((screen.x, screen.y), (800.0, 600.0));
}

#[test]
fn deferred_projection_observes_pending_pixel_perfect_letterbox_and_snap_settings() {
    crate::register();

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let entity = world.spawn();
    world.add_component(entity, Camera2D::default());
    world.insert_resource(ScreenSize::new(1920, 1200));
    world.insert_resource(PixelsPerUnit::new(16.0));
    enter_deferred();
    begin_script_overlay();
    overlay_record_camera_2d(
        entity,
        PendingCamera2D {
            zoom: 1.0,
            viewport_x: 0.0,
            viewport_y: 0.0,
            viewport_width: 1.0,
            viewport_height: 1.0,
            scaling_mode: 1,
            framing_mode: 0,
            pixel_snap_mode: 1,
            reference_width: 320,
            reference_height: 180,
            ..Default::default()
        },
    );
    let top_center = camera2d_world_to_screen(&world, entity, FfiVec2 { x: 0.0, y: 5.625 }).unwrap();
    let fit = camera2d_fit_zoom(&world, entity, FfiVec2 { x: 10.0, y: 5.625 }).unwrap();
    end_script_overlay();
    exit_deferred();
    assert_eq!((top_center.x, top_center.y), (960.0, 60.0));
    assert_eq!(fit, 2.0);
}

#[test]
fn camera_2d_projection_honors_project_default_pixel_snap_mode() {
    use acacia_ecs::WorldTransform2D;
    use acacia_render2d::engine::PixelPerfectDefaults;
    use acacia_render2d::{PixelSnapMode, PixelUpscaleFilter};
    use glam::Vec2;

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(ScreenSize::new(320, 180));
    world.insert_resource(PixelsPerUnit::new(100.0));
    world.insert_resource(PixelPerfectDefaults {
        pixel_snap_mode: PixelSnapMode::Transform,
        upscale_filter: PixelUpscaleFilter::Nearest,
    });

    let inherited = world.spawn();
    world.add_component(inherited, Camera2D::default());
    world.add_component(
        inherited,
        acacia_ecs::engine::world_transform_2d(Vec2::new(0.004, 0.0), 0.0, Vec2::ONE),
    );

    let explicit_none = world.spawn();
    world.add_component(
        explicit_none,
        Camera2D::default().with_pixel_snap_mode(Some(PixelSnapMode::None)),
    );
    world.add_component(
        explicit_none,
        acacia_ecs::engine::world_transform_2d(Vec2::new(0.004, 0.0), 0.0, Vec2::ONE),
    );

    // Inherited Transform snap snaps camera center from 0.004 to 0.0 -> world 0.0 lands at screen x=160.0.
    let snapped = camera2d_world_to_screen(&world, inherited, FfiVec2 { x: 0.0, y: 0.0 }).unwrap();
    assert!((snapped.x - 160.0).abs() < 1e-4, "snapped.x={}", snapped.x);

    // Explicit None leaves camera at 0.004 -> world 0.0 lands at screen x=159.6.
    let unsnapped = camera2d_world_to_screen(&world, explicit_none, FfiVec2 { x: 0.0, y: 0.0 }).unwrap();
    assert!((unsnapped.x - 159.6).abs() < 1e-4, "unsnapped.x={}", unsnapped.x);
}
