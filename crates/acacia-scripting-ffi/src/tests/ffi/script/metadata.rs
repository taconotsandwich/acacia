use super::support::*;

#[test]
fn set_execution_order_success() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let status = acacia_script_set_execution_order(TYPE_ID, -50);
        assert_eq!(status, StatusCode::Ok);

        let tid = acacia_scripting_core::script_host::ScriptTypeId::from(TYPE_ID);
        let order = scope.with_mut(|world| {
            world
                .get_resource::<ScriptTypeMap>()
                .map(|m| m.execution_order(tid))
                .unwrap_or(0)
        });
        assert_eq!(order, -50);
    })
    .expect("no world is bound");
}

#[test]
fn set_execution_order_no_world_returns_internal_error() {
    let status = acacia_script_set_execution_order(TYPE_ID, 10);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn attach_rejects_same_type_reattach() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        assert_eq!(status, StatusCode::Ok);

        let status2 = acacia_script_attach(entity, TYPE_ID, FfiGCHandle(0xBEEF));
        assert_eq!(status2, StatusCode::AlreadyExists);
        scope.with_mut(|world| {
            assert_eq!(
                script_entry(world, acacia_core::Entity::from(entity), TYPE_ID)
                    .slot()
                    .gc_handle,
                GC_HANDLE.0
            );
        });
    })
    .expect("no world is bound");
}

// --- RequiredComponents tests ---

#[test]
fn set_required_components_success() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let ids: [u64; 2] = [100, 200];
        // SAFETY: `ids` is a live two-element u64 array on this frame and its length 2 is passed as
        // `count`, so `component_ids` points to `count` valid u64 values as the `# Safety` contract
        // requires.
        let status = unsafe { acacia_script_set_required_components(TYPE_ID, ids.as_ptr(), 2) };
        assert_eq!(status, StatusCode::Ok);

        let tid = acacia_scripting_core::script_host::ScriptTypeId::from(TYPE_ID);
        let required = scope.with_mut(|world| {
            world
                .get_resource::<ScriptTypeMap>()
                .map(|m| m.required_components(tid).to_vec())
                .unwrap_or_default()
        });
        assert_eq!(required.len(), 2);
        assert_eq!(required[0], ScriptTypeId(100));
        assert_eq!(required[1], ScriptTypeId(200));
    })
    .expect("no world is bound");
}

#[test]
fn set_required_components_unregistered_returns_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let ids: [u64; 1] = [100];
        let status =
            // SAFETY: `ids` is a live one-element u64 array on this frame and its length 1 is
            // passed as `count`; the unregistered type is rejected only after the export copies
            // those values.
            unsafe { acacia_script_set_required_components(FfiScriptTypeId(999), ids.as_ptr(), 1) };
        assert_eq!(status, StatusCode::ScriptNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn set_required_components_no_world_returns_internal_error() {
    let ids: [u64; 1] = [100];
    // SAFETY: `ids` is a live one-element u64 array on this frame and its length 1 is passed as
    // `count`, so the export may copy it before finding no bound world.
    let status = unsafe { acacia_script_set_required_components(TYPE_ID, ids.as_ptr(), 1) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn set_required_components_negative_count_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        register_type(TYPE_ID);
        let status =
            // SAFETY: the `# Safety` contract only allows a null `component_ids` with a zero count,
            // but the export returns `InvalidArgument` on its `count < 0` check before it looks at
            // the pointer, so this null pointer is never read.
            unsafe { acacia_script_set_required_components(TYPE_ID, std::ptr::null(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn set_required_components_zero_count_clears() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let ids: [u64; 1] = [100];
        // SAFETY: `ids` is a live one-element u64 array on this frame and its length 1 is passed as
        // `count`, matching the `# Safety` contract.
        unsafe {
            acacia_script_set_required_components(TYPE_ID, ids.as_ptr(), 1);
        }
        // SAFETY: the `# Safety` contract allows a null `component_ids` when `count` is zero, and
        // the export then builds an empty list without reading the pointer.
        let status = unsafe { acacia_script_set_required_components(TYPE_ID, std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::Ok);

        let tid = acacia_scripting_core::script_host::ScriptTypeId::from(TYPE_ID);
        let required = scope.with_mut(|world| {
            world
                .get_resource::<ScriptTypeMap>()
                .map(|m| m.required_components(tid).to_vec())
                .unwrap_or_default()
        });
        assert!(required.is_empty());
    })
    .expect("no world is bound");
}

// --- RequireComponent validation in attach ---

#[test]
fn attach_missing_required_component_returns_error() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        register_type(TYPE_ID);
        let dep_id = FfiScriptTypeId(43);
        register_type(dep_id);

        let ids: [u64; 1] = [dep_id.0];
        // SAFETY: `ids` is a live one-element u64 array holding `dep_id` and its length 1 is passed
        // as `count`, matching the `# Safety` contract.
        unsafe {
            acacia_script_set_required_components(TYPE_ID, ids.as_ptr(), 1);
        }

        let entity = acacia_entity_create();
        let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        assert_eq!(status, StatusCode::MissingRequiredComponent);
    })
    .expect("no world is bound");
}

#[test]
fn attach_with_required_component_present_succeeds() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        register_type(TYPE_ID);
        let dep_id = FfiScriptTypeId(43);
        register_type(dep_id);

        let ids: [u64; 1] = [dep_id.0];
        // SAFETY: `ids` is a live one-element u64 array holding `dep_id` and its length 1 is passed
        // as `count`, matching the `# Safety` contract.
        unsafe {
            acacia_script_set_required_components(TYPE_ID, ids.as_ptr(), 1);
        }

        let entity = acacia_entity_create();

        let status = acacia_script_attach(entity, dep_id, FfiGCHandle(0xABCD));
        assert_eq!(status, StatusCode::Ok);

        let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        assert_eq!(status, StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize, acacia_ecs::Component)]
