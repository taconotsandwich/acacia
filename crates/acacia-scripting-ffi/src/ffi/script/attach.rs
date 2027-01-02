use acacia_core::engine::EntityBits;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::with_active_world;
use acacia_scripting_core::managed_dispatch::ActiveManagedDispatchSerial;
use acacia_scripting_core::script_commands::CommandStatusScope;
use acacia_scripting_core::script_packet::DispatchFixedBlob;
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_teardown::is_script_entity_retiring;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{FfiEntity, FfiGCHandle, FfiScriptTypeId, StatusCode};
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore, ManagedScriptStoreError};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};

use super::fields::{
    ScriptFieldReloadFallback, hydrate_resolved_dynamic_fields_value, pending_script_enabled,
    report_field_reload_fallbacks, resolve_pending_script_fields, script_has_dynamic_fields,
    validate_existing_native_script_storage,
};
use super::handles::collect_live_gc_handles;

mod batch;
mod lifecycle;
mod storage;

pub use batch::acacia_script_attach_batch_to_world;
pub use lifecycle::{
    acacia_script_detach, acacia_script_detach_for_reload_from_world, acacia_script_detach_from_world,
    acacia_script_get_enabled, acacia_script_remove_placeholder_from_world, acacia_script_set_enabled,
};
pub use storage::discard_all_managed_script_storage;

#[derive(Clone, Copy)]
enum AttachedStorageKind {
    Inserted,
    AdoptedNeutralized,
}

#[derive(Clone, Copy)]
struct AttachDispatch {
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
    bits: u64,
    gc: u64,
    script_type_id: u64,
    attachment_identity: u64,
    enabled: bool,
    fixed_blob: DispatchFixedBlob,
    call_awake: bool,
    call_enable: bool,
    graph_enable: bool,
    storage_kind: AttachedStorageKind,
}

fn validate_attach_context(world: &acacia_ecs::World) -> Result<(), StatusCode> {
    if world.get_resource::<ActiveManagedDispatchSerial>().is_none() {
        return Ok(());
    }
    set_last_error("script attach cannot run during a managed callback dispatch");
    Err(StatusCode::InternalError)
}

