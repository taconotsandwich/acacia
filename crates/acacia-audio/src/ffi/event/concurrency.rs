use super::{instance, mutate, read};
use crate::ffi::{options::resolve_fade, status_from_audio_error, value};
use crate::{
    AudioError, AudioEventId, ConcurrencyDucking, ConcurrencyRule, ConcurrencySettings, DuckingMode,
};
use acacia_scripting_core::abi::{self, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{FfiAudioConcurrencyOptions, FfiAudioConcurrencySettings, StatusCode};

/// Copies the concurrency options a call passed beside its other arguments.
/// No options means no groups, owner 0 and stealing allowed.
///
/// # Safety
///
/// When `options` is set, its group array is null or points to `group_count`
/// readable groups, and each group's name is null or points to `length`
/// readable bytes, for this call.
pub(crate) unsafe fn resolve_options(
    options: In<'_, FfiAudioConcurrencyOptions>,
) -> Result<crate::ConcurrencyOptions, AudioError> {
    let Some(options) = options else {
        return Ok(Default::default());
    };
    let invalid_options = || AudioError::InvalidEvent("invalid concurrency options".into());
    if options.group_count > 8 || options.protect_from_stealing > 1 {
        return Err(invalid_options());
    }
    // SAFETY: the caller's contract covers the group array.
    let groups = unsafe { abi::slice(options.groups, options.group_count) }
        .map_err(|_| invalid_options())?;
    let invalid_name =
        || AudioError::InvalidEvent("concurrency names need 1 to 256 UTF-8 bytes".into());
    let mut names = Vec::with_capacity(groups.len());
    for group in groups {
        if group.length == 0 || group.length > 256 {
            return Err(invalid_name());
        }
        // SAFETY: the caller's contract covers each group's name bytes.
        let bytes = unsafe { abi::slice(group.name, group.length) }.map_err(|_| invalid_name())?;
        let name = std::str::from_utf8(bytes)
            .map_err(|_| AudioError::InvalidEvent("concurrency name is not UTF-8".into()))?;
        names.push(name.to_owned());
    }
    let resolved = crate::ConcurrencyOptions {
        groups: names,
        owner: options.owner,
        protected: options.protect_from_stealing != 0,
    };
    resolved.validate()?;
    Ok(resolved)
}

fn change(operation: impl FnOnce(&mut crate::AudioState) -> Result<(), AudioError>) -> StatusCode {
    match acacia_scripting_core::ffi::access::write_resource::<crate::AudioState, _>(operation) {
        Ok(result) => result.map_or_else(status_from_audio_error, |()| StatusCode::Ok),
        Err(status) => {
            acacia_scripting_core::error_buffer::set_last_error(
                "AudioState resource or world not found",
            );
            status
        }
    }
}

impl TryFrom<FfiAudioConcurrencySettings> for ConcurrencySettings {
    type Error = AudioError;

    fn try_from(raw: FfiAudioConcurrencySettings) -> Result<Self, Self::Error> {
        let rule = match raw.rule {
            0 => ConcurrencyRule::PreventNew,
            1 => ConcurrencyRule::StopOldest,
            2 => ConcurrencyRule::StopFarthestThenPreventNew,
            3 => ConcurrencyRule::StopFarthestThenOldest,
            4 => ConcurrencyRule::StopLowestPriority,
            5 => ConcurrencyRule::StopQuietest,
            6 => ConcurrencyRule::StopLowestPriorityThenPreventNew,
            _ => return Err(AudioError::InvalidEvent("invalid concurrency rule".into())),
        };
        if raw.limit_to_owner > 1
            || raw.reserved != 0
            || raw.duck_can_recover > 1
            || raw.duck_reserved != 0
        {
            return Err(AudioError::InvalidEvent("invalid concurrency flags".into()));
        }
        let mode = match raw.duck_mode {
            0 => DuckingMode::Age,
            1 => DuckingMode::Distance,
            2 => DuckingMode::Priority,
            _ => return Err(AudioError::InvalidEvent("invalid ducking mode".into())),
        };
        let settings = Self {
            max_count: raw.max_count,
            retrigger_seconds: raw.retrigger_seconds,
            steal_fade: resolve_fade(raw.steal_fade_seconds, raw.steal_fade_shape)?,
            rule,
            limit_to_owner: raw.limit_to_owner != 0,
            ducking: ConcurrencyDucking {
                volume_scale: raw.duck_volume_scale,
                attack_seconds: raw.duck_attack_seconds,
                recovery_seconds: raw.duck_recovery_seconds,
                mode,
                can_recover: raw.duck_can_recover != 0,
            },
        };
        settings.validate()?;
        Ok(settings)
    }
}

impl From<ConcurrencySettings> for FfiAudioConcurrencySettings {
    fn from(settings: ConcurrencySettings) -> Self {
        Self {
            max_count: settings.max_count,
            retrigger_seconds: settings.retrigger_seconds,
            steal_fade_seconds: settings.steal_fade.seconds,
            rule: settings.rule as u8,
            limit_to_owner: u8::from(settings.limit_to_owner),
            steal_fade_shape: settings.steal_fade.shape as u8,
            reserved: 0,
            duck_volume_scale: settings.ducking.volume_scale,
            duck_attack_seconds: settings.ducking.attack_seconds,
            duck_recovery_seconds: settings.ducking.recovery_seconds,
            duck_mode: settings.ducking.mode as u8,
            duck_can_recover: u8::from(settings.ducking.can_recover),
            duck_reserved: 0,
        }
    }
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_configure_concurrency(
    name: *const u8,
    len: i32,
    settings: In<'_, FfiAudioConcurrencySettings>,
) -> StatusCode {
    let settings = match abi::required(settings) {
        Ok(settings) => *settings,
        Err(err) => return report("settings", err),
    };
    // SAFETY: the caller passes `name` as null or readable for `len` bytes,
    // as this export's contract states.
    let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
        Ok(name) => name,
        Err(status) => return status,
    };
    let settings = match ConcurrencySettings::try_from(settings) {
        Ok(settings) => settings,
        Err(error) => return status_from_audio_error(error),
    };
    change(|audio| audio.configure_concurrency(name, settings))
}

/// Returns 1 when configured, 0 when absent, and -1 on error.
///
/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_get_concurrency(
    name: *const u8,
    len: i32,
    out: Out<'_, FfiAudioConcurrencySettings>,
) -> i32 {
    // SAFETY: the caller passes `name` as null or readable for `len` bytes,
    // as this export's contract states.
    let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
        Ok(name) => name,
        Err(_) => return -1,
    };
    value::write_optional(
        out,
        crate::ffi::status::read(|audio| audio.concurrency_settings(name).map(Into::into)),
    )
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_remove_concurrency(name: *const u8, len: i32) -> StatusCode {
    // SAFETY: the caller passes `name` as null or readable for `len` bytes,
    // as this export's contract states.
    let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
        Ok(name) => name,
        Err(status) => return status,
    };
    change(|audio| audio.remove_concurrency(name))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_concurrency_owner(id: u32, owner: u64) -> StatusCode {
    mutate(|events| events.set_concurrency_owner(AudioEventId(id), owner))
}

/// Writes the event's concurrency owner to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_concurrency_owner(
    id: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    value::write(
        out,
        read(|events| Ok(instance(events, id)?.concurrency_owner())),
    )
}