struct TestListener {
    volume: f32,
}

const TEST_LISTENER_KEY: &str = "acacia.component.TestListener";

fn world_with_test_listener() -> World {
    let mut world = setup_world();
    world.register_component::<TestListener>("TestListener");
    let mut registry = acacia_node::NodeComponentRegistry::new();
    registry.register_runtime_with_default::<TestListener>("TestListener");
    world.insert_resource(registry);
    world
}

fn require_test_listener(type_id: FfiScriptTypeId) -> StatusCode {
    // SAFETY: `TEST_LISTENER_KEY` is a static `&str`, so `keys_ptr` points to `keys_len` readable
    // bytes for the whole call, and that short length fits in i32.
    unsafe {
        acacia_script_set_required_native_components(
            type_id,
            TEST_LISTENER_KEY.as_ptr(),
            TEST_LISTENER_KEY.len() as i32,
        )
    }
}

#[test]
fn set_required_native_components_stores_each_key() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);

        let keys = "acacia.audio.AudioListener3D\nacacia.physics3d.Collider3D";
        // SAFETY: `keys` is a static `&str` literal, so `keys_ptr` points to `keys_len` readable
        // bytes for the call, and that short length fits in i32.
        let status = unsafe {
            acacia_script_set_required_native_components(TYPE_ID, keys.as_ptr(), keys.len() as i32)
        };
        assert_eq!(status, StatusCode::Ok);
        let padded = "acacia.audio.AudioListener3D\n";
        // SAFETY: `padded` is a static `&str` literal, so `keys_ptr` points to `keys_len` readable
        // bytes for the call; the padding is rejected as a value after the bytes are read.
        let status = unsafe {
            acacia_script_set_required_native_components(
                TYPE_ID,
                padded.as_ptr(),
                padded.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        let tid = acacia_scripting_core::script_host::ScriptTypeId::from(TYPE_ID);
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<ScriptTypeMap>()
                    .required_native_components(tid),
                [
                    "acacia.audio.AudioListener3D",
                    "acacia.physics3d.Collider3D"
                ]
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn attach_succeeds_when_the_required_native_component_is_present() {
    let mut world = world_with_test_listener();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        assert_eq!(require_test_listener(TYPE_ID), StatusCode::Ok);

        let entity = acacia_entity_create();
        scope.with_mut(|world| {
            world.add_component(acacia_core::Entity::from(entity), TestListener::default())
        });

        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
}

#[test]
fn attach_refuses_while_the_required_native_component_is_missing() {
    let mut world = world_with_test_listener();
    enter_world(&mut world, |_| {
        register_type(TYPE_ID);
        assert_eq!(require_test_listener(TYPE_ID), StatusCode::Ok);

        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::MissingRequiredComponent
        );
    })
    .expect("no world is bound");
}

// --- Script handle lookup (`acacia_script_collect_handles`) ---
//
// The native lookup that replaced the managed `ManagedComponentStore`: it reads
// each attached script's managed GC handle straight from `ManagedScriptStore`, so
// a script is findable the instant its slot exists. These tests pin the FFI's
// found-after-attach, dispatch ordering, clone re-shell, despawn, off-thread, and
// two-call contract behaviors that the managed `ScriptLookup` builds on.
