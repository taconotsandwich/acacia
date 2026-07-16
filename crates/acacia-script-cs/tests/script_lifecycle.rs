#![cfg(feature = "dotnet")]

use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
use acacia_script_cs::dispatch::ScriptDispatcher;
use acacia_script_cs::hosting::bridge::CoreClrHost;
use acacia_script_cs::hosting::runtime::CoreClrRuntime;
use acacia_script_cs::systems::script_update;
use acacia_scripting_core::field_map::{FieldBlobEntry, FieldMapResource};
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore};

type TestSerializationInitFn = unsafe extern "C" fn() -> i32;
type VerifySerializerCompositionFn = unsafe extern "C" fn() -> i32;
const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;

fn fixture_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("ScriptTestAssembly")
}

static BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn build_and_get_paths() -> (std::path::PathBuf, std::path::PathBuf) {
    retain_managed_pinvoke_exports();

    let _guard = BUILD_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let dir = fixture_dir();
    let status = std::process::Command::new("dotnet")
        .arg("build")
        .arg("-c")
        .arg("Release")
        .arg("-p:AcaciaEditor=true")
        .current_dir(&dir)
        .status()
        .expect("failed to run dotnet build");
    assert!(
        status.success(),
        "dotnet build of ScriptTestAssembly failed"
    );

    let bin = dir.join("bin").join("Release").join("net10.0");
    let dll = bin.join("ScriptTestAssembly.dll");
    let config = bin.join("ScriptTestAssembly.runtimeconfig.json");
    (dll, config)
}

fn engine_dll_path() -> std::path::PathBuf {
    fixture_dir()
        .join("bin")
        .join("Release")
        .join("net10.0")
        .join("Acacia.Engine.dll")
}

fn emit_woven_metadata_for_assemblies(
    assembly_dll: &Path,
    output_name: &str,
    include_package: bool,
) -> std::path::PathBuf {
    let _guard = BUILD_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let weaver = workspace
        .join("dotnet")
        .join("Acacia")
        .join("Weaver")
        .join("Acacia.Weaver.csproj");
    let output = fixture_dir().join("obj").join(output_name);
    let rust_output = output.join("rust");
    let bin_output = output.join("bin");
    let mut command = std::process::Command::new("dotnet");
    command
        .arg("run")
        .arg("-c")
        .arg("Release")
        .arg("--project")
        .arg(weaver)
        .arg("--")
        .arg("--metadata")
        .arg("--assembly")
        .arg(assembly_dll);
    let package_dll = assembly_dll.with_file_name("ScriptPackageAssembly.dll");
    if include_package && package_dll.is_file() {
        command.arg("--assembly").arg(package_dll);
    }
    let status = command
        .arg("--rust-output-dir")
        .arg(&rust_output)
        .arg("--binary-output-dir")
        .arg(&bin_output)
        .status()
        .expect("failed to run Weaver metadata extraction");
    assert!(
        status.success(),
        "Weaver metadata extraction must accept the exact woven fixture"
    );
    assert!(rust_output.join("script_fields.rs").is_file());
    assert!(bin_output.join("field_map.bin").is_file());
    assert!(bin_output.join("behavior_manifest.json").is_file());
    assert!(bin_output.join("data_manifest.json").is_file());
    assert!(bin_output.join("descriptor_manifest.json").is_file());
    bin_output
}

fn emit_woven_metadata(assembly_dll: &Path, output_name: &str) -> std::path::PathBuf {
    emit_woven_metadata_for_assemblies(assembly_dll, output_name, true)
}

fn woven_metadata_dir(assembly_dll: &Path) -> std::path::PathBuf {
    static BIN_OUTPUT: OnceLock<std::path::PathBuf> = OnceLock::new();
    BIN_OUTPUT
        .get_or_init(|| emit_woven_metadata(assembly_dll, "aggregate-lifecycle-field-map"))
        .clone()
}

fn woven_field_map_entries(assembly_dll: &Path) -> Vec<FieldBlobEntry> {
    static ENTRIES: OnceLock<Vec<FieldBlobEntry>> = OnceLock::new();
    ENTRIES
        .get_or_init(|| {
            acacia_scripting_core::field_map::load_field_map(
                &woven_metadata_dir(assembly_dll).join("field_map.bin"),
            )
            .expect("field_map.bin emitted for the woven fixture must load")
            .script_types
        })
        .clone()
}

#[test]
fn woven_fixture_emits_complete_weaver_metadata() {
    let (assembly_dll, _) = build_and_get_paths();
    let metadata_dir = woven_metadata_dir(&assembly_dll);
    let field_map = acacia_scripting_core::field_map::load_named_field_map(&metadata_dir)
        .expect("load paired Weaver metadata for the exact woven fixture");
    assert!(field_map
        .get_by_name("ScriptTestAssembly.AggregateLifecycleScript")
        .is_some());
    assert!(field_map
        .get_by_name("ScriptPackageAssembly.ReferencedPackageScript")
        .is_some());
}

fn script_layout_fingerprint(world: &World, type_id: ScriptTypeId) -> u64 {
    world
        .resource::<FieldMapResource>()
        .get_by_id(type_id.0)
        .expect("registered script field metadata")
        .layout_fingerprint
}

struct ScopedEnvironmentVariable {
    name: &'static str,
    previous: Option<std::ffi::OsString>,
}

impl ScopedEnvironmentVariable {
    fn set(name: &'static str, value: &std::ffi::OsStr) -> Self {
        let previous = std::env::var_os(name);
        std::env::set_var(name, value);
        Self { name, previous }
    }
}

impl Drop for ScopedEnvironmentVariable {
    fn drop(&mut self) {
        if let Some(previous) = &self.previous {
            std::env::set_var(self.name, previous);
        } else {
            std::env::remove_var(self.name);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ScriptStorageSnapshot {
    blob: Vec<u8>,
    dynamic: Vec<(String, Option<Vec<u8>>)>,
}

fn script_storage_snapshot(
    world: &World,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
    field_entry: &FieldBlobEntry,
) -> ScriptStorageSnapshot {
    let store = world.resource::<ManagedScriptStore>();
    let blob = store
        .get(entity, type_id)
        .expect("managed script storage must be present")
        .fixed_fields()
        .to_vec();
    let fields = store.dynamic_fields(entity);
    let dynamic = field_entry
        .dynamic_fields
        .iter()
        .map(|entry| {
            (
                entry.name.clone(),
                fields
                    .and_then(|values| values.get(type_id.0, &entry.name))
                    .map(|value| value.bytes.clone()),
            )
        })
        .collect();

    ScriptStorageSnapshot { blob, dynamic }
}

/// CoreCLR can be initialized only once per process, and cargo runs every test
/// in this binary in the same process. Build the fixtures and initialize one
/// host on first use, then share it — re-initializing returns hostfxr
/// `0x80008081` (HostApiUnsupportedScenario).
fn shared_host() -> &'static CoreClrHost {
    static HOST: OnceLock<CoreClrHost> = OnceLock::new();
    HOST.get_or_init(|| {
        let (_, config) = build_and_get_paths();
        CoreClrHost::init(&config).expect("CoreCLR host init should succeed")
    })
}

/// Serialize the managed tests. They share one CoreCLR runtime and touch
/// process-global state (the asset-database path and the managed `DataBridge`
/// cache), so they must not run concurrently.
fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Bootstrap the generated managed test serializer via
/// `TestHelper.InitializeTestSerialization` so reload/serialization tests can
/// round-trip node assets through the managed `DataBridge`. The shared host runs
/// one CoreCLR runtime for the whole binary, so this runs exactly once.
fn initialize_test_serialization(runtime: &CoreClrRuntime, assembly_dll: &Path) {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let bootstrap_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
        let init_ptr = runtime
            .get_function_pointer(assembly_dll, bootstrap_type, "InitializeTestSerialization")
            .expect("TestHelper.InitializeTestSerialization must be resolvable");
        let init: TestSerializationInitFn = unsafe { std::mem::transmute(init_ptr) };
        let rc = unsafe { init() };
        assert_eq!(rc, 0, "generated test serializer initialization failed");
    });
}

#[test]
fn entry_and_package_generated_serializers_compose() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    initialize_test_serialization(runtime, &assembly_dll);
    let pointer = runtime
        .get_function_pointer(
            &assembly_dll,
            "ScriptTestAssembly.TestHelper, ScriptTestAssembly",
            "VerifyEntryPackageSerializerComposition",
        )
        .expect("entry/package serializer composition helper must resolve");
    let verify: VerifySerializerCompositionFn = unsafe { std::mem::transmute(pointer) };
    assert_eq!(unsafe { verify() }, 0);
}

fn proxy_dispatcher(runtime: &CoreClrRuntime, assembly_dll: &Path) -> ScriptDispatcher {
    let pointer = runtime
        .get_function_pointer(
            assembly_dll,
            "ScriptTestAssembly.TestHelper, ScriptTestAssembly",
            "ProxyDispatchPacket",
        )
        .expect("ProxyDispatchPacket must be resolvable");
    let dispatch_packet: acacia_script_cs::dispatch::ManagedScriptDispatchPacketFn =
        unsafe { std::mem::transmute(pointer) };
    ScriptDispatcher {
        dispatch_packet: Some(dispatch_packet),
        ..ScriptDispatcher::new()
    }
}

fn insert_dispatcher(world: &mut World, dispatcher: ScriptDispatcher) {
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(ManagedScriptStore::new());
    acacia_script_cs::systems::install_script_teardown_observer(world);
}

fn setup_world_with_managed_dispatcher() -> (MutexGuard<'static, ()>, World) {
    let serial = serial();
    let engine_dll = engine_dll_path();

    let (dispatcher, data_dispatcher) = shared_host()
        .resolve_dispatchers(&engine_dll)
        .expect("managed runtime init should succeed");

    let mut world = World::new();
    insert_dispatcher(&mut world, dispatcher);
    world.insert_resource(data_dispatcher);
    world.insert_resource(ScriptTypeMap::new());
    (serial, world)
}

fn setup_world_with_fixture_dispatcher(assembly_dll: &Path) -> (MutexGuard<'static, ()>, World) {
    let serial = serial();
    let mut world = World::new();
    insert_dispatcher(
        &mut world,
        proxy_dispatcher(shared_host().runtime(), assembly_dll),
    );
    world.insert_resource(ScriptTypeMap::new());
    (serial, world)
}

