use super::projection::{camera2d_fit_zoom, camera2d_screen_to_world, camera2d_world_to_screen};
use super::*;
use crate::overlays::{PendingCamera2D, overlay_record_camera_2d};
use acacia_ecs::World;
use acacia_render2d::{PixelsPerUnit, ScreenSize};
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
};
use acacia_scripting_core::types::FfiVec2;

#[test]
fn fitting_and_projection_observe_pending_camera_settings_without_changing_live_world() {
    crate::register();

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let entity = world.spawn();
    world.add_component(entity, Camera2D::default());
    world.insert_resource(ScreenSize {
        width: 1600,
        height: 1200,
    });
    world.insert_resource(PixelsPerUnit(100.0));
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
    assert_eq!(world.get_component::<Camera2D>(entity).unwrap().zoom, 1.0);
    assert_eq!(
        world.get_component::<Camera2D>(entity).unwrap().viewport,
        [0.0, 0.0, 1.0, 1.0]
    );
}

#[test]
fn fitting_ffi_rejects_null_invalid_and_dead_entities() {
    use acacia_scripting_core::abi::Out;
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
    world.insert_resource(ScreenSize {
        width: 800,
        height: 600,
    });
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
