//! Rust script method tables for the managed timeline binder: name lookup and
//! invoke over the world's [`NativeScriptMethods`].

use acacia_scripting_core::abi::{Out, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::native_script_methods::{NativeMethodFailure, NativeScriptMethods, ScriptMethodMatch};
use acacia_scripting_core::script_teardown::is_script_entity_retiring;
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, ScriptTypeId, StatusCode, report};

/// Resolve `type_name` against the Rust script method tables.
///
/// Writes the match kind (`ScriptMethodMatch`), the matched script type id
/// (0 unless the name resolved) and whether that type has `method`. Every
/// output is written first as "no match", so a world without Rust scripts
/// returns `Ok` with `ScriptMethodMatch::None`.
///
/// # Safety
///
/// `type_ptr` points to `type_len` readable bytes and `method_ptr` to
/// `method_len` readable bytes, or the length is 0. Each output is null or
/// points to a writable slot of its type.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_native_script_method_lookup(
    type_ptr: *const u8,
    type_len: i32,
    method_ptr: *const u8,
    method_len: i32,
    mut out_match: Out<'_, u32>,
    mut out_script_type: Out<'_, u64>,
    mut out_has_method: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        out_match.reborrow().write(ScriptMethodMatch::None as u32);
        out_script_type.reborrow().write(0);
        out_has_method.reborrow().write(0);
        // SAFETY: C# passes `type_ptr` as `type_len` readable UTF-8 bytes.
        let type_name = match unsafe { utf8(type_ptr, type_len) } {
            Ok(name) => name,
            Err(err) => return report("type_ptr", err),
        };
        // SAFETY: C# passes `method_ptr` as `method_len` readable UTF-8 bytes.
        let method = match unsafe { utf8(method_ptr, method_len) } {
            Ok(name) => name,
            Err(err) => return report("method_ptr", err),
        };
        let found = read_world(|world| {
            world
                .get_resource::<NativeScriptMethods>()
                .map(|methods| methods.lookup(type_name, method))
        })
        .flatten();
        if let Some(found) = found {
            out_match.write(found.matched as u32);
            out_script_type.write(found.script_type.map_or(0, |id| id.value()));
            out_has_method.write(u8::from(found.has_method));
        }
        StatusCode::Ok
    })
}

/// Run `method` on `entity`'s instance of the Rust script `script_type`.
///
/// Commands the method queues land when the outermost deferred scope commits;
/// a method that panics drops them and returns `InternalError`.
///
/// # Safety
///
/// `method_ptr` points to `method_len` readable bytes, or `method_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_native_script_invoke_method(
    entity: FfiEntity,
    script_type: FfiScriptTypeId,
    method_ptr: *const u8,
    method_len: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `method_ptr` as `method_len` readable UTF-8 bytes.
        let method = match unsafe { utf8(method_ptr, method_len) } {
            Ok(name) => name,
            Err(err) => return report("method_ptr", err),
        };
        let entity = acacia_core::Entity::from(entity);
        let outcome = write_world(|world| {
            if !world.is_alive(entity) || is_script_entity_retiring(world, entity) {
                return Err((StatusCode::EntityDead, "entity is not alive"));
            }
            let Some(invoke) = world
                .get_resource::<NativeScriptMethods>()
                .map(|methods| methods.invoker())
            else {
                return Err((StatusCode::ScriptNotFound, "no Rust script methods are installed"));
            };
            invoke(world, entity, ScriptTypeId::from_raw_unchecked(script_type.0), method).map_err(failure)
        });
        let (status, message) = match outcome {
            Some(Ok(())) => return StatusCode::Ok,
            Some(Err(error)) => error,
            None => (StatusCode::InternalError, "world is unavailable"),
        };
        set_last_error(message);
        status
    })
}

fn failure(failure: NativeMethodFailure) -> (StatusCode, &'static str) {
    match failure {
        NativeMethodFailure::UnknownScript => (StatusCode::ScriptNotFound, "Rust script type is not registered"),
        NativeMethodFailure::UnknownMethod => (StatusCode::InvalidArgument, "Rust script type has no such method"),
        NativeMethodFailure::MissingScript => (StatusCode::ComponentNotFound, "entity does not have this Rust script"),
        NativeMethodFailure::Faulted => (StatusCode::InternalError, "Rust script method faulted"),
    }
}

#[cfg(test)]
#[path = "../../tests/ffi/script/methods/mod.rs"]
mod tests;
