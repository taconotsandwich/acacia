use std::alloc::Layout;
use std::mem::MaybeUninit;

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
    let id = reg.register::<Position>("Position");

    let info = reg
        .get(id)
        .expect("registered component must be retrievable");
    assert_eq!(info.name, "Position");
    assert_eq!(info.type_id, id);
    assert_eq!(info.layout, Layout::new::<Position>());
}

#[test]
#[should_panic(expected = "already registered")]
fn registry_panics_on_double_register() {
    let mut reg = ComponentRegistry::new();
    reg.register::<Position>("Position");
    reg.register::<Position>("Position");
}

#[test]
fn registry_get_or_register_is_idempotent() {
    let mut reg = ComponentRegistry::new();
    let id1 = reg.get_or_register::<Velocity>("Velocity");
    let id2 = reg.get_or_register::<Velocity>("Velocity");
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
    let info = ComponentInfo::of::<Tag>("Tag");
    assert!(info.drop_fn.is_none(), "Tag needs no drop");
    assert!(!info.byte_accessible);
}

#[test]
fn component_info_has_drop_for_owned_type() {
    let info = ComponentInfo::of::<Owned>("Owned");
    assert!(info.drop_fn.is_some(), "Owned has a non-trivial drop");
}

#[test]
fn component_info_correct_layout() {
    let info = ComponentInfo::of::<Position>("Position");
    assert_eq!(info.layout, Layout::new::<Position>());
}

#[test]
fn component_info_zero_size_layout() {
    let info = ComponentInfo::of::<Tag>("Tag");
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
}

#[test]
fn register_by_id_round_trip() {
    let mut reg = ComponentRegistry::new();
    let id = ComponentTypeId::next_dynamic();
    let layout = Layout::new::<[u8; 24]>();
    reg.register_by_id(id, layout, None, None, "ScriptSlot");

    let info = reg
        .get(id)
        .expect("registered component must be retrievable");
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
        ComponentTypeId(usize::MAX),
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
    let drop_fn = ComponentInfo::of::<Owned>("Owned").drop_fn;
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
    let drop_fn = ComponentInfo::of::<Owned>("Owned")
        .drop_fn
        .expect("Owned needs drop glue");
    let mut bytes = [0_u8; 1];
    // SAFETY: the length check panics before the glue can observe the bytes as
    // an `Owned` value.
    unsafe { drop_fn.call(&mut bytes) };
}

#[test]
fn clone_glue_round_trips_a_value() {
    use std::mem::size_of;

    let clone_fn = ComponentInfo::of_clone::<Position>("Position")
        .clone_fn
        .expect("Position is Clone");
    let source = Position { x: 4.0, y: 9.0 };
    let mut destination = MaybeUninit::<Position>::uninit();
    // SAFETY: `source` is one live `Position`; `destination` is one distinct,
    // aligned `MaybeUninit<Position>` viewed as bytes until the glue writes it,
    // then read as a `Position` only after the glue returns.
    let cloned = unsafe {
        clone_fn.call(
            std::slice::from_raw_parts((&source as *const Position).cast(), size_of::<Position>()),
            std::slice::from_raw_parts_mut(
                destination.as_mut_ptr().cast::<MaybeUninit<u8>>(),
                size_of::<Position>(),
            ),
        );
        destination.assume_init()
    };
    assert_eq!(cloned, source);
}

// -----------------------------------------------------------------------
// Requirement & removal policy tests
// -----------------------------------------------------------------------

#[derive(Default)]
struct Transform3D {
    x: f32,
    y: f32,
    z: f32,
}

#[test]
fn add_required_populates_field() {
    let mut info = ComponentInfo::of::<Position>("Camera");
    info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Prevent);

    assert_eq!(info.required_components.len(), 1);
    let req = &info.required_components[0];
    assert_eq!(req.type_id, ComponentTypeId::of::<Transform3D>());
    assert_eq!(req.name, "Transform3D");
    assert_eq!(req.removal_policy, RemovalPolicy::Prevent);
    assert!(req.default_fn.is_some());
}

