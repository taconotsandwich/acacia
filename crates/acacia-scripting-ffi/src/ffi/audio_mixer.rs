use acacia_audio::{AudioCommand, AudioMixerState, AudioState, BusId};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

/// Set the volume of a bus.
#[no_mangle]
pub extern "C" fn acacia_audio_mixer_set_bus_volume(bus_id: u32, volume: f32) -> StatusCode {
    match with_world_mut(|world| {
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
        if let Some(bus) = mixer.find_bus_mut(BusId(bus_id)) {
            bus.volume = volume;
        }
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
    read_resource_optional::<AudioMixerState, _>(|mixer| {
        mixer
            .buses
            .iter()
            .find(|b| b.id == BusId(bus_id))
            .map(|b| b.volume)
            .unwrap_or(0.0)
    })
    .flatten()
    .unwrap_or(0.0)
}

/// Mute or unmute a bus.
#[no_mangle]
pub extern "C" fn acacia_audio_mixer_set_bus_muted(bus_id: u32, muted: u8) -> StatusCode {
    match with_world_mut(|world| {
        let is_muted = muted != 0;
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
        if let Some(bus) = mixer.find_bus_mut(BusId(bus_id)) {
            bus.muted = is_muted;
        }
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
    read_resource_optional::<AudioMixerState, _>(|mixer| {
        mixer
            .buses
            .iter()
            .find(|b| b.id == BusId(bus_id))
            .map(|b| if b.muted { 1u8 } else { 0u8 })
            .unwrap_or(0)
    })
    .flatten()
    .unwrap_or(0)
}

/// Pause or resume a bus.
#[no_mangle]
pub extern "C" fn acacia_audio_mixer_set_bus_paused(bus_id: u32, paused: u8) -> StatusCode {
    match with_world_mut(|world| {
        let is_paused = paused != 0;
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
        if let Some(bus) = mixer.find_bus_mut(BusId(bus_id)) {
            bus.paused = is_paused;
        }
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
    read_resource_optional::<AudioMixerState, _>(|mixer| {
        mixer
            .buses
            .iter()
            .find(|b| b.id == BusId(bus_id))
            .map(|b| if b.paused { 1u8 } else { 0u8 })
            .unwrap_or(0)
    })
    .flatten()
    .unwrap_or(0)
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
            tracked_audio_components: std::collections::HashMap::new(),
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
    fn no_world_bus_volume_defaults() {
        clear_world_ptr();
        assert_eq!(acacia_audio_mixer_get_bus_volume(0), 0.0);
        assert_eq!(acacia_audio_mixer_get_bus_muted(0), 0);
    }

    #[test]
    fn send_error_returns_internal_error() {
        let mut world = World::new();
        let (tx, rx) = crossbeam_channel::unbounded();
        world.insert_resource(AudioState {
            command_tx: tx,
            voice_pool: acacia_audio::VoicePool::new(64),
            tracked_audio_components: std::collections::HashMap::new(),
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
