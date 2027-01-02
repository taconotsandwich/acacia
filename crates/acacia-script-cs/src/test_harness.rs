//! CoreCLR test harness for in-process managed runtime tests across packages.
//!
//! Each test binary links CoreCLR once per process, retains the core scripting
//! C ABI exports (plus whichever package `-ffi` exports its own tests call),
//! and serializes tests that share the process-global CoreCLR runtime.

use acacia_core::engine::EntityBits;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_ffi_abi::{IdIn, IdOut, Out};
use acacia_script_fields::ScriptReferenceFieldRegistry;
use acacia_script_fields::field_map::FieldMapResource;
use acacia_script_fields::reference_table::GCHandle;
use acacia_scripting_core::dispatch::{ManagedScriptDispatchPacketFn, ScriptDispatcher};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::managed_component;
use acacia_scripting_core::managed_dispatch::{DispatchControlBatch, dispatch_controls};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_packet::{DispatchAttachmentEntry, ScriptStorageEpoch};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{FfiNodeSpawnOptions, ManagedScriptEntry, ManagedScriptStore};

use crate::StatusCode;
use crate::hosting::abi::ManagedHostKind;
use crate::hosting::bridge::CoreClrHost;
use crate::hosting::runtime::{CoreClrRuntime, ScriptingError};
use crate::types::{FfiBool, FfiEntity, FfiScriptTypeId};

const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;

/// Process-global CoreCLR host shared by every test in a test binary.
///
/// CoreCLR can be initialized only once per process; re-initializing returns
/// hostfxr `0x80008081` (`HostApiUnsupportedScenario`). Callers hold
/// [`Self::serial`] while interacting with the shared runtime.
pub struct CoreClrTestHost {
    host: CoreClrHost,
    serial: Mutex<()>,
}

impl CoreClrTestHost {
    /// Initialize the process-global CoreCLR host on first use and return it.
    ///
    /// Retains the core scripting C ABI exports before starting CoreCLR so the
    /// managed `NativeLibraryResolver` resolves them from this test binary.
    pub fn shared(runtime_config: &Path) -> Result<&'static Self, ScriptingError> {
        static HOST: OnceLock<&'static CoreClrTestHost> = OnceLock::new();
        if let Some(host) = HOST.get() {
            return Ok(*host);
        }
        static INIT_LOCK: Mutex<()> = Mutex::new(());
        let _guard = INIT_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(host) = HOST.get() {
            return Ok(*host);
        }
        retain_core_ffi_exports();
        let host = CoreClrHost::init(runtime_config, ManagedHostKind::Editor)?;
        let leaked: &'static CoreClrTestHost = Box::leak(Box::new(Self {
            host,
            serial: Mutex::new(()),
        }));
        let _ = HOST.set(leaked);
        Ok(leaked)
    }

    pub fn runtime(&self) -> &CoreClrRuntime {
        self.host.runtime()
    }

    pub fn host(&self) -> &CoreClrHost {
        &self.host
    }

    /// Serialize tests in this binary that share the CoreCLR host.
    pub fn serial(&self) -> MutexGuard<'_, ()> {
        self.serial.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Resolve `ScriptTestAssembly.TestHelper.ProxyDispatchPacket` as a
    /// [`ScriptDispatcher`].
    pub fn proxy_dispatcher(&self, assembly_dll: &Path) -> Result<ScriptDispatcher, ScriptingError> {
        // SAFETY: `ProxyDispatchPacket` is an `[UnmanagedCallersOnly]` method with
        // exactly this signature and the shared runtime stays loaded.
        let dispatch_packet: ManagedScriptDispatchPacketFn = unsafe {
            self.host.runtime().get_function_pointer(
                assembly_dll,
                "ScriptTestAssembly.TestHelper, ScriptTestAssembly",
                "ProxyDispatchPacket",
            )
        }?;
        Ok(ScriptDispatcher {
            dispatch_packet: Some(dispatch_packet),
        })
    }
}

