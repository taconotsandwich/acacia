use acacia_core::ComponentTypeId;

use crate::error_buffer::{report, set_last_error};
use crate::ffi::{access, world_ptr::with_world};
use crate::script_commands::{CoreCommand, DeferredComponentValue, is_deferred};
use crate::status::StatusCode;
use crate::types::{FfiBool, FfiComponentTypeId, FfiEntity};
use acacia_ffi_abi::{ArgError, Out, out_slice, slice};

/// Return whether the entity has a component of the given type.
///
/// Returns `FfiBool::FALSE` if the entity is dead, the component is absent,
/// or no World pointer is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_has_component(entity: FfiEntity, type_id: FfiComponentTypeId) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        tracing::trace!(
            "acacia_entity_has_component called entity={:?} type_id={:?}",
            entity,
            type_id
        );
        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            let cid = ComponentTypeId::from(type_id);
            FfiBool::from(world.has_component_by_id(e, cid))
        }) {
            Some(b) => b,
            None => {
                set_last_error("no world pointer set");
                FfiBool::FALSE
            }
        }
    })
}

/// Add or overwrite a component on an entity using raw byte data.
///
/// # Safety
///
/// `data` must point to `data_len` bytes of valid, properly-initialized
/// component data matching the layout registered for `type_id`. A value with
/// drop glue must already be in [`std::mem::ManuallyDrop`] or have otherwise
/// had its ownership relinquished, and it must not alias another owned value.
/// The caller may reclaim ownership after a non-`Ok` return, but not after
/// success or unwind.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_add_component(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
    data: *const u8,
    data_len: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        tracing::trace!(
            "acacia_entity_add_component called entity={:?} type_id={:?} data_len={}",
            entity,
            type_id,
            data_len
        );
        if data.is_null() {
            return report("data", ArgError::Null { len: Some(data_len) });
        }
        // SAFETY: C# passes `data` as `data_len` bytes of one component value,
        // unchanged for the call.
        let bytes = match unsafe { slice(data, data_len) } {
            Ok(bytes) => bytes,
            Err(err) => return report("data", err),
        };
        add_component(acacia_core::Entity::from(entity), ComponentTypeId::from(type_id), bytes)
    })
}

fn add_component(e: acacia_core::Entity, cid: ComponentTypeId, bytes: &[u8]) -> StatusCode {
    if is_deferred() {
        return match access::is_alive(e) {
            Ok(true) => {
                let value = DeferredComponentValue::new(cid, bytes.to_vec());
                access::enqueue(CoreCommand::InsertComponentById { entity: e, value });
                StatusCode::Ok
            }
            Ok(false) => {
                set_last_error("entity is dead");
                StatusCode::EntityDead
            }
            Err(_) => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match access::insert_dynamic_component(e, cid, bytes) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is dead");
            StatusCode::EntityDead
        }
        StatusCode::ComponentNotFound => {
            set_last_error("component type not registered");
            StatusCode::ComponentNotFound
        }
        StatusCode::InvalidArgument => {
            set_last_error("data size mismatch");
            StatusCode::InvalidArgument
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

/// Read component data from an entity into the caller-supplied buffer.
///
/// Copies the component bytes identified by `type_id` from the entity into
/// `out_buf`. `buf_len` must be at least as large as the registered component
/// size.
///
/// Returns:
/// - `StatusCode::Ok`                on success
/// - `StatusCode::InvalidArgument`   if `out_buf` is null or `buf_len` is too small
/// - `StatusCode::EntityDead`        if the entity is not alive
/// - `StatusCode::ComponentNotFound` if the component is absent or type is unregistered
/// - `StatusCode::InternalError`     if no World is set
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_component(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
    out_buf: *mut u8,
    buf_len: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        tracing::trace!(
            "acacia_entity_get_component called entity={:?} type_id={:?} buf_len={}",
            entity,
            type_id,
            buf_len
        );
        if out_buf.is_null() {
            return report(
                "out_buf",
                ArgError::Null {
                    len: Some(buf_len as usize),
                },
            );
        }
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_buf", err),
        };

        let e = acacia_core::Entity::from(entity);
        let cid = ComponentTypeId::from(type_id);
        match access::read_dynamic_component(e, cid, out) {
            StatusCode::Ok => StatusCode::Ok,
            StatusCode::EntityDead => {
                set_last_error("entity is not alive");
                StatusCode::EntityDead
            }
            StatusCode::ComponentNotFound => {
                set_last_error("component type not registered");
                StatusCode::ComponentNotFound
            }
            StatusCode::InvalidArgument => {
                set_last_error("buf_len is smaller than component size");
                StatusCode::InvalidArgument
            }
            StatusCode::InternalError => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
            status => status,
        }
    })
}