fn retain_managed_pinvoke_exports() {
    type FfiEntity = acacia_script_cs::types::FfiEntity;
    type FfiBool = acacia_script_cs::types::FfiBool;
    type FfiScriptTypeId = acacia_script_cs::types::FfiScriptTypeId;
    type FfiTransform3D = acacia_script_cs::types::FfiTransform3D;
    type FfiVec3 = acacia_script_cs::types::FfiVec3;
    type StatusCode = acacia_script_cs::StatusCode;

    // Sentinel probed by the managed NativeLibraryResolver to confirm this
    // process image carries the live FFI surface (the one whose
    // WORLD_CONTEXT the test binary's script_update sets). Without it the
    // resolver falls back to libacacia_net.dylib in target/debug/, whose
    // independent WORLD_CONTEXT is never set, and every FFI call that
    // needs the world returns "not alive."
    std::hint::black_box(
        acacia_script_cs::acacia_ffi_main_program_marker as extern "C" fn() -> u32,
    );
    std::hint::black_box(
        acacia_script_cs::acacia_get_last_error as unsafe extern "C" fn(*mut u8, i32) -> i32,
    );
    std::hint::black_box(acacia_script_cs::acacia_clear_error as extern "C" fn());
    std::hint::black_box(
        acacia_script_cs::ffi::entity::acacia_entity_is_alive
            as extern "C" fn(FfiEntity) -> FfiBool,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::component_probe::acacia_component_exists
            as extern "C" fn(FfiEntity, u32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node::acacia_node_get_dimension
            as unsafe extern "C" fn(FfiEntity, *mut u8) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node::acacia_node_get_id
            as unsafe extern "C" fn(FfiEntity, *mut u8) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node::acacia_node_find_by_id
            as unsafe extern "C" fn(*const u8, *mut FfiEntity) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_get_transform_3d
            as unsafe extern "C" fn(FfiEntity, *mut FfiTransform3D) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_set_transform_3d
            as unsafe extern "C" fn(FfiEntity, *const FfiTransform3D) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_set_transform_3d_batch
            as unsafe extern "C" fn(
                *const FfiEntity,
                *const FfiTransform3D,
                *mut StatusCode,
                usize,
            ) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_get_position_3d
            as unsafe extern "C" fn(FfiEntity, *mut FfiVec3) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_set_position_3d
            as unsafe extern "C" fn(FfiEntity, *const FfiVec3) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::data_asset::acacia_data_load_ref
            as unsafe extern "C" fn(*const u8) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node_asset::acacia_node_asset_load_ref
            as unsafe extern "C" fn(*const u8) -> u64,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node_asset::acacia_node_asset_unload
            as extern "C" fn(u64) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node_asset::acacia_node_asset_root_dimension
            as unsafe extern "C" fn(u64, *mut u8) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node_asset::acacia_node_asset_instantiate
            as extern "C" fn(u64, FfiTransform3D, u8) -> FfiEntity,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::asset::acacia_handle_state as extern "C" fn(u64) -> u8,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::asset::acacia_handle_progress as extern "C" fn(u64) -> f32,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::asset::acacia_handle_error
            as unsafe extern "C" fn(u64, *mut u8, i32) -> i32,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_report_engine_access_fatal
            as unsafe extern "C" fn(u64, u64, u32, *const u8, i32),
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_exchange
            as unsafe extern "C" fn(*mut u8, u32) -> u32,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_registration_begin
            as extern "C" fn() -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_register_type
            as unsafe extern "C" fn(FfiScriptTypeId, u64, *const u8, i32, u8) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_set_execution_order
            as extern "C" fn(FfiScriptTypeId, i32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_set_required_components
            as unsafe extern "C" fn(FfiScriptTypeId, *const u64, i32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_set_enabled
            as extern "C" fn(FfiEntity, FfiScriptTypeId, u64, FfiBool) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_field_map_load
            as unsafe extern "C" fn(*const u8, i32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::data_asset::acacia_data_register_type
            as unsafe extern "C" fn(u64, *const u8, i32) -> StatusCode,
    );
    // The managed batch loop brackets every Start/Update/FixedUpdate/LateUpdate
    // callback with a per-script command overlay via these exports.
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_overlay_begin as extern "C" fn(),
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_overlay_end as extern "C" fn(),
    );
    // Managed `ScriptLookup` (Get/TryGet/Require<TScript>) resolves sibling
    // scripts by reading their GC handles out of native managed-script storage
    // through this export.
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_collect_handles
            as unsafe extern "C" fn(FfiEntity, *mut u64, i32, *mut i32) -> StatusCode,
    );
}

fn register_script_type(
    world: &mut World,
    script_type_id: ScriptTypeId,
    name: &str,
    mask: CallbackMask,
) {
    if world.get_resource::<ScriptTypeMap>().is_none() {
        world.insert_resource(ScriptTypeMap::new());
    }
    if world.get_resource::<ManagedScriptStore>().is_none() {
        world.insert_resource(ManagedScriptStore::new());
    }
    let layout_fingerprint = world
        .get_resource::<FieldMapResource>()
        .and_then(|field_map| field_map.get_by_id(script_type_id.0))
        .map(|entry| entry.layout_fingerprint)
        // Only synthetic fieldless bookkeeping tests omit shipped metadata;
        // production registration has no fingerprint fallback.
        .unwrap_or(TEST_LAYOUT_FINGERPRINT);
    world.resource_mut::<ScriptTypeMap>().register(
        script_type_id,
        name.to_owned(),
        layout_fingerprint,
        mask,
    );
}

fn add_script_slot(
    world: &mut World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    gc_handle: u64,
    mask: CallbackMask,
    started: bool,
    enabled: bool,
) {
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    let mut slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits, mask);
    slot.started = if started { 1 } else { 0 };
    slot.enabled = if enabled { 1 } else { 0 };
    let fixed_size = world
        .resource::<ScriptTypeMap>()
        .field_blob_size(script_type_id);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, vec![0; fixed_size]),
            fixed_size,
        )
        .expect("managed script storage must attach");
}

/// The script type id the generated managed bootstrap computes for a
/// fully-qualified script type name: xxh64 over the UTF-8 name, seed 0.
///
fn managed_script_type_id(fully_qualified_name: &str) -> ScriptTypeId {
    ScriptTypeId(xxhash_rust::xxh64::xxh64(
        fully_qualified_name.as_bytes(),
        0,
    ))
}

fn add_script_field_blob(
    world: &mut World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    bytes: &[u8],
    align: usize,
) {
    world.resource_mut::<ScriptTypeMap>().register_field_blob(
        script_type_id,
        bytes.len(),
        align,
        bytes.len(),
    );
    let slot = *world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type_id)
        .expect("managed script storage must already exist")
        .slot();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, bytes.to_vec()),
            bytes.len(),
        )
        .expect("managed script field storage must attach");
    bind_script_attachments(world, [(entity, script_type_id)]);
}

fn bind_script_attachments(
    world: &mut World,
    scripts: impl IntoIterator<Item = (acacia_core::Entity, ScriptTypeId)>,
) {
    let entries = {
        let store = world.resource::<ManagedScriptStore>();
        scripts
            .into_iter()
            .map(|(entity, script_type_id)| {
                let entry = store
                    .get(entity, script_type_id)
                    .expect("managed script storage must be present before binding");
                assert_ne!(entry.slot().gc_handle, 0);
                assert_ne!(entry.attachment_identity(), 0);
                acacia_scripting_core::script_packet::DispatchAttachmentEntry {
                    gc_handle: entry.slot().gc_handle,
                    entity_bits: entry.slot().entity_bits,
                    script_type_id: script_type_id.0,
                    attachment_identity: entry.attachment_identity(),
                    enabled: u8::from(entry.slot().is_enabled()),
                }
            })
            .collect::<Vec<_>>()
    };
    if entries.is_empty() {
        return;
    }
    let _world_guard = acacia_script_cs::ffi::world_ptr::enter_world_ptr(world as *mut World)
        .expect("managed attachment binding must enter the world pointer");
    assert!(
        acacia_scripting_core::managed_dispatch::dispatch_controls(
            world,
            &[
                acacia_scripting_core::managed_dispatch::DispatchControlBatch::Attachments {
                    entries,
                }
            ],
        ),
        "managed attachment binding must dispatch"
    );
}

/// Allocate a live managed StartCounter and return its GCHandle value.
///
/// Dispatch skips zero-handle slots by design (a neutralized placeholder —
/// e.g. a cloned slot awaiting its fresh managed shell — is never a live
/// instance), so tests that assert start-marking must back their slots with a
/// real managed object. The engine-ALC ScriptBridge sees the fixture-ALC
/// object as a foreign type and no-ops every callback, which is exactly what
/// these Rust-side bookkeeping tests need.
fn create_start_counter_handle(assembly_dll: &Path) -> u64 {
    let create_ptr = shared_host()
        .runtime()
        .get_function_pointer(
            assembly_dll,
            "ScriptTestAssembly.TestHelper, ScriptTestAssembly",
            "CreateStartCounter",
        )
        .expect("CreateStartCounter must be resolvable");
    let create_fn: extern "C" fn() -> u64 = unsafe { std::mem::transmute(create_ptr) };
    let handle = create_fn();
    assert_ne!(
        handle, 0,
        "CreateStartCounter must return a non-zero GCHandle"
    );
    handle
}

fn add_transform_3d(world: &mut World, entity: acacia_core::Entity) {
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.add_component(entity, LocalTransform3D::identity());
}

fn is_script_started(
    world: &mut World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
) -> bool {
    world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.get(entity, script_type_id))
        .is_some_and(|entry| entry.slot().started != 0)
}

fn has_script(world: &World, entity: acacia_core::Entity, script_type_id: ScriptTypeId) -> bool {
    world
        .get_resource::<ManagedScriptStore>()
        .is_some_and(|store| store.contains(entity, script_type_id))
}

#[test]
fn managed_runtime_init_succeeds() {
    let (_serial, _world) = setup_world_with_managed_dispatcher();
}