/// Retain the core scripting C ABI exports that `ScriptTestAssembly` probes and
/// `Acacia.Engine` resolve from the test binary image.
pub fn retain_core_ffi_exports() {
    // Sentinel probed by the managed NativeLibraryResolver to confirm this
    // process image carries the live FFI surface whose WORLD_CONTEXT this test
    // binary binds.
    std::hint::black_box(crate::acacia_ffi_main_program_marker as extern "C" fn() -> u32);
    std::hint::black_box(crate::acacia_error_get_last as unsafe extern "C" fn(*mut u8, i32) -> i32);
    std::hint::black_box(crate::acacia_error_clear as extern "C" fn());
    std::hint::black_box(crate::acacia_error_take_refusal as extern "C" fn() -> u32);
    std::hint::black_box(crate::ffi::entity::acacia_entity_is_alive as extern "C" fn(FfiEntity) -> FfiBool);
    std::hint::black_box(
        crate::ffi::name::acacia_entity_get_name as unsafe extern "C" fn(FfiEntity, *mut u8, i32) -> i32,
    );
    std::hint::black_box(
        crate::ffi::component_probe::acacia_component_exists as extern "C" fn(FfiEntity, u32) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::component_probe::acacia_component_get_enabled
            as extern "C" fn(FfiEntity, u32, Out<'_, FfiBool>) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::component_probe::acacia_component_set_enabled
            as extern "C" fn(FfiEntity, u32, FfiBool) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::node::acacia_node_get_dimension as extern "C" fn(FfiEntity, Out<'_, u8>) -> StatusCode,
    );
    std::hint::black_box(crate::ffi::node::acacia_node_get_id as extern "C" fn(FfiEntity, IdOut<'_>) -> StatusCode);
    std::hint::black_box(
        crate::ffi::node::acacia_node_find_by_id as extern "C" fn(IdIn<'_>, Out<'_, FfiEntity>) -> StatusCode,
    );
    #[cfg(feature = "dimension-3d")]
    {
        use crate::types::{FfiTransform3D, FfiVec3};
        use acacia_ffi_abi::In;
        std::hint::black_box(
            acacia_scripting_core::ffi::transform3d::local::acacia_transform3d_get
                as extern "C" fn(FfiEntity, Out<'_, FfiTransform3D>) -> StatusCode,
        );
        std::hint::black_box(
            acacia_scripting_core::ffi::transform3d::local::acacia_transform3d_set
                as extern "C" fn(FfiEntity, In<'_, FfiTransform3D>) -> StatusCode,
        );
        std::hint::black_box(
            acacia_scripting_core::ffi::transform3d::local::acacia_transform3d_teleport
                as extern "C" fn(FfiEntity, In<'_, FfiTransform3D>) -> StatusCode,
        );
        std::hint::black_box(
            acacia_scripting_core::ffi::transform3d::local::acacia_transform3d_set_batch
                as unsafe extern "C" fn(*const FfiEntity, *const FfiTransform3D, *mut StatusCode, usize) -> StatusCode,
        );
        std::hint::black_box(
            acacia_scripting_core::ffi::transform3d::local::acacia_transform3d_get_position
                as extern "C" fn(FfiEntity, Out<'_, FfiVec3>) -> StatusCode,
        );
        std::hint::black_box(
            acacia_scripting_core::ffi::transform3d::local::acacia_transform3d_set_position
                as extern "C" fn(FfiEntity, In<'_, FfiVec3>) -> StatusCode,
        );
        std::hint::black_box(
            acacia_scripting_core::ffi::transform3d::world::acacia_transform3d_get_world
                as extern "C" fn(FfiEntity, Out<'_, FfiTransform3D>) -> StatusCode,
        );
    }
    #[cfg(feature = "dimension-2d")]
    {
        use crate::types::FfiTransform2D;
        use acacia_ffi_abi::In;
        std::hint::black_box(
            crate::ffi::transform2d::world::acacia_transform2d_get_world
                as extern "C" fn(FfiEntity, Out<'_, FfiTransform2D>) -> StatusCode,
        );
        std::hint::black_box(
            crate::ffi::transform2d::local::acacia_transform2d_set
                as extern "C" fn(FfiEntity, In<'_, FfiTransform2D>) -> StatusCode,
        );
        std::hint::black_box(
            crate::ffi::transform2d::local::acacia_transform2d_teleport
                as extern "C" fn(FfiEntity, In<'_, FfiTransform2D>) -> StatusCode,
        );
    }
    std::hint::black_box(
        crate::ffi::hierarchy::acacia_entity_set_parent as extern "C" fn(FfiEntity, FfiEntity) -> StatusCode,
    );
    std::hint::black_box(crate::ffi::hierarchy::acacia_entity_get_parent as extern "C" fn(FfiEntity) -> FfiEntity);
    std::hint::black_box(
        crate::ffi::active::acacia_entity_set_active as extern "C" fn(FfiEntity, FfiBool) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::node::acacia_node_clone
            as extern "C" fn(
                FfiEntity,
                FfiEntity,
                u8,
                f32,
                f32,
                f32,
                f32,
                f32,
                f32,
                f32,
                u8,
                Out<'_, FfiEntity>,
            ) -> StatusCode,
    );
    std::hint::black_box(crate::ffi::data_asset::acacia_data_load_ref as extern "C" fn(IdIn<'_>) -> StatusCode);
    std::hint::black_box(crate::ffi::node_asset::acacia_node_asset_load_ref as extern "C" fn(IdIn<'_>) -> u64);
    std::hint::black_box(crate::ffi::node_asset::acacia_node_asset_unload as extern "C" fn(u64) -> StatusCode);
    std::hint::black_box(
        crate::ffi::node_asset::acacia_node_asset_root_dimension as extern "C" fn(u64, Out<'_, u8>) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::node_asset::acacia_node_asset_instantiate as extern "C" fn(u64, FfiNodeSpawnOptions) -> FfiEntity,
    );
    std::hint::black_box(crate::ffi::asset::acacia_asset_handle_state as extern "C" fn(u64) -> u8);
    std::hint::black_box(crate::ffi::asset::acacia_asset_handle_progress as extern "C" fn(u64) -> f32);
    std::hint::black_box(
        crate::ffi::asset::acacia_asset_handle_error as unsafe extern "C" fn(u64, *mut u8, i32) -> i32,
    );
    std::hint::black_box(
        crate::ffi::script::acacia_script_report_engine_access_fatal
            as unsafe extern "C" fn(u64, u64, u32, *const u8, i32),
    );
    std::hint::black_box(crate::ffi::script::acacia_script_exchange as unsafe extern "C" fn(*mut u8, u32) -> u32);
    std::hint::black_box(
        acacia_scripting_ffi::ffi::script::acacia_script_fixed_arena_page_address
            as extern "C" fn(u16, Out<'_, u64>) -> StatusCode,
    );
    std::hint::black_box(
        acacia_scripting_ffi::ffi::script::acacia_script_fixed_arena_slot_lookup
            as extern "C" fn(
                FfiEntity,
                FfiScriptTypeId,
                u64,
                Out<'_, u16>,
                Out<'_, u16>,
                Out<'_, u32>,
                Out<'_, u32>,
            ) -> StatusCode,
    );
    std::hint::black_box(
        acacia_scripting_ffi::ffi::script::acacia_script_fixed_fields_publish
            as unsafe extern "C" fn(*const u64, u32) -> StatusCode,
    );
    use crate::ffi::zone_schema;
    std::hint::black_box(zone_schema::acacia_zone_install as extern "C" fn() -> StatusCode);
    std::hint::black_box(
        zone_schema::acacia_zone_registry_begin_registration
            as unsafe extern "C" fn(*const u8, u32, Out<'_, u64>) -> StatusCode,
    );
    std::hint::black_box(
        zone_schema::acacia_zone_registry_register
            as unsafe extern "C" fn(u64, *const u8, u32, Out<'_, u64>) -> StatusCode,
    );
    std::hint::black_box(zone_schema::acacia_zone_registry_commit_registration as extern "C" fn(u64) -> StatusCode);
    std::hint::black_box(zone_schema::acacia_zone_registry_abort_registration as extern "C" fn(u64) -> StatusCode);
    std::hint::black_box(
        zone_schema::acacia_zone_registry_unregister as unsafe extern "C" fn(*const u8, u32) -> StatusCode,
    );
    std::hint::black_box(zone_schema::acacia_zone_type_release as extern "C" fn(u64) -> StatusCode);
    std::hint::black_box(crate::ffi::script::acacia_script_registration_begin as extern "C" fn() -> StatusCode);
    std::hint::black_box(crate::ffi::script::acacia_script_registration_commit as extern "C" fn() -> StatusCode);
    std::hint::black_box(
        crate::ffi::script::acacia_script_register_type
            as unsafe extern "C" fn(FfiScriptTypeId, u64, *const u8, i32, u32) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::script::acacia_script_set_execution_order as extern "C" fn(FfiScriptTypeId, i32) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::script::acacia_script_set_required_components
            as unsafe extern "C" fn(FfiScriptTypeId, *const u64, i32) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::script::acacia_script_set_lifecycle_descriptor
            as unsafe extern "C" fn(FfiScriptTypeId, u32, u8, *const u64, i32, *const u64, i32) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::script::acacia_script_register_network_contract
            as extern "C" fn(FfiScriptTypeId, u64) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::script::acacia_script_register_rpc
            as extern "C" fn(FfiScriptTypeId, u64, u64, u8, u8, u8) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::script::acacia_script_set_enabled
            as extern "C" fn(FfiEntity, FfiScriptTypeId, u64, FfiBool) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::script::acacia_script_field_map_load as unsafe extern "C" fn(*const u8, i32) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::data_asset::acacia_data_register_type as unsafe extern "C" fn(u64, *const u8, i32) -> StatusCode,
    );
    std::hint::black_box(
        crate::ffi::data_asset::acacia_data_register_project_settings
            as unsafe extern "C" fn(*const u8, i32, *const u8, i32) -> StatusCode,
    );
    std::hint::black_box(crate::ffi::script::acacia_script_overlay_begin as extern "C" fn());
    std::hint::black_box(crate::ffi::script::acacia_script_overlay_end as extern "C" fn());
    std::hint::black_box(
        crate::ffi::script::acacia_script_collect_handles
            as unsafe extern "C" fn(FfiEntity, *mut u64, i32, Out<'_, i32>) -> StatusCode,
    );
    std::hint::black_box(crate::ffi::events::acacia_events_drain as *const ());
    {
        use crate::ffi::time;
        std::hint::black_box(acacia_scripting_ffi::ffi::application::acacia_application_is_exited as *const ());
        std::hint::black_box(time::acacia_time_get_elapsed as *const ());
        std::hint::black_box(time::acacia_time_get_unscaled_elapsed as *const ());
        std::hint::black_box(time::acacia_time_get_delta_time as *const ());
        std::hint::black_box(time::acacia_time_get_unscaled_delta_time as *const ());
        std::hint::black_box(time::acacia_time_get_fixed_delta_time as *const ());
        std::hint::black_box(time::acacia_time_get_frame_count as *const ());
        std::hint::black_box(time::acacia_time_get_fixed_elapsed as *const ());
        std::hint::black_box(time::acacia_time_get_fixed_tick_count as *const ());
        std::hint::black_box(time::acacia_time_get_scale as *const ());
        std::hint::black_box(time::acacia_time_set_scale as *const ());
        std::hint::black_box(time::acacia_time_get_paused as *const ());
        std::hint::black_box(time::acacia_time_set_paused as *const ());
        std::hint::black_box(time::acacia_time_add_clock as *const ());
        std::hint::black_box(time::acacia_time_remove_clock as *const ());
        std::hint::black_box(time::acacia_time_has_clock as *const ());
        std::hint::black_box(time::acacia_time_get_clock as *const ());
        std::hint::black_box(time::acacia_time_set_clock_scale as *const ());
        std::hint::black_box(time::acacia_time_set_clock_paused as *const ());
    }
}

/// Give `world` the managed dispatcher, script storage and lifecycle observers
/// needed to drive managed scripts without `ScriptingPlugin`.
///
/// Package tests that rely on package component probes, hooks or asset handlers
/// call their own `<pkg>_ffi::register()` alongside this.
pub fn install_fixture_world(world: &mut World, dispatcher: ScriptDispatcher) {
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(ManagedScriptStore::new());
    if world.get_resource::<ScriptTypeMap>().is_none() {
        world.insert_resource(ScriptTypeMap::new());
    }
    crate::systems::install_script_teardown_observer(world);
    crate::systems::install_script_activity_observer(world);
}

/// Compute the script type id the generated managed bootstrap derives for a
/// fully-qualified script type name: xxh64 over UTF-8 bytes with seed 0.
pub fn managed_script_type_id(fully_qualified_name: &str) -> ScriptTypeId {
    ScriptTypeId::from_raw_unchecked(xxhash_rust::xxh64::xxh64(fully_qualified_name.as_bytes(), 0))
}

/// Register a script type in `world`'s [`ScriptTypeMap`], picking its layout
/// fingerprint from [`FieldMapResource`] when present.
pub fn register_script_type(world: &mut World, script_type_id: ScriptTypeId, name: &str, mask: CallbackMask) {
    if world.get_resource::<ScriptTypeMap>().is_none() {
        world.insert_resource(ScriptTypeMap::new());
    }
    if world.get_resource::<ManagedScriptStore>().is_none() {
        world.insert_resource(ManagedScriptStore::new());
    }
    let layout_fingerprint = world
        .get_resource::<FieldMapResource>()
        .and_then(|field_map| {
            field_map
                .get_by_id(script_type_id.value())
                .map(|entry| entry.layout_fingerprint)
        })
        // Only synthetic fieldless bookkeeping tests omit shipped metadata;
        // production registration has no fingerprint fallback.
        .unwrap_or(TEST_LAYOUT_FINGERPRINT);
    world
        .resource_mut::<ScriptTypeMap>()
        .register(script_type_id, name.to_owned(), layout_fingerprint, mask);
}

/// Attach a managed script slot backed by `gc_handle` to `entity`.
pub fn attach_script_slot(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    gc_handle: u64,
    mask: CallbackMask,
    started: bool,
    enabled: bool,
) {
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    let mut slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits, mask);
    slot.started = u8::from(started);
    let fixed_size = world.resource::<ScriptTypeMap>().field_blob_size(script_type_id);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, vec![0; fixed_size]),
            fixed_size,
        )
        .expect("managed script storage must attach");
    managed_component::attach(world, entity, script_type_id, enabled);
}

/// Seed an attached script's fixed-field blob and bind its managed attachment.
pub fn attach_script_field_blob(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    bytes: &[u8],
    align: usize,
) {
    world
        .resource_mut::<ScriptTypeMap>()
        .register_field_blob(script_type_id, bytes.len(), align, bytes.len());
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

/// Dispatch managed attachment bindings for the given `(entity, script_type_id)` pairs.
pub fn bind_script_attachments(world: &mut World, scripts: impl IntoIterator<Item = (Entity, ScriptTypeId)>) {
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
                DispatchAttachmentEntry {
                    gc_handle: entry.slot().gc_handle,
                    entity_bits: entry.slot().entity_bits,
                    script_type_id: script_type_id.value(),
                    attachment_identity: entry.attachment_identity(),
                    enabled: u8::from(managed_component::is_enabled(world, entity, script_type_id)),
                    fixed_blob: entry.fixed_fields_slot().into(),
                }
            })
            .collect::<Vec<_>>()
    };
    if entries.is_empty() {
        return;
    }
    enter_world(world, |scope| {
        scope.with_mut(|world| {
            assert!(
                dispatch_controls(world, &[DispatchControlBatch::Attachments { entries }]),
                "managed attachment binding must dispatch"
            );
        });
    })
    .expect("no world is bound");
}

/// Insert `field_map` and its reflected [`ScriptReferenceFieldRegistry`] into `world`.
pub fn insert_script_field_metadata(world: &mut World, field_map: FieldMapResource) {
    let mut reference_fields = ScriptReferenceFieldRegistry::new();
    acacia_script_fields::field_map::reflection::replace_script_reference_fields(
        &mut reference_fields,
        None,
        &field_map,
    )
    .expect("woven field metadata must define an unambiguous reference contract");
    world.insert_resource(field_map);
    world.insert_resource(reference_fields);
}
