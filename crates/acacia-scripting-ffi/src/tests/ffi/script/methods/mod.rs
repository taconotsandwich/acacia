use std::sync::Arc;

use super::*;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

const DOOR: u64 = 7;
const GATE: u64 = 8;

/// A method table whose invoke function answers by method name, so each
/// failure kind can be driven through the export.
fn world_with_methods() -> World {
    let mut methods = NativeScriptMethods::new(Arc::new(|world, entity, script_type, method| {
        assert!(world.is_alive(entity));
        assert_eq!(script_type, ScriptTypeId::from_raw_unchecked(DOOR));
        match method {
            "open" => Ok(()),
            "missing_script" => Err(NativeMethodFailure::MissingScript),
            "unknown_method" => Err(NativeMethodFailure::UnknownMethod),
            "unknown_script" => Err(NativeMethodFailure::UnknownScript),
            _ => Err(NativeMethodFailure::Faulted),
        }
    }));
    methods.register(
        "game::Door",
        ScriptTypeId::from_raw_unchecked(DOOR),
        vec!["open".into()],
    );
    methods.register(
        "game::Gate",
        ScriptTypeId::from_raw_unchecked(GATE),
        vec!["lift".into()],
    );
    methods.register("other::Gate", ScriptTypeId::from_raw_unchecked(9), vec!["lift".into()]);
    let mut world = World::new();
    world.insert_resource(methods);
    world
}

fn lookup(type_name: &str, method: &str) -> (StatusCode, u32, u64, u8) {
    let (mut matched, mut script_type, mut has_method) = (99, 99, 99);
    // SAFETY: both strings are live for the call and the outputs are locals.
    let status = unsafe {
        acacia_native_script_method_lookup(
            type_name.as_ptr(),
            type_name.len() as i32,
            method.as_ptr(),
            method.len() as i32,
            Out::from(&mut matched),
            Out::from(&mut script_type),
            Out::from(&mut has_method),
        )
    };
    (status, matched, script_type, has_method)
}

fn invoke(entity: FfiEntity, script_type: u64, method: &str) -> StatusCode {
    // SAFETY: `method` is live for the call.
    unsafe {
        acacia_native_script_invoke_method(
            entity,
            FfiScriptTypeId(script_type),
            method.as_ptr(),
            method.len() as i32,
        )
    }
}

#[test]
fn lookup_reports_no_match_without_a_world_or_tables() {
    assert_eq!(lookup("Door", "open"), (StatusCode::Ok, 0, 0, 0));
    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(lookup("Door", "open"), (StatusCode::Ok, 0, 0, 0));
    })
    .expect("no world is bound");
}

#[test]
fn lookup_resolves_full_simple_and_shared_names() {
    let mut world = world_with_methods();
    enter_world(&mut world, |_| {
        assert_eq!(lookup("game::Door", "open"), (StatusCode::Ok, 1, DOOR, 1));
        assert_eq!(lookup("Door", "open"), (StatusCode::Ok, 2, DOOR, 1));
        assert_eq!(lookup("Door", "close"), (StatusCode::Ok, 2, DOOR, 0));
        assert_eq!(lookup("Gate", "lift"), (StatusCode::Ok, 3, 0, 0));
        assert_eq!(lookup("game::Gate", "lift"), (StatusCode::Ok, 1, GATE, 1));
        assert_eq!(lookup("Hatch", "open"), (StatusCode::Ok, 0, 0, 0));
    })
    .expect("no world is bound");
}

#[test]
fn lookup_rejects_invalid_utf8_after_clearing_the_outputs() {
    let bad = [0xff_u8];
    let (mut matched, mut script_type, mut has_method) = (99, 99, 99);
    // SAFETY: both buffers are live for the call and the outputs are locals.
    let status = unsafe {
        acacia_native_script_method_lookup(
            bad.as_ptr(),
            1,
            b"open".as_ptr(),
            4,
            Out::from(&mut matched),
            Out::from(&mut script_type),
            Out::from(&mut has_method),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!((matched, script_type, has_method), (0, 0, 0));
}

#[test]
fn invoke_maps_each_failure_to_a_status_and_message() {
    let mut world = world_with_methods();
    let entity = FfiEntity::from(world.spawn());
    let dead = world.spawn();
    world.despawn(dead);
    enter_world(&mut world, |_| {
        assert_eq!(invoke(entity, DOOR, "open"), StatusCode::Ok);
        for (method, status, message) in [
            (
                "missing_script",
                StatusCode::ComponentNotFound,
                "entity does not have this Rust script",
            ),
            (
                "unknown_method",
                StatusCode::InvalidArgument,
                "Rust script type has no such method",
            ),
            (
                "unknown_script",
                StatusCode::ScriptNotFound,
                "Rust script type is not registered",
            ),
            ("fault", StatusCode::InternalError, "Rust script method faulted"),
        ] {
            assert_eq!(invoke(entity, DOOR, method), status);
            assert_eq!(peek_last_error(), message);
        }
        assert_eq!(invoke(FfiEntity::from(dead), DOOR, "open"), StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn invoke_needs_a_world_and_installed_tables() {
    let mut world = World::new();
    let entity = FfiEntity::from(world.spawn());
    assert_eq!(invoke(entity, DOOR, "open"), StatusCode::InternalError);
    enter_world(&mut world, |_| {
        assert_eq!(invoke(entity, DOOR, "open"), StatusCode::ScriptNotFound);
    })
    .expect("no world is bound");
}
