use super::*;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::ffi::world_ptr::{cross_world, enter_world};

mod dom;
mod media_preferences;
mod mount;
mod render_texture;

#[derive(acacia_ecs::Component)]
#[component(clone = never)]
struct TestCameraTarget;

fn is_test_camera_target(world: &World, target: acacia_core::Entity) -> bool {
    world.get_component::<TestCameraTarget>(target).is_some()
}

fn setup() -> World {
    let mut world = World::new();
    world.register_component::<acacia_ui_mount::UICanvas>("UICanvas");
    world.insert_resource(acacia_ui_mount::UIDocumentStore::new());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world
}

fn default_ffi_canvas() -> FfiUICanvas {
    FfiUICanvas {
        document_id: [0; 16],
        render_mode: 0,
        scale_mode: 0,
        target_window: 0,
        sort_layer: 1,
        sort_order: 0,
        target_camera: 0,
        world_placement: 0,
        reference_resolution_x: 960.0,
        reference_resolution_y: 540.0,
        screen_match_mode: 0,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size_x: 1.0,
        world_size_y: 1.0,
        depth_test: 1,
        face_camera: 0,
        integer_scale: 0,
        frame_mode: 0,
    }
}

/// What the FFI reports for the canvas on `entity`.
fn canvas_of(entity: FfiEntity) -> Result<FfiUICanvas, StatusCode> {
    let mut out = FfiUICanvas {
        target_camera: u64::MAX,
        ..default_ffi_canvas()
    };
    match acacia_ui_canvas_get(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

#[test]
fn canvas_get_no_world() {
    assert_eq!(canvas_of(FfiEntity(1)).err(), Some(StatusCode::InternalError));
}

#[test]
fn canvas_get_null_ptr() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let status = acacia_ui_canvas_get(FfiEntity(1), Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            acacia_scripting_core::error_buffer::peek_last_error(),
            "out_data: null pointer"
        );
        assert_eq!(acacia_ui_canvas_set(FfiEntity(1), None), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_scripting_core::error_buffer::peek_last_error(),
            "data: null pointer"
        );
    })
    .expect("no world is bound");
}

#[test]
fn canvas_add_get_set_round_trips_target_camera() {
    let mut world = setup();
    world.register_component::<TestCameraTarget>("TestCameraTarget");
    // A canvas target camera is only valid once a render backend has registered
    // its target validator, the way a renderer does at startup.
    let mut camera_providers = acacia_render::CameraViewportProviders::new();
    camera_providers.register_target_validator(is_test_camera_target);
    world.insert_resource(camera_providers);
    enter_world(&mut world, |scope| {
        let canvas_entity = scope.with_mut(|world| world.spawn());
        let camera_entity = scope.with_mut(|world| world.spawn());
        scope.with_mut(|world| world.add_component(camera_entity, TestCameraTarget));

        let mut data = default_ffi_canvas();
        data.document_id = [3; 16];
        data.render_mode = render_mode_to_u8(acacia_ui_mount::RenderMode::ScreenSpaceCamera);
        data.sort_order = 7;
        data.target_camera = FfiEntity::from(camera_entity).0;

        let status = acacia_ui_canvas_add(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::Ok);

        let out = canvas_of(FfiEntity::from(canvas_entity)).expect("the canvas reads back");
        assert_eq!(out.target_camera, FfiEntity::from(camera_entity).0);
        assert_eq!(out.sort_order, 7);

        data.target_camera = 0;
        let status = acacia_ui_canvas_set(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::InvalidArgument);

        data.render_mode = render_mode_to_u8(acacia_ui_mount::RenderMode::ScreenSpaceOverlay);
        let status = acacia_ui_canvas_set(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::Ok);

        let out = canvas_of(FfiEntity::from(canvas_entity)).expect("the canvas reads back");
        assert_eq!(out.target_camera, 0);
    })
    .expect("no world is bound");
}

#[test]
fn canvas_add_rejects_screen_space_camera_without_target_camera() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let canvas_entity = scope.with_mut(|world| world.spawn());
        let mut data = default_ffi_canvas();
        data.document_id = [4; 16];
        data.render_mode = render_mode_to_u8(acacia_ui_mount::RenderMode::ScreenSpaceCamera);

        let status = acacia_ui_canvas_add(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn canvas_add_rejects_world_space_without_world_placement() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let canvas_entity = scope.with_mut(|world| world.spawn());
        let mut data = default_ffi_canvas();
        data.document_id = [5; 16];
        data.render_mode = render_mode_to_u8(acacia_ui_mount::RenderMode::WorldSpace);

        let status = acacia_ui_canvas_add(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn canvas_add_get_round_trips_constant_physical_size() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let canvas_entity = scope.with_mut(|world| world.spawn());
        let mut data = default_ffi_canvas();
        data.document_id = [6; 16];
        data.scale_mode = scale_mode_to_u8(acacia_ui_mount::CanvasScaleMode::ConstantPhysicalSize);

        let status = acacia_ui_canvas_add(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::Ok);
        let out = canvas_of(FfiEntity::from(canvas_entity)).expect("the canvas reads back");
        assert_eq!(out.scale_mode, 2);
    })
    .expect("no world is bound");
}

