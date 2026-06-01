use acacia_audio::{
    AttenuationModel, AudioClip, AudioCommand, AudioComponent, AudioState, VoiceId,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use glam::Vec3;

use crate::ffi::asset::typed_asset_handle;
use crate::ffi::audio::{
    play_resolved_voice, resolve_audio_clip_asset, resolve_audio_clip_handle, resolve_play_options,
    FfiAudioPlayOptions,
};

use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::FfiFfiAudioComponent;

const AUDIO_COMPONENT_KEY: &str = "acacia.audio_component.value";

fn attenuation_model_to_ffi(model: &AttenuationModel) -> u8 {
    match model {
        AttenuationModel::Linear => 0,
        AttenuationModel::Inverse => 1,
        AttenuationModel::InverseSquared => 2,
        AttenuationModel::Logarithmic => 3,
        AttenuationModel::Custom { .. } => 4,
    }
}

/// Add an AudioComponent-compatible native AudioComponent to an entity.
#[no_mangle]
pub extern "C" fn acacia_audio_component_add(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        world.register_component::<AudioComponent>("AudioComponent");
        if world.get_component::<AudioComponent>(e).is_none() {
            world.add_component(e, AudioComponent::default());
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

/// Play an audio asset through an entity's AudioComponent-compatible native AudioComponent.
///
/// # Safety
///
/// `asset_id_ptr` must point to a 16-byte asset id.
/// `options` may be null or point to `FfiAudioPlayOptions`.
/// `out_voice_id` must point to a writable `u32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_audio_component_play(
    entity: FfiEntity,
    asset_handle: u64,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    if out_voice_id.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let component_defaults = match world.get_component::<AudioComponent>(e) {
            Some(component) => component.clone(),
            None => {
                set_last_error("entity has no AudioComponent");
                return StatusCode::ComponentNotFound;
            }
        };
        let clip = if asset_handle == 0 {
            let Some(sound) = component_defaults.sound.as_ref() else {
                set_last_error("AudioComponent has no sound assigned");
                return StatusCode::InvalidArgument;
            };
            let Some(clip) = sound.get() else {
                set_last_error("AudioComponent sound is not loaded");
                return StatusCode::InvalidArgument;
            };
            match resolve_audio_clip_asset(&clip) {
                Ok(clip) => clip,
                Err(status) => return status,
            }
        } else {
            match resolve_audio_clip_handle(asset_handle) {
                Ok(clip) => clip,
                Err(status) => return status,
            }
        };
        let position = world
            .get_component::<acacia_ecs::GlobalTransform3D>(e)
            .map_or(Vec3::ZERO, |transform| transform.position);
        let resolved = unsafe { resolve_play_options(options, Some(&component_defaults), true) };

        match play_resolved_voice(world, clip, resolved, Some(position), Some(e)) {
            Ok(voice_id) => {
                if let Some(component) = world.get_component_mut::<AudioComponent>(e) {
                    component.instances.push(voice_id);
                }
                unsafe { *out_voice_id = voice_id.0 };
                StatusCode::Ok
            }
            Err(status) => status,
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Assign the default sound handle used when an AudioComponent plays without an explicit sound.
#[no_mangle]
pub extern "C" fn acacia_audio_component_set_sound(
    entity: FfiEntity,
    asset_handle: u64,
) -> StatusCode {
    let Some(handle) = typed_asset_handle::<AudioClip>(asset_handle) else {
        set_last_error("asset handle is not an AudioClipAsset");
        return StatusCode::InvalidArgument;
    };
    if handle.get().is_none() {
        set_last_error("AudioClipAsset is not loaded");
        return StatusCode::InvalidArgument;
    }
    let sound_id = handle.id();

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        match world.get_component_mut::<AudioComponent>(e) {
            Some(component) => {
                component.sound_id = Some(sound_id);
                component.sound = Some(handle);
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no AudioComponent");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Clear the default sound assigned to an AudioComponent.
#[no_mangle]
pub extern "C" fn acacia_audio_component_clear_sound(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        match world.get_component_mut::<AudioComponent>(e) {
            Some(component) => {
                component.sound_id = None;
                component.sound = None;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no AudioComponent");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Return 1 when an AudioComponent has a default sound assigned.
#[no_mangle]
pub extern "C" fn acacia_audio_component_has_sound(entity: FfiEntity) -> u8 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        world
            .get_component::<AudioComponent>(e)
            .and_then(|component| component.sound.as_ref())
            .map(|_| 1u8)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

/// Pause all voices tracked by an AudioComponent-compatible native AudioComponent.
#[no_mangle]
pub extern "C" fn acacia_audio_component_pause_all(entity: FfiEntity) -> StatusCode {
    send_to_all_component_voices(entity, |voice_id| AudioCommand::PauseVoice { voice_id })
}

/// Resume all voices tracked by an AudioComponent-compatible native AudioComponent.
#[no_mangle]
pub extern "C" fn acacia_audio_component_resume_all(entity: FfiEntity) -> StatusCode {
    send_to_all_component_voices(entity, |voice_id| AudioCommand::ResumeVoice { voice_id })
}

fn send_to_all_component_voices(
    entity: FfiEntity,
    command: impl Fn(VoiceId) -> AudioCommand,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let voice_ids: Vec<VoiceId> = match world.get_component::<AudioComponent>(e) {
            Some(component) => component.instances.clone(),
            None => {
                set_last_error("entity has no AudioComponent");
                return StatusCode::ComponentNotFound;
            }
        };

        let state = world.resource_mut::<AudioState>();
        for voice_id in voice_ids {
            if state.command_tx.send(command(voice_id)).is_err() {
                set_last_error("audio command channel closed");
                return StatusCode::InternalError;
            }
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

fn attenuation_model_from_ffi(value: u8, existing: &AttenuationModel) -> AttenuationModel {
    match value {
        0 => AttenuationModel::Linear,
        1 => AttenuationModel::Inverse,
        2 => AttenuationModel::InverseSquared,
        3 => AttenuationModel::Logarithmic,
        4 => match existing {
            AttenuationModel::Custom { curve } => AttenuationModel::Custom {
                curve: curve.clone(),
            },
            _ => AttenuationModel::Custom { curve: Vec::new() },
        },
        _ => AttenuationModel::InverseSquared,
    }
}

/// Read the AudioComponent component properties from an entity.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiFfiAudioComponent`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_audio_component_get(
    entity: FfiEntity,
    out: *mut FfiFfiAudioComponent,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(component) = script_commands::overlay_get_value(e, AUDIO_COMPONENT_KEY) {
            unsafe { *out = component };
            return StatusCode::Ok;
        }
        match world.get_component::<AudioComponent>(e) {
            Some(component) => {
                unsafe {
                    *out = FfiFfiAudioComponent {
                        bus_id: component.bus.0,
                        volume: component.volume,
                        pitch: component.pitch,
                        pan: component.pan,
                        min_distance: component.min_distance,
                        max_distance: component.max_distance,
                        falloff_model: attenuation_model_to_ffi(&component.attenuation_model),
                        loop_enabled: if component.loop_enabled { 1 } else { 0 },
                        is_playing: if !component.instances.is_empty() {
                            1
                        } else {
                            0
                        },
                    }
                };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no AudioComponent");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the AudioComponent component properties to an entity.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiFfiAudioComponent`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_audio_component_set(
    entity: FfiEntity,
    data: *const FfiFfiAudioComponent,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let data = unsafe { *data };

    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<AudioComponent>(e).is_none() {
                set_last_error("entity has no AudioComponent");
                return StatusCode::ComponentNotFound;
            }
            script_commands::overlay_record_value(e, AUDIO_COMPONENT_KEY, data);
            script_commands::push_world_command(move |world| {
                if let Some(component) = world.get_component_mut::<AudioComponent>(e) {
                    component.volume = data.volume;
                    component.bus = acacia_audio::BusId(data.bus_id);
                    component.pitch = data.pitch;
                    component.pan = data.pan;
                    component.min_distance = data.min_distance;
                    component.max_distance = data.max_distance;
                    component.attenuation_model = attenuation_model_from_ffi(
                        data.falloff_model,
                        &component.attenuation_model,
                    );
                    component.loop_enabled = data.loop_enabled != 0;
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
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<AudioComponent>(e) {
            Some(component) => {
                component.volume = data.volume;
                component.bus = acacia_audio::BusId(data.bus_id);
                component.pitch = data.pitch;
                component.pan = data.pan;
                component.min_distance = data.min_distance;
                component.max_distance = data.max_distance;
                component.attenuation_model =
                    attenuation_model_from_ffi(data.falloff_model, &component.attenuation_model);
                component.loop_enabled = data.loop_enabled != 0;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no AudioComponent");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Stop all voices on an entity's AudioComponent.
#[no_mangle]
pub extern "C" fn acacia_audio_component_stop_all(entity: FfiEntity, fade_ms: u32) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let voice_ids: Vec<VoiceId> = match world.get_component::<AudioComponent>(e) {
            Some(component) => component.instances.clone(),
            None => {
                set_last_error("entity has no AudioComponent");
                return StatusCode::ComponentNotFound;
            }
        };

        {
            let state = world.resource_mut::<AudioState>();
            for vid in &voice_ids {
                if state
                    .command_tx
                    .send(AudioCommand::StopVoice {
                        voice_id: *vid,
                        fade_ms,
                    })
                    .is_err()
                {
                    set_last_error("audio command channel closed");
                    return StatusCode::InternalError;
                }
            }
            if let Some(tracked) = state.tracked_audio_components.get_mut(&e) {
                tracked.retain(|voice_id| !voice_ids.contains(voice_id));
                if tracked.is_empty() {
                    state.tracked_audio_components.remove(&e);
                }
            }
            for vid in &voice_ids {
                state.voice_pool.free(*vid);
            }
        }

        let Some(component) = world.get_component_mut::<AudioComponent>(e) else {
            set_last_error("AudioComponent disappeared unexpectedly");
            return StatusCode::InternalError;
        };
        component.instances.clear();
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use acacia_core::AssetId;
    use acacia_ecs::world::World;
    use acacia_loader::handle::{Handle, UntypedHandle};

    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, clear_world_commands, end_script_overlay, enter_deferred,
        exit_deferred, flush_world_commands, take_commands,
    };

    use super::*;

    fn setup_world() -> (World, crossbeam_channel::Receiver<AudioCommand>) {
        let mut world = World::new();
        world.register_component::<AudioComponent>("AudioComponent");
        world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
        let (tx, rx) = crossbeam_channel::unbounded();
        world.insert_resource(AudioState {
            command_tx: tx,
            voice_pool: acacia_audio::VoicePool::new(64),
            tracked_audio_components: std::collections::HashMap::new(),
        });
        (world, rx)
    }

    fn reset_dispatch_state() {
        exit_deferred();
        end_script_overlay();
        let _ = take_commands();
        clear_world_commands();
    }

    fn make_audio_handle() -> u64 {
        let handle = Handle::<AudioClip>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(AudioClip::buffered(
            Arc::from([0.0f32, 0.0, 0.0, 0.0].as_slice()),
            48_000,
            2,
            2,
            2.0 / 48_000.0,
        )));
        crate::ffi::asset::alloc_asset_handle(UntypedHandle::from_typed(&handle))
    }

    fn generate_pcm16_wav_bytes(sample_rate: u32, channels: u16, frames: usize) -> Vec<u8> {
        let data_len = frames * channels as usize * 2;
        let mut bytes = Vec::with_capacity(44 + data_len);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * channels as u32 * 2).to_le_bytes());
        bytes.extend_from_slice(&(channels * 2).to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data_len as u32).to_le_bytes());
        bytes.resize(44 + data_len, 0);
        bytes
    }

    fn make_streaming_audio_handle(path: std::path::PathBuf) -> u64 {
        let handle = Handle::<AudioClip>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(AudioClip::streaming(
            path,
            acacia_audio::AudioCodec::Wav,
            48_000,
            2,
            4,
            4.0 / 48_000.0,
        )));
        crate::ffi::asset::alloc_asset_handle(UntypedHandle::from_typed(&handle))
    }

    #[test]
    fn component_get_returns_stored_properties() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            let mut component = AudioComponent {
                volume: 0.25,
                pitch: 1.5,
                pan: -0.5,
                min_distance: 2.0,
                max_distance: 45.0,
                attenuation_model: AttenuationModel::Logarithmic,
                loop_enabled: true,
                ..Default::default()
            };
            component.instances.push(VoiceId(7));
            w.add_component(e, component);
        });

        let mut data = FfiFfiAudioComponent {
            bus_id: 0,
            volume: 0.0,
            pitch: 0.0,
            pan: 0.0,
            min_distance: 0.0,
            max_distance: 0.0,
            falloff_model: 0,
            loop_enabled: 0,
            is_playing: 0,
        };
        let status =
            unsafe { acacia_audio_component_get(entity, &mut data as *mut FfiFfiAudioComponent) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(data.volume, 0.25);
        assert_eq!(data.pitch, 1.5);
        assert_eq!(data.pan, -0.5);
        assert_eq!(data.min_distance, 2.0);
        assert_eq!(data.max_distance, 45.0);
        assert_eq!(data.falloff_model, 3);
        assert_eq!(data.loop_enabled, 1);
        assert_eq!(data.is_playing, 1);

        clear_world_ptr();
    }

    #[test]
    fn component_set_round_trips_properties_without_changing_instances() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            let mut component = AudioComponent::default();
            component.instances.push(VoiceId(11));
            w.add_component(e, component);
        });

        let data = FfiFfiAudioComponent {
            bus_id: 0,
            volume: 0.4,
            pitch: 0.75,
            pan: 0.8,
            min_distance: 3.0,
            max_distance: 80.0,
            falloff_model: 1,
            loop_enabled: 1,
            is_playing: 0,
        };
        let status =
            unsafe { acacia_audio_component_set(entity, &data as *const FfiFfiAudioComponent) };
        assert_eq!(status, StatusCode::Ok);

        let mut round_trip = FfiFfiAudioComponent {
            bus_id: 0,
            volume: 0.0,
            pitch: 0.0,
            pan: 0.0,
            min_distance: 0.0,
            max_distance: 0.0,
            falloff_model: 0,
            loop_enabled: 0,
            is_playing: 0,
        };
        let status = unsafe {
            acacia_audio_component_get(entity, &mut round_trip as *mut FfiFfiAudioComponent)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(round_trip.volume, 0.4);
        assert_eq!(round_trip.pitch, 0.75);
        assert_eq!(round_trip.pan, 0.8);
        assert_eq!(round_trip.min_distance, 3.0);
        assert_eq!(round_trip.max_distance, 80.0);
        assert_eq!(round_trip.falloff_model, 1);
        assert_eq!(round_trip.loop_enabled, 1);
        assert_eq!(round_trip.is_playing, 1);

        clear_world_ptr();
    }

    #[test]
    fn deferred_component_set_reads_through_and_flushes() {
        reset_dispatch_state();
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let mut component = AudioComponent::default();
        component.volume = 0.2;
        component.instances.push(VoiceId(3));
        world.add_component(e, component);

        enter_deferred();
        begin_script_overlay();

        let data = FfiFfiAudioComponent {
            bus_id: 2,
            volume: 0.8,
            pitch: 1.2,
            pan: -0.25,
            min_distance: 4.0,
            max_distance: 40.0,
            falloff_model: 2,
            loop_enabled: 1,
            is_playing: 1,
        };
        assert_eq!(
            unsafe { acacia_audio_component_set(entity, &data as *const FfiFfiAudioComponent) },
            StatusCode::Ok
        );

        let mut out = FfiFfiAudioComponent {
            bus_id: 0,
            volume: 0.0,
            pitch: 0.0,
            pan: 0.0,
            min_distance: 0.0,
            max_distance: 0.0,
            falloff_model: 0,
            loop_enabled: 0,
            is_playing: 0,
        };
        assert_eq!(
            unsafe { acacia_audio_component_get(entity, &mut out as *mut FfiFfiAudioComponent) },
            StatusCode::Ok
        );
        assert_eq!(out.volume, 0.8);
        assert_eq!(
            world.get_component::<AudioComponent>(e).unwrap().volume,
            0.2
        );

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        let flushed = world.get_component::<AudioComponent>(e).unwrap();
        assert_eq!(flushed.volume, 0.8);
        assert_eq!(flushed.instances, vec![VoiceId(3)]);

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn component_set_preserves_existing_custom_attenuation_curve() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            let component = AudioComponent {
                attenuation_model: AttenuationModel::Custom {
                    curve: vec![(1.0, 1.0), (10.0, 0.25)],
                },
                ..Default::default()
            };
            w.add_component(e, component);
        });

        let data = FfiFfiAudioComponent {
            bus_id: 0,
            volume: 0.6,
            pitch: 1.0,
            pan: 0.0,
            min_distance: 1.0,
            max_distance: 100.0,
            falloff_model: 4,
            loop_enabled: 0,
            is_playing: 0,
        };
        let status =
            unsafe { acacia_audio_component_set(entity, &data as *const FfiFfiAudioComponent) };
        assert_eq!(status, StatusCode::Ok);

        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            let component = w.get_component::<AudioComponent>(e).unwrap();
            match &component.attenuation_model {
                AttenuationModel::Custom { curve } => {
                    assert_eq!(curve.as_slice(), &[(1.0, 1.0), (10.0, 0.25)]);
                }
                other => panic!("expected custom attenuation model, got {other:?}"),
            }
            assert_eq!(component.volume, 0.6);
        });

        clear_world_ptr();
    }

    #[test]
    fn component_set_missing_component_returns_not_found() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let data = FfiFfiAudioComponent {
            bus_id: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            min_distance: 1.0,
            max_distance: 100.0,
            falloff_model: 2,
            loop_enabled: 0,
            is_playing: 0,
        };

        let status =
            unsafe { acacia_audio_component_set(entity, &data as *const FfiFfiAudioComponent) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn component_play_adds_voice() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(
                e,
                AudioComponent {
                    volume: 0.35,
                    pitch: 1.25,
                    pan: 0.4,
                    min_distance: 3.0,
                    max_distance: 42.0,
                    attenuation_model: AttenuationModel::Logarithmic,
                    loop_enabled: true,
                    ..Default::default()
                },
            );
            w.add_component(
                e,
                acacia_ecs::GlobalTransform3D {
                    position: Vec3::new(1.0, 2.0, 3.0),
                    ..Default::default()
                },
            );
        });

        let handle = make_audio_handle();
        let mut voice_id: u32 = 0;
        let status = unsafe {
            acacia_audio_component_play(entity, handle, std::ptr::null(), &mut voice_id as *mut u32)
        };
        assert_eq!(status, StatusCode::Ok);

        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            let component = w.get_component::<AudioComponent>(e).unwrap();
            assert_eq!(component.instances.len(), 1);
            let state = w.resource::<AudioState>();
            assert_eq!(
                state.tracked_audio_components.get(&e),
                Some(&vec![VoiceId(voice_id)])
            );
            let voice = state
                .voice_pool
                .virtual_voices
                .iter()
                .find(|voice| voice.id == VoiceId(voice_id))
                .unwrap();
            assert_eq!(voice.volume, 0.35);
            assert_eq!(voice.pitch, 1.25);
            assert_eq!(voice.min_distance, 3.0);
            assert_eq!(voice.max_distance, 42.0);
            assert!(matches!(
                voice.attenuation_model,
                AttenuationModel::Logarithmic
            ));
            assert_eq!(voice.position, Vec3::new(1.0, 2.0, 3.0));
        });

        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice {
                volume,
                pitch,
                pan,
                looping,
                spatial,
                ..
            } => {
                assert_eq!(volume, 0.35);
                assert_eq!(pitch, 1.25);
                assert_eq!(pan, 0.4);
                assert!(looping);
                let spatial = spatial.unwrap();
                assert_eq!(spatial.position, Vec3::new(1.0, 2.0, 3.0));
                assert_eq!(spatial.min_distance, 3.0);
                assert_eq!(spatial.max_distance, 42.0);
                assert!(matches!(
                    spatial.attenuation_model,
                    AttenuationModel::Logarithmic
                ));
            }
            other => panic!("expected PlayVoice command, got {other:?}"),
        }

        clear_world_ptr();
    }

    #[test]
    fn component_play_no_component_returns_not_found() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let handle = make_audio_handle();
        let mut voice_id: u32 = 0;
        let status = unsafe {
            acacia_audio_component_play(entity, handle, std::ptr::null(), &mut voice_id as *mut u32)
        };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn component_play_without_explicit_sound_requires_assigned_sound() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(e, AudioComponent::default());
        });

        let mut voice_id: u32 = 0;
        let status = unsafe {
            acacia_audio_component_play(entity, 0, std::ptr::null(), &mut voice_id as *mut u32)
        };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert!(rx.try_recv().is_err());
        clear_world_ptr();
    }

    #[test]
    fn component_set_clear_sound_updates_native_sound() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(e, AudioComponent::default());
        });

        let handle = make_audio_handle();
        assert_eq!(
            acacia_audio_component_set_sound(entity, handle),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_component_has_sound(entity), 1);
        assert_eq!(acacia_audio_component_clear_sound(entity), StatusCode::Ok);
        assert_eq!(acacia_audio_component_has_sound(entity), 0);

        clear_world_ptr();
    }

    #[test]
    fn component_play_uses_assigned_sound_when_handle_is_zero() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(e, AudioComponent::default());
        });

        let handle = make_audio_handle();
        assert_eq!(
            acacia_audio_component_set_sound(entity, handle),
            StatusCode::Ok
        );

        let mut voice_id: u32 = 0;
        let status = unsafe {
            acacia_audio_component_play(entity, 0, std::ptr::null(), &mut voice_id as *mut u32)
        };

        assert_eq!(status, StatusCode::Ok);
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice {
                clip_sample_rate,
                clip_channels,
                ..
            } => {
                assert_eq!(clip_sample_rate, 48_000);
                assert_eq!(clip_channels, 2);
            }
            other => panic!("expected PlayVoice command, got {other:?}"),
        }

        clear_world_ptr();
    }

    #[test]
    fn component_play_uses_assigned_streaming_sound_when_handle_is_zero() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(e, AudioComponent::default());
        });

        let path =
            std::env::temp_dir().join(format!("acacia-component-streaming-{}.wav", AssetId::new()));
        std::fs::write(&path, generate_pcm16_wav_bytes(48_000, 2, 4)).unwrap();
        let handle = make_streaming_audio_handle(path.clone());
        assert_eq!(
            acacia_audio_component_set_sound(entity, handle),
            StatusCode::Ok
        );

        let mut voice_id: u32 = 0;
        let status = unsafe {
            acacia_audio_component_play(entity, 0, std::ptr::null(), &mut voice_id as *mut u32)
        };

        assert_eq!(status, StatusCode::Ok);
        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice {
                source, clip_data, ..
            } => {
                assert_eq!(source, acacia_audio::VoiceSource::Streaming);
                assert_eq!(clip_data.len(), 8);
            }
            other => panic!("expected PlayVoice command, got {other:?}"),
        }
        let _ = std::fs::remove_file(path);

        clear_world_ptr();
    }

    #[test]
    fn component_stop_all_clears_instances() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(e, AudioComponent::default());
        });

        let handle = make_audio_handle();
        let mut v1: u32 = 0;
        let mut v2: u32 = 0;
        unsafe {
            acacia_audio_component_play(entity, handle, std::ptr::null(), &mut v1);
            acacia_audio_component_play(entity, handle, std::ptr::null(), &mut v2);
        }

        // Drain play commands
        while rx.try_recv().is_ok() {}

        let status = acacia_audio_component_stop_all(entity, 50);
        assert_eq!(status, StatusCode::Ok);

        // Should have sent 2 StopVoice commands
        let mut stop_count = 0;
        while let Ok(cmd) = rx.try_recv() {
            if matches!(cmd, AudioCommand::StopVoice { .. }) {
                stop_count += 1;
            }
        }
        assert_eq!(stop_count, 2);

        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            let component = w.get_component::<AudioComponent>(e).unwrap();
            assert!(component.instances.is_empty());
            let state = w.resource::<AudioState>();
            assert!(!state.tracked_audio_components.contains_key(&e));
            assert_eq!(state.voice_pool.virtual_count(), 0);
        });

        clear_world_ptr();
    }

    #[test]
    fn component_stop_all_releases_voice_pool_capacity() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        with_world_mut(|w| {
            w.resource_mut::<AudioState>().voice_pool.max_virtual_voices = 1;
        });

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(e, AudioComponent::default());
        });

        let handle = make_audio_handle();
        let mut first_voice_id: u32 = 0;
        let status = unsafe {
            acacia_audio_component_play(
                entity,
                handle,
                std::ptr::null(),
                &mut first_voice_id as *mut u32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_audio_component_stop_all(entity, 0), StatusCode::Ok);

        let mut second_voice_id: u32 = 0;
        let status = unsafe {
            acacia_audio_component_play(
                entity,
                handle,
                std::ptr::null(),
                &mut second_voice_id as *mut u32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(first_voice_id, second_voice_id);

        with_world_mut(|w| {
            let state = w.resource::<AudioState>();
            assert_eq!(state.voice_pool.virtual_count(), 1);
        });

        clear_world_ptr();
    }

    #[test]
    fn component_play_dead_entity_returns_entity_dead() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let handle = make_audio_handle();
        let mut voice_id: u32 = 0;
        let status = unsafe {
            acacia_audio_component_play(entity, handle, std::ptr::null(), &mut voice_id as *mut u32)
        };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn component_play_null_out_returns_invalid() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let handle = make_audio_handle();
        let status = unsafe {
            acacia_audio_component_play(entity, handle, std::ptr::null(), std::ptr::null_mut())
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn no_world_component_play_returns_error() {
        clear_world_ptr();
        let handle = make_audio_handle();
        let mut voice_id: u32 = 0;
        let status = unsafe {
            acacia_audio_component_play(
                FfiEntity(1),
                handle,
                std::ptr::null(),
                &mut voice_id as *mut u32,
            )
        };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn send_error_returns_internal_error() {
        let mut world = World::new();
        world.register_component::<AudioComponent>("AudioComponent");
        let (tx, rx) = crossbeam_channel::unbounded();
        world.insert_resource(AudioState {
            command_tx: tx,
            voice_pool: acacia_audio::VoicePool::new(64),
            tracked_audio_components: std::collections::HashMap::new(),
        });
        drop(rx);

        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(e, AudioComponent::default());
        });

        let handle = make_audio_handle();
        let mut voice_id: u32 = 0;
        let status = unsafe {
            acacia_audio_component_play(entity, handle, std::ptr::null(), &mut voice_id as *mut u32)
        };
        assert_eq!(status, StatusCode::InternalError);

        with_world_mut(|w| {
            let state = w.resource::<AudioState>();
            assert_eq!(state.voice_pool.virtual_count(), 0);
            assert!(state.tracked_audio_components.is_empty());
        });

        clear_world_ptr();
    }
}
