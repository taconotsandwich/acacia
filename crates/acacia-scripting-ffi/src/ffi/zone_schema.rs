use acacia_core::{SettingBlock, SettingSchema};
use acacia_ecs::{Resource, World};
use acacia_ffi_abi::{Out, copy_exact, query_out_slice, slice};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world;
use acacia_zone::__private::SchemaBody;
use acacia_zone::engine::Zones;
use acacia_zone::{
    ZoneError, ZoneErrorCode, ZoneOverrideRegistry, ZoneProfile, ZoneRegistration, ZoneResolveMode, ZoneType,
};
use std::collections::BTreeMap;

pub mod profiles;

enum HandleData {
    Type(ZoneType<SettingBlock>),
    Registration(ZoneRegistration),
    Profile(ZoneProfile),
}

#[derive(Default)]
struct ZoneHost {
    handles: BTreeMap<u64, HandleData>,
    script_batch: Option<u64>,
}
impl Resource for ZoneHost {}

impl ZoneHost {
    fn insert(&mut self, data: HandleData) -> Result<u64, ZoneError> {
        let id = acacia_scripting_core::handle_ids::alloc_handle();
        self.handles.insert(id, data);
        Ok(id)
    }
    fn binding(&self, id: u64) -> Result<&ZoneType<SettingBlock>, ZoneError> {
        match self.handles.get(&id) {
            Some(HandleData::Type(value)) => Ok(value),
            _ => Err(stale()),
        }
    }
    fn profile(&self, id: u64) -> Result<&ZoneProfile, ZoneError> {
        match self.handles.get(&id) {
            Some(HandleData::Profile(value)) => Ok(value),
            _ => Err(stale()),
        }
    }
    fn profile_mut(&mut self, id: u64) -> Result<&mut ZoneProfile, ZoneError> {
        match self.handles.get_mut(&id) {
            Some(HandleData::Profile(value)) => Ok(value),
            _ => Err(stale()),
        }
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) fn clone_binding_in_world(world: &World, id: u64) -> Result<ZoneType<SettingBlock>, ZoneError> {
    world.get_resource::<ZoneHost>().ok_or_else(stale)?.binding(id).cloned()
}

pub(crate) fn error(code: ZoneErrorCode, message: impl Into<String>) -> ZoneError {
    ZoneError {
        code,
        message: message.into(),
        source: None,
        profile: None,
        type_name: None,
        field: None,
    }
}
pub(crate) fn stale() -> ZoneError {
    error(
        ZoneErrorCode::StaleHandle,
        "zone handle is stale, belongs to another world, or has the wrong kind",
    )
}
pub(crate) fn invalid(message: impl Into<String>) -> ZoneError {
    error(ZoneErrorCode::InvalidValue, message)
}
pub(crate) fn status(result: Result<(), ZoneError>) -> StatusCode {
    match result {
        Ok(()) => StatusCode::Ok,
        Err(error) => {
            let code = match error.code {
                ZoneErrorCode::StaleHandle | ZoneErrorCode::StaleBinding => StatusCode::InvalidHandle,
                ZoneErrorCode::SchemaConflict => StatusCode::AlreadyExists,
                ZoneErrorCode::UnknownType | ZoneErrorCode::UnavailableContent => StatusCode::NotReady,
                ZoneErrorCode::WrongThread => StatusCode::InternalError,
                _ => StatusCode::InvalidArgument,
            };
            set_last_error(&error.to_string());
            code
        }
    }
}
fn run(call: impl FnOnce(&World, &mut ZoneHost) -> Result<(), ZoneError>) -> StatusCode {
    let result = write_world(|world| {
        let Some(mut host) = world.remove_resource::<ZoneHost>() else {
            return Err(error(
                ZoneErrorCode::UnavailableContent,
                "install zones before using the zone bridge",
            ));
        };
        let result = call(world, &mut host);
        world.insert_resource(host);
        result
    })
    .unwrap_or_else(|| {
        Err(error(
            ZoneErrorCode::WrongThread,
            "zone operation requires a live control-thread world",
        ))
    });
    status(result)
}
fn registry(world: &World) -> Result<ZoneOverrideRegistry, ZoneError> {
    world
        .get_resource::<ZoneOverrideRegistry>()
        .map(|registry| registry.clone())
        .ok_or_else(|| error(ZoneErrorCode::UnavailableContent, "zone registry is not installed"))
}
pub(crate) unsafe fn input<'a>(ptr: *const u8, len: u32) -> Result<&'a [u8], ZoneError> {
    let len = i32::try_from(len).map_err(|_| invalid("byte span is too large"))?;
    // SAFETY: the export's caller supplies this readable span; the ABI helper checks its null/length contract.
    unsafe { slice(ptr, len) }.map_err(|e| invalid(e.to_string()))
}
unsafe fn text_input<'a>(ptr: *const u8, len: u32) -> Result<&'a str, ZoneError> {
    // SAFETY: the export's caller supplies the readable span.
    std::str::from_utf8(unsafe { input(ptr, len) }?).map_err(|e| invalid(e.to_string()))
}
pub(crate) unsafe fn output(
    ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
    bytes: &[u8],
) -> Result<(), ZoneError> {
    if required.is_null() {
        return Err(invalid("required length output is null"));
    }
    let capacity = i32::try_from(capacity).map_err(|_| invalid("byte capacity is too large"))?;
    // SAFETY: the export's caller supplies the writable span; the ABI helper checks null/length.
    let out = unsafe { query_out_slice(ptr, capacity) }.map_err(|e| invalid(e.to_string()))?;
    required.write(u32::try_from(bytes.len()).map_err(|_| invalid("encoded data is too large"))?);
    if out.len() < bytes.len() {
        return Err(error(
            ZoneErrorCode::InsufficientCapacity,
            "insufficient zone output capacity",
        ));
    }
    let _ = copy_exact(out, bytes);
    Ok(())
}
fn encode<T: serde::Serialize>(value: &T) -> Result<Vec<u8>, ZoneError> {
    let value = acacia_binary::to_value(value).map_err(|e| invalid(e.to_string()))?;
    acacia_binary::binary_value::encode(&value).map_err(|e| invalid(e.to_string()))
}
fn decode_schema(bytes: &[u8]) -> Result<(SettingSchema, ZoneResolveMode), ZoneError> {
    let value = acacia_binary::binary_value::decode(bytes).map_err(|e| invalid(e.to_string()))?;
    let body: SchemaBody = acacia_binary::from_value(value).map_err(|e| invalid(e.to_string()))?;
    Ok(body.into_parts())
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_install() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        status(
            write_world(|world| {
                Zones::install(world);
                if world.get_resource::<ZoneHost>().is_none() {
                    world.insert_resource(ZoneHost::default());
                }
                Ok(())
            })
            .unwrap_or_else(|| {
                Err(error(
                    ZoneErrorCode::WrongThread,
                    "zone install requires a live control-thread world",
                ))
            }),
        )
    })
}

