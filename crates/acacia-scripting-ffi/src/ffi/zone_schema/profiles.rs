use super::*;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_profile_create(out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("profile output is null")));
        }
        run(|_, host| {
            out.write(host.insert(HandleData::Profile(ZoneProfile::new()))?);
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_profile_clone(profile: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("profile output is null")));
        }
        run(|_, host| {
            let clone = if let Ok(profile) = host.profile(profile) {
                profile.clone()
            } else {
                acacia_scripting_core::assets::loaded_asset::<ZoneProfile>(profile)
                    .ok_or_else(stale)?
                    .as_ref()
                    .clone()
            };
            out.write(host.insert(HandleData::Profile(clone))?);
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_profile_release(profile: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        run(|_, host| {
            host.profile(profile)?;
            host.handles.remove(&profile);
            Ok(())
        })
    })
}

/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_profile_insert(
    profile: u64,
    binding: u64,
    data_ptr: *const u8,
    data_len: u32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: caller supplies data_len readable bytes.
        let bytes = match unsafe { input(data_ptr, data_len) } {
            Ok(value) => value,
            Err(e) => return status(Err(e)),
        };
        run(|_, host| {
            let binding = host.binding(binding)?.clone();
            let block = ZoneFieldBlock::try_from((&binding, bytes))?;
            host.profile_mut(profile)?.insert(&binding, block)
        })
    })
}

/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_profile_get(
    profile: u64,
    binding: u64,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
    present: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if present.is_null() {
            return status(Err(invalid("presence output is null")));
        }
        run(|_, host| {
            let block = host.profile(profile)?.get(host.binding(binding)?)?;
            let bytes = block.as_ref().map(Vec::<u8>::try_from).transpose()?.unwrap_or_default();
            // SAFETY: caller supplies capacity writable bytes and the required-length slot.
            unsafe { output(out_ptr, capacity, required, &bytes) }?;
            present.write(u8::from(block.is_some()));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_profile_remove(profile: u64, binding: u64, removed: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if removed.is_null() {
            return status(Err(invalid("removed output is null")));
        }
        run(|_, host| {
            let binding = host.binding(binding)?.clone();
            removed.write(u8::from(host.profile_mut(profile)?.remove(&binding)?));
            Ok(())
        })
    })
}

/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_profile_type_names(
    profile: u64,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        run(|_, host| {
            let bytes = encode(&host.profile(profile)?.type_names().collect::<Vec<_>>())?;
            // SAFETY: caller supplies capacity writable bytes and the required-length slot.
            unsafe { output(out_ptr, capacity, required, &bytes) }
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_profile_validate(profile: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| run(|_, host| host.profile(profile)?.validate()))
}

/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_profile_encode(
    profile: u64,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        run(|_, host| {
            #[cfg(not(feature = "authoring"))]
            {
                let _ = (host, profile, out_ptr, capacity, required);
                Err(error(
                    ZoneErrorCode::UnavailableContent,
                    "profile encoding requires an authoring host",
                ))
            }
            #[cfg(feature = "authoring")]
            {
                let bytes = host.profile(profile)?.encode()?;
                // SAFETY: caller supplies capacity writable bytes and the required-length slot.
                unsafe { output(out_ptr, capacity, required, &bytes) }
            }
        })
    })
}

/// # Safety
/// Pointer arguments must reference their stated readable/writable spans for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_profile_decode(
    data_ptr: *const u8,
    data_len: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("profile output is null")));
        }
        // SAFETY: caller supplies data_len readable bytes.
        let bytes = match unsafe { input(data_ptr, data_len) } {
            Ok(value) => value,
            Err(e) => return status(Err(e)),
        };
        run(|world, host| {
            let profile = ZoneProfile::decode(bytes, &registry(world)?)?;
            out.write(host.insert(HandleData::Profile(profile))?);
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_profile_load(
    asset_id: acacia_scripting_core::abi::IdIn<'_>,
    out: acacia_scripting_core::abi::IdOut<'_>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("asset output is null")));
        }
        let id = match acacia_scripting_core::abi::required(asset_id) {
            Ok(id) => acacia_core::AssetId::from_uuid(uuid::Uuid::from_bytes(*id)),
            Err(e) => return status(Err(invalid(e.to_string()))),
        };
        run(|world, _| {
            let handle = ZoneProfile::load(world, id);
            out.write(*handle.id().uuid().as_bytes());
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_profile_publish(
    profile: u64,
    asset_id: acacia_scripting_core::abi::IdIn<'_>,
    out: acacia_scripting_core::abi::IdOut<'_>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("asset output is null")));
        }
        let id = match acacia_scripting_core::abi::required(asset_id) {
            Ok(id) => acacia_core::AssetId::from_uuid(uuid::Uuid::from_bytes(*id)),
            Err(e) => return status(Err(invalid(e.to_string()))),
        };
        run(|world, host| {
            let handle = host.profile(profile)?.publish(world, id)?;
            out.write(*handle.id().uuid().as_bytes());
            Ok(())
        })
    })
}