#[test]
fn assets_load_data_ref_loads_acaciadata_from_asset_database() {
    use acacia_script_cs::data_dispatch::{DataDispatcher, DataLoadFn};
    use acacia_script_cs::ffi::asset_database::{
        clear_project_assets_path, set_project_assets_path, update_asset_database,
    };
    use acacia_script_cs::ffi::world_ptr::enter_world_ptr;

    struct AssetDbGuard {
        root: std::path::PathBuf,
    }

    impl Drop for AssetDbGuard {
        fn drop(&mut self) {
            update_asset_database(vec![]);
            clear_project_assets_path();
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    let data_load_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "ProxyDataLoad")
        .expect("ProxyDataLoad must be resolvable");
    let data_load_fn: DataLoadFn = unsafe { std::mem::transmute(data_load_ptr) };

    let load_asset_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "LoadTestStatsAsset")
        .expect("LoadTestStatsAsset must be resolvable");
    let load_asset_fn: unsafe extern "C" fn(*const u8) -> i32 =
        unsafe { std::mem::transmute(load_asset_ptr) };

    let asset_id = acacia_core::AssetId::new();
    let root = std::env::temp_dir().join(format!("acacia-data-e2e-{asset_id}"));
    let assets_dir = root.join("assets");
    let data_path = assets_dir.join("Data").join("test_stats.acaciadata");
    let _guard = AssetDbGuard { root };

    std::fs::create_dir_all(
        data_path
            .parent()
            .expect("data asset path must have a parent"),
    )
    .expect("data asset directory must be created");
    std::fs::write(
        &data_path,
        "type = \"TestStats\"\nDamage = 25.5\nLevel = 7\nName = \"Sword\"",
    )
    .expect("data asset fixture must be written");

    set_project_assets_path(assets_dir);
    update_asset_database(vec![(
        asset_id.to_string(),
        "Data/test_stats.acaciadata".to_string(),
    )]);

    let mut world = World::new();
    world.insert_resource(DataDispatcher {
        load: Some(data_load_fn),
        evict: None,
        reload: None,
    });

    let _world_guard =
        enter_world_ptr(&mut world as *mut World).expect("world pointer must be available");
    let result = unsafe { load_asset_fn(asset_id.uuid().as_bytes().as_ptr()) };

    assert_eq!(
        result, 0,
        "Assets.Load<TestStats>(AssetRef<TestStats>) must load the .acaciadata through the asset database path"
    );
}

#[test]
fn serialized_asset_ref_nodeasset_loads_and_instantiates() {
    use acacia_loader::{AssetServer, HandleState};
    use acacia_script_cs::ffi::world_ptr::enter_world_ptr;

    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();
    initialize_test_serialization(runtime, &assembly_dll);

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    let load_asset_ptr = runtime
        .get_function_pointer(
            &assembly_dll,
            helper_type,
            "LoadSerializedNodeAssetAndSpawn",
        )
        .expect("LoadSerializedNodeAssetAndSpawn must be resolvable");
    let load_asset_fn: unsafe extern "C" fn(u64, *const u8) -> i32 =
        unsafe { std::mem::transmute(load_asset_ptr) };
    let create_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "CreateSerializedNodeSpawner")
        .expect("CreateSerializedNodeSpawner must be resolvable");
    let create: extern "C" fn() -> u64 = unsafe { std::mem::transmute(create_ptr) };

    let asset_id = acacia_core::AssetId::new();
    let tree_id = uuid::Uuid::new_v4();
    let node_id = uuid::Uuid::new_v4();
    let toml = format!(
        r#"[node_file]
id = "{tree_id}"
name = "Serialized Prefab"
format_version = 1

[[node]]
id = "{node_id}"
name = "Root"
dimension = "general"
"#
    );

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));
    acacia_node::register_node_runtime_components(&mut world);
    world.insert_resource(acacia_node::NodeComponentRegistry::default());

    let mut server = AssetServer::new();
    server.register_loader(acacia_node::NodeAssetLoader);
    let handle = server.load_from_bytes::<acacia_node::NodeAsset>(asset_id, toml.as_bytes());
    assert_eq!(handle.state(), HandleState::Loaded);
    world.insert_resource(server);

    let _world_guard =
        enter_world_ptr(&mut world as *mut World).expect("world pointer must be available");
    let type_name = "ScriptTestAssembly.SerializedNodeSpawner";
    let type_id = managed_script_type_id(type_name);
    let mask = CallbackMask(CallbackMask::CB_AWAKE | CallbackMask::CB_DESTROY);
    let register_status = unsafe {
        acacia_script_cs::ffi::script::acacia_script_register_type(
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
            script_layout_fingerprint(&world, type_id),
            type_name.as_ptr(),
            type_name.len() as i32,
            mask.0,
        )
    };
    assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);
    let entity = world.spawn();
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let gc_handle = create();
    let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
        acacia_script_cs::types::FfiEntity(entity_bits),
        acacia_script_cs::types::FfiScriptTypeId(type_id.0),
        acacia_script_cs::types::FfiGCHandle(gc_handle),
    );
    assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);
    let result = unsafe { load_asset_fn(gc_handle, asset_id.uuid().as_bytes().as_ptr()) };
    let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
        acacia_script_cs::types::FfiEntity(entity_bits),
        acacia_script_cs::types::FfiScriptTypeId(type_id.0),
    );
    assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);

    assert_eq!(
        result, 0,
        "[SerializeField] AssetRef<NodeAsset> woven into the field blob must round-trip through the reference accessors, load through Assets.Load, and instantiate"
    );
}

#[test]
fn start_called_once_across_frames() {
    let (assembly_dll, _) = build_and_get_paths();
    let (_serial, mut world) = setup_world_with_fixture_dispatcher(&assembly_dll);
    let handle = create_start_counter_handle(&assembly_dll);
    let entity = world.spawn();
    let tid = ScriptTypeId(1);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script_slot(
        &mut world,
        entity,
        tid,
        handle,
        CallbackMask::ALL,
        false,
        true,
    );

    script_update(&mut world, 0.016);
    script_update(&mut world, 0.016);

    assert!(
        is_script_started(&mut world, entity, tid),
        "script must be marked started after first update"
    );
}

#[test]
fn disabled_script_skips_start_and_update() {
    let (_serial, mut world) = setup_world_with_managed_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(2);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script_slot(&mut world, entity, tid, 0, CallbackMask::ALL, false, false);

    script_update(&mut world, 0.016);

    assert!(
        !is_script_started(&mut world, entity, tid),
        "disabled script must not be started"
    );
}

#[test]
fn multiple_scripts_per_entity_all_started() {
    let (assembly_dll, _) = build_and_get_paths();
    let (_serial, mut world) = setup_world_with_fixture_dispatcher(&assembly_dll);
    let handle1 = create_start_counter_handle(&assembly_dll);
    let handle2 = create_start_counter_handle(&assembly_dll);
    let entity = world.spawn();
    let tid1 = ScriptTypeId(3);
    let tid2 = ScriptTypeId(4);
    register_script_type(&mut world, tid1, "TestA", CallbackMask::ALL);
    register_script_type(&mut world, tid2, "TestB", CallbackMask::ALL);
    add_script_slot(
        &mut world,
        entity,
        tid1,
        handle1,
        CallbackMask::ALL,
        false,
        true,
    );
    add_script_slot(
        &mut world,
        entity,
        tid2,
        handle2,
        CallbackMask::ALL,
        false,
        true,
    );

    script_update(&mut world, 0.016);

    assert!(
        is_script_started(&mut world, entity, tid1),
        "first script must be marked started"
    );
    assert!(
        is_script_started(&mut world, entity, tid2),
        "second script must be marked started"
    );
}

#[test]
fn despawn_removes_scripts() {
    let (_serial, mut world) = setup_world_with_managed_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(5);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script_slot(&mut world, entity, tid, 0, CallbackMask::ALL, false, true);
    assert!(has_script(&world, entity, tid));

    world.despawn(entity);
    assert!(
        !has_script(&world, entity, tid),
        "managed script entry must be removed after despawn"
    );
}

#[test]
fn already_started_script_skips_on_start() {
    let (_serial, mut world) = setup_world_with_managed_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(6);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script_slot(&mut world, entity, tid, 0, CallbackMask::ALL, true, true);

    script_update(&mut world, 0.016);

    assert!(
        is_script_started(&mut world, entity, tid),
        "previously-started script must still be started"
    );
}

#[test]
fn multiple_entities_all_get_started() {
    let (assembly_dll, _) = build_and_get_paths();
    let (_serial, mut world) = setup_world_with_fixture_dispatcher(&assembly_dll);
    let h1 = create_start_counter_handle(&assembly_dll);
    let h2 = create_start_counter_handle(&assembly_dll);
    let h3 = create_start_counter_handle(&assembly_dll);
    let e1 = world.spawn();
    let e2 = world.spawn();
    let e3 = world.spawn();
    let tid1 = ScriptTypeId(10);
    let tid2 = ScriptTypeId(11);
    let tid3 = ScriptTypeId(12);
    register_script_type(&mut world, tid1, "A", CallbackMask::ALL);
    register_script_type(&mut world, tid2, "B", CallbackMask::ALL);
    register_script_type(&mut world, tid3, "C", CallbackMask::ALL);
    add_script_slot(&mut world, e1, tid1, h1, CallbackMask::ALL, false, true);
    add_script_slot(&mut world, e2, tid2, h2, CallbackMask::ALL, false, true);
    add_script_slot(&mut world, e3, tid3, h3, CallbackMask::ALL, false, true);

    script_update(&mut world, 0.016);

    assert!(is_script_started(&mut world, e1, tid1));
    assert!(is_script_started(&mut world, e2, tid2));
    assert!(is_script_started(&mut world, e3, tid3));
}

