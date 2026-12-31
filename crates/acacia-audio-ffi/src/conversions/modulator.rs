use crate::ffi_types::FfiAudioModulatorHandle;
use acacia_audio_voice::voice::modulation::AudioModulation;
use acacia_audio_voice::voice::modulation::AudioModulatorOwner;
use acacia_audio_voice::voice::modulation::control::ModulatorHandleInternal;
use acacia_ffi_abi::{self as abi, In};
use acacia_scripting_core::{
    StatusCode,
    error_buffer::{report, set_last_error},
};
fn invalid(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

/// The handle a script receives. Id zero stands for an empty slot.
pub fn encode(handle: Option<AudioModulation>) -> FfiAudioModulatorHandle {
    let Some(handle) = handle else {
        return FfiAudioModulatorHandle {
            id: 0,
            owner: 0,
            kind: 0,
            slot: 0,
        };
    };
    let kind = match handle.owner() {
        AudioModulatorOwner::Voice => 0,
        AudioModulatorOwner::Event => 1,
        AudioModulatorOwner::Bus => 2,
    };
    FfiAudioModulatorHandle {
        id: handle.id(),
        owner: handle.owner_id(),
        kind,
        slot: handle.slot() as u8,
    }
}

/// The handle a script passed, refused when null, zero, outside the slot
/// range or owned by an unknown kind.
pub fn resolve(handle: In<'_, FfiAudioModulatorHandle>) -> Result<AudioModulation, StatusCode> {
    let handle = abi::required(handle).map_err(|err| report("handle", err))?;
    if handle.id == 0 || usize::from(handle.slot) >= acacia_audio_voice::voice::modulation::MAX_MODULATORS {
        return Err(invalid("invalid modulator handle"));
    }
    let owner = match handle.kind {
        0 => AudioModulatorOwner::Voice,
        1 => AudioModulatorOwner::Event,
        2 => AudioModulatorOwner::Bus,
        _ => return Err(invalid("invalid modulator owner kind")),
    };
    Ok(AudioModulation::from_parts(
        handle.id,
        owner,
        handle.owner,
        usize::from(handle.slot),
    ))
}
