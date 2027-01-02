use crate::value::status_from_audio_error;
use acacia_audio_core::AudioError;
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::AudioListener2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::AudioListener3D;
use acacia_audio_spatial::ZoneLayerMask;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// A listener value scripts read and write. Each travels as `f32` through the
/// deferred overlay, so one read and one write path serve all three.
#[derive(Clone, Copy)]
enum Field {
    Volume,
    Index,
    Weight,
}

trait AudioListenerFields: acacia_ecs::Component + Clone {
    const NAME: &'static str;
    /// Overlay keys, indexed by `Field`.
    const KEYS: [&'static str; 3];
    const ZONE_LAYERS_KEY: &'static str;

    fn field(&self, field: Field) -> f32;
    fn set_field(&mut self, field: Field, value: f32) -> Result<(), AudioError>;
    fn layers(&self) -> u32;
    fn set_layers(&mut self, layers: u32);
}

macro_rules! audio_listener_fields {
    ($component:ident, $prefix:literal) => {
        impl AudioListenerFields for $component {
            const NAME: &'static str = stringify!($component);
            const KEYS: [&'static str; 3] = [
                concat!($prefix, ".volume"),
                concat!($prefix, ".index"),
                concat!($prefix, ".weight"),
            ];
            const ZONE_LAYERS_KEY: &'static str = concat!($prefix, ".zone_layers");

            fn field(&self, field: Field) -> f32 {
                match field {
                    Field::Volume => self.volume(),
                    Field::Index => f32::from(self.index()),
                    Field::Weight => self.weight(),
                }
            }

            fn set_field(&mut self, field: Field, value: f32) -> Result<(), AudioError> {
                match field {
                    Field::Volume => self.set_volume(value),
                    Field::Index => self.set_index(value as u8),
                    Field::Weight => self.set_weight(value),
                }
            }

            fn layers(&self) -> u32 {
                self.zone_layers().value()
            }

            fn set_layers(&mut self, layers: u32) {
                self.set_zone_layers(ZoneLayerMask::new(layers));
            }
        }
    };
}

#[cfg(feature = "dimension-3d")]
audio_listener_fields!(AudioListener3D, "acacia.audio_listener3d");
#[cfg(feature = "dimension-2d")]
audio_listener_fields!(AudioListener2D, "acacia.audio_listener2d");

fn audio_listener_get<T: AudioListenerFields>(entity: FfiEntity, field: Field) -> f32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Some(value) = script_commands::overlay_get_value(e, T::KEYS[field as usize]) {
            return value;
        }
        match world.get_component::<T>(e) {
            Some(listener) => listener.field(field),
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

/// Reads the index as an integer, `-1` where the float path reports NaN.
fn audio_listener_get_index<T: AudioListenerFields>(entity: FfiEntity) -> i32 {
    let index = audio_listener_get::<T>(entity, Field::Index);
    if index.is_finite() { index as i32 } else { -1 }
}

fn audio_listener_set<T: AudioListenerFields>(entity: FfiEntity, field: Field, value: f32) -> StatusCode {
    let e = acacia_core::Entity::from(entity);
    let status = if script_commands::is_deferred() {
        with_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(mut checked) = world.get_component::<T>(e).map(|listener| listener.clone()) else {
                set_last_error(&format!("entity does not have {} component", T::NAME));
                return StatusCode::ComponentNotFound;
            };
            if let Err(error) = checked.set_field(field, value) {
                return status_from_audio_error(error);
            }
            script_commands::overlay_record_value(e, T::KEYS[field as usize], value);
            script_commands::push_world_command(move |world| {
                if let Some(mut listener) = world.get_component_mut::<T>(e) {
                    let _checked = listener.set_field(field, value);
                }
            });
            StatusCode::Ok
        })
    } else {
        with_world_mut(|world| {
            if let Some(mut listener) = world.get_component_mut::<T>(e) {
                listener
                    .set_field(field, value)
                    .map_or_else(status_from_audio_error, |()| StatusCode::Ok)
            } else {
                set_last_error(&format!("entity does not have {} component", T::NAME));
                StatusCode::ComponentNotFound
            }
        })
    };
    status.unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

fn audio_listener_get_zone_layers<T: AudioListenerFields>(
    entity: FfiEntity,
    out_layers: acacia_ffi_abi::Out<'_, u32>,
) -> StatusCode {
    if out_layers.is_null() {
        return acacia_scripting_core::error_buffer::report("out_layers", acacia_ffi_abi::ArgError::Null { len: None });
    }
    let e = acacia_core::Entity::from(entity);
    with_world(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(listener) = world.get_component::<T>(e) else {
            set_last_error("entity does not have audio listener component");
            return StatusCode::ComponentNotFound;
        };
        let value = if script_commands::is_deferred() {
            script_commands::overlay_get_value::<u32>(e, T::ZONE_LAYERS_KEY).unwrap_or_else(|| listener.layers())
        } else {
            listener.layers()
        };
        out_layers.write(value);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

fn audio_listener_set_zone_layers<T: AudioListenerFields>(entity: FfiEntity, layers: u32) -> StatusCode {
    let e = acacia_core::Entity::from(entity);
    let status = if script_commands::is_deferred() {
        with_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<T>(e).is_none() {
                set_last_error(&format!("entity does not have {} component", T::NAME));
                return StatusCode::ComponentNotFound;
            }
            script_commands::overlay_record_value(e, T::ZONE_LAYERS_KEY, layers);
            script_commands::push_world_command(move |world| {
                if let Some(mut listener) = world.get_component_mut::<T>(e) {
                    listener.set_layers(layers);
                }
            });
            StatusCode::Ok
        })
    } else {
        with_world_mut(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(mut listener) = world.get_component_mut::<T>(e) {
                listener.set_layers(layers);
                StatusCode::Ok
            } else {
                set_last_error(&format!("entity does not have {} component", T::NAME));
                StatusCode::ComponentNotFound
            }
        })
    };
    status.unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Get the AudioListener3D volume for an entity.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener3d_get_volume(entity: FfiEntity) -> f32 {
    acacia_ffi_abi::guard(|| audio_listener_get::<AudioListener3D>(entity, Field::Volume))
}

/// Set the AudioListener3D volume for an entity.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener3d_set_volume(entity: FfiEntity, volume: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| audio_listener_set::<AudioListener3D>(entity, Field::Volume, volume))
}