/// End-to-end test: a real managed GCHandle is created by calling into
/// ScriptTestAssembly's TestHelper.CreateStartCounter, and the lifecycle
/// dispatch is wired using proxy callbacks that live in the SAME
/// assembly-load context as the script objects.
///
/// Background: `load_assembly_and_get_function_pointer` loads each assembly
/// into an isolated AssemblyLoadContext. GCHandle.Target objects created in
/// one context appear as a different type to code from another context, causing
/// `as AcaciaScript` casts in ScriptBridge to return null. The proxy methods
/// in TestHelper replicate the ScriptBridge logic entirely within ScriptTestAssembly's
/// context, so type identity is preserved end-to-end.
#[test]
fn end_to_end_start_counter_with_real_gc_handle() {
    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    let on_start_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "ProxyOnStart")
        .expect("ProxyOnStart must be resolvable");

    let on_start: unsafe extern "C" fn(u64, u64) = unsafe { std::mem::transmute(on_start_ptr) };
    let dispatcher = proxy_dispatcher(runtime, &assembly_dll);

    let reset_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "ResetStartCount")
        .expect("ResetStartCount must be resolvable");
    let reset_fn: extern "C" fn() = unsafe { std::mem::transmute(reset_ptr) };

    let create_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "CreateStartCounter")
        .expect("CreateStartCounter must be resolvable");
    let create_fn: extern "C" fn() -> u64 = unsafe { std::mem::transmute(create_ptr) };

    let get_count_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "GetStartCount")
        .expect("GetStartCount must be resolvable");
    let get_count_fn: extern "C" fn() -> i32 = unsafe { std::mem::transmute(get_count_ptr) };

    reset_fn();
    assert_eq!(get_count_fn(), 0, "start count must be 0 after reset");

    let gc_handle_value = create_fn();
    assert_ne!(
        gc_handle_value, 0,
        "CreateStartCounter must return a non-zero GCHandle"
    );
    assert_eq!(
        get_count_fn(),
        0,
        "create does not call Start; count must still be 0"
    );

    unsafe { on_start(gc_handle_value, 0) };
    assert_eq!(
        get_count_fn(),
        1,
        "ProxyOnStart must invoke Start() and increment StartCount"
    );

    reset_fn();

    let mut world = World::new();
    insert_dispatcher(&mut world, dispatcher);
    world.insert_resource(ScriptTypeMap::new());

    let entity = world.spawn();
    let gc_handle_value2 = create_fn();
    let tid = ScriptTypeId(99);
    register_script_type(&mut world, tid, "StartCounter", CallbackMask::ALL);
    add_script_slot(
        &mut world,
        entity,
        tid,
        gc_handle_value2,
        CallbackMask::ALL,
        false,
        true,
    );

    assert_eq!(
        get_count_fn(),
        0,
        "start count must be 0 before any script_update"
    );

    script_update(&mut world, 0.016);

    assert_eq!(
        get_count_fn(),
        1,
        "start count must be 1 after first script_update"
    );

    script_update(&mut world, 0.016);

    assert_eq!(
        get_count_fn(),
        1,
        "start count must remain 1 after second script_update (OnStart fires only once)"
    );

    assert!(is_script_started(&mut world, entity, tid));
}

#[test]
fn managed_awake_reads_authored_fixed_and_default_dynamic_native_fields() {
    use acacia_scripting_core::field_map::{
        DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldEntry,
        FieldMapResource, DYNAMIC_TAG_STRING,
    };
    use acacia_scripting_core::PendingScriptFields;

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    let create: extern "C" fn() -> u64 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "CreateAwakeFieldReader")
                .expect("CreateAwakeFieldReader must be resolvable"),
        )
    };
    let reset: extern "C" fn() = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "ResetAwakeFieldReader")
                .expect("ResetAwakeFieldReader must be resolvable"),
        )
    };
    let observed_speed: extern "C" fn() -> f32 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "GetAwakeObservedSpeed")
                .expect("GetAwakeObservedSpeed must be resolvable"),
        )
    };
    let observed_default_label: extern "C" fn() -> i32 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "AwakeObservedDefaultLabel")
                .expect("AwakeObservedDefaultLabel must be resolvable"),
        )
    };

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());

    let type_name = "ScriptTestAssembly.AwakeFieldReader";
    let type_id = managed_script_type_id(type_name);
    let label = b"awake-default";
    let mut label_default = (label.len() as i32).to_le_bytes().to_vec();
    label_default.extend_from_slice(label);
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: type_id.0,
            layout_fingerprint: 0,
            type_aliases: Vec::new(),
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                replication: Default::default(),
                type_tag: 0,
                ecs_offset: 0,
                name: "Speed".to_string(),
                aliases: Vec::new(),
            }],
            dynamic_fields: vec![DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "Label".to_string(),
                aliases: Vec::new(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: 2.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: vec![DynamicFieldDefault {
                name: "Label".to_string(),
                bytes: label_default,
            }],
        })
        .expect("seal canonical v8 field-map fixture"),
    ]));

    PendingScriptFields::register(&mut world);
    let entity = world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored(type_name.to_string(), b"Speed = 7.25\n".to_vec());
    world.add_component(entity, pending);

    let _world_scope = acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
        .expect("ambient world must install");
    let mask = CallbackMask(CallbackMask::CB_AWAKE | CallbackMask::CB_DESTROY);
    let register_status = unsafe {
        acacia_script_cs::ffi::script::acacia_script_register_type(
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
            script_layout_fingerprint(&world, type_id),
            type_name.as_ptr(),
            type_name.len() as i32,
            mask.0,
        )
    };
    assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);

    reset();
    let gc_handle = create();
    assert_ne!(gc_handle, 0);
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
        acacia_script_cs::types::FfiEntity(entity_bits),
        acacia_script_cs::types::FfiScriptTypeId(type_id.0),
        acacia_script_cs::types::FfiGCHandle(gc_handle),
    );
    assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);
    assert_eq!(observed_speed(), 7.25);
    assert_eq!(observed_default_label(), 1);

    let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
        acacia_script_cs::types::FfiEntity(entity_bits),
        acacia_script_cs::types::FfiScriptTypeId(type_id.0),
    );
    assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
}

#[test]
fn managed_rmw_preserves_reentrant_siblings_and_updates_array_element_once() {
    use acacia_scripting_core::field_map::{
        DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldEntry,
        FieldMapResource, DYNAMIC_TAG_I32,
    };

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    let create: extern "C" fn() -> u64 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "CreateRmwFieldScript")
                .expect("CreateRmwFieldScript must be resolvable"),
        )
    };
    let reset: extern "C" fn() = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "ResetRmwFieldScript")
                .expect("ResetRmwFieldScript must be resolvable"),
        )
    };
    let observed: extern "C" fn() -> i32 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "RmwFieldScriptObserved")
                .expect("RmwFieldScriptObserved must be resolvable"),
        )
    };

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());

    let type_name = "ScriptTestAssembly.RmwFieldScript";
    let type_id = managed_script_type_id(type_name);
    let mut position_default = Vec::new();
    position_default.extend_from_slice(&1f32.to_le_bytes());
    position_default.extend_from_slice(&2f32.to_le_bytes());
    position_default.extend_from_slice(&3f32.to_le_bytes());
    let mut counters_default = 2i32.to_le_bytes().to_vec();
    counters_default.extend_from_slice(&10i32.to_le_bytes());
    counters_default.extend_from_slice(&20i32.to_le_bytes());
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: type_id.0,
            layout_fingerprint: 0,
            type_aliases: Vec::new(),
            blob_size: 12,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                replication: Default::default(),
                type_tag: 9,
                ecs_offset: 0,
                name: "Position".to_string(),
                aliases: Vec::new(),
            }],
            dynamic_fields: vec![DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Array,
                element_tag: DYNAMIC_TAG_I32,
                key_tag: 0,
                value_tag: 0,
                name: "Counters".to_string(),
                aliases: Vec::new(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: position_default,
            dynamic_defaults: vec![DynamicFieldDefault {
                name: "Counters".to_string(),
                bytes: counters_default,
            }],
        })
        .expect("seal canonical v8 field-map fixture"),
    ]));

    let entity = world.spawn();
    let world_scope = acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
        .expect("ambient world must install");
    let mask =
        CallbackMask(CallbackMask::CB_START | CallbackMask::CB_UPDATE | CallbackMask::CB_DESTROY);
    let register_status = unsafe {
        acacia_script_cs::ffi::script::acacia_script_register_type(
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
            script_layout_fingerprint(&world, type_id),
            type_name.as_ptr(),
            type_name.len() as i32,
            mask.0,
        )
    };
    assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);

    reset();
    let gc_handle = create();
    assert_ne!(gc_handle, 0);
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
        acacia_script_cs::types::FfiEntity(entity_bits),
        acacia_script_cs::types::FfiScriptTypeId(type_id.0),
        acacia_script_cs::types::FfiGCHandle(gc_handle),
    );
    assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);

    drop(world_scope);
    script_update(&mut world, 0.016);
    assert_eq!(
        observed(),
        0b11_1111,
        "RMW observation bits are X, Y, unchanged Z, array value, single index evaluation, and caught RHS throw",
    );

    let _world_scope = acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
        .expect("ambient world must reinstall for detach");
    let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
        acacia_script_cs::types::FfiEntity(entity_bits),
        acacia_script_cs::types::FfiScriptTypeId(type_id.0),
    );
    assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
}