#[test]
fn canvas_add_get_round_trips_every_setting() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let canvas_entity = scope.with_mut(|world| world.spawn());
        let data = FfiUICanvas {
            document_id: [8; 16],
            scale_mode: 1,
            sort_layer: 3,
            sort_order: -2,
            reference_resolution_x: 1280.0,
            reference_resolution_y: 720.0,
            screen_match_mode: 2,
            match_width_or_height: 0.25,
            pixels_per_unit: 50.0,
            world_size_x: 2.0,
            world_size_y: 3.0,
            depth_test: 0,
            face_camera: 1,
            integer_scale: 1,
            frame_mode: 1,
            ..default_ffi_canvas()
        };
        let status = acacia_ui_canvas_add(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let canvas = world
                .get_component::<acacia_ui_mount::UICanvas>(canvas_entity)
                .expect("the canvas is added");
            assert_eq!(
                canvas.scale_mode(),
                acacia_ui_mount::CanvasScaleMode::ScaleWithScreenSize
            );
            assert_eq!(
                canvas.screen_match_mode(),
                acacia_ui_mount::CanvasScreenMatchMode::Shrink
            );
            assert!(!canvas.depth_test());
            assert!(canvas.face_camera());
            assert!(canvas.integer_scale());
            assert_eq!(canvas.frame_mode(), acacia_ui_mount::CanvasFrameMode::CameraFrame);
        });
        let out = canvas_of(FfiEntity::from(canvas_entity)).expect("the canvas reads back");
        assert_eq!(out.document_id, [8; 16]);
        assert_eq!(out.scale_mode, 1);
        assert_eq!((out.sort_layer, out.sort_order), (3, -2));
        assert_eq!(
            (out.reference_resolution_x, out.reference_resolution_y),
            (1280.0, 720.0)
        );
        assert_eq!(out.screen_match_mode, 2);
        assert_eq!(out.match_width_or_height, 0.25);
        assert_eq!(out.pixels_per_unit, 50.0);
        assert_eq!((out.world_size_x, out.world_size_y), (2.0, 3.0));
        assert_eq!(
            (out.depth_test, out.face_camera, out.integer_scale, out.frame_mode),
            (0, 1, 1, 1)
        );
    })
    .expect("no world is bound");
}

#[test]
fn canvas_add_refuses_each_world_setting_out_of_range() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let canvas_entity = FfiEntity::from(scope.with_mut(|world| world.spawn()));
        let resolution = "reference_resolution must be finite and greater than zero";
        let matching = "match_width_or_height must be finite and between 0 and 1";
        let density = "pixels_per_unit must be finite and greater than zero";
        let size = "world_size must be finite and greater than zero";
        let integer_scale = "integer_scale must be 0 or 1";
        let frame_mode = "invalid frame mode";
        type Flaw = fn(&mut FfiUICanvas);
        let flaws: [(Flaw, &str); 11] = [
            (|data| data.reference_resolution_x = f32::NAN, resolution),
            (|data| data.reference_resolution_y = f32::INFINITY, resolution),
            (|data| data.reference_resolution_y = 0.0, resolution),
            (|data| data.match_width_or_height = 1.5, matching),
            (|data| data.match_width_or_height = -0.5, matching),
            (|data| data.match_width_or_height = f32::NAN, matching),
            (|data| data.pixels_per_unit = 0.0, density),
            (|data| data.world_size_x = f32::NAN, size),
            (|data| data.world_size_y = -1.0, size),
            (|data| data.integer_scale = 2, integer_scale),
            (|data| data.frame_mode = 2, frame_mode),
        ];
        for (flaw, error) in flaws {
            let mut data = default_ffi_canvas();
            flaw(&mut data);
            assert_eq!(
                acacia_ui_canvas_add(canvas_entity, Some(&data)),
                StatusCode::InvalidArgument,
                "{error}"
            );
            assert_eq!(acacia_scripting_core::error_buffer::peek_last_error(), error);
        }
        assert_eq!(
            canvas_of(canvas_entity).err(),
            Some(StatusCode::ComponentNotFound),
            "a refused canvas is not added"
        );

        let edge = FfiUICanvas {
            match_width_or_height: 1.0,
            ..default_ffi_canvas()
        };
        assert_eq!(acacia_ui_canvas_add(canvas_entity, Some(&edge)), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn canvas_add_names_why_a_world_placement_is_refused() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let canvas_entity = FfiEntity::from(scope.with_mut(|world| world.spawn()));
        let bare = scope.with_mut(|world| world.spawn());
        let gone = scope.with_mut(|world| world.spawn());
        scope.with_mut(|world| assert!(world.despawn(gone)));

        for (placement, error) in [
            (gone, "world placement entity is not alive"),
            (bare, "world placement entity has no transform in an enabled dimension"),
        ] {
            let data = FfiUICanvas {
                render_mode: render_mode_to_u8(acacia_ui_mount::RenderMode::WorldSpace),
                world_placement: FfiEntity::from(placement).0,
                ..default_ffi_canvas()
            };
            assert_eq!(
                acacia_ui_canvas_add(canvas_entity, Some(&data)),
                StatusCode::InvalidArgument,
                "{error}"
            );
            assert_eq!(acacia_scripting_core::error_buffer::peek_last_error(), error);
        }
    })
    .expect("no world is bound");
}