/// Remove a component from an entity by dynamic component type id.
///
/// Returns `StatusCode::Ok` if the component was removed or was not present,
/// `StatusCode::EntityDead` if the entity is not alive, or
/// `StatusCode::InternalError` if no World is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_remove_component(entity: FfiEntity, type_id: FfiComponentTypeId) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        tracing::trace!(
            "acacia_entity_remove_component called entity={:?} type_id={:?}",
            entity,
            type_id
        );
        let e = acacia_core::Entity::from(entity);
        let cid = ComponentTypeId::from(type_id);
        if is_deferred() {
            match access::is_alive(e) {
                Ok(true) => {
                    access::enqueue(CoreCommand::RemoveComponentById {
                        entity: e,
                        component_id: cid,
                    });
                    return StatusCode::Ok;
                }
                Ok(false) => {
                    set_last_error("entity is dead");
                    return StatusCode::EntityDead;
                }
                Err(_) => {
                    set_last_error("no world pointer set");
                    return StatusCode::InternalError;
                }
            }
        }
        match access::remove_dynamic_component(e, cid) {
            StatusCode::EntityDead => {
                set_last_error("entity is dead");
                StatusCode::EntityDead
            }
            StatusCode::InternalError => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
            status => status,
        }
    })
}

// ---------------------------------------------------------------------------
// Multi-instance FFI
// ---------------------------------------------------------------------------