#[test]
fn managed_math_collections_hydrate_and_preserve_native_value_semantics() {
    use acacia_scripting_core::field_map::{
        DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldMapResource,
        DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4,
    };
    fn encode_vectors<const N: usize>(values: &[[f32; N]]) -> Vec<u8> {
        let mut bytes = (values.len() as i32).to_le_bytes().to_vec();
        for value in values {
            for component in value {
                bytes.extend_from_slice(&component.to_le_bytes());
            }
        }
        bytes
    }

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    let create: extern "C" fn() -> u64 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "CreateMathCollectionScript")
                .expect("CreateMathCollectionScript must be resolvable"),
        )
    };
    let reset: extern "C" fn() = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "ResetMathCollectionScript")
                .expect("ResetMathCollectionScript must be resolvable"),
        )
    };
    let observed: extern "C" fn() -> i32 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "MathCollectionScriptObserved")
                .expect("MathCollectionScriptObserved must be resolvable"),
        )
    };

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());

    let type_name = "ScriptTestAssembly.MathCollectionScript";
    let type_id = managed_script_type_id(type_name);
    let mut rotations_default = 1i32.to_le_bytes().to_vec();
    for component in [0f32, 2f32] {
        rotations_default.extend_from_slice(&component.to_le_bytes());
    }
    for component in [0.1f32, 0.2f32, 0.3f32, 0.9f32] {
        rotations_default.extend_from_slice(&component.to_le_bytes());
    }
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: type_id.0,
            layout_fingerprint: 0,
            type_aliases: Vec::new(),
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: vec![
                DynamicFieldEntry {
                    replication: Default::default(),
                    kind: DynamicFieldKind::Array,
                    element_tag: DYNAMIC_TAG_VECTOR2,
                    key_tag: 0,
                    value_tag: 0,
                    name: "Points".to_string(),
                    aliases: Vec::new(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
                DynamicFieldEntry {
                    replication: Default::default(),
                    kind: DynamicFieldKind::List,
                    element_tag: DYNAMIC_TAG_VECTOR3,
                    key_tag: 0,
                    value_tag: 0,
                    name: "Path".to_string(),
                    aliases: Vec::new(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
                DynamicFieldEntry {
                    replication: Default::default(),
                    kind: DynamicFieldKind::Dictionary,
                    element_tag: 0,
                    key_tag: DYNAMIC_TAG_VECTOR2,
                    value_tag: DYNAMIC_TAG_QUATERNION,
                    name: "Rotations".to_string(),
                    aliases: Vec::new(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
                DynamicFieldEntry {
                    replication: Default::default(),
                    kind: DynamicFieldKind::Set,
                    element_tag: DYNAMIC_TAG_VECTOR4,
                    key_tag: 0,
                    value_tag: 0,
                    name: "Seen".to_string(),
                    aliases: Vec::new(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
            ],
            default_blob: Vec::new(),
            dynamic_defaults: vec![
                DynamicFieldDefault {
                    name: "Points".to_string(),
                    bytes: encode_vectors(&[[1f32, 2f32], [3f32, 4f32]]),
                },
                DynamicFieldDefault {
                    name: "Path".to_string(),
                    bytes: encode_vectors(&[[5f32, 6f32, 7f32]]),
                },
                DynamicFieldDefault {
                    name: "Rotations".to_string(),
                    bytes: rotations_default,
                },
                DynamicFieldDefault {
                    name: "Seen".to_string(),
                    bytes: encode_vectors(&[[1f32, 2f32, 3f32, 4f32]]),
                },
            ],
        })
        .expect("seal canonical v8 field-map fixture"),
    ]));

    let entity = world.spawn();
    let world_scope = acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
        .expect("ambient world must install");
    let mask =
        CallbackMask(CallbackMask::CB_START | CallbackMask::CB_UPDATE | CallbackMask::CB_DESTROY);
    let register_status = unsafe {
        acacia_script_cs::ffi::script::acacia_script_register_type(
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
            script_layout_fingerprint(&world, type_id),
            type_name.as_ptr(),
            type_name.len() as i32,
            mask.0,
        )
    };
    assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);

    reset();
    let gc_handle = create();
    assert_ne!(gc_handle, 0);
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
        acacia_script_cs::types::FfiEntity(entity_bits),
        acacia_script_cs::types::FfiScriptTypeId(type_id.0),
        acacia_script_cs::types::FfiGCHandle(gc_handle),
    );
    assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);

    drop(world_scope);
    script_update(&mut world, 0.016);
    let rotations = &world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(entity)
        .expect("dynamic script fields must be present")
        .get(type_id.0, "Rotations")
        .expect("rotation dictionary must be present")
        .bytes;
    assert_eq!(rotations.len(), 4 + 8 + 16);
    assert_eq!(
        f32::from_le_bytes(rotations[12..16].try_into().unwrap()),
        9f32,
        "dictionary indexer assignment must replace the native quaternion value",
    );
    assert_eq!(
        observed(),
        0x7ff,
        "math collection bits cover native defaults, signed-zero vector keys, direct replacement, persisted mutations, remove/add, and NaN set equality",
    );

    let _world_scope = acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
        .expect("ambient world must reinstall for detach");
    let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
        acacia_script_cs::types::FfiEntity(entity_bits),
        acacia_script_cs::types::FfiScriptTypeId(type_id.0),
    );
    assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
}

#[test]
fn managed_aggregate_lifecycle_survives_clone_save_and_fresh_instantiation() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    let create: extern "C" fn() -> u64 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "CreateAggregateLifecycleScript")
                .expect("CreateAggregateLifecycleScript must be resolvable"),
        )
    };
    let reset: extern "C" fn() = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "ResetAggregateLifecycleScript")
                .expect("ResetAggregateLifecycleScript must be resolvable"),
        )
    };
    let observed: extern "C" fn() -> u64 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(
                    &assembly_dll,
                    helper_type,
                    "AggregateLifecycleScriptObserved",
                )
                .expect("AggregateLifecycleScriptObserved must be resolvable"),
        )
    };
    let try_subtype: extern "C" fn(u64) -> i32 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "AggregateLifecycleTrySubtype")
                .expect("AggregateLifecycleTrySubtype must be resolvable"),
        )
    };
    let mutate: extern "C" fn(u64, i32) -> i32 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "AggregateLifecycleMutate")
                .expect("AggregateLifecycleMutate must be resolvable"),
        )
    };

    let type_name = "ScriptTestAssembly.AggregateLifecycleScript";
    let type_id = managed_script_type_id(type_name);
    let metadata = acacia_scripting_core::field_map::load_field_map(
        &woven_metadata_dir(&assembly_dll).join("field_map.bin"),
    )
    .expect("field_map.bin emitted for the woven fixture must load");
    let entries = metadata.script_types.clone();
    let field_entry = entries
        .iter()
        .find(|entry| entry.type_id == type_id.0)
        .expect("real Weaver output must contain AggregateLifecycleScript")
        .clone();
    for name in [
        "Settings._baseValue",
        "Settings.Other",
        "Settings.Nested.Counter",
        "Settings.Child.Value",
        "Settings.Box.Value",
        "StructState.Counter",
        "StructState.Nested.Counter",
        "Optional._value",
    ] {
        assert!(
            field_entry.fields.iter().any(|field| field.name == name),
            "fixed aggregate leaf {name} must use its canonical dotted name"
        );
    }
    for name in [
        "Settings.Numbers",
        "Settings.Items",
        "Settings.Lookup",
        "Settings.Seen",
        "PairArray",
        "PairList",
        "PairMap",
        "PairSet",
    ] {
        assert!(
            field_entry
                .dynamic_fields
                .iter()
                .any(|field| field.name == name),
            "dynamic aggregate field {name} must use its canonical name"
        );
    }

    let mask = CallbackMask(
        CallbackMask::CB_AWAKE
            | CallbackMask::CB_START
            | CallbackMask::CB_UPDATE
            | CallbackMask::CB_DESTROY,
    );
    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_metadata(metadata.clone()));
    acacia_script_cs::systems::install_script_clone_observer(&mut world);

    let entity = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let source_node_id = world.assign_id(entity);
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    let source_handle;
    {
        let _world_scope =
            acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
                .expect("ambient source world must install");
        let register_status = unsafe {
            acacia_script_cs::ffi::script::acacia_script_register_type(
                acacia_script_cs::types::FfiScriptTypeId(type_id.0),
                script_layout_fingerprint(&world, type_id),
                type_name.as_ptr(),
                type_name.len() as i32,
                mask.0,
            )
        };
        assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);
        reset();
        source_handle = create();
        assert_ne!(source_handle, 0);
        let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
            acacia_script_cs::types::FfiEntity(entity_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
            acacia_script_cs::types::FfiGCHandle(source_handle),
        );
        assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);
        assert_eq!(
            observed(),
            0,
            "Awake must run before authored references exist"
        );
    }

    script_update(&mut world, 0.016);
    assert_eq!(
        observed(),
        (1u64 << 14) - 1,
        "initial Start and Update must observe defaults, nested RMW, collection mutations, and private constructor state"
    );

    {
        let _world_scope =
            acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
                .expect("ambient source world must reinstall");
        let before = script_storage_snapshot(&world, entity, type_id, &field_entry);
        assert_eq!(try_subtype(source_handle), 1);
        let after = script_storage_snapshot(&world, entity, type_id, &field_entry);
        assert_eq!(
            after, before,
            "a rejected runtime subtype must not change fixed or dynamic native storage"
        );
    }

    let registry = acacia_node::NodeComponentRegistry::default();
    let saved = acacia_node::save_node(
        &world,
        &registry,
        uuid::Uuid::new_v4(),
        "Aggregate lifecycle",
        &[entity],
    )
    .expect("aggregate lifecycle node must save");
    let saved_toml =
        acacia_node::to_toml_string(&saved).expect("aggregate lifecycle node must serialize");
    let script_table = saved.nodes[0]
        .scripts
        .get(type_name)
        .and_then(|value| value.as_table())
        .expect("saved node must contain the canonical aggregate script table");
    assert_eq!(
        script_table
            .get("Settings.Other")
            .and_then(|value| value.as_integer()),
        Some(99)
    );
    assert_eq!(
        script_table
            .get("StructState.Counter")
            .and_then(|value| value.as_integer()),
        Some(21)
    );
    for name in [
        "Settings.Items",
        "Settings.Lookup",
        "PairArray",
        "PairList",
        "PairMap",
        "PairSet",
    ] {
        assert!(
            script_table.contains_key(name),
            "saved script table must contain {name}"
        );
    }
    assert!(
        saved_toml.contains("\"Settings.Other\" = 99"),
        "serialized node text must preserve dotted keys literally"
    );

    let source_before_clone = script_storage_snapshot(&world, entity, type_id, &field_entry);
    let clone = world
        .clone_entity_recursive(entity, None, None)
        .expect("aggregate script entity must clone");
    world.assign_id(clone);
    assert_eq!(
        script_storage_snapshot(&world, clone, type_id, &field_entry),
        source_before_clone,
        "clone must begin with an independent deep copy of fixed and dynamic storage"
    );
    let clone_bits = (clone.generation() as u64) << 32 | clone.index() as u64;
    let clone_handle;
    {
        let _world_scope =
            acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
                .expect("ambient clone world must install");
        clone_handle = create();
        assert_ne!(clone_handle, 0);
        let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
            acacia_script_cs::types::FfiEntity(clone_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
            acacia_script_cs::types::FfiGCHandle(clone_handle),
        );
        assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);
        assert_eq!(mutate(clone_handle, 111), 1);
    }
    assert_eq!(
        script_storage_snapshot(&world, entity, type_id, &field_entry),
        source_before_clone,
        "mutating the clone must not change the source"
    );
    let clone_after_mutation = script_storage_snapshot(&world, clone, type_id, &field_entry);
    assert_ne!(clone_after_mutation, source_before_clone);
    {
        let _world_scope =
            acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
                .expect("ambient source world must reinstall for mutation");
        assert_eq!(mutate(source_handle, 222), 1);
    }
    assert_eq!(
        script_storage_snapshot(&world, clone, type_id, &field_entry),
        clone_after_mutation,
        "mutating the source must not change the clone"
    );

    {
        let _world_scope =
            acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
                .expect("ambient source world must reinstall for detach");
        for bits in [clone_bits, entity_bits] {
            let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
                acacia_script_cs::types::FfiEntity(bits),
                acacia_script_cs::types::FfiScriptTypeId(type_id.0),
            );
            assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
        }
    }
    world.despawn(clone);

    let mut loaded_world = World::new();
    insert_dispatcher(&mut loaded_world, proxy_dispatcher(runtime, &assembly_dll));
    loaded_world.insert_resource(ScriptTypeMap::new());
    loaded_world.insert_resource(FieldMapResource::from_metadata(metadata));
    acacia_node::register_node_runtime_components(&mut loaded_world);
    {
        let _world_scope =
            acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut loaded_world as *mut World)
                .expect("ambient instantiated world must install for type registration");
        let register_status = unsafe {
            acacia_script_cs::ffi::script::acacia_script_register_type(
                acacia_script_cs::types::FfiScriptTypeId(type_id.0),
                script_layout_fingerprint(&loaded_world, type_id),
                type_name.as_ptr(),
                type_name.len() as i32,
                mask.0,
            )
        };
        assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);
    }
    let loaded = acacia_node::instantiate_node_file(&mut loaded_world, &registry, &saved, None)
        .expect("saved aggregate lifecycle node must instantiate with fresh node IDs");
    acacia_node::mark_node_entities(&mut loaded_world, &loaded.all_entities);
    let loaded_entity = loaded.root_entities[0];
    assert_ne!(
        loaded_world
            .get_entity_id(loaded_entity)
            .expect("instantiated root must have a node ID"),
        source_node_id
    );
    let loaded_bits = (loaded_entity.generation() as u64) << 32 | loaded_entity.index() as u64;
    {
        let _world_scope =
            acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut loaded_world as *mut World)
                .expect("ambient instantiated world must install");
        reset();
        let loaded_handle = create();
        assert_ne!(loaded_handle, 0);
        let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
            acacia_script_cs::types::FfiEntity(loaded_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
            acacia_script_cs::types::FfiGCHandle(loaded_handle),
        );
        assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);
        assert_eq!(
            observed(),
            1u64 << 21,
            "Awake must observe every aggregate Node reference after fresh-ID remapping and before Start"
        );
    }

    script_update(&mut loaded_world, 0.016);
    assert_eq!(
        observed(),
        (1u64 << 22) - (1u64 << 6),
        "fresh instantiation must preserve aggregate state and then run Awake, Start, and Update in order"
    );
    {
        let _world_scope =
            acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut loaded_world as *mut World)
                .expect("ambient instantiated world must reinstall for detach");
        let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
            acacia_script_cs::types::FfiEntity(loaded_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
        );
        assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
    }
}