#[test]
fn add_required_by_id_populates_field() {
    let mut info = ComponentInfo::of::<Position>("Camera");
    let transform_id = ComponentTypeId::of::<Transform3D>();
    // SAFETY: No default bytes are produced, and the id identifies the
    // `Send + Sync` `Transform3D` representation.
    unsafe {
        info.add_required_by_id(transform_id, "Transform3D", None, RemovalPolicy::Warn);
    }

    assert_eq!(info.required_components.len(), 1);
    assert_eq!(info.required_components[0].type_id, transform_id);
    assert_eq!(
        info.required_components[0].removal_policy,
        RemovalPolicy::Warn
    );
    assert!(info.required_components[0].default_fn.is_none());
}

#[test]
fn default_fn_writes_correct_bytes() {
    let mut info = ComponentInfo::of::<Position>("Camera");
    info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Prevent);

    let default_fn = info.required_components[0].default_fn.as_ref().unwrap();
    let mut buf = Vec::new();
    default_fn(&mut buf);

    assert_eq!(buf.len(), std::mem::size_of::<Transform3D>());
    let val = unsafe { &*(buf.as_ptr() as *const Transform3D) };
    assert_eq!(val.x, 0.0);
    assert_eq!(val.y, 0.0);
    assert_eq!(val.z, 0.0);
}

#[test]
fn required_by_reverse_map() {
    let mut reg = ComponentRegistry::new();
    let transform_id = reg.register::<Transform3D>("Transform3D");
    let camera_id = reg.register::<Position>("Camera");

    // SAFETY: Both ids were registered from `Send + Sync` concrete types and
    // this requirement does not produce default bytes.
    unsafe {
        assert!(reg.add_required_by_id(
            camera_id,
            transform_id,
            "Transform3D",
            None,
            RemovalPolicy::Prevent,
        ));
    }
    reg.rebuild_required_by();

    assert_eq!(reg.required_by(transform_id), &[camera_id]);
    assert!(reg.required_by(camera_id).is_empty());
}

#[test]
fn required_by_multiple_dependents() {
    let mut reg = ComponentRegistry::new();
    let transform_id = reg.register::<Transform3D>("Transform3D");
    let camera_id = reg.register::<Position>("Camera");
    let light_id = reg.register::<Velocity>("Light");

    // SAFETY: All ids were registered from `Send + Sync` concrete types and
    // these requirements do not produce default bytes.
    unsafe {
        assert!(reg.add_required_by_id(
            camera_id,
            transform_id,
            "Transform3D",
            None,
            RemovalPolicy::Prevent,
        ));
        assert!(reg.add_required_by_id(
            light_id,
            transform_id,
            "Transform3D",
            None,
            RemovalPolicy::Prevent,
        ));
    }
    reg.rebuild_required_by();

    let dependents = reg.required_by(transform_id);
    assert_eq!(dependents.len(), 2);
    assert!(dependents.contains(&camera_id));
    assert!(dependents.contains(&light_id));
}

#[test]
fn component_info_starts_with_empty_requirements() {
    let info = ComponentInfo::of::<Position>("Position");
    assert!(info.required_components.is_empty());
}

#[test]
fn registry_clone_preserves_requirements() {
    let mut reg = ComponentRegistry::new();
    let transform_id = reg.register::<Transform3D>("Transform3D");
    let camera_id = reg.register::<Position>("Camera");

    // SAFETY: Both ids were registered from `Send + Sync` concrete types and
    // this requirement does not produce default bytes.
    unsafe {
        assert!(reg.add_required_by_id(
            camera_id,
            transform_id,
            "Transform3D",
            None,
            RemovalPolicy::Cascade,
        ));
    }
    reg.rebuild_required_by();

    let cloned = reg.clone();
    let info = cloned.get(camera_id).unwrap();
    assert_eq!(info.required_components.len(), 1);
    assert_eq!(info.required_components[0].type_id, transform_id);
    assert_eq!(
        info.required_components[0].removal_policy,
        RemovalPolicy::Cascade
    );
    assert_eq!(cloned.required_by(transform_id), &[camera_id]);
}
