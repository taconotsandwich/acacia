use alloc::string::String;
use core::alloc::Layout;

use super::*;

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
struct Position {
    x: f32,
    y: f32,
}

#[allow(dead_code)]
struct Velocity {
    dx: f32,
    dy: f32,
}

// A trivially-copyable, no-drop type.
#[derive(Clone, Copy)]
struct Tag;

// A type with a non-trivial drop.
#[allow(dead_code)]
struct Owned(String);

#[test]
fn component_type_id_same_type_same_id() {
    let a = ComponentTypeId::of::<Position>();
    let b = ComponentTypeId::of::<Position>();
    assert_eq!(a, b);
}

#[test]
fn component_type_id_cache_is_thread_consistent() {
    let main_id = ComponentTypeId::of::<Position>();
    let worker_id = std::thread::spawn(ComponentTypeId::of::<Position>)
        .join()
        .expect("worker thread should complete");

    assert_eq!(main_id, worker_id);
    assert_eq!(main_id, ComponentTypeId::of::<Position>());
}

#[test]
fn component_type_id_different_types_different_ids() {
    let a = ComponentTypeId::of::<Position>();
    let b = ComponentTypeId::of::<Velocity>();
    assert_ne!(a, b);
}

#[test]
fn registry_register_and_get_round_trip() {
    let mut reg = ComponentRegistry::new();
    let id = reg.register::<Position>("Position", CloneBehavior::Copy);

    let info = reg.get(id).expect("registered component must be retrievable");
    assert_eq!(info.name, "Position");
    assert_eq!(info.type_id, id);
    assert_eq!(info.layout, Layout::new::<Position>());
}

#[test]
#[should_panic(expected = "already registered")]
fn registry_panics_on_double_register() {
    let mut reg = ComponentRegistry::new();
    reg.register::<Position>("Position", CloneBehavior::Copy);
    reg.register::<Position>("Position", CloneBehavior::Copy);
}

#[test]
fn registry_get_or_register_is_idempotent() {
    let mut reg = ComponentRegistry::new();
    let id1 = reg.get_or_register::<Velocity>("Velocity", CloneBehavior::Copy);
    let id2 = reg.get_or_register::<Velocity>("Velocity", CloneBehavior::Copy);
    assert_eq!(id1, id2);

    // Only one entry should exist.
    assert_eq!(reg.infos.len(), 1);
}

#[test]
fn registry_get_unknown_returns_none() {
    let reg = ComponentRegistry::new();
    // Use a type that was never registered in this specific registry.
    let id = ComponentTypeId::of::<Tag>();
    assert!(reg.get(id).is_none());
}

#[test]
fn component_info_no_drop_for_copy_type() {
    let info = ComponentInfo::of::<Tag>("Tag", CloneBehavior::Copy);
    assert!(info.drop_fn.is_none(), "Tag needs no drop");
    assert!(!info.byte_accessible);
}

#[test]
fn component_info_carries_no_byte_glue_for_owned_type() {
    let info = ComponentInfo::of::<Owned>("Owned", CloneBehavior::Copy);
    assert!(info.drop_fn.is_none(), "typed components carry no byte glue");
    assert!(info.clone_fn.is_none(), "typed components carry no byte glue");
}

#[test]
fn component_info_correct_layout() {
    let info = ComponentInfo::of::<Position>("Position", CloneBehavior::Copy);
    assert_eq!(info.layout, Layout::new::<Position>());
}

#[test]
fn component_info_zero_size_layout() {
    let info = ComponentInfo::of::<Tag>("Tag", CloneBehavior::Copy);
    assert_eq!(info.layout.size(), 0);
}

#[test]
fn next_dynamic_returns_unique_ids() {
    let a = ComponentTypeId::next_dynamic();
    let b = ComponentTypeId::next_dynamic();
    assert_ne!(a, b);
}

#[test]
fn next_dynamic_does_not_collide_with_of() {
    let dyn_id = ComponentTypeId::next_dynamic();
    let static_id = ComponentTypeId::of::<Position>();
    assert_ne!(dyn_id, static_id);
    assert_eq!(dyn_id.value() % 2, 1);
    assert_eq!(static_id.value() % 2, 0);
    assert!(dyn_id.is_dynamic());
    assert!(!static_id.is_dynamic());
    assert_eq!(ComponentTypeId::from_raw(dyn_id.value()), Some(dyn_id));
    assert_eq!(ComponentTypeId::from_raw(static_id.value()), Some(static_id));
    assert_eq!(ComponentTypeId::from_raw(usize::MAX), None);
    assert_eq!(ComponentTypeId::from_raw(usize::MAX - 1), None);
}

