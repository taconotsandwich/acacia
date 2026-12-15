#![cfg(feature = "dotnet")]

use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, OnceLock};

#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::Transform3D;
use acacia_ecs::world::World;
use acacia_script_cs::dispatch::ScriptDispatcher;
use acacia_script_cs::hosting::abi::{MANAGED_ABI_EDITOR_CAPABILITY, MANAGED_ABI_VERSION};
use acacia_script_cs::hosting::bridge::{CoreClrHost, managed_types};
use acacia_script_cs::hosting::nativeaot::ManagedVersionFn;
use acacia_script_cs::hosting::runtime::CoreClrRuntime;
use acacia_script_cs::systems::script_update;
use acacia_script_fields::field_map::{FieldBlobEntry, FieldMapResource};
use acacia_script_fields::reference_table::GCHandle;
use acacia_scripting_build::script_test_assembly::{
    ScriptTestAssemblyPaths, build_script_test_assembly, emit_script_test_metadata,
};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore};

#[allow(dead_code)]
#[path = "../src/test_harness.rs"]
mod test_harness;

#[cfg(any(feature = "dimension-3d", feature = "acacia-behavior"))]
use test_harness::attach_script_field_blob as add_script_field_blob;
use test_harness::{
    CoreClrTestHost, attach_script_slot as add_script_slot, bind_script_attachments, insert_script_field_metadata,
    managed_script_type_id, register_script_type,
};

type TestSerializationInitFn = extern "C" fn() -> i32;
type VerifySerializerCompositionFn = extern "C" fn() -> i32;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn staged_paths() -> &'static ScriptTestAssemblyPaths {
    static PATHS: OnceLock<ScriptTestAssemblyPaths> = OnceLock::new();
    PATHS.get_or_init(|| {
        retain_managed_pinvoke_exports();
        build_script_test_assembly(&workspace_root()).expect("stage ScriptTestAssembly")
    })
}

fn build_and_get_paths() -> (PathBuf, PathBuf) {
    let paths = staged_paths();
    (paths.assembly_dll.clone(), paths.runtime_config.clone())
}

fn engine_dll_path() -> PathBuf {
    staged_paths().engine_dll.clone()
}

fn emit_woven_metadata_for_assemblies(_assembly_dll: &Path, output_name: &str, include_package: bool) -> PathBuf {
    emit_script_test_metadata(&workspace_root(), staged_paths(), output_name, include_package)
        .expect("Weaver metadata extraction must accept the exact woven fixture")
}

fn emit_woven_metadata(assembly_dll: &Path, output_name: &str) -> PathBuf {
    emit_woven_metadata_for_assemblies(assembly_dll, output_name, true)
}

fn woven_metadata_dir(assembly_dll: &Path) -> PathBuf {
    static BIN_OUTPUT: OnceLock<PathBuf> = OnceLock::new();
    BIN_OUTPUT
        .get_or_init(|| emit_woven_metadata(assembly_dll, "aggregate-lifecycle-field-map"))
        .clone()
}

fn woven_field_map_entries(assembly_dll: &Path) -> Vec<FieldBlobEntry> {
    static ENTRIES: OnceLock<Vec<FieldBlobEntry>> = OnceLock::new();
    ENTRIES
        .get_or_init(|| {
            acacia_script_fields::field_map::load_field_map(&woven_metadata_dir(assembly_dll).join("field_map.bin"))
                .expect("field_map.bin emitted for the woven fixture must load")
                .script_types
        })
        .clone()
}

fn test_host() -> &'static CoreClrTestHost {
    let (_, config) = build_and_get_paths();
    CoreClrTestHost::shared(&config).expect("CoreCLR host init should succeed")
}

fn shared_host() -> &'static CoreClrHost {
    test_host().host()
}

fn serial() -> MutexGuard<'static, ()> {
    test_host().serial()
}

fn proxy_dispatcher(_runtime: &CoreClrRuntime, assembly_dll: &Path) -> ScriptDispatcher {
    test_host()
        .proxy_dispatcher(assembly_dll)
        .expect("ProxyDispatchPacket must be resolvable")
}

fn insert_dispatcher(world: &mut World, dispatcher: ScriptDispatcher) {
    register_test_packages();
    test_harness::install_fixture_world(world, dispatcher);
}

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
