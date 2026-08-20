use crate::{AudioCommand, AudioMixerState, AudioState, BusId};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

use super::FFI_ERROR_BOOL;

/// Set the volume of a bus.
#[no_mangle]
pub extern "C" fn acacia_audio_mixer_set_bus_volume(bus_id: u32, volume: f32) -> StatusCode {
    if !volume.is_finite() || volume < 0.0 {
        set_last_error("bus volume must be non-negative and finite");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let Some(mixer_view) = world.get_resource::<AudioMixerState>() else {
            set_last_error("AudioMixerState resource not found");
            return StatusCode::InternalError;
        };
        if mixer_view.buses.iter().all(|bus| bus.id != BusId(bus_id)) {
            set_last_error("audio mixer bus not found");
            return StatusCode::InvalidArgument;
        }
        drop(mixer_view);
        if world.get_resource::<AudioState>().is_none() {
            set_last_error("AudioState resource not found");
            return StatusCode::InternalError;
        }
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::SetBusVolume {
                bus_id: BusId(bus_id),
                volume,
                fade_ms: 0,
            })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        let mixer = world.resource_mut::<AudioMixerState>();
        let Some(bus) = mixer.find_bus_mut(BusId(bus_id)) else {
            set_last_error("audio mixer bus not found");
            return StatusCode::InvalidArgument;
        };
        bus.volume = volume;
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the volume of a bus.
#[no_mangle]
pub extern "C" fn acacia_audio_mixer_get_bus_volume(bus_id: u32) -> f32 {
    match read_resource_optional::<AudioMixerState, _>(|mixer| {
        mixer
            .buses
            .iter()
            .find(|b| b.id == BusId(bus_id))
            .map(|b| b.volume)
    }) {
        Some(Some(Some(volume))) => volume,
        Some(Some(None)) => {
            set_last_error("audio mixer bus not found");
            f32::NAN
        }
        Some(None) => {
            set_last_error("AudioMixerState resource not found");
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Mute or unmute a bus.
#[no_mangle]
pub extern "C" fn acacia_audio_mixer_set_bus_muted(bus_id: u32, muted: u8) -> StatusCode {
    if muted > 1 {
        set_last_error("muted must be 0 or 1");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let is_muted = muted != 0;
        let Some(mixer_view) = world.get_resource::<AudioMixerState>() else {
            set_last_error("AudioMixerState resource not found");
            return StatusCode::InternalError;
        };
        if mixer_view.buses.iter().all(|bus| bus.id != BusId(bus_id)) {
            set_last_error("audio mixer bus not found");
            return StatusCode::InvalidArgument;
        }
        drop(mixer_view);
        if world.get_resource::<AudioState>().is_none() {
            set_last_error("AudioState resource not found");
            return StatusCode::InternalError;
        }
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::SetBusMute {
                bus_id: BusId(bus_id),
                muted: is_muted,
            })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        let mixer = world.resource_mut::<AudioMixerState>();
        let Some(bus) = mixer.find_bus_mut(BusId(bus_id)) else {
            set_last_error("audio mixer bus not found");
            return StatusCode::InvalidArgument;
        };
        bus.muted = is_muted;
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Check if a bus is muted.
#[no_mangle]
pub extern "C" fn acacia_audio_mixer_get_bus_muted(bus_id: u32) -> u8 {
    match read_resource_optional::<AudioMixerState, _>(|mixer| {
        mixer
            .buses
            .iter()
            .find(|b| b.id == BusId(bus_id))
            .map(|b| if b.muted { 1u8 } else { 0u8 })
    }) {
        Some(Some(Some(muted))) => muted,
        Some(Some(None)) => {
            set_last_error("audio mixer bus not found");
            FFI_ERROR_BOOL
        }
        Some(None) => {
            set_last_error("AudioMixerState resource not found");
            FFI_ERROR_BOOL
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_BOOL
        }
    }
}

/// Pause or resume a bus.
#[no_mangle]
pub extern "C" fn acacia_audio_mixer_set_bus_paused(bus_id: u32, paused: u8) -> StatusCode {
    if paused > 1 {
        set_last_error("paused must be 0 or 1");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let is_paused = paused != 0;
        let Some(mixer_view) = world.get_resource::<AudioMixerState>() else {
            set_last_error("AudioMixerState resource not found");
            return StatusCode::InternalError;
        };
        if mixer_view.buses.iter().all(|bus| bus.id != BusId(bus_id)) {
            set_last_error("audio mixer bus not found");
            return StatusCode::InvalidArgument;
        }
        drop(mixer_view);
        if world.get_resource::<AudioState>().is_none() {
            set_last_error("AudioState resource not found");
            return StatusCode::InternalError;
        }
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::SetBusPause {
                bus_id: BusId(bus_id),
                paused: is_paused,
            })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        let mixer = world.resource_mut::<AudioMixerState>();
        let Some(bus) = mixer.find_bus_mut(BusId(bus_id)) else {
            set_last_error("audio mixer bus not found");
            return StatusCode::InvalidArgument;
        };
        bus.paused = is_paused;
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Check whether a bus is paused.
#[no_mangle]
pub extern "C" fn acacia_audio_mixer_get_bus_paused(bus_id: u32) -> u8 {
    match read_resource_optional::<AudioMixerState, _>(|mixer| {
        mixer
            .buses
            .iter()
            .find(|b| b.id == BusId(bus_id))
            .map(|b| if b.paused { 1u8 } else { 0u8 })
    }) {
        Some(Some(Some(paused))) => paused,
        Some(Some(None)) => {
            set_last_error("audio mixer bus not found");
            FFI_ERROR_BOOL
        }
        Some(None) => {
            set_last_error("AudioMixerState resource not found");
            FFI_ERROR_BOOL
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_BOOL
        }
    }
}