/// Get the listener slot an entity's AudioListener3D drives, or -1.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener3d_get_index(entity: FfiEntity) -> i32 {
    acacia_ffi_abi::guard(|| audio_listener_get_index::<AudioListener3D>(entity))
}

/// Set the listener slot an entity's AudioListener3D drives.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener3d_set_index(entity: FfiEntity, index: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| audio_listener_set::<AudioListener3D>(entity, Field::Index, f32::from(index)))
}

/// Get the AudioListener3D blend weight for an entity.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener3d_get_weight(entity: FfiEntity) -> f32 {
    acacia_ffi_abi::guard(|| audio_listener_get::<AudioListener3D>(entity, Field::Weight))
}

/// Set the AudioListener3D blend weight for an entity.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener3d_set_weight(entity: FfiEntity, weight: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| audio_listener_set::<AudioListener3D>(entity, Field::Weight, weight))
}

/// Get the AudioListener3D zone layer mask for an entity.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener3d_get_zone_layers(
    entity: FfiEntity,
    out_layers: acacia_ffi_abi::Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| audio_listener_get_zone_layers::<AudioListener3D>(entity, out_layers))
}

/// Set the AudioListener3D zone layer mask for an entity.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener3d_set_zone_layers(entity: FfiEntity, layers: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| audio_listener_set_zone_layers::<AudioListener3D>(entity, layers))
}

/// Get the AudioListener2D volume for an entity.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener2d_get_volume(entity: FfiEntity) -> f32 {
    acacia_ffi_abi::guard(|| audio_listener_get::<AudioListener2D>(entity, Field::Volume))
}

/// Set the AudioListener2D volume for an entity.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener2d_set_volume(entity: FfiEntity, volume: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| audio_listener_set::<AudioListener2D>(entity, Field::Volume, volume))
}

/// Get the listener slot an entity's AudioListener2D drives, or -1.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener2d_get_index(entity: FfiEntity) -> i32 {
    acacia_ffi_abi::guard(|| audio_listener_get_index::<AudioListener2D>(entity))
}

/// Set the listener slot an entity's AudioListener2D drives.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener2d_set_index(entity: FfiEntity, index: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| audio_listener_set::<AudioListener2D>(entity, Field::Index, f32::from(index)))
}

/// Get the AudioListener2D blend weight for an entity.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener2d_get_weight(entity: FfiEntity) -> f32 {
    acacia_ffi_abi::guard(|| audio_listener_get::<AudioListener2D>(entity, Field::Weight))
}

/// Set the AudioListener2D blend weight for an entity.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener2d_set_weight(entity: FfiEntity, weight: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| audio_listener_set::<AudioListener2D>(entity, Field::Weight, weight))
}

/// Get the AudioListener2D zone layer mask for an entity.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener2d_get_zone_layers(
    entity: FfiEntity,
    out_layers: acacia_ffi_abi::Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| audio_listener_get_zone_layers::<AudioListener2D>(entity, out_layers))
}

/// Set the AudioListener2D zone layer mask for an entity.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_listener2d_set_zone_layers(entity: FfiEntity, layers: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| audio_listener_set_zone_layers::<AudioListener2D>(entity, layers))
}