/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_registry_begin_registration(
    owner_ptr: *const u8,
    owner_len: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("registration output is null")));
        }
        // SAFETY: caller supplies owner_len readable UTF-8 bytes.
        let owner = match unsafe { text_input(owner_ptr, owner_len) } {
            Ok(value) => value,
            Err(e) => return status(Err(e)),
        };
        run(|world, host| {
            let batch = registry(world)?.begin_registration(owner)?;
            let id = host.insert(HandleData::Registration(batch))?;
            if world
                .get_resource::<acacia_scripting_core::ScriptTypeMap>()
                .is_some_and(|types| types.registration_set_active())
            {
                host.script_batch = Some(id);
            }
            out.write(id);
            Ok(())
        })
    })
}

/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_registry_register(
    batch: u64,
    schema_ptr: *const u8,
    schema_len: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("type output is null")));
        }
        // SAFETY: caller supplies schema_len readable bytes.
        let (schema, resolve_mode) = match unsafe { input(schema_ptr, schema_len) }.and_then(decode_schema) {
            Ok(value) => value,
            Err(e) => return status(Err(e)),
        };
        run(|_, host| {
            let binding = match host.handles.get(&batch) {
                Some(HandleData::Registration(batch)) => batch.register_schema(schema, resolve_mode)?,
                _ => return Err(stale()),
            };
            out.write(host.insert(HandleData::Type(binding))?);
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_registry_commit_registration(batch: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        run(|_, host| {
            if host.script_batch == Some(batch) {
                return Err(error(
                    ZoneErrorCode::WrongThread,
                    "script schemas commit at the host registration barrier",
                ));
            }
            if !matches!(host.handles.get(&batch), Some(HandleData::Registration(_))) {
                return Err(stale());
            }
            let Some(HandleData::Registration(batch)) = host.handles.remove(&batch) else {
                unreachable!()
            };
            batch.commit()
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_registry_abort_registration(batch: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        run(|_, host| {
            if !matches!(host.handles.get(&batch), Some(HandleData::Registration(_))) {
                return Err(stale());
            }
            if host.script_batch == Some(batch) {
                host.script_batch = None;
            }
            host.handles.remove(&batch);
            Ok(())
        })
    })
}

/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_registry_unregister(owner_ptr: *const u8, owner_len: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller supplies owner_len readable UTF-8 bytes.
        let owner = match unsafe { text_input(owner_ptr, owner_len) } {
            Ok(value) => value,
            Err(e) => return status(Err(e)),
        };
        run(|world, _| registry(world)?.unregister(owner))
    })
}

/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_registry_bind(
    name_ptr: *const u8,
    name_len: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("type output is null")));
        }
        // SAFETY: caller supplies name_len readable UTF-8 bytes.
        let name = match unsafe { text_input(name_ptr, name_len) } {
            Ok(value) => value,
            Err(e) => return status(Err(e)),
        };
        run(|world, host| {
            let binding = registry(world)?.bind(name)?;
            out.write(host.insert(HandleData::Type(binding))?);
            Ok(())
        })
    })
}