#[test]
fn register_by_id_round_trip() {
    let mut reg = ComponentRegistry::new();
    let id = ComponentTypeId::next_dynamic();
    let layout = Layout::new::<[u8; 24]>();
    reg.register_by_id(id, layout, None, None, "ScriptSlot");

    let info = reg.get(id).expect("registered component must be retrievable");
    assert_eq!(info.name, "ScriptSlot");
    assert_eq!(info.type_id, id);
    assert_eq!(info.layout, layout);
    assert!(info.byte_accessible);
}

#[test]
#[should_panic(expected = "already registered")]
fn register_by_id_panics_on_double() {
    let mut reg = ComponentRegistry::new();
    let id = ComponentTypeId::next_dynamic();
    let layout = Layout::new::<u64>();
    reg.register_by_id(id, layout, None, None, "Foo");
    reg.register_by_id(id, layout, None, None, "Foo");
}

#[test]
fn get_or_register_by_id_is_idempotent() {
    let mut reg = ComponentRegistry::new();
    let id = ComponentTypeId::next_dynamic();
    let layout = Layout::new::<u64>();
    let id1 = reg.get_or_register_by_id(id, layout, None, None, "Bar");
    let id2 = reg.get_or_register_by_id(id, layout, None, None, "Bar");
    assert_eq!(id1, id2);
    assert_eq!(reg.infos.len(), 1);
    assert!(reg.get(id).unwrap().byte_accessible);
}

#[test]
#[should_panic(expected = "is not a dynamic id")]
fn register_by_id_rejects_a_static_id() {
    let mut reg = ComponentRegistry::new();
    reg.register_by_id(
        ComponentTypeId::of::<Position>(),
        Layout::new::<Position>(),
        None,
        None,
        "Position",
    );
}

#[test]
#[should_panic(expected = "is not a dynamic id")]
fn register_by_id_rejects_an_unissued_id() {
    let mut reg = ComponentRegistry::new();
    reg.register_by_id(
        ComponentTypeId::from_raw_unchecked(usize::MAX),
        Layout::new::<u64>(),
        None,
        None,
        "Unissued",
    );
}

#[test]
#[should_panic(expected = "built for a different layout")]
fn register_by_id_rejects_glue_built_for_another_layout() {
    let mut reg = ComponentRegistry::new();
    let drop_fn = Some(DropFn::new(Layout::new::<u32>(), |_| {}));
    reg.register_by_id(
        ComponentTypeId::next_dynamic(),
        Layout::new::<u64>(),
        drop_fn,
        None,
        "Owned",
    );
}

#[test]
#[should_panic(expected = "different layout")]
fn get_or_register_by_id_rejects_a_different_layout() {
    let mut reg = ComponentRegistry::new();
    let id = ComponentTypeId::next_dynamic();
    reg.register_by_id(id, Layout::new::<u64>(), None, None, "Dynamic");
    reg.get_or_register_by_id(id, Layout::new::<u8>(), None, None, "Dynamic");
}

#[test]
#[should_panic(expected = "does not match its layout")]
fn drop_glue_call_checks_the_length() {
    let drop_fn = DropFn::new(Layout::new::<u64>(), |_| {});
    let mut bytes = [0_u8; 1];
    drop_fn.call(&mut bytes);
}

#[test]
fn clone_glue_round_trips_a_value() {
    let clone_fn = CloneFn::new(Layout::new::<u64>(), |source, destination| {
        destination.copy_from_slice(source);
    });
    let source = 0x1122_3344_5566_7788u64.to_ne_bytes();
    let mut destination = 0u64.to_ne_bytes();
    clone_fn.call(&source, &mut destination);
    assert_eq!(u64::from_ne_bytes(destination), 0x1122_3344_5566_7788);
}

// -----------------------------------------------------------------------
// Requirement & removal policy tests
// -----------------------------------------------------------------------

#[derive(Default)]
struct TestTransform3D {
    x: f32,
    y: f32,
    z: f32,
}

#[test]
fn add_required_populates_field() {
    let mut info = ComponentInfo::of::<Position>("Camera", CloneBehavior::Copy);
    info.add_required::<TestTransform3D>("TestTransform3D", RemovalPolicy::Prevent);

    assert_eq!(info.required_components.len(), 1);
    let req = &info.required_components[0];
    assert_eq!(req.type_id, ComponentTypeId::of::<TestTransform3D>());
    assert_eq!(req.name, "TestTransform3D");
    assert_eq!(req.removal_policy, RemovalPolicy::Prevent);
    assert!(req.default_fn.is_some());
}

#[test]
fn add_required_by_id_populates_field() {
    let mut info = ComponentInfo::of::<Position>("Camera", CloneBehavior::Copy);
    let transform_id = ComponentTypeId::of::<TestTransform3D>();
    info.add_required_by_id(transform_id, "TestTransform3D", None, RemovalPolicy::Warn);

    assert_eq!(info.required_components.len(), 1);
    assert_eq!(info.required_components[0].type_id, transform_id);
    assert_eq!(info.required_components[0].removal_policy, RemovalPolicy::Warn);
    assert!(info.required_components[0].default_fn.is_none());
}