#[test]
fn canvas_remove_no_component() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let e = scope.with_mut(|world| world.spawn());
        let ffi_e = FfiEntity::from(e);
        let status = acacia_ui_canvas_remove(ffi_e);
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn unified_events_drain_names_a_bad_output_buffer() {
    let mut info = acacia_events::FfiEngineEventBatchInfo::default();
    for (capacity, error) in [
        (-1, "out_events: negative length -1"),
        (4, "out_events: null pointer with length 4"),
    ] {
        // SAFETY: a null buffer with a nonzero capacity is refused before it
        // is touched.
        let status = unsafe {
            acacia_scripting_core::ffi::events::acacia_events_drain(
                acacia_events::EventBlock::UI_MASK,
                0,
                0,
                0,
                core::ptr::null_mut(),
                capacity,
                core::ptr::null_mut(),
                0,
                Out::from(&mut info),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_scripting_core::error_buffer::peek_last_error(), error);
    }
}

#[test]
fn canvas_clock_ffi_defaults_by_space_and_allows_override_and_reset() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let overlay = scope.with_mut(|world| world.spawn());
        let mut data = default_ffi_canvas();
        data.document_id = [7; 16];
        assert_eq!(
            acacia_ui_canvas_add(FfiEntity::from(overlay), Some(&data)),
            StatusCode::Ok
        );

        let mut buf = [0_u8; 64];
        let mut len = 0_u32;
        // SAFETY: `buf` (64 writable bytes), `len`, and static name slices match their declared lengths.
        unsafe {
            assert_eq!(
                acacia_ui_canvas_get_clock(FfiEntity::from(overlay), buf.as_mut_ptr(), 64, Out::from(&mut len)),
                StatusCode::Ok
            );
            assert_eq!(len, 0);
            assert_eq!(
                acacia_ui_canvas_get_effective_clock(
                    FfiEntity::from(overlay),
                    buf.as_mut_ptr(),
                    64,
                    Out::from(&mut len)
                ),
                StatusCode::Ok
            );
            assert_eq!(&buf[..len as usize], b"real");

            assert_eq!(
                acacia_ui_canvas_set_clock(FfiEntity::from(overlay), b"ui".as_ptr(), 2),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_ui_canvas_get_clock(FfiEntity::from(overlay), buf.as_mut_ptr(), 64, Out::from(&mut len)),
                StatusCode::Ok
            );
            assert_eq!(&buf[..len as usize], b"ui");
            assert_eq!(
                acacia_ui_canvas_get_effective_clock(
                    FfiEntity::from(overlay),
                    buf.as_mut_ptr(),
                    64,
                    Out::from(&mut len)
                ),
                StatusCode::Ok
            );
            assert_eq!(&buf[..len as usize], b"ui");

            // Empty name clears the override back to space default.
            assert_eq!(
                acacia_ui_canvas_set_clock(FfiEntity::from(overlay), core::ptr::null(), 0),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_ui_canvas_get_clock(FfiEntity::from(overlay), buf.as_mut_ptr(), 64, Out::from(&mut len)),
                StatusCode::Ok
            );
            assert_eq!(len, 0);
            assert_eq!(
                acacia_ui_canvas_get_effective_clock(
                    FfiEntity::from(overlay),
                    buf.as_mut_ptr(),
                    64,
                    Out::from(&mut len)
                ),
                StatusCode::Ok
            );
            assert_eq!(&buf[..len as usize], b"real");
        }
    })
    .expect("no world is bound");
}
