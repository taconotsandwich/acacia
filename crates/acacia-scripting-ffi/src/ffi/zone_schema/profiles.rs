use super::*;

/// Copy the loaded zone profile asset behind the asset handle `profile` into a
/// profile handle that `acacia_zone_profile_get` and the other readers take.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_profile_clone(profile: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("profile output is null")));
        }
        run(|_, host| {
            let clone = acacia_scripting_core::assets::loaded_asset::<ZoneProfile>(profile)
                .ok_or_else(stale)?
                .as_ref()
                .clone();
            out.write(host.insert(HandleData::Profile(clone))?);
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_profile_release(profile: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
pub unsafe extern "C" fn acacia_zone_profile_get(
    profile: u64,
    binding: u64,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
    present: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if present.is_null() {
            return status(Err(invalid("presence output is null")));
        }
        run(|_, host| {
            let binding = host.binding(binding)?;
            let block = host.profile(profile)?.get(binding)?;
            let bytes = block
                .as_ref()
                .map(|block| binding.encode_block(block))
                .transpose()?
                .unwrap_or_default();
            // SAFETY: caller supplies capacity writable bytes and the required-length slot.
            unsafe { output(out_ptr, capacity, required, &bytes) }?;
            present.write(u8::from(block.is_some()));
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
    acacia_ffi_abi::guard(|| {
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
    acacia_ffi_abi::guard(|| run(|_, host| host.profile(profile)?.validate()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_profile_load(
    asset_id: acacia_ffi_abi::IdIn<'_>,
    out: acacia_ffi_abi::IdOut<'_>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return status(Err(invalid("asset output is null")));
        }
        let id = match acacia_ffi_abi::required(asset_id) {
            Ok(id) => acacia_core::AssetId::from_uuid(uuid::Uuid::from_bytes(*id)),
            Err(e) => return status(Err(invalid(e.to_string()))),
        };
        run(|world, _| {
            let handle = acacia_zone::engine::load_zone_profile(world, id);
            out.write(*handle.id().value().as_bytes());
            Ok(())
        })
    })
}
