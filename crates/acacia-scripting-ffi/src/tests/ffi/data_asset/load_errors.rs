use super::*;
use acacia_scripting_core::error_buffer::{peek_last_error, set_last_error};
use acacia_scripting_core::ffi::world_ptr::enter_world;

const FIELD_ERROR: &str = "blocks[0].id: Expected an integer, found the number 1.5.";

fn report_field_error() -> i32 {
    // SAFETY: `FIELD_ERROR` is readable for its whole length.
    let status =
        unsafe { acacia_data_report_load_error(FIELD_ERROR.as_ptr(), FIELD_ERROR.len() as i32) };
    assert_eq!(status, StatusCode::Ok);
    -2
}

extern "C" fn reporting_load_fn(_: *const u8, _: i32, _: u64, _: *const u8, _: i32) -> i32 {
    report_field_error()
}

extern "C" fn reporting_reload_fn(_: *const u8, _: i32, _: *const u8, _: i32) -> i32 {
    report_field_error()
}

extern "C" fn silent_reload_fn(_: *const u8, _: i32, _: *const u8, _: i32) -> i32 {
    1
}

fn dispatch(world: &mut acacia_ecs::World, reload: bool) -> StatusCode {
    let id = "ability";
    let payload = bake("type = \"MobStatsData\"\nhp = 7\n");
    // A stale message from an earlier failure must not stand in for this one.
    set_last_error("stale");
    // SAFETY: `id` and `payload` are live for their whole lengths.
    enter_world(world, |_| unsafe {
        if reload {
            acacia_data_reload(
                id.as_ptr(),
                id.len() as i32,
                payload.as_ptr(),
                payload.len() as i32,
            )
        } else {
            acacia_data_load(
                id.as_ptr(),
                id.len() as i32,
                payload.as_ptr(),
                payload.len() as i32,
            )
        }
    })
    .expect("no world is bound")
}

fn world_with(dispatcher: DataDispatcher) -> acacia_ecs::World {
    let mut world = acacia_ecs::World::new();
    install_test_data_bridge(&mut world, &["MobStatsData"]);
    world.insert_resource(dispatcher);
    world
}

#[test]
fn a_failed_managed_load_reports_the_error_the_managed_side_sent() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for reload in [false, true] {
        let mut world = world_with(DataDispatcher {
            load: Some(reporting_load_fn),
            evict: None,
            reload: Some(reporting_reload_fn),
        });

        assert_eq!(dispatch(&mut world, reload), StatusCode::InternalError);
        assert_eq!(peek_last_error(), FIELD_ERROR, "reload: {reload}");
        assert!(world.resource::<DataAssetStore>().get("ability").is_none());
    }
}

#[test]
fn a_failed_managed_load_without_a_report_names_the_operation() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut world = world_with(DataDispatcher {
        load: Some(failing_load_fn),
        evict: None,
        reload: Some(silent_reload_fn),
    });

    assert_eq!(dispatch(&mut world, false), StatusCode::InternalError);
    assert_eq!(peek_last_error(), "managed data load failed");
    assert_eq!(dispatch(&mut world, true), StatusCode::InternalError);
    assert_eq!(peek_last_error(), "managed data reload failed");
}

#[test]
fn a_report_with_a_bad_message_is_an_invalid_argument() {
    // SAFETY: a null pointer with a nonzero length is rejected before any read.
    let status = unsafe { acacia_data_report_load_error(std::ptr::null(), 4) };

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "message_ptr: null pointer with length 4");
}
