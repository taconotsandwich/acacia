#![cfg(feature = "dotnet")]

use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
use acacia_script_cs::dispatch::ScriptDispatcher;
use acacia_script_cs::hosting::abi::{MANAGED_ABI_EDITOR_CAPABILITY, MANAGED_ABI_VERSION, ManagedHostKind};
use acacia_script_cs::hosting::bridge::{CoreClrHost, managed_types};
use acacia_script_cs::hosting::nativeaot::ManagedVersionFn;
use acacia_script_cs::hosting::runtime::CoreClrRuntime;
use acacia_script_cs::systems::script_update;
use acacia_script_fields::field_map::{FieldBlobEntry, FieldMapResource};
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use {
    acacia_script_fields::ScriptReferenceFieldRegistry,
    acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore},
};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};

type TestSerializationInitFn = extern "C" fn() -> i32;
type VerifySerializerCompositionFn = extern "C" fn() -> i32;

include!("fixtures/managed_host.rs");
include!("fixtures/managed_storage.rs");
#[cfg(any(feature = "dimension-3d", feature = "acacia-behavior"))]
include!("fixtures/managed_fields.rs");
include!("script_lifecycle/support.rs");
include!("script_lifecycle/dispatch_support.rs");
include!("script_lifecycle/basic_lifecycle.rs");
include!("script_lifecycle/fields_and_collections.rs");
include!("script_lifecycle/aggregates_and_lookup.rs");
include!("script_lifecycle/controls_and_stress.rs");
include!("script_lifecycle/reload.rs");
include!("script_lifecycle/former_names.rs");
// The pending-parent pose checks read `Transform3D`, which the managed
// component lookup only knows with `dimension-3d`.
#[cfg(feature = "dimension-3d")]
include!("script_lifecycle/pending_nodes.rs");
include!("script_lifecycle/node_activity.rs");
include!("script_lifecycle/node_reparent.rs");

#[cfg(all(feature = "acacia-behavior", feature = "test-support"))]
#[path = "script_lifecycle/behavior_lifecycle.rs"]
mod behavior_lifecycle;

#[cfg(all(feature = "acacia-ui", feature = "test-support"))]
#[path = "script_lifecycle/ui_presentation.rs"]
mod ui_presentation;

#[cfg(all(feature = "acacia-networking", feature = "test-support"))]
#[path = "script_lifecycle/network.rs"]
mod network;

#[cfg(all(feature = "acacia-terrain3d", feature = "test-support"))]
#[path = "script_lifecycle/terrain.rs"]
mod terrain;

#[cfg(feature = "dimension-3d")]
#[path = "script_lifecycle/teleport.rs"]
mod teleport;

#[cfg(all(feature = "acacia-audio", feature = "test-support"))]
#[path = "script_lifecycle/audio_processors.rs"]
mod audio_processors;

#[test]
fn missing_bootstrap_export_initialize_project_assembly_leaves_world_invariant() {
    use acacia_script_cs::ffi::world_ptr::enter_world;
    use acacia_script_cs::hosting::runtime::ScriptingError;

    let (assembly_dll, _) = build_and_get_paths();
    let engine_dll = assembly_dll.with_file_name("Acacia.Engine.dll");
    let _serial = serial();

    let mut world = World::new();
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(ScriptTypeMap::new());
    let entity = world.spawn();

    let err = enter_world(&mut world, |_| shared_host().initialize_project_assembly(&engine_dll))
        .expect("no world is bound")
        .expect_err("Acacia.Engine.dll lacks GeneratedRuntimeBootstrap and must fail");

    assert!(
        matches!(
            err,
            ScriptingError::FunctionNotFound { .. } | ScriptingError::ManagedLoadFailed(_)
        ),
        "expected missing bootstrap export or managed load failure, got {err}"
    );
    assert_eq!(world.alive_count(), 1);
    assert!(world.is_alive(entity));
    assert_eq!(world.resource::<ManagedScriptStore>().len(), 0);
    assert!(world.resource::<ScriptTypeMap>().registration_snapshot().is_empty());
}
