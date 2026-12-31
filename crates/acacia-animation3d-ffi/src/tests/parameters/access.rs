use acacia_ffi_abi::In;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, flush_core_commands,
};
use glam::Vec3;

use super::*;
use crate::{acacia_animator3d_get_speed, acacia_animator3d_set_speed};

fn set_float(entity: Entity, name: &str, value: f32) -> StatusCode {
    // SAFETY: `name` holds `name.len()` readable bytes.
    unsafe { acacia_animator3d_set_float(entity.into(), name.as_ptr(), name.len() as i32, value) }
}

fn set_bool(entity: Entity, name: &str, value: bool) -> StatusCode {
    // SAFETY: `name` holds `name.len()` readable bytes.
    unsafe { acacia_animator3d_set_bool(entity.into(), name.as_ptr(), name.len() as i32, u8::from(value)) }
}

fn set_int(entity: Entity, name: &str, value: i32) -> StatusCode {
    // SAFETY: `name` holds `name.len()` readable bytes.
    unsafe { acacia_animator3d_set_int(entity.into(), name.as_ptr(), name.len() as i32, value) }
}

fn set_trigger(entity: Entity, name: &str) -> StatusCode {
    // SAFETY: `name` holds `name.len()` readable bytes.
    unsafe { acacia_animator3d_set_trigger(entity.into(), name.as_ptr(), name.len() as i32) }
}

fn set_vec3(entity: Entity, name: &str, value: Vec3) -> StatusCode {
    let value = FfiVec3::from(value);
    // SAFETY: `name` holds `name.len()` readable bytes and `value` is live.
    unsafe { acacia_animator3d_set_vec3(entity.into(), name.as_ptr(), name.len() as i32, In::from(&value)) }
}

fn get_float(entity: Entity, name: &str) -> Result<f32, StatusCode> {
    let mut out = f32::MIN;
    // SAFETY: `name` holds `name.len()` readable bytes and `out` is writable.
    let status =
        unsafe { acacia_animator3d_get_float(entity.into(), name.as_ptr(), name.len() as i32, Out::from(&mut out)) };
    if status == StatusCode::Ok { Ok(out) } else { Err(status) }
}

fn get_bool(entity: Entity, name: &str) -> Result<u8, StatusCode> {
    let mut out = u8::MAX;
    // SAFETY: `name` holds `name.len()` readable bytes and `out` is writable.
    let status =
        unsafe { acacia_animator3d_get_bool(entity.into(), name.as_ptr(), name.len() as i32, Out::from(&mut out)) };
    if status == StatusCode::Ok { Ok(out) } else { Err(status) }
}

fn get_int(entity: Entity, name: &str) -> Result<i32, StatusCode> {
    let mut out = i32::MIN;
    // SAFETY: `name` holds `name.len()` readable bytes and `out` is writable.
    let status =
        unsafe { acacia_animator3d_get_int(entity.into(), name.as_ptr(), name.len() as i32, Out::from(&mut out)) };
    if status == StatusCode::Ok { Ok(out) } else { Err(status) }
}

fn get_vec3(entity: Entity, name: &str) -> Result<Vec3, StatusCode> {
    let mut out = FfiVec3::from(Vec3::MIN);
    // SAFETY: `name` holds `name.len()` readable bytes and `out` is writable.
    let status =
        unsafe { acacia_animator3d_get_vec3(entity.into(), name.as_ptr(), name.len() as i32, Out::from(&mut out)) };
    if status == StatusCode::Ok {
        Ok(Vec3::new(out.x, out.y, out.z))
    } else {
        Err(status)
    }
}

fn get_speed(entity: Entity) -> Result<f32, StatusCode> {
    let mut out = f32::MIN;
    let status = acacia_animator3d_get_speed(entity.into(), Out::from(&mut out));
    if status == StatusCode::Ok { Ok(out) } else { Err(status) }
}

fn refused(status: StatusCode, expected: StatusCode, message: &str) {
    assert_eq!(status, expected);
    assert_eq!(peek_last_error(), message);
}

