use acacia_ecs::tags::Name;
use acacia_ecs::{ActivityPolicyKind, Parent};
use acacia_scripting_core::abi::{ArgError, IdIn, Out, query_out_slice, required, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::report;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::tags::policy;
use super::{parse_node_id, require_non_blank};

/// Find the first user-facing Node whose `Name` component matches.
///
/// `activity` is 0 (`Active`: a node inactive in the hierarchy is skipped) or
/// 1 (`IncludeInactive`: every live node).
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_find_by_name(name_ptr: *const u8, name_len: i32, activity: u8) -> FfiEntity {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => {
                report("name_ptr", err);
                return FfiEntity(0);
            }
        };
        let Ok(name) = require_non_blank(name, "name") else {
            return FfiEntity(0);
        };
        let Ok(activity) = policy(activity) else {
            return FfiEntity(0);
        };
        let active_only = activity == ActivityPolicyKind::Active;

        with_world(|world| {
            for entity in world.entities() {
                if active_only && !world.is_active_in_hierarchy(entity) {
                    continue;
                }
                if !acacia_node::is_node_entity(world, entity) {
                    continue;
                }
                if world
                    .get_component::<Name>(entity)
                    .is_some_and(|component| component.0 == name)
                {
                    return FfiEntity::from(entity);
                }
            }

            FfiEntity(0)
        })
        .unwrap_or(FfiEntity(0))
    })
}

/// Find a live user-facing Node by stable UUID.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_find_by_id(node_id_ptr: IdIn<'_>, out_entity: Out<'_, FfiEntity>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let node_id_ptr = match required(node_id_ptr) {
            Ok(bytes) => bytes,
            Err(err) => return report("node_id_ptr", err),
        };
        if out_entity.is_null() {
            return report("out_entity", ArgError::Null { len: None });
        }
        let node_id = match parse_node_id(node_id_ptr) {
            Ok(node_id) => node_id,
            Err(status) => return status,
        };

        match with_world(|world| {
            let Some(entity) = world.lookup_by_id(node_id) else {
                set_last_error("node id not found");
                return StatusCode::ComponentNotFound;
            };
            if !acacia_node::is_node_entity(world, entity) {
                set_last_error("entity for id is not a node");
                return StatusCode::InvalidArgument;
            }

            out_entity.write(FfiEntity::from(entity));
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Get the number of live root Nodes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_get_root_count() -> i32 {
    acacia_scripting_core::abi::guard(|| {
        with_world(|world| {
            world
                .entities()
                .filter(|&entity| {
                    acacia_node::is_node_entity(world, entity) && world.get_component::<Parent>(entity).is_none()
                })
                .count() as i32
        })
        .unwrap_or_default()
    })
}

/// Write live root Nodes into `out_buf`.
///
/// Returns the total root count. If `out_buf` is non-null, writes up to
/// `buf_len` entity handles.
///
/// # Safety
///
/// `out_buf` points to `buf_len` writable entity slots, or is null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_get_roots(out_buf: *mut FfiEntity, buf_len: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable entity slots, or null to count roots.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };

        with_world(|world| {
            let mut count = 0usize;
            for entity in world.entities() {
                if !acacia_node::is_node_entity(world, entity) || world.get_component::<Parent>(entity).is_some() {
                    continue;
                }

                if let Some(slot) = out.get_mut(count) {
                    slot.write(FfiEntity::from(entity));
                }
                count += 1;
            }

            count as i32
        })
        .unwrap_or_default()
    })
}