#[test]
fn end_to_end_component_lookup_is_unified_for_scripts_and_native_components() {
    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    let reset_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "ResetLookupProbe")
        .expect("ResetLookupProbe must be resolvable");
    let reset_fn: extern "C" fn() = unsafe { std::mem::transmute(reset_ptr) };

    let get_flags_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "GetLookupProbeFlags")
        .expect("GetLookupProbeFlags must be resolvable");
    let get_flags_fn: extern "C" fn() -> i32 = unsafe { std::mem::transmute(get_flags_ptr) };

    let create_target_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "CreateLookupTarget")
        .expect("CreateLookupTarget must be resolvable");
    let create_target_fn: extern "C" fn() -> u64 =
        unsafe { std::mem::transmute(create_target_ptr) };

    let create_probe_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "CreateLookupProbe")
        .expect("CreateLookupProbe must be resolvable");
    let create_probe_fn: extern "C" fn() -> u64 = unsafe { std::mem::transmute(create_probe_ptr) };

    let dispatcher = proxy_dispatcher(runtime, &assembly_dll);

    reset_fn();

    let mut world = World::new();
    insert_dispatcher(&mut world, dispatcher);
    world.insert_resource(ScriptTypeMap::new());
    world.register_component::<acacia_physics3d::Rigidbody3D>("Rigidbody3D");

    let entity = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.insert(entity, acacia_physics3d::Rigidbody3D::default());

    let target_handle = create_target_fn();
    let probe_handle = create_probe_fn();
    assert_ne!(target_handle, 0);
    assert_ne!(probe_handle, 0);

    let target_type = ScriptTypeId(120);
    let probe_type = ScriptTypeId(121);
    register_script_type(&mut world, target_type, "LookupTarget", CallbackMask::ALL);
    register_script_type(&mut world, probe_type, "LookupProbe", CallbackMask::ALL);
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(target_type, -10);
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(probe_type, 10);

    add_script_slot(
        &mut world,
        entity,
        target_type,
        target_handle,
        CallbackMask::ALL,
        false,
        true,
    );
    add_script_slot(
        &mut world,
        entity,
        probe_type,
        probe_handle,
        CallbackMask::ALL,
        false,
        true,
    );

    script_update(&mut world, 0.016);

    let flags = get_flags_fn();
    let expected_component_flags = 0b0010_1111
        | if cfg!(feature = "acacia-physics3d") {
            0b0100_0000
        } else {
            0
        };
    assert_eq!(
        flags & 0b0110_1111,
        expected_component_flags,
        "LookupProbe must resolve sibling scripts, and native Rigidbody only when acacia-physics3d is enabled; flags={flags:#010b}"
    );
    assert_eq!(
        flags & 0b0001_0000,
        0,
        "Require<LookupTarget>() must not throw; flags={flags:#010b}"
    );
}

/// Run a PlayerMover script for 60 frames and verify X position advances.
///
/// PlayerMover.Update() moves the entity along X by Speed * Time.DeltaTime.
/// After 60 frames at 1/60 s and speed 10, X should be ~10.0.
#[test]
fn player_mover_60_frames() {
    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    let delta_time: f32 = 1.0 / 60.0;
    let frames: u32 = 60;

    let create_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "CreatePlayerMover")
        .expect("CreatePlayerMover must be resolvable");
    let create_fn: extern "C" fn() -> u64 = unsafe { std::mem::transmute(create_ptr) };

    let dispatcher = proxy_dispatcher(runtime, &assembly_dll);

    let speed: f32 = 10.0;
    let gc_handle_value = create_fn();
    assert_ne!(
        gc_handle_value, 0,
        "CreatePlayerMover must return a non-zero GCHandle"
    );

    let mut world = World::new();
    insert_dispatcher(&mut world, dispatcher);
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));

    let entity = world.spawn();
    add_transform_3d(&mut world, entity);
    // Speed is a woven Tier-1 field: the managed getter resolves the blob by
    // the REAL managed type id, and the harness seeds it like the TOML→blob
    // loader would.
    let tid = managed_script_type_id("ScriptTestAssembly.PlayerMover");
    register_script_type(&mut world, tid, "PlayerMover", CallbackMask::ALL);
    add_script_slot(
        &mut world,
        entity,
        tid,
        gc_handle_value,
        CallbackMask::ALL,
        false,
        true,
    );
    add_script_field_blob(&mut world, entity, tid, &speed.to_le_bytes(), 4);

    for _ in 0..frames {
        script_update(&mut world, delta_time);
    }

    // Read the position back from the world: proves the woven Speed getter
    // pulled the blob-seeded 10.0 inside Update on every frame.
    let actual_x = world
        .get_component::<LocalTransform3D>(entity)
        .expect("PlayerMover entity must keep its transform")
        .position
        .x;
    assert!(
        actual_x > 9.5 && actual_x < 10.5,
        "expected X ~ 10.0 after 60 frames at blob-seeded speed 10, got {:.4}",
        actual_x,
    );
}

#[test]
fn enabled_setter_defers_reentrant_controls_and_preserves_hierarchy_enable_token() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    let create: extern "C" fn() -> u64 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "CreateEnabledLifecycleScript")
                .expect("CreateEnabledLifecycleScript must be resolvable"),
        )
    };
    let reset: extern "C" fn() = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "ResetEnabledLifecycleScript")
                .expect("ResetEnabledLifecycleScript must be resolvable"),
        )
    };
    let counts: extern "C" fn() -> u64 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "EnabledLifecycleScriptCounts")
                .expect("EnabledLifecycleScriptCounts must be resolvable"),
        )
    };
    let set_enabled: extern "C" fn(u64, i32) -> i32 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(
                    &assembly_dll,
                    helper_type,
                    "SetEnabledLifecycleScriptEnabled",
                )
                .expect("SetEnabledLifecycleScriptEnabled must be resolvable"),
        )
    };
    let disabled_cancelled: extern "C" fn(u64) -> i32 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(
                    &assembly_dll,
                    helper_type,
                    "EnabledLifecycleScriptDisabledCancelled",
                )
                .expect("EnabledLifecycleScriptDisabledCancelled must be resolvable"),
        )
    };

    reset();
    let gc_handle = create();
    assert_ne!(gc_handle, 0);

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));

    let entity = world.spawn();
    let type_name = "ScriptTestAssembly.EnabledLifecycleScript";
    let type_id = managed_script_type_id(type_name);
    let callback_mask = CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_ON_DISABLE);
    register_script_type(&mut world, type_id, type_name, callback_mask);
    add_script_slot(
        &mut world,
        entity,
        type_id,
        gc_handle,
        callback_mask,
        false,
        true,
    );
    bind_script_attachments(&mut world, [(entity, type_id)]);
    acacia_script_cs::systems::script_active_transitions(&mut world);

    assert_eq!(disabled_cancelled(gc_handle), 0);
    script_update(&mut world, 0.016);

    let observed = counts();
    assert_eq!(observed as u32, 1, "Update must complete exactly once");
    assert_eq!(observed >> 32, 1, "deferred Disable must run after Update");
    assert_eq!(disabled_cancelled(gc_handle), 1);
    let entry = world
        .resource::<ManagedScriptStore>()
        .get(entity, type_id)
        .expect("script storage must survive its authored disable");
    assert!(!entry.slot().is_enabled());
    assert!(!entry.is_lifecycle_active());

    world.set_active(entity, false);
    acacia_script_cs::systems::script_active_transitions(&mut world);
    {
        let _world_guard =
            acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
                .expect("managed setter must enter the world pointer");
        assert_eq!(set_enabled(gc_handle, 1), 0);
    }
    assert_eq!(disabled_cancelled(gc_handle), 1);
    let entry = world
        .resource::<ManagedScriptStore>()
        .get(entity, type_id)
        .expect("script storage must survive its inactive authored enable");
    assert!(entry.slot().is_enabled());
    assert!(!entry.is_lifecycle_active());

    world.set_active(entity, true);
    acacia_script_cs::systems::script_active_transitions(&mut world);
    assert_eq!(
        disabled_cancelled(gc_handle),
        0,
        "the real hierarchy Enable control must reset the disable token"
    );

    let _world_guard = acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
        .expect("managed detach must enter the world pointer");
    assert_eq!(
        acacia_script_cs::ffi::script::acacia_script_detach(
            acacia_script_cs::types::FfiEntity::from(entity),
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
        ),
        acacia_script_cs::StatusCode::Ok
    );
}

