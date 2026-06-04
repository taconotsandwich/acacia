use acacia_audio::{AudioCommand, AudioMixerState, AudioState, BusId};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

const FFI_ERROR_BOOL: u8 = 255;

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

#[cfg(test)]
mod tests {
    use acacia_audio::AudioConfig;
    use acacia_ecs::world::World;

    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    use super::*;

    fn setup_world() -> (World, crossbeam_channel::Receiver<AudioCommand>) {
        let mut world = World::new();
        let (tx, rx) = crossbeam_channel::unbounded();
        world.insert_resource(AudioState {
            command_tx: tx,
            voice_pool: acacia_audio::VoicePool::new(64),
            tracked_audio_sources: std::collections::HashMap::new(),
        });
        world.insert_resource(AudioMixerState::new_from_config(&AudioConfig::default()));
        (world, rx)
    }

    #[test]
    fn bus_volume_set_and_get() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let status = acacia_audio_mixer_set_bus_volume(1, 0.5);
        assert_eq!(status, StatusCode::Ok);
        assert!((acacia_audio_mixer_get_bus_volume(1) - 0.5).abs() < 1e-6);
        clear_world_ptr();
    }

    #[test]
    fn bus_mute_set_and_get() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_audio_mixer_get_bus_muted(1), 0);
        let status = acacia_audio_mixer_set_bus_muted(1, 1);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_audio_mixer_get_bus_muted(1), 1);
        clear_world_ptr();
    }

    #[test]
    fn no_world_bus_getters_return_error_sentinels() {
        clear_world_ptr();
        assert!(acacia_audio_mixer_get_bus_volume(0).is_nan());
        assert_eq!(acacia_audio_mixer_get_bus_muted(0), FFI_ERROR_BOOL);
    }

    #[test]
    fn send_error_returns_internal_error() {
        let mut world = World::new();
        let (tx, rx) = crossbeam_channel::unbounded();
        world.insert_resource(AudioState {
            command_tx: tx,
            voice_pool: acacia_audio::VoicePool::new(64),
            tracked_audio_sources: std::collections::HashMap::new(),
        });
        world.insert_resource(AudioMixerState::new_from_config(&AudioConfig::default()));
        drop(rx);

        set_world_ptr(&mut world as *mut World);

        let status = acacia_audio_mixer_set_bus_volume(1, 0.5);
        assert_eq!(status, StatusCode::InternalError);

        let status = acacia_audio_mixer_set_bus_muted(1, 1);
        assert_eq!(status, StatusCode::InternalError);

        clear_world_ptr();
    }
}