fn attach_script_storage(
    world: &mut acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    gc_handle: FfiGCHandle,
) -> Result<(AttachDispatch, Vec<ScriptFieldReloadFallback>), StatusCode> {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if is_script_entity_retiring(world, e) {
        set_last_error("entity is being destroyed");
        return Err(StatusCode::EntityDead);
    }
    validate_attach_context(world)?;
    if crate::systems::is_managed_play_teardown_active(world) {
        set_last_error("managed play teardown is active");
        return Err(StatusCode::InternalError);
    }
    if gc_handle.0 == 0 {
        set_last_error("script GC handle must be nonzero");
        return Err(StatusCode::InvalidArgument);
    }
    let tid = ScriptTypeId::from(type_id);

    let (type_name, field_blob_size, mask, required_types, required_native) = {
        let stm = match world.get_resource::<ScriptTypeMap>() {
            Some(m) => m,
            None => {
                set_last_error("script type not registered");
                return Err(StatusCode::ScriptNotFound);
            }
        };
        if stm.is_registered(tid) {
            (
                stm.type_name(tid)
                    .expect("registered script type has a canonical name")
                    .to_owned(),
                stm.field_blob_size(tid),
                stm.callback_mask(tid).unwrap_or(CallbackMask::ALL),
                stm.required_components(tid).to_vec(),
                stm.required_native_components(tid).to_vec(),
            )
        } else {
            set_last_error("script type not registered");
            return Err(StatusCode::ScriptNotFound);
        }
    };

    if crate::systems::is_script_retiring(world, e, tid) {
        set_last_error("script is retiring");
        return Err(StatusCode::AlreadyExists);
    }
    if !acacia_scripting_core::managed_dispatch::has_managed_dispatch_callback(world)
        || acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world)
    {
        set_last_error("managed script lifecycle dispatcher is unavailable");
        return Err(StatusCode::InternalError);
    }

    let already_attached = world
        .get_resource::<ManagedScriptStore>()
        .is_some_and(|store| store.get(e, tid).is_some_and(|entry| entry.slot().gc_handle != 0));
    if already_attached {
        set_last_error("entity already has a script of this type");
        return Err(StatusCode::AlreadyExists);
    }

    for required_type in &required_types {
        let present = world.get_resource::<ManagedScriptStore>().is_some_and(|store| {
            store
                .get(e, *required_type)
                .is_some_and(|entry| entry.slot().gc_handle != 0)
        });
        if !present {
            set_last_error(
                "a required component is missing; attach all required \
                 components before this script",
            );
            return Err(StatusCode::MissingRequiredComponent);
        }
    }
    if let Some(key) = required_native
        .iter()
        .find(|key| !acacia_node::has_component_by_key(world, e, key))
    {
        set_last_error(&format!(
            "the required native component '{key}' is missing; add it before this script"
        ));
        return Err(StatusCode::MissingRequiredComponent);
    }

    let live_handles = collect_live_gc_handles(world).map_err(|error| {
        set_last_error(&format!("invalid live GC-handle ownership: {error}"));
        StatusCode::InvalidHandle
    })?;
    if live_handles.contains(&gc_handle.0) {
        set_last_error("script GC handle is already owned by another live managed object");
        return Err(StatusCode::InvalidHandle);
    }

    let bits = (e.generation() as u64) << 32 | e.index() as u64;
    let gc = gc_handle.0;

    validate_existing_native_script_storage(world, e, tid)?;

    if world.get_resource::<ManagedScriptStore>().is_none() {
        world.insert_resource(ManagedScriptStore::new());
        crate::systems::index::ensure_dispatch_index(world);
    }
    if world
        .get_resource::<acacia_script_fields::managed_script_fields::ManagedScriptFieldReaders>()
        .is_none()
    {
        crate::node_persistence::install(world);
    }

    let fixed_blob_size = (field_blob_size != 0).then_some(field_blob_size);
    let has_dynamic_fields = script_has_dynamic_fields(world, tid);
    let has_field_map_entry = world
        .get_resource::<acacia_script_fields::field_map::FieldMapResource>()
        .is_some_and(|field_map| field_map.get_by_id(tid.value()).is_some());
    let resolved_fields = if fixed_blob_size.is_some() || has_dynamic_fields || has_field_map_entry {
        Some(resolve_pending_script_fields(
            world,
            e,
            tid,
            fixed_blob_size,
            has_dynamic_fields,
        )?)
    } else {
        None
    };
    let (resolved_blob, mut resolved_dynamic, fallbacks) = match resolved_fields {
        Some(resolved) => (resolved.fixed_blob, resolved.dynamic, resolved.fallbacks),
        None => (None, None, Vec::new()),
    };

    let slot = ScriptSlot::new(GCHandle::from(gc_handle), bits, mask);
    let pending_enabled = pending_script_enabled(world, e, &type_name);
    let fixed = resolved_blob.unwrap_or_default();
    let (inserted, revisions_before) = {
        let mut store = world.resource_mut::<ManagedScriptStore>();
        let revisions_before = store.revisions();
        let inserted = match store.adopt_neutralized(e, tid, slot, field_blob_size) {
            Ok(true) => false,
            Ok(false) => {
                store
                    .insert(e, tid, ManagedScriptEntry::new(slot, fixed), field_blob_size)
                    .map_err(|error| {
                        set_last_error(&format!("could not attach managed script storage: {error:?}"));
                        StatusCode::InternalError
                    })?;
                true
            }
            Err(ManagedScriptStoreError::AlreadyAttached) => {
                set_last_error("entity already has a script of this type");
                return Err(StatusCode::AlreadyExists);
            }
            Err(error) => {
                set_last_error(&format!("could not adopt managed script storage: {error:?}"));
                return Err(StatusCode::InternalError);
            }
        };
        (inserted, revisions_before)
    };
    if inserted {
        acacia_scripting_core::managed_component::attach(world, e, tid, pending_enabled);
        if let Some(resolved) = resolved_dynamic.take() {
            let mut managed_script_store = world.resource_mut::<ManagedScriptStore>();
            let fields = managed_script_store
                .dynamic_fields_mut(e)
                .expect("new script entry owns dynamic storage");
            hydrate_resolved_dynamic_fields_value(fields, tid, resolved);
        }
    }
    let enabled = acacia_scripting_core::managed_component::is_enabled(world, e, tid);
    let lifecycle_active = enabled && world.is_active_in_hierarchy(e);
    world
        .resource_mut::<ManagedScriptStore>()
        .set_lifecycle_active(e, tid, lifecycle_active)
        .expect("attached script storage is present");
    crate::systems::index_attached_script(world, e, tid, revisions_before);
    let (attachment_identity, fixed_blob) = {
        let store = world.resource::<ManagedScriptStore>();
        let entry = store.get(e, tid).expect("attached script storage is present");
        (
            entry.attachment_identity(),
            DispatchFixedBlob::from(entry.fixed_fields_slot()),
        )
    };
    assert_ne!(attachment_identity, 0);

    Ok((
        AttachDispatch {
            entity: e,
            type_id: tid,
            bits,
            gc,
            script_type_id: tid.value(),
            attachment_identity,
            enabled,
            fixed_blob,
            call_awake: mask.has(CallbackMask::CB_AWAKE),
            call_enable: lifecycle_active,
            graph_enable: lifecycle_active
                && (mask.has(CallbackMask::CB_AWAKE) || mask.has(CallbackMask::CB_ON_ENABLE)),
            storage_kind: if inserted {
                AttachedStorageKind::Inserted
            } else {
                AttachedStorageKind::AdoptedNeutralized
            },
        },
        fallbacks,
    ))
}