#[test]
fn managed_product_scale_empty_and_field_transform_callbacks() {
    const EMPTY_SCRIPT_COUNT: usize = 64;
    const PLAYER_MOVER_COUNT: usize = 64;

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    let create_empty: extern "C" fn() -> u64 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "CreateEmptyUpdateScript")
                .expect("CreateEmptyUpdateScript must be resolvable"),
        )
    };
    let reset_empty: extern "C" fn() = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "ResetEmptyUpdateCount")
                .expect("ResetEmptyUpdateCount must be resolvable"),
        )
    };
    let get_empty_count: extern "C" fn() -> i32 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "GetEmptyUpdateCount")
                .expect("GetEmptyUpdateCount must be resolvable"),
        )
    };
    let create_mover: extern "C" fn() -> u64 = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "CreatePlayerMover")
                .expect("CreatePlayerMover must be resolvable"),
        )
    };
    let free: extern "C" fn(u64) = unsafe {
        std::mem::transmute(
            runtime
                .get_function_pointer(&assembly_dll, helper_type, "FreeTestHandle")
                .expect("FreeTestHandle must be resolvable"),
        )
    };

    struct ManagedHandles {
        values: Vec<u64>,
        free: extern "C" fn(u64),
    }

    impl Drop for ManagedHandles {
        fn drop(&mut self) {
            for handle in self.values.drain(..) {
                (self.free)(handle);
            }
        }
    }

    reset_empty();
    let mut handles = ManagedHandles {
        values: Vec::with_capacity(EMPTY_SCRIPT_COUNT + PLAYER_MOVER_COUNT),
        free,
    };
    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));
    world.register_component::<LocalTransform3D>("LocalTransform3D");

    let callback_mask = CallbackMask(CallbackMask::CB_UPDATE);
    let empty_type_id = managed_script_type_id("ScriptTestAssembly.EmptyUpdateScript");
    register_script_type(
        &mut world,
        empty_type_id,
        "EmptyUpdateScript",
        callback_mask,
    );
    for _ in 0..EMPTY_SCRIPT_COUNT {
        let handle = create_empty();
        assert_ne!(handle, 0);
        handles.values.push(handle);
        let entity = world.spawn();
        add_script_slot(
            &mut world,
            entity,
            empty_type_id,
            handle,
            callback_mask,
            true,
            true,
        );
    }

    let mover_type_id = managed_script_type_id("ScriptTestAssembly.PlayerMover");
    register_script_type(&mut world, mover_type_id, "PlayerMover", callback_mask);
    world.resource_mut::<ScriptTypeMap>().register_field_blob(
        mover_type_id,
        std::mem::size_of::<f32>(),
        std::mem::align_of::<f32>(),
        std::mem::size_of::<f32>(),
    );

    let speed = 10.0f32;
    let local = LocalTransform3D::identity();
    let mut mover_entities = Vec::with_capacity(PLAYER_MOVER_COUNT);
    for _ in 0..PLAYER_MOVER_COUNT {
        let handle = create_mover();
        assert_ne!(handle, 0);
        handles.values.push(handle);
        let entity = world.spawn();
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let mut slot = ScriptSlot::new(GCHandle(handle), entity_bits, callback_mask);
        slot.started = 1;
        world.add_component(entity, local);
        world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                entity,
                mover_type_id,
                ManagedScriptEntry::new(slot, speed.to_le_bytes().to_vec()),
                std::mem::size_of::<f32>(),
            )
            .expect("managed product-scale script storage");
        mover_entities.push(entity);
    }
    bind_script_attachments(
        &mut world,
        mover_entities
            .iter()
            .copied()
            .map(|entity| (entity, mover_type_id)),
    );

    script_update(&mut world, 1.0 / 60.0);

    assert_eq!(
        get_empty_count(),
        i32::try_from(EMPTY_SCRIPT_COUNT).expect("empty callback count")
    );
    let expected_x = speed / 60.0;
    assert!(mover_entities.iter().all(|entity| {
        world
            .get_component::<LocalTransform3D>(*entity)
            .is_some_and(|transform| (transform.position.x - expected_x).abs() < 1e-5)
    }));
}

#[test]
#[ignore = "8,192-script native/CoreCLR field and transform stress test"]
fn managed_player_mover_stress_crosses_native_field_and_transform_boundaries() {
    const SCRIPT_COUNT: usize = 8_192;
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    let create_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "CreatePlayerMover")
        .expect("CreatePlayerMover must be resolvable");
    let create: extern "C" fn() -> u64 = unsafe { std::mem::transmute(create_ptr) };
    let free_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "FreeTestHandle")
        .expect("FreeTestHandle must be resolvable");
    let free: extern "C" fn(u64) = unsafe { std::mem::transmute(free_ptr) };

    struct HandleBatch {
        values: Vec<u64>,
        free: extern "C" fn(u64),
    }
    impl Drop for HandleBatch {
        fn drop(&mut self) {
            for handle in self.values.drain(..) {
                (self.free)(handle);
            }
        }
    }

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));
    world.register_component::<LocalTransform3D>("LocalTransform3D");

    let script_type_id = managed_script_type_id("ScriptTestAssembly.PlayerMover");
    let callback_mask = CallbackMask(CallbackMask::CB_UPDATE);
    register_script_type(&mut world, script_type_id, "PlayerMover", callback_mask);
    world.resource_mut::<ScriptTypeMap>().register_field_blob(
        script_type_id,
        std::mem::size_of::<f32>(),
        std::mem::align_of::<f32>(),
        std::mem::size_of::<f32>(),
    );

    let speed = 10.0f32;
    let local = LocalTransform3D::identity();
    let mut entities = Vec::with_capacity(SCRIPT_COUNT);
    let mut handles = HandleBatch {
        values: Vec::with_capacity(SCRIPT_COUNT),
        free,
    };
    for _ in 0..SCRIPT_COUNT {
        let entity = world.spawn();
        let handle = create();
        assert_ne!(handle, 0);
        handles.values.push(handle);
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let mut slot = ScriptSlot::new(GCHandle(handle), entity_bits, callback_mask);
        slot.started = 1;
        world.add_component(entity, local);
        world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(slot, speed.to_le_bytes().to_vec()),
                std::mem::size_of::<f32>(),
            )
            .expect("stress entity storage must attach");
        entities.push(entity);
    }
    bind_script_attachments(
        &mut world,
        entities
            .iter()
            .copied()
            .map(|entity| (entity, script_type_id)),
    );

    script_update(&mut world, 1.0 / 60.0);

    let expected_x = speed / 60.0;
    let updated = entities
        .iter()
        .filter(|entity| {
            world
                .get_component::<LocalTransform3D>(**entity)
                .is_some_and(|transform| (transform.position.x - expected_x).abs() < 1e-5)
        })
        .count();
    assert_eq!(updated, SCRIPT_COUNT);
}

/// Full ALC hot-reload cycle.
///
/// Exercises the full serialize -> unload -> reload -> deserialize path
/// using mock callbacks. Verifies that `full_reload` completes without
/// error and that `re_resolve_callbacks` returns fresh function pointers.
#[test]
fn hot_reload_alc() {
    use acacia_script_cs::hosting::reload::{full_reload, re_resolve_callbacks, ReloadCallbacks};

    let (assembly_dll, _) = build_and_get_paths();
    let engine_dll = engine_dll_path();

    let _serial = serial();
    let runtime = shared_host().runtime();
    initialize_test_serialization(runtime, &assembly_dll);

    let callbacks = ReloadCallbacks::resolve(runtime, &engine_dll)
        .expect("ReloadCallbacks must resolve from engine DLL");

    let result = full_reload(&callbacks);
    assert!(result.is_ok(), "full_reload must succeed: {:?}", result);

    let fresh = re_resolve_callbacks(runtime, &engine_dll);
    assert!(
        fresh.is_ok(),
        "re_resolve_callbacks must succeed after reload"
    );
}

/// NativeAOT parity: build with NativeAOT, load, initialize, and verify
/// the resulting ScriptDispatcher has all expected callbacks populated.
///
/// This test remains `#[ignore]` because NativeAOT publish is slow (~30s+)
/// and requires the full .NET SDK with AOT workload installed.
#[test]
#[ignore]
fn nativeaot_parity_scenario() {
    use acacia_script_cs::hosting::nativeaot::NativeAotRuntime;
    use acacia_scripting_build::NativeAotBuilder;

    retain_managed_pinvoke_exports();
    let _ = build_and_get_paths();
    let field_map_dir =
        emit_woven_metadata_for_assemblies(&engine_dll_path(), "nativeaot-parity-field-map", false);
    let field_map_path = field_map_dir.join("field_map.bin");
    assert!(field_map_path.is_file(), "Weaver must emit field_map.bin");
    assert!(
        field_map_dir.join("behavior_manifest.json").is_file(),
        "Weaver must emit the paired behavior manifest"
    );
    let _serial = serial();
    let _field_map_path =
        ScopedEnvironmentVariable::set("ACACIA_MANAGED_FIELD_MAP_PATH", field_map_path.as_os_str());

    let engine_project = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("dotnet")
        .join("Acacia")
        .join("Engine")
        .join("Acacia.Engine.csproj");

    let builder = NativeAotBuilder::new(&engine_project);
    let lib_path = builder.build().expect("NativeAOT build must succeed");

    let nativeaot_runtime = NativeAotRuntime::load(&lib_path).expect("NativeAOT library must load");
    let mut world = World::new();
    world.insert_resource(ScriptTypeMap::new());
    let world_guard = acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
        .expect("NativeAOT initialization world context");
    let (dispatcher, data_dispatcher) = nativeaot_runtime
        .initialize()
        .expect("NativeAOT initialize must succeed");
    drop(world_guard);

    assert!(
        world
            .get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
            .is_some(),
        "NativeAOT initialization must load the Weaver-authored field map"
    );

    assert!(
        dispatcher.dispatch_packet.is_some(),
        "dispatch_packet must be populated"
    );
    assert!(
        data_dispatcher.load.is_some(),
        "data load must be populated"
    );
}