/// Add another instance of a component to an entity. If the entity has no
/// base component yet, this behaves like `add_component`. The instance index
/// is written to `out_index` on success, or -1 when the add is deferred.
///
/// # Safety
///
/// `data` must point to `data_len` bytes of valid component data matching the
/// layout registered for `type_id`. A value with drop glue must already be in
/// [`std::mem::ManuallyDrop`] or have otherwise had its ownership relinquished,
/// and it must not alias another owned value. The caller may reclaim ownership
/// after a non-`Ok` return, but not after success or unwind.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_add_instance(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
    data: *const u8,
    data_len: usize,
    out_index: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if data.is_null() {
            return report("data", ArgError::Null { len: Some(data_len) });
        }
        if out_index.is_null() {
            return report("out_index", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `data` as `data_len` bytes of one component value,
        // unchanged for the call.
        let bytes = match unsafe { slice(data, data_len) } {
            Ok(bytes) => bytes,
            Err(err) => return report("data", err),
        };
        let e = acacia_core::Entity::from(entity);
        let cid = ComponentTypeId::from(type_id);
        match add_instance(e, cid, bytes) {
            Ok(index) => {
                out_index.write(index);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

fn add_instance(e: acacia_core::Entity, cid: ComponentTypeId, bytes: &[u8]) -> Result<i32, StatusCode> {
    if is_deferred() {
        return match access::is_alive(e) {
            Ok(true) => {
                let value = DeferredComponentValue::new(cid, bytes.to_vec());
                access::enqueue(CoreCommand::AddInstanceById { entity: e, value });
                Ok(-1)
            }
            Ok(false) => {
                set_last_error("entity is dead");
                Err(StatusCode::EntityDead)
            }
            Err(_) => {
                set_last_error("no world pointer set");
                Err(StatusCode::InternalError)
            }
        };
    }

    match access::add_dynamic_instance(e, cid, bytes) {
        Ok(idx) => Ok(idx as i32),
        Err(StatusCode::EntityDead) => {
            set_last_error("entity is dead");
            Err(StatusCode::EntityDead)
        }
        Err(StatusCode::ComponentNotFound) => {
            set_last_error("component type not registered");
            Err(StatusCode::ComponentNotFound)
        }
        Err(StatusCode::InvalidArgument) => {
            set_last_error("data size mismatch");
            Err(StatusCode::InvalidArgument)
        }
        Err(StatusCode::InternalError) => {
            set_last_error("no world pointer set");
            Err(StatusCode::InternalError)
        }
        Err(status) => Err(status),
    }
}

/// Get the total number of instances of a component on an entity (base + extras).
/// Returns 0 if the entity is dead, the component is absent, or no World is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_instance_count(entity: FfiEntity, type_id: FfiComponentTypeId) -> i32 {
    acacia_ffi_abi::guard(|| {
        let e = acacia_core::Entity::from(entity);
        let cid = ComponentTypeId::from(type_id);
        access::dynamic_instance_count(e, cid)
            .map(|count| count as i32)
            .unwrap_or(0)
    })
}

/// Read a specific instance of a component into the caller-provided buffer.
/// Instance index 0 is the base component; index > 0 are extras.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_instance(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
    instance_index: i32,
    out_buf: *mut u8,
    buf_len: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_buf.is_null() {
            return report(
                "out_buf",
                ArgError::Null {
                    len: Some(buf_len as usize),
                },
            );
        }
        if instance_index < 0 {
            set_last_error("negative instance index");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_buf", err),
        };

        let e = acacia_core::Entity::from(entity);
        let cid = ComponentTypeId::from(type_id);
        match access::read_dynamic_instance(e, cid, instance_index as usize, out) {
            StatusCode::Ok => StatusCode::Ok,
            StatusCode::EntityDead => {
                set_last_error("entity is not alive");
                StatusCode::EntityDead
            }
            StatusCode::ComponentNotFound => {
                set_last_error("instance or component not found");
                StatusCode::ComponentNotFound
            }
            StatusCode::InvalidArgument => {
                set_last_error("buffer too small or instance index out of range");
                StatusCode::InvalidArgument
            }
            StatusCode::InternalError => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
            status => status,
        }
    })
}

/// Remove an extra instance of a component by its extra-index (0-based among
/// extras, i.e. the 2nd overall instance is extra_index 0).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_remove_instance(
    entity: FfiEntity,
    type_id: FfiComponentTypeId,
    extra_index: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if extra_index < 0 {
            set_last_error("negative extra index");
            return StatusCode::InvalidArgument;
        }

        let e = acacia_core::Entity::from(entity);
        let cid = ComponentTypeId::from(type_id);
        if is_deferred() {
            match access::is_alive(e) {
                Ok(true) => {
                    access::enqueue(CoreCommand::RemoveInstanceById {
                        entity: e,
                        component_id: cid,
                        extra_index: extra_index as usize,
                    });
                    return StatusCode::Ok;
                }
                Ok(false) => {
                    set_last_error("entity is dead");
                    return StatusCode::EntityDead;
                }
                Err(_) => {
                    set_last_error("no world pointer set");
                    return StatusCode::InternalError;
                }
            }
        }
        match access::remove_dynamic_instance(e, cid, extra_index as usize) {
            StatusCode::Ok => StatusCode::Ok,
            StatusCode::ComponentNotFound => {
                set_last_error("instance not found");
                StatusCode::ComponentNotFound
            }
            StatusCode::EntityDead => {
                set_last_error("entity is dead");
                StatusCode::EntityDead
            }
            StatusCode::InternalError => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
            status => status,
        }
    })
}

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "../tests/ffi/component/mod.rs"]
mod tests;