/// Attach a script from Rust code that already owns the world.
///
/// Script callbacks re-enter FFI only when the caller holds `world` through
/// the world scope it bound for them.
pub fn acacia_script_attach_to_world(
    world: &mut acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    gc_handle: FfiGCHandle,
) -> StatusCode {
    match batch::attach_script_requests(
        world,
        &[(entity, type_id, gc_handle)],
        batch::AttachPanicCleanup::ReleaseManaged,
    ) {
        Ok(()) => StatusCode::Ok,
        Err((_, status)) => status,
    }
}

/// Attach a script instance (identified by its GC handle) to an entity.
///
/// Fails with `StatusCode::EntityDead` if the entity is not alive,
/// `StatusCode::ScriptNotFound` if the type has not been registered via
/// `acacia_script_register_type`, `StatusCode::AlreadyExists` if the entity
/// already has this script type, or
/// `StatusCode::MissingRequiredComponent` if any required script or native
/// component (declared via `acacia_script_set_required_components` and
/// `acacia_script_set_required_native_components`) is absent.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_attach(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    gc_handle: FfiGCHandle,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        CommandStatusScope::capture(|| {
            tracing::trace!("acacia_script_attach called entity={:?} type_id={:?}", entity, type_id);
            with_active_world(|world| {
                let (dispatch, fallbacks) = match attach_script_storage(world, entity, type_id, gc_handle) {
                    Ok(staged) => staged,
                    Err(status) => return status,
                };
                match batch::finish_staged_attachments(world, vec![dispatch], batch::AttachPanicCleanup::ReleaseManaged)
                {
                    Ok(()) => {
                        report_field_reload_fallbacks(fallbacks);
                        StatusCode::Ok
                    }
                    Err(status) => status,
                }
            })
            .unwrap_or_else(|| {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            })
        })
    })
}
