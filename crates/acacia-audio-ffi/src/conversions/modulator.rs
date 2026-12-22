use crate::ffi_types::FfiAudioModulatorHandle;
use acacia_audio_core::AudioBusId;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_voice::voice::modulation::AudioModulation;
use acacia_audio_voice::voice::modulation::ModulatorOwner;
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
    let (kind, owner) = match handle.owner {
        ModulatorOwner::Voice(voice) => (0, voice.0),
        ModulatorOwner::Event(event) => (1, event.0),
        ModulatorOwner::Bus(bus) => (2, bus.0),
    };
    FfiAudioModulatorHandle {
        id: handle.id,
        owner,
        kind,
        slot: handle.slot as u8,
    }
}

/// The handle a script passed, refused when null, zero, outside the slot
/// range or owned by an unknown kind.
pub fn resolve(handle: In<'_, FfiAudioModulatorHandle>) -> Result<AudioModulation, StatusCode> {
    let handle = abi::required(handle).map_err(|err| report("handle", err))?;
    if handle.id == 0 || usize::from(handle.slot) >= acacia_audio_voice::voice::modulation::MAX_MODULATORS {
        return Err(invalid("invalid modulator handle"));
    }
    Ok(AudioModulation {
        id: handle.id,
        slot: usize::from(handle.slot),
        owner: match handle.kind {
            0 => ModulatorOwner::Voice(AudioVoiceId(handle.owner)),
            1 => ModulatorOwner::Event(AudioEventId(handle.owner)),
            2 => ModulatorOwner::Bus(AudioBusId(handle.owner)),
            _ => return Err(invalid("invalid modulator owner kind")),
        },
    })
}