/// A layout with two parameters of every read kind, and one name, `shared`,
/// that a float and an int both carry.
fn wide_layout() -> ParameterLayout {
    let mut layout = layout();
    parameter_layout_float_names_mut(&mut layout).insert("lean".into(), 1);
    parameter_layout_float_names_mut(&mut layout).insert("shared".into(), 2);
    parameter_layout_bool_names_mut(&mut layout).insert("crouched".into(), 1);
    parameter_layout_int_names_mut(&mut layout).insert("weapon".into(), 1);
    parameter_layout_int_names_mut(&mut layout).insert("shared".into(), 2);
    parameter_layout_vec3_names_mut(&mut layout).insert("look".into(), 1);
    layout
}

fn spawn_wide(scene: &mut Scene) -> Entity {
    scene.spawn_with(engine::animator_new(AssetId::NIL, 0, &wide_layout()))
}

fn begin_dispatch() {
    begin_script_overlay();
    enter_deferred();
}

fn end_dispatch(scene: &mut Scene) {
    exit_deferred();
    end_script_overlay();
    assert_eq!(scene.host(flush_core_commands), StatusCode::Ok);
}

fn trigger_fired(scene: &mut Scene, entity: Entity, index: u16) -> bool {
    scene.host(|world| {
        let animator = world
            .get_component::<Animator3D>(entity)
            .expect("the entity has an animator");
        engine::animator_parameters(&animator).trigger(index)
    })
}

fn revision(scene: &mut Scene, entity: Entity) -> u64 {
    scene.host(|world| {
        let animator = world
            .get_component::<Animator3D>(entity)
            .expect("the entity has an animator");
        engine::animator_parameters(&animator).revision()
    })
}

fn write_every_kind(entity: Entity) {
    assert_eq!(set_float(entity, "speed", 3.25), StatusCode::Ok);
    assert_eq!(set_float(entity, "lean", -0.5), StatusCode::Ok);
    assert_eq!(set_bool(entity, "armed", true), StatusCode::Ok);
    assert_eq!(set_int(entity, "combo", 7), StatusCode::Ok);
    assert_eq!(set_int(entity, "weapon", -2), StatusCode::Ok);
    assert_eq!(set_vec3(entity, "aim", Vec3::new(1.0, 2.0, 3.0)), StatusCode::Ok);
    assert_eq!(set_trigger(entity, "go"), StatusCode::Ok);
    assert_eq!(set_float(entity, "speed", 4.5), StatusCode::Ok);
}