/// Snapshot test: record entity X position each frame for 10 frames.
///
/// PlayerMover moves X by Speed * DeltaTime per frame. Recording a
/// reproducible trace guards against regressions in the update math.
#[test]
fn position_trace_snapshot() {
    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    let delta_time: f32 = 1.0 / 60.0;
    let frames: u32 = 10;
    let speed: f32 = 10.0;

    let create_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "CreatePlayerMover")
        .expect("CreatePlayerMover must be resolvable");
    let create_fn: extern "C" fn() -> u64 = unsafe { std::mem::transmute(create_ptr) };

    let dispatcher = proxy_dispatcher(runtime, &assembly_dll);

    let gc_handle_value = create_fn();
    assert_ne!(
        gc_handle_value, 0,
        "CreatePlayerMover must return a non-zero GCHandle"
    );

    let mut world = World::new();
    insert_dispatcher(&mut world, dispatcher);
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));

    let entity = world.spawn();
    add_transform_3d(&mut world, entity);
    // Speed is woven: register under the real managed type id and seed the
    // fixed field bytes the woven getter reads from ManagedScriptStore.
    let tid = managed_script_type_id("ScriptTestAssembly.PlayerMover");
    register_script_type(&mut world, tid, "PlayerMover", CallbackMask::ALL);
    add_script_slot(
        &mut world,
        entity,
        tid,
        gc_handle_value,
        CallbackMask::ALL,
        false,
        true,
    );
    add_script_field_blob(&mut world, entity, tid, &speed.to_le_bytes(), 4);

    let mut x_positions: Vec<f32> = Vec::with_capacity(frames as usize);

    for _ in 0..frames {
        script_update(&mut world, delta_time);
        let actual_x = world
            .get_component::<LocalTransform3D>(entity)
            .expect("PlayerMover entity must keep its transform")
            .position
            .x;
        let rounded = (actual_x * 1000.0).round() / 1000.0;
        x_positions.push(rounded);
    }

    insta::assert_debug_snapshot!("player_mover_x_trace_10_frames", x_positions);
}

/// Hot-reload serialize/deserialize round-trip test.
///
/// This test validates the reload serializer's contract for WOVEN Tier-1
/// fields: they are ManagedScriptStore-owned (native sparse storage survives
/// the ALC swap),
/// so the managed snapshot must neither save nor restore them. It does NOT
/// perform a full ALC unload/reload (that is covered by `hot_reload_alc`),
/// but instead exercises the serialize -> mutate -> deserialize path that is
/// the core of state preservation during reload.
///
/// Steps:
/// 1. Create a tracked PlayerMover; seed its stored fixed fields with Speed=5
/// 2. Run 60 frames (position advances by 5 * dt * 60)
/// 3. Serialize all tracked instances (snapshot excludes woven Speed)
/// 4. Mutate Speed to 10 through the woven property (writes the store entry)
/// 5. Deserialize the snapshot
/// 6. Verify Speed REMAINS 10: ManagedScriptStore is authoritative and the managed
///    deserializer must not clobber it
/// 7. Run 60 more frames at speed=10
/// 8. Verify total position = 5*dt*60 + 10*dt*60 = 15
///
/// Also verifies that Start() is NOT re-called on already-started instances
/// by checking the StartCounter across the reload boundary.
#[test]
#[ignore] // Requires .NET SDK; run with: cargo test --features dotnet -- --ignored
fn hot_reload_preserves_state_and_applies_new_speed() {
    use acacia_script_cs::ffi::world_ptr::enter_world_ptr;

    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    let delta_time: f32 = 1.0 / 60.0;
    let frames: u32 = 60;

    let dispatcher = proxy_dispatcher(runtime, &assembly_dll);

    // Resolve hot-reload round-trip helpers
    let create_tracked_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "CreateTrackedPlayerMover")
        .expect("CreateTrackedPlayerMover");
    let create_tracked_fn: extern "C" fn() -> u64 =
        unsafe { std::mem::transmute(create_tracked_ptr) };

    let serialize_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "SerializeTracked")
        .expect("SerializeTracked");
    let serialize_fn: extern "C" fn() -> i32 = unsafe { std::mem::transmute(serialize_ptr) };

    let deserialize_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "DeserializeTracked")
        .expect("DeserializeTracked");
    let deserialize_fn: extern "C" fn() -> i32 = unsafe { std::mem::transmute(deserialize_ptr) };

    let set_speed_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "SetPlayerMoverSpeed")
        .expect("SetPlayerMoverSpeed");
    let set_speed_fn: extern "C" fn(u64, f32) = unsafe { std::mem::transmute(set_speed_ptr) };

    let get_speed_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "GetPlayerMoverSpeed")
        .expect("GetPlayerMoverSpeed");
    let get_speed_fn: extern "C" fn(u64) -> f32 = unsafe { std::mem::transmute(get_speed_ptr) };

    // Resolve start-counter helpers to verify Start() is not re-called
    let create_tracked_counter_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "CreateTrackedStartCounter")
        .expect("CreateTrackedStartCounter");
    let create_tracked_counter_fn: extern "C" fn() -> u64 =
        unsafe { std::mem::transmute(create_tracked_counter_ptr) };

    let reset_start_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "ResetStartCount")
        .expect("ResetStartCount");
    let reset_start_fn: extern "C" fn() = unsafe { std::mem::transmute(reset_start_ptr) };

    let get_start_count_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "GetStartCount")
        .expect("GetStartCount");
    let get_start_count_fn: extern "C" fn() -> i32 =
        unsafe { std::mem::transmute(get_start_count_ptr) };

    // --- Setup ---

    let initial_speed: f32 = 5.0;
    let gc_mover = create_tracked_fn();
    assert_ne!(gc_mover, 0, "CreateTrackedPlayerMover must return non-zero");

    reset_start_fn();
    let gc_counter = create_tracked_counter_fn();
    assert_ne!(
        gc_counter, 0,
        "CreateTrackedStartCounter must return non-zero"
    );

    let mut world = World::new();
    insert_dispatcher(&mut world, dispatcher);
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));

    let entity_mover = world.spawn();
    add_transform_3d(&mut world, entity_mover);
    // Speed is woven: real managed type id + fixed store bytes seeded with the
    // initial value (the mover instance itself carries no field state).
    let tid_mover = managed_script_type_id("ScriptTestAssembly.PlayerMover");
    register_script_type(&mut world, tid_mover, "PlayerMover", CallbackMask::ALL);
    add_script_slot(
        &mut world,
        entity_mover,
        tid_mover,
        gc_mover,
        CallbackMask::ALL,
        false,
        true,
    );
    add_script_field_blob(
        &mut world,
        entity_mover,
        tid_mover,
        &initial_speed.to_le_bytes(),
        4,
    );

    let entity_counter = world.spawn();
    // StartCounter has no woven fields, so an arbitrary id still works: type
    // ids only need to be real for scripts whose accessors fetch fixed fields.
    let tid_counter = ScriptTypeId(101);
    register_script_type(&mut world, tid_counter, "StartCounter", CallbackMask::ALL);
    add_script_slot(
        &mut world,
        entity_counter,
        tid_counter,
        gc_counter,
        CallbackMask::ALL,
        false,
        true,
    );

    // --- Phase 1: Run 60 frames at speed=5 ---

    for _ in 0..frames {
        script_update(&mut world, delta_time);
    }

    assert_eq!(
        get_start_count_fn(),
        1,
        "Start() must have been called exactly once during phase 1"
    );
    assert!(
        is_script_started(&mut world, entity_mover, tid_mover),
        "PlayerMover must be marked started after phase 1"
    );
    assert!(
        is_script_started(&mut world, entity_counter, tid_counter),
        "StartCounter must be marked started after phase 1"
    );

    // The woven Speed accessors resolve the entity's ManagedScriptStore entry through the ambient
    // world pointer; outside `script_update` the test installs it explicitly,
    // exactly like the dispatch loop does.
    {
        let _world_scope =
            enter_world_ptr(&mut world as *mut World).expect("ambient world must install");
        assert!(
            (get_speed_fn(gc_mover) - initial_speed).abs() < f32::EPSILON,
            "woven Speed must read the store-seeded 5.0 after attach"
        );
    }

    // --- Simulated hot-reload: serialize -> mutate -> deserialize ---

    // Step 1: Serialize all tracked instances. Woven Speed is EXCLUDED from
    // the snapshot (store-owned); the payload still carries instance headers.
    let serialized_len = serialize_fn();
    assert!(
        serialized_len > 0,
        "serialized data must be non-empty, got {}",
        serialized_len
    );

    // Step 2: Mutate Speed through the woven property (writes fixed store bytes).
    let mutated_speed: f32 = 10.0;
    {
        let _world_scope =
            enter_world_ptr(&mut world as *mut World).expect("ambient world must install");
        set_speed_fn(gc_mover, mutated_speed);
        assert!(
            (get_speed_fn(gc_mover) - mutated_speed).abs() < f32::EPSILON,
            "speed must be 10.0 after mutation"
        );
    }

    // Step 3: Deserialize. The snapshot has no woven fields, so the mutated
    // store value must SURVIVE: in a real reload ManagedScriptStore outlives
    // the ALC swap and is the sole authority for Tier-1 state.
    let rc = deserialize_fn();
    assert_eq!(rc, 0, "DeserializeTracked must succeed");

    let speed_after_deserialize = {
        let _world_scope =
            enter_world_ptr(&mut world as *mut World).expect("ambient world must install");
        get_speed_fn(gc_mover)
    };
    assert!(
        (speed_after_deserialize - mutated_speed).abs() < f32::EPSILON,
        "woven Speed is store-owned; deserialize must not clobber it: expected {} got {}",
        mutated_speed,
        speed_after_deserialize
    );

    // --- Phase 2: Run 60 more frames at the mutated speed=10 ---
    // The managed store entries still have started=true, so Start() must NOT be re-called.

    for _ in 0..frames {
        script_update(&mut world, delta_time);
    }

    // Verify Start() was NOT re-called (count should still be 1)
    assert_eq!(
        get_start_count_fn(),
        1,
        "Start() must NOT be re-called after reload; count should remain 1"
    );

    // Verify position from the world: 60 frames at speed=5 then 60 at speed=10.
    // Expected X = 5*(1/60)*60 + 10*(1/60)*60 = 15.0
    let actual_x = world
        .get_component::<LocalTransform3D>(entity_mover)
        .expect("PlayerMover entity must keep its transform")
        .position
        .x;
    assert!(
        (actual_x - 15.0).abs() < 0.5,
        "total X displacement should be ~15.0 (speed 5 then 10, 60 frames each), got {:.4}",
        actual_x,
    );
}
