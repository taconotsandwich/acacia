#[cfg(feature = "internal-core2d")]
use acacia_audio::AudioListener2D;
#[cfg(feature = "internal-core3d")]
use acacia_audio::AudioListener3D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode};

#[cfg(feature = "internal-core3d")]
const AUDIO_LISTENER3D_VOLUME_KEY: &str = "acacia.audio_listener3d.volume";
#[cfg(feature = "internal-core2d")]
const AUDIO_LISTENER2D_VOLUME_KEY: &str = "acacia.audio_listener2d.volume";

fn audio_listener_get_volume<T>(entity: FfiEntity, overlay_key: &'static str) -> f32
where
    T: acacia_ecs::Component + AudioListenerVolume,
{
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Some(volume) = script_commands::overlay_get_value(e, overlay_key) {
            return volume;
        }
        match world.get_component::<T>(e) {
            Some(listener) => listener.volume(),
            None => {
                set_last_error("entity does not have audio listener component");
                f32::NAN
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        f32::NAN
    })
}

fn audio_listener_set_volume<T>(
    entity: FfiEntity,
    volume: f32,
    overlay_key: &'static str,
    component_name: &'static str,
) -> StatusCode
where
    T: acacia_ecs::Component + AudioListenerVolume,
{
    if !volume.is_finite() || volume < 0.0 {
        set_last_error("listener volume must be non-negative and finite");
        return StatusCode::InvalidArgument;
    }
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<T>(e).is_none() {
                set_last_error(&format!("entity does not have {component_name} component"));
                return StatusCode::ComponentNotFound;
            }
            script_commands::overlay_record_value(e, overlay_key, volume);
            script_commands::push_world_command(move |world| {
                if let Some(listener) = world.get_component_mut::<T>(e) {
                    listener.set_volume(volume);
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Some(listener) = world.get_component_mut::<T>(e) {
            listener.set_volume(volume);
            StatusCode::Ok
        } else {
            set_last_error(&format!("entity does not have {component_name} component"));
            StatusCode::ComponentNotFound
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

trait AudioListenerVolume {
    fn volume(&self) -> f32;
    fn set_volume(&mut self, volume: f32);
}

#[cfg(feature = "internal-core3d")]
impl AudioListenerVolume for AudioListener3D {
    fn volume(&self) -> f32 {
        self.volume
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }
}

#[cfg(feature = "internal-core2d")]
impl AudioListenerVolume for AudioListener2D {
    fn volume(&self) -> f32 {
        self.volume
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }
}

/// Get the AudioListener3D volume for an entity.
#[cfg(feature = "internal-core3d")]
#[no_mangle]
pub extern "C" fn acacia_audio_listener3d_get_volume(entity: FfiEntity) -> f32 {
    audio_listener_get_volume::<AudioListener3D>(entity, AUDIO_LISTENER3D_VOLUME_KEY)
}

/// Set the AudioListener3D volume for an entity.
#[cfg(feature = "internal-core3d")]
#[no_mangle]
pub extern "C" fn acacia_audio_listener3d_set_volume(entity: FfiEntity, volume: f32) -> StatusCode {
    audio_listener_set_volume::<AudioListener3D>(
        entity,
        volume,
        AUDIO_LISTENER3D_VOLUME_KEY,
        "AudioListener3D",
    )
}

/// Get the AudioListener2D volume for an entity.
#[cfg(feature = "internal-core2d")]
#[no_mangle]
pub extern "C" fn acacia_audio_listener2d_get_volume(entity: FfiEntity) -> f32 {
    audio_listener_get_volume::<AudioListener2D>(entity, AUDIO_LISTENER2D_VOLUME_KEY)
}

/// Set the AudioListener2D volume for an entity.
#[cfg(feature = "internal-core2d")]
#[no_mangle]
pub extern "C" fn acacia_audio_listener2d_set_volume(entity: FfiEntity, volume: f32) -> StatusCode {
    audio_listener_set_volume::<AudioListener2D>(
        entity,
        volume,
        AUDIO_LISTENER2D_VOLUME_KEY,
        "AudioListener2D",
    )
}