fn read_every_kind(entity: Entity) {
    assert_eq!(get_float(entity, "speed"), Ok(4.5));
    assert_eq!(get_float(entity, "lean"), Ok(-0.5));
    assert_eq!(get_bool(entity, "armed"), Ok(1));
    assert_eq!(get_bool(entity, "crouched"), Ok(0));
    assert_eq!(get_int(entity, "combo"), Ok(7));
    assert_eq!(get_int(entity, "weapon"), Ok(-2));
    assert_eq!(get_vec3(entity, "aim"), Ok(Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(get_vec3(entity, "look"), Ok(Vec3::ZERO));
}

#[test]
fn an_immediate_set_is_read_back_at_once() {
    crate::register();
    let mut scene = Scene::new();
    let entity = spawn_wide(&mut scene);

    write_every_kind(entity);
    read_every_kind(entity);
    assert!(trigger_fired(&mut scene, entity, 0));
}

#[test]
fn a_deferred_set_is_read_back_in_its_dispatch_and_lands_at_the_flush() {
    crate::register();
    let mut scene = Scene::new();
    let entity = spawn_wide(&mut scene);
    let before = revision(&mut scene, entity);

    begin_dispatch();
    write_every_kind(entity);
    read_every_kind(entity);
    assert!(!trigger_fired(&mut scene, entity, 0));
    assert_eq!(revision(&mut scene, entity), before);
    end_dispatch(&mut scene);

    read_every_kind(entity);
    assert!(trigger_fired(&mut scene, entity, 0));
    assert!(revision(&mut scene, entity) > before);
    clear_commands();
}

#[test]
fn a_deferred_set_is_not_seen_by_the_next_dispatch_before_it_lands() {
    crate::register();
    let mut scene = Scene::new();
    let entity = spawn_wide(&mut scene);

    begin_dispatch();
    assert_eq!(set_float(entity, "speed", 3.25), StatusCode::Ok);
    assert_eq!(set_bool(entity, "armed", true), StatusCode::Ok);
    exit_deferred();
    end_script_overlay();

    begin_dispatch();
    assert_eq!(get_float(entity, "speed"), Ok(0.0));
    assert_eq!(get_bool(entity, "armed"), Ok(0));
    end_dispatch(&mut scene);
    assert_eq!(get_float(entity, "speed"), Ok(3.25));
    assert_eq!(get_bool(entity, "armed"), Ok(1));
    clear_commands();
}

#[test]
fn deferred_sets_of_one_name_keep_their_kinds_apart() {
    crate::register();
    let mut scene = Scene::new();
    let entity = spawn_wide(&mut scene);

    begin_dispatch();
    assert_eq!(set_float(entity, "shared", 1.5), StatusCode::Ok);
    assert_eq!(get_float(entity, "shared"), Ok(1.5));
    assert_eq!(get_int(entity, "shared"), Ok(0));
    assert_eq!(set_int(entity, "shared", 9), StatusCode::Ok);
    assert_eq!(set_float(entity, "shared", 2.5), StatusCode::Ok);
    assert_eq!(get_float(entity, "shared"), Ok(2.5));
    assert_eq!(get_int(entity, "shared"), Ok(9));
    end_dispatch(&mut scene);

    assert_eq!(get_float(entity, "shared"), Ok(2.5));
    assert_eq!(get_int(entity, "shared"), Ok(9));
    clear_commands();
}

#[test]
fn deferred_sets_stay_with_their_own_entity() {
    crate::register();
    let mut scene = Scene::new();
    let first = spawn_wide(&mut scene);
    let second = spawn_wide(&mut scene);

    begin_dispatch();
    assert_eq!(set_float(first, "speed", 3.25), StatusCode::Ok);
    assert_eq!(set_float(second, "lean", 0.75), StatusCode::Ok);
    assert_eq!(get_float(first, "speed"), Ok(3.25));
    assert_eq!(get_float(first, "lean"), Ok(0.0));
    assert_eq!(get_float(second, "speed"), Ok(0.0));
    assert_eq!(get_float(second, "lean"), Ok(0.75));
    end_dispatch(&mut scene);

    assert_eq!(get_float(first, "speed"), Ok(3.25));
    assert_eq!(get_float(second, "speed"), Ok(0.0));
    assert_eq!(get_float(second, "lean"), Ok(0.75));
    clear_commands();
}

#[test]
fn deferred_parameter_and_property_sets_read_back_in_either_order() {
    crate::register();
    let mut scene = Scene::new();
    let entity = spawn_wide(&mut scene);

    begin_dispatch();
    assert_eq!(set_float(entity, "speed", 3.25), StatusCode::Ok);
    assert_eq!(acacia_animator3d_set_speed(entity.into(), 2.0), StatusCode::Ok);
    assert_eq!(get_float(entity, "speed"), Ok(3.25));
    assert_eq!(get_float(entity, "lean"), Ok(0.0));
    assert_eq!(get_speed(entity), Ok(2.0));
    refused(
        get_float(entity, "missing").unwrap_err(),
        StatusCode::InvalidArgument,
        "unknown float parameter",
    );
    refused(
        set_float(entity, "missing", 1.0),
        StatusCode::InvalidArgument,
        "unknown float parameter",
    );

    assert_eq!(set_int(entity, "combo", 4), StatusCode::Ok);
    assert_eq!(get_int(entity, "combo"), Ok(4));
    assert_eq!(get_speed(entity), Ok(2.0));
    end_dispatch(&mut scene);

    assert_eq!(get_float(entity, "speed"), Ok(3.25));
    assert_eq!(get_int(entity, "combo"), Ok(4));
    assert_eq!(get_speed(entity), Ok(2.0));
    clear_commands();
}

fn refuse_bad_sets(entity: Entity) {
    let unknown = StatusCode::InvalidArgument;
    refused(set_float(entity, "missing", 1.0), unknown, "unknown float parameter");
    refused(set_bool(entity, "missing", true), unknown, "unknown bool parameter");
    refused(set_int(entity, "missing", 1), unknown, "unknown int parameter");
    refused(set_trigger(entity, "missing"), unknown, "unknown trigger parameter");
    refused(
        set_vec3(entity, "missing", Vec3::ONE),
        unknown,
        "unknown vec3 parameter",
    );

    refused(set_float(entity, "armed", 1.0), unknown, "unknown float parameter");
    refused(set_bool(entity, "speed", true), unknown, "unknown bool parameter");
    refused(set_int(entity, "speed", 1), unknown, "unknown int parameter");
    refused(set_trigger(entity, "speed"), unknown, "unknown trigger parameter");
    refused(set_vec3(entity, "speed", Vec3::ONE), unknown, "unknown vec3 parameter");

    refused(
        set_float(entity, "speed", f32::INFINITY),
        unknown,
        "float parameter must be finite",
    );
    refused(
        set_float(entity, "missing", f32::NAN),
        unknown,
        "float parameter must be finite",
    );
    refused(
        set_vec3(entity, "aim", Vec3::new(0.0, f32::NAN, 0.0)),
        unknown,
        "vec3 parameter must be finite",
    );
}

fn refuse_bad_gets(entity: Entity) {
    let unknown = StatusCode::InvalidArgument;
    refused(
        get_float(entity, "missing").unwrap_err(),
        unknown,
        "unknown float parameter",
    );
    refused(
        get_bool(entity, "missing").unwrap_err(),
        unknown,
        "unknown bool parameter",
    );
    refused(
        get_int(entity, "missing").unwrap_err(),
        unknown,
        "unknown int parameter",
    );
    refused(
        get_vec3(entity, "missing").unwrap_err(),
        unknown,
        "unknown vec3 parameter",
    );
    refused(
        get_float(entity, "armed").unwrap_err(),
        unknown,
        "unknown float parameter",
    );
    refused(
        get_bool(entity, "speed").unwrap_err(),
        unknown,
        "unknown bool parameter",
    );
    refused(get_int(entity, "speed").unwrap_err(), unknown, "unknown int parameter");
    refused(
        get_vec3(entity, "speed").unwrap_err(),
        unknown,
        "unknown vec3 parameter",
    );
}

fn nothing_was_written(scene: &mut Scene, entity: Entity, before: u64) {
    assert_eq!(get_float(entity, "speed"), Ok(0.0));
    assert_eq!(get_bool(entity, "armed"), Ok(0));
    assert_eq!(get_int(entity, "combo"), Ok(0));
    assert_eq!(get_vec3(entity, "aim"), Ok(Vec3::ZERO));
    assert!(!trigger_fired(scene, entity, 0));
    assert_eq!(revision(scene, entity), before);
}

#[test]
fn an_immediate_set_of_a_missing_name_or_another_kind_is_refused() {
    crate::register();
    let mut scene = Scene::new();
    let entity = spawn_wide(&mut scene);
    let before = revision(&mut scene, entity);

    refuse_bad_sets(entity);
    refuse_bad_gets(entity);
    nothing_was_written(&mut scene, entity, before);
}

#[test]
fn a_deferred_set_of_a_missing_name_or_another_kind_is_refused_and_queues_nothing() {
    crate::register();
    let mut scene = Scene::new();
    let entity = spawn_wide(&mut scene);
    let before = revision(&mut scene, entity);

    begin_dispatch();
    refuse_bad_sets(entity);
    refuse_bad_gets(entity);
    nothing_was_written(&mut scene, entity, before);
    assert_eq!(set_bool(entity, "armed", true), StatusCode::Ok);
    refuse_bad_sets(entity);
    refuse_bad_gets(entity);
    assert_eq!(get_bool(entity, "armed"), Ok(1));
    end_dispatch(&mut scene);

    assert_eq!(get_bool(entity, "armed"), Ok(1));
    assert_eq!(get_float(entity, "speed"), Ok(0.0));
    assert_eq!(get_int(entity, "combo"), Ok(0));
    assert_eq!(get_vec3(entity, "aim"), Ok(Vec3::ZERO));
    assert!(!trigger_fired(&mut scene, entity, 0));
    assert_eq!(revision(&mut scene, entity), before + 1);
    clear_commands();
}

fn refuse_every_export(entity: Entity, expected: StatusCode, message: &str) {
    refused(set_float(entity, "speed", 1.0), expected, message);
    refused(set_bool(entity, "armed", true), expected, message);
    refused(set_int(entity, "combo", 1), expected, message);
    refused(set_trigger(entity, "go"), expected, message);
    refused(set_vec3(entity, "aim", Vec3::ONE), expected, message);
    refused(get_float(entity, "speed").unwrap_err(), expected, message);
    refused(get_bool(entity, "armed").unwrap_err(), expected, message);
    refused(get_int(entity, "combo").unwrap_err(), expected, message);
    refused(get_vec3(entity, "aim").unwrap_err(), expected, message);
}

#[test]
fn a_dead_entity_or_one_without_an_animator_is_refused_in_either_mode() {
    crate::register();
    let mut scene = Scene::new();
    let plain = scene.host(|world| world.spawn());
    let dead = spawn_wide(&mut scene);
    scene.host(|world| world.despawn(dead));

    refuse_every_export(plain, StatusCode::ComponentNotFound, "entity has no Animator3D");
    refuse_every_export(dead, StatusCode::EntityDead, "entity is not alive");

    begin_dispatch();
    refuse_every_export(plain, StatusCode::ComponentNotFound, "entity has no Animator3D");
    refuse_every_export(dead, StatusCode::EntityDead, "entity is not alive");
    end_dispatch(&mut scene);
    clear_commands();
}

#[test]
fn no_world_refuses_every_parameter_export_in_either_mode() {
    crate::register();
    drop(Scene::new());
    let entity = Entity::new(1, 1);

    refuse_every_export(entity, StatusCode::InternalError, "no world pointer set");
    enter_deferred();
    refuse_every_export(entity, StatusCode::InternalError, "no world pointer set");
    exit_deferred();
    clear_commands();
}

#[test]
fn a_deferred_set_on_an_entity_destroyed_before_the_flush_is_dropped() {
    crate::register();
    let mut scene = Scene::new();
    let doomed = spawn_wide(&mut scene);
    let stripped = spawn_wide(&mut scene);
    let kept = spawn_wide(&mut scene);

    begin_dispatch();
    for entity in [doomed, stripped, kept] {
        write_every_kind(entity);
    }
    scene.host(|world| {
        world.despawn(doomed);
        world.remove_component::<Animator3D>(stripped);
    });
    refused(
        get_float(doomed, "speed").unwrap_err(),
        StatusCode::EntityDead,
        "entity is not alive",
    );
    end_dispatch(&mut scene);

    refused(
        get_float(doomed, "speed").unwrap_err(),
        StatusCode::EntityDead,
        "entity is not alive",
    );
    refused(
        get_float(stripped, "speed").unwrap_err(),
        StatusCode::ComponentNotFound,
        "entity has no Animator3D",
    );
    assert!(scene.host(|world| world.get_component::<Animator3D>(stripped).is_none()));
    read_every_kind(kept);
    assert!(trigger_fired(&mut scene, kept, 0));
    clear_commands();
}