#[test]
fn default_fn_produces_the_default_value() {
    let mut info = ComponentInfo::of::<Position>("Camera", CloneBehavior::Copy);
    info.add_required::<TestTransform3D>("TestTransform3D", RemovalPolicy::Prevent);

    let default_fn = info.required_components[0].default_fn.as_ref().unwrap();
    let value = default_fn();
    let val = value.downcast::<TestTransform3D>().expect("typed default");
    assert_eq!(val.x, 0.0);
    assert_eq!(val.y, 0.0);
    assert_eq!(val.z, 0.0);
}

#[test]
fn required_by_reverse_map() {
    let mut reg = ComponentRegistry::new();
    let transform_id = reg.register::<TestTransform3D>("TestTransform3D", CloneBehavior::Copy);
    let camera_id = reg.register::<Position>("Camera", CloneBehavior::Copy);

    assert!(reg.add_required_by_id(camera_id, transform_id, "TestTransform3D", None, RemovalPolicy::Prevent,));
    reg.rebuild_required_by();

    assert_eq!(reg.required_by(transform_id), &[camera_id]);
    assert!(reg.required_by(camera_id).is_empty());
}

#[test]
fn required_by_multiple_dependents() {
    let mut reg = ComponentRegistry::new();
    let transform_id = reg.register::<TestTransform3D>("TestTransform3D", CloneBehavior::Copy);
    let camera_id = reg.register::<Position>("Camera", CloneBehavior::Copy);
    let light_id = reg.register::<Velocity>("Light", CloneBehavior::Copy);

    assert!(reg.add_required_by_id(camera_id, transform_id, "TestTransform3D", None, RemovalPolicy::Prevent,));
    assert!(reg.add_required_by_id(light_id, transform_id, "TestTransform3D", None, RemovalPolicy::Prevent,));
    reg.rebuild_required_by();

    let dependents = reg.required_by(transform_id);
    assert_eq!(dependents.len(), 2);
    assert!(dependents.contains(&camera_id));
    assert!(dependents.contains(&light_id));
}

#[test]
fn component_info_starts_with_empty_requirements() {
    let info = ComponentInfo::of::<Position>("Position", CloneBehavior::Copy);
    assert!(info.required_components.is_empty());
}

#[test]
fn registry_clone_preserves_requirements() {
    let mut reg = ComponentRegistry::new();
    let transform_id = reg.register::<TestTransform3D>("TestTransform3D", CloneBehavior::Copy);
    let camera_id = reg.register::<Position>("Camera", CloneBehavior::Copy);

    assert!(reg.add_required_by_id(camera_id, transform_id, "TestTransform3D", None, RemovalPolicy::Cascade,));
    reg.rebuild_required_by();

    let cloned = reg.clone();
    let info = cloned.get(camera_id).unwrap();
    assert_eq!(info.required_components.len(), 1);
    assert_eq!(info.required_components[0].type_id, transform_id);
    assert_eq!(info.required_components[0].removal_policy, RemovalPolicy::Cascade);
    assert_eq!(cloned.required_by(transform_id), &[camera_id]);
}

#[test]
fn registration_records_the_declared_clone_behavior() {
    let mut registry = ComponentRegistry::new();
    let position = registry.register::<Position>("Position", CloneBehavior::Skip);
    let velocity = registry.get_or_register::<Velocity>("Velocity", CloneBehavior::Never);
    assert_eq!(registry.get(position).unwrap().clone_behavior, CloneBehavior::Skip);
    assert_eq!(registry.get(velocity).unwrap().clone_behavior, CloneBehavior::Never);
    assert_eq!(
        ComponentInfo::of::<Tag>("Tag", CloneBehavior::SkipEntity).clone_behavior,
        CloneBehavior::SkipEntity
    );
}

#[test]
fn typed_registration_by_dynamic_id_is_copied() {
    let mut registry = ComponentRegistry::new();
    let id = registry.register_typed_by_id::<Position>(ComponentTypeId::next_dynamic(), "Script");
    assert_eq!(registry.get(id).unwrap().clone_behavior, CloneBehavior::Copy);
}

#[test]
fn register_by_id_copies_a_component_only_with_clone_glue() {
    let mut registry = ComponentRegistry::new();
    let without = ComponentTypeId::next_dynamic();
    registry.register_by_id(without, Layout::new::<u64>(), None, None, "Without");
    let with = ComponentTypeId::next_dynamic();
    let clone_fn = CloneFn::new(Layout::new::<u64>(), |source, destination| {
        destination.copy_from_slice(source);
    });
    registry.register_by_id(with, Layout::new::<u64>(), None, Some(clone_fn), "With");
    assert_eq!(registry.get(without).unwrap().clone_behavior, CloneBehavior::Never);
    assert_eq!(registry.get(with).unwrap().clone_behavior, CloneBehavior::Copy);
}