/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_registry_schemas(
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        run(|world, _| {
            let bodies: Vec<_> = registry(world)?
                .schemas()
                .iter()
                .map(|(schema, mode)| SchemaBody::new(schema, *mode))
                .collect();
            let bytes = encode(&bodies)?;
            // SAFETY: caller supplies capacity writable bytes and the required-length slot.
            unsafe { output(out_ptr, capacity, required, &bytes) }
        })
    })
}

/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_type_schema(
    binding: u64,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        run(|_, host| {
            let binding = host.binding(binding)?;
            let bytes = encode(&SchemaBody::new(binding.schema()?, binding.resolve_mode()))?;
            // SAFETY: caller supplies capacity writable bytes and the required-length slot.
            unsafe { output(out_ptr, capacity, required, &bytes) }
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_type_release(binding: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        run(|_, host| {
            host.binding(binding)?;
            host.handles.remove(&binding);
            Ok(())
        })
    })
}

pub(crate) fn commit_script_schemas(world: &mut World) -> Result<(), ZoneError> {
    let Some(mut host) = world.remove_resource::<ZoneHost>() else {
        return Ok(());
    };
    let result = match host.script_batch.take().and_then(|id| host.handles.remove(&id)) {
        Some(HandleData::Registration(batch)) => batch.commit(),
        None => Ok(()),
        _ => Err(stale()),
    };
    world.insert_resource(host);
    result
}

pub(crate) fn abort_script_schemas(world: &mut World) {
    if let Some(host) = world.get_resource_mut::<ZoneHost>()
        && let Some(id) = host.script_batch.take()
    {
        host.handles.remove(&id);
    }
}

#[cfg(test)]
#[path = "../tests/ffi/zone/zone_schema.rs"]
mod tests;
