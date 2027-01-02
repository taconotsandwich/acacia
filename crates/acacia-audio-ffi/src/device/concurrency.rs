use crate::ffi_types::FfiAudioConcurrencyOptions;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use acacia_ffi_abi::{self as abi, In};

/// Copies the concurrency options a call passed beside its other arguments.
/// No options means no groups, owner 0 and stealing allowed.
///
/// # Safety
///
/// When `options` is set, its group array is null or points to `group_count`
/// readable groups, and each group's name is null or points to `length`
/// readable bytes, for this call.
pub unsafe fn resolve_options(
    options: In<'_, FfiAudioConcurrencyOptions>,
) -> Result<acacia_audio_core::AudioConcurrencyOptions, AudioError> {
    let Some(options) = options else {
        return Ok(Default::default());
    };
    let refused = |reason| AudioError::InvalidParameter {
        name: "concurrency",
        reason,
    };
    let invalid_options = || refused("invalid concurrency options");
    if options.group_count > 8 || options.protect_from_stealing > 1 {
        return Err(invalid_options());
    }
    // SAFETY: the caller's contract covers the group array.
    let groups = unsafe { abi::slice(options.groups, options.group_count) }.map_err(|_| invalid_options())?;
    let invalid_name = || refused("concurrency names need 1 to 256 UTF-8 bytes");
    let mut names = Vec::with_capacity(groups.len());
    for group in groups {
        if group.length == 0 || group.length > 256 {
            return Err(invalid_name());
        }
        // SAFETY: the caller's contract covers each group's name bytes.
        let bytes = unsafe { abi::slice(group.name, group.length) }.map_err(|_| invalid_name())?;
        let name = std::str::from_utf8(bytes).map_err(|_| refused("concurrency name is not UTF-8"))?;
        names.push(name.to_owned());
    }
    let mut resolved = acacia_audio_core::AudioConcurrencyOptions::default()
        .with_groups(names)
        .with_protected(options.protect_from_stealing != 0);
    resolved.owner = acacia_audio_core::engine::owner_from_code(options.owner);
    resolved.validate()?;
    Ok(resolved)
}
