use acacia_audio::{
    AttenuationModel, AudioClip, AudioCommand, AudioSource2D, AudioSource3D, AudioSourceComponent,
    AudioSourceDomain, AudioSourceKey, AudioSourceSettings, AudioState, VoiceId,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::FfiAudioSource;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use glam::Vec3;

use crate::ffi::asset::typed_asset_handle;
use crate::ffi::audio::{
    play_resolved_voice, resolve_audio_clip_asset, resolve_audio_clip_handle, resolve_play_options,
    FfiAudioPlayOptions,
};

const AUDIO_SOURCE3D_KEY: &str = "acacia.audio_source3d.value";
const AUDIO_SOURCE2D_KEY: &str = "acacia.audio_source2d.value";

trait AudioSourceFfiDomain {
    type Component: AudioSourceComponent;

    const COMPONENT_NAME: &'static str;
    const REGISTERED_NAME: &'static str;
    const OVERLAY_KEY: &'static str;
    const DOMAIN: AudioSourceDomain;

    fn position(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Vec3;
}

struct AudioSource3DDomain;

impl AudioSourceFfiDomain for AudioSource3DDomain {
    type Component = AudioSource3D;

    const COMPONENT_NAME: &'static str = "AudioSource3D";
    const REGISTERED_NAME: &'static str = "AudioSource3D";
    const OVERLAY_KEY: &'static str = AUDIO_SOURCE3D_KEY;
    const DOMAIN: AudioSourceDomain = AudioSourceDomain::Source3D;

    fn position(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Vec3 {
        world
            .get_component::<acacia_ecs::GlobalTransform3D>(entity)
            .map_or(Vec3::ZERO, |transform| transform.position)
    }
}

struct AudioSource2DDomain;

impl AudioSourceFfiDomain for AudioSource2DDomain {
    type Component = AudioSource2D;

    const COMPONENT_NAME: &'static str = "AudioSource2D";
    const REGISTERED_NAME: &'static str = "AudioSource2D";
    const OVERLAY_KEY: &'static str = AUDIO_SOURCE2D_KEY;
    const DOMAIN: AudioSourceDomain = AudioSourceDomain::Source2D;

    fn position(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Vec3 {
        world
            .get_component::<acacia_ecs::GlobalTransform2D>(entity)
            .map_or(Vec3::ZERO, |transform| {
                Vec3::new(transform.position.x, transform.position.y, 0.0)
            })
    }
}

fn attenuation_model_to_ffi(model: &AttenuationModel) -> u8 {
    match model {
        AttenuationModel::Linear => 0,
        AttenuationModel::Inverse => 1,
        AttenuationModel::InverseSquared => 2,
        AttenuationModel::Logarithmic => 3,
        AttenuationModel::Custom { .. } => 4,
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

fn source_key<D: AudioSourceFfiDomain>(entity: acacia_core::Entity) -> AudioSourceKey {
    AudioSourceKey {
        entity,
        domain: D::DOMAIN,
    }
}

fn audio_source_add<D: AudioSourceFfiDomain>(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        world.register_component::<D::Component>(D::REGISTERED_NAME);
        if world.get_component::<D::Component>(e).is_none() {
            world.add_component(e, D::Component::default());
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

unsafe fn audio_source_play<D: AudioSourceFfiDomain>(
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

        let component_defaults = match world.get_component::<D::Component>(e) {
            Some(component) => component.settings().clone(),
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
                return StatusCode::ComponentNotFound;
            }
        };
        let clip = if asset_handle == 0 {
            let Some(sound) = component_defaults.sound.as_ref() else {
                set_last_error(&format!("{} has no sound assigned", D::COMPONENT_NAME));
                return StatusCode::InvalidArgument;
            };
            let Some(clip) = sound.get() else {
                set_last_error(&format!("{} sound is not loaded", D::COMPONENT_NAME));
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
        let position = D::position(world, e);
        let resolved = unsafe { resolve_play_options(options, Some(&component_defaults), true) };

        match play_resolved_voice(
            world,
            clip,
            resolved,
            Some(position),
            Some(source_key::<D>(e)),
        ) {
            Ok(voice_id) => {
                if let Some(component) = world.get_component_mut::<D::Component>(e) {
                    component.settings_mut().instances.push(voice_id);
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

fn audio_source_set_sound<D: AudioSourceFfiDomain>(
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

        match world.get_component_mut::<D::Component>(e) {
            Some(component) => {
                let settings = component.settings_mut();
                settings.sound_id = Some(sound_id);
                settings.sound = Some(handle);
                StatusCode::Ok
            }
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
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

fn audio_source_clear_sound<D: AudioSourceFfiDomain>(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        match world.get_component_mut::<D::Component>(e) {
            Some(component) => {
                let settings = component.settings_mut();
                settings.sound_id = None;
                settings.sound = None;
                StatusCode::Ok
            }
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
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

fn audio_source_has_sound<D: AudioSourceFfiDomain>(entity: FfiEntity) -> u8 {
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        world.get_component::<D::Component>(e).map(|component| {
            if component.settings().sound.is_some() {
                1u8
            } else {
                0u8
            }
        })
    }) {
        Some(Some(has_sound)) => has_sound,
        Some(None) => {
            set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
            255
        }
        None => {
            set_last_error("no world pointer set");
            255
        }
    }
}

fn send_to_all_source_voices<D: AudioSourceFfiDomain>(
    entity: FfiEntity,
    command: impl Fn(VoiceId) -> AudioCommand,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let voice_ids: Vec<VoiceId> = match world.get_component::<D::Component>(e) {
            Some(component) => component.settings().instances.clone(),
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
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

fn audio_source_get<D: AudioSourceFfiDomain>(
    entity: FfiEntity,
    out: *mut FfiAudioSource,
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
        if let Some(component) = script_commands::overlay_get_value(e, D::OVERLAY_KEY) {
            unsafe { *out = component };
            return StatusCode::Ok;
        }
        match world.get_component::<D::Component>(e) {
            Some(component) => {
                let source = component.settings();
                unsafe {
                    *out = FfiAudioSource {
                        bus_id: source.bus.0,
                        volume: source.volume,
                        pitch: source.pitch,
                        pan: source.pan,
                        min_distance: source.min_distance,
                        max_distance: source.max_distance,
                        falloff_model: attenuation_model_to_ffi(&source.attenuation_model),
                        loop_enabled: if source.loop_enabled { 1 } else { 0 },
                        is_playing: if !source.instances.is_empty() { 1 } else { 0 },
                    }
                };
                StatusCode::Ok
            }
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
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

fn apply_source_data(source: &mut AudioSourceSettings, data: FfiAudioSource) {
    source.volume = data.volume;
    source.bus = acacia_audio::BusId(data.bus_id);
    source.pitch = data.pitch;
    source.pan = data.pan;
    source.min_distance = data.min_distance;
    source.max_distance = data.max_distance;
    source.attenuation_model =
        attenuation_model_from_ffi(data.falloff_model, &source.attenuation_model);
    source.loop_enabled = data.loop_enabled != 0;
}

fn audio_source_set<D: AudioSourceFfiDomain>(
    entity: FfiEntity,
    data: *const FfiAudioSource,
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
            if world.get_component::<D::Component>(e).is_none() {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
                return StatusCode::ComponentNotFound;
            }
            script_commands::overlay_record_value(e, D::OVERLAY_KEY, data);
            script_commands::push_world_command(move |world| {
                if let Some(component) = world.get_component_mut::<D::Component>(e) {
                    apply_source_data(component.settings_mut(), data);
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
        match world.get_component_mut::<D::Component>(e) {
            Some(component) => {
                apply_source_data(component.settings_mut(), data);
                StatusCode::Ok
            }
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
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

fn audio_source_stop_all<D: AudioSourceFfiDomain>(entity: FfiEntity, fade_ms: u32) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let voice_ids: Vec<VoiceId> = match world.get_component::<D::Component>(e) {
            Some(component) => component.settings().instances.clone(),
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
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
            let key = source_key::<D>(e);
            if let Some(tracked) = state.tracked_audio_sources.get_mut(&key) {
                tracked.retain(|voice_id| !voice_ids.contains(voice_id));
                if tracked.is_empty() {
                    state.tracked_audio_sources.remove(&key);
                }
            }
            for vid in &voice_ids {
                state.voice_pool.free(*vid);
            }
        }

        let Some(component) = world.get_component_mut::<D::Component>(e) else {
            set_last_error(&format!("{} disappeared unexpectedly", D::COMPONENT_NAME));
            return StatusCode::InternalError;
        };
        component.settings_mut().instances.clear();
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_audio_source3d_add(entity: FfiEntity) -> StatusCode {
    audio_source_add::<AudioSource3DDomain>(entity)
}

#[no_mangle]
pub unsafe extern "C" fn acacia_audio_source3d_play(
    entity: FfiEntity,
    asset_handle: u64,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    unsafe { audio_source_play::<AudioSource3DDomain>(entity, asset_handle, options, out_voice_id) }
}

#[no_mangle]
pub extern "C" fn acacia_audio_source3d_set_sound(
    entity: FfiEntity,
    asset_handle: u64,
) -> StatusCode {
    audio_source_set_sound::<AudioSource3DDomain>(entity, asset_handle)
}

#[no_mangle]
pub extern "C" fn acacia_audio_source3d_clear_sound(entity: FfiEntity) -> StatusCode {
    audio_source_clear_sound::<AudioSource3DDomain>(entity)
}

#[no_mangle]
pub extern "C" fn acacia_audio_source3d_has_sound(entity: FfiEntity) -> u8 {
    audio_source_has_sound::<AudioSource3DDomain>(entity)
}

#[no_mangle]
pub extern "C" fn acacia_audio_source3d_pause_all(entity: FfiEntity) -> StatusCode {
    send_to_all_source_voices::<AudioSource3DDomain>(entity, |voice_id| AudioCommand::PauseVoice {
        voice_id,
    })
}

#[no_mangle]
pub extern "C" fn acacia_audio_source3d_resume_all(entity: FfiEntity) -> StatusCode {
    send_to_all_source_voices::<AudioSource3DDomain>(entity, |voice_id| AudioCommand::ResumeVoice {
        voice_id,
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_audio_source3d_get(
    entity: FfiEntity,
    out: *mut FfiAudioSource,
) -> StatusCode {
    audio_source_get::<AudioSource3DDomain>(entity, out)
}

#[no_mangle]
pub unsafe extern "C" fn acacia_audio_source3d_set(
    entity: FfiEntity,
    data: *const FfiAudioSource,
) -> StatusCode {
    audio_source_set::<AudioSource3DDomain>(entity, data)
}

#[no_mangle]
pub extern "C" fn acacia_audio_source3d_stop_all(entity: FfiEntity, fade_ms: u32) -> StatusCode {
    audio_source_stop_all::<AudioSource3DDomain>(entity, fade_ms)
}

#[no_mangle]
pub extern "C" fn acacia_audio_source2d_add(entity: FfiEntity) -> StatusCode {
    audio_source_add::<AudioSource2DDomain>(entity)
}

#[no_mangle]
pub unsafe extern "C" fn acacia_audio_source2d_play(
    entity: FfiEntity,
    asset_handle: u64,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    unsafe { audio_source_play::<AudioSource2DDomain>(entity, asset_handle, options, out_voice_id) }
}

#[no_mangle]
pub extern "C" fn acacia_audio_source2d_set_sound(
    entity: FfiEntity,
    asset_handle: u64,
) -> StatusCode {
    audio_source_set_sound::<AudioSource2DDomain>(entity, asset_handle)
}

#[no_mangle]
pub extern "C" fn acacia_audio_source2d_clear_sound(entity: FfiEntity) -> StatusCode {
    audio_source_clear_sound::<AudioSource2DDomain>(entity)
}

#[no_mangle]
pub extern "C" fn acacia_audio_source2d_has_sound(entity: FfiEntity) -> u8 {
    audio_source_has_sound::<AudioSource2DDomain>(entity)
}

#[no_mangle]
pub extern "C" fn acacia_audio_source2d_pause_all(entity: FfiEntity) -> StatusCode {
    send_to_all_source_voices::<AudioSource2DDomain>(entity, |voice_id| AudioCommand::PauseVoice {
        voice_id,
    })
}

#[no_mangle]
pub extern "C" fn acacia_audio_source2d_resume_all(entity: FfiEntity) -> StatusCode {
    send_to_all_source_voices::<AudioSource2DDomain>(entity, |voice_id| AudioCommand::ResumeVoice {
        voice_id,
    })
}

#[no_mangle]
pub unsafe extern "C" fn acacia_audio_source2d_get(
    entity: FfiEntity,
    out: *mut FfiAudioSource,
) -> StatusCode {
    audio_source_get::<AudioSource2DDomain>(entity, out)
}

#[no_mangle]
pub unsafe extern "C" fn acacia_audio_source2d_set(
    entity: FfiEntity,
    data: *const FfiAudioSource,
) -> StatusCode {
    audio_source_set::<AudioSource2DDomain>(entity, data)
}

#[no_mangle]
pub extern "C" fn acacia_audio_source2d_stop_all(entity: FfiEntity, fade_ms: u32) -> StatusCode {
    audio_source_stop_all::<AudioSource2DDomain>(entity, fade_ms)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use acacia_core::AssetId;
    use acacia_ecs::world::World;
    use acacia_ecs::{GlobalTransform2D, GlobalTransform3D};
    use acacia_loader::handle::{Handle, UntypedHandle};
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, clear_world_commands, end_script_overlay, enter_deferred,
        exit_deferred, flush_world_commands, take_commands,
    };
    use glam::{Vec2, Vec3};

    use super::*;

    fn setup_world() -> (World, crossbeam_channel::Receiver<AudioCommand>) {
        let mut world = World::new();
        world.register_component::<AudioSource3D>("AudioSource3D");
        world.register_component::<AudioSource2D>("AudioSource2D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");

        let (tx, rx) = crossbeam_channel::unbounded();
        world.insert_resource(AudioState {
            command_tx: tx,
            voice_pool: acacia_audio::VoicePool::new(64),
            tracked_audio_sources: HashMap::new(),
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

    fn ffi_source_data() -> FfiAudioSource {
        FfiAudioSource {
            bus_id: 2,
            volume: 0.8,
            pitch: 1.2,
            pan: -0.25,
            min_distance: 4.0,
            max_distance: 40.0,
            falloff_model: 2,
            loop_enabled: 1,
            is_playing: 0,
        }
    }

    fn blank_source_data() -> FfiAudioSource {
        FfiAudioSource {
            bus_id: 0,
            volume: 0.0,
            pitch: 0.0,
            pan: 0.0,
            min_distance: 0.0,
            max_distance: 0.0,
            falloff_model: 0,
            loop_enabled: 0,
            is_playing: 0,
        }
    }

    fn key(entity: acacia_core::Entity, domain: AudioSourceDomain) -> AudioSourceKey {
        AudioSourceKey { entity, domain }
    }

    #[test]
    fn source_add_creates_only_requested_domain() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let source2d_entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let source2d = acacia_core::Entity::from(source2d_entity);
        assert_eq!(acacia_audio_source2d_add(source2d_entity), StatusCode::Ok);
        assert!(world.get_component::<AudioSource2D>(source2d).is_some());
        assert!(world.get_component::<AudioSource3D>(source2d).is_none());

        let source3d_entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let source3d = acacia_core::Entity::from(source3d_entity);
        assert_eq!(acacia_audio_source3d_add(source3d_entity), StatusCode::Ok);
        assert!(world.get_component::<AudioSource3D>(source3d).is_some());
        assert!(world.get_component::<AudioSource2D>(source3d).is_none());

        clear_world_ptr();
    }

    #[test]
    fn source_set_missing_component_returns_not_found_for_both_domains() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let data = ffi_source_data();

        assert_eq!(
            unsafe { acacia_audio_source3d_set(entity, &data as *const FfiAudioSource) },
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            unsafe { acacia_audio_source2d_set(entity, &data as *const FfiAudioSource) },
            StatusCode::ComponentNotFound
        );

        clear_world_ptr();
    }

    #[test]
    fn deferred_source3d_set_reads_through_and_flushes() {
        reset_dispatch_state();
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let mut source = AudioSource3D::default();
        source.volume = 0.2;
        source.instances.push(VoiceId(3));
        world.add_component(e, source);

        enter_deferred();
        begin_script_overlay();

        let data = ffi_source_data();
        assert_eq!(
            unsafe { acacia_audio_source3d_set(entity, &data as *const FfiAudioSource) },
            StatusCode::Ok
        );

        let mut out = blank_source_data();
        assert_eq!(
            unsafe { acacia_audio_source3d_get(entity, &mut out as *mut FfiAudioSource) },
            StatusCode::Ok
        );
        assert_eq!(out.volume, 0.8);
        assert_eq!(world.get_component::<AudioSource3D>(e).unwrap().volume, 0.2);

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        let flushed = world.get_component::<AudioSource3D>(e).unwrap();
        assert_eq!(flushed.volume, 0.8);
        assert_eq!(flushed.instances, vec![VoiceId(3)]);

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn deferred_source2d_set_reads_through_and_flushes() {
        reset_dispatch_state();
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let mut source = AudioSource2D::default();
        source.volume = 0.25;
        source.instances.push(VoiceId(4));
        world.add_component(e, source);

        enter_deferred();
        begin_script_overlay();

        let data = ffi_source_data();
        assert_eq!(
            unsafe { acacia_audio_source2d_set(entity, &data as *const FfiAudioSource) },
            StatusCode::Ok
        );

        let mut out = blank_source_data();
        assert_eq!(
            unsafe { acacia_audio_source2d_get(entity, &mut out as *mut FfiAudioSource) },
            StatusCode::Ok
        );
        assert_eq!(out.volume, 0.8);
        assert_eq!(
            world.get_component::<AudioSource2D>(e).unwrap().volume,
            0.25
        );

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        let flushed = world.get_component::<AudioSource2D>(e).unwrap();
        assert_eq!(flushed.volume, 0.8);
        assert_eq!(flushed.instances, vec![VoiceId(4)]);

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn source3d_play_tracks_domain_and_world_position() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(
            e,
            AudioSource3D {
                settings: AudioSourceSettings {
                    volume: 0.35,
                    pitch: 1.25,
                    pan: 0.4,
                    min_distance: 3.0,
                    max_distance: 42.0,
                    attenuation_model: AttenuationModel::Logarithmic,
                    loop_enabled: true,
                    ..Default::default()
                },
            },
        );
        world.add_component(
            e,
            GlobalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                ..Default::default()
            },
        );

        let handle = make_audio_handle();
        let mut voice_id: u32 = 0;
        let status =
            unsafe { acacia_audio_source3d_play(entity, handle, std::ptr::null(), &mut voice_id) };
        assert_eq!(status, StatusCode::Ok);

        let source = world.get_component::<AudioSource3D>(e).unwrap();
        assert_eq!(source.instances, vec![VoiceId(voice_id)]);
        let state = world.resource::<AudioState>();
        assert_eq!(
            state
                .tracked_audio_sources
                .get(&key(e, AudioSourceDomain::Source3D)),
            Some(&vec![VoiceId(voice_id)])
        );
        assert!(!state
            .tracked_audio_sources
            .contains_key(&key(e, AudioSourceDomain::Source2D)));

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
    fn source2d_play_tracks_domain_and_projects_world_position() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(
            e,
            AudioSource2D {
                settings: AudioSourceSettings {
                    volume: 0.45,
                    pitch: 0.9,
                    pan: -0.2,
                    min_distance: 2.0,
                    max_distance: 24.0,
                    attenuation_model: AttenuationModel::Inverse,
                    ..Default::default()
                },
            },
        );
        world.add_component(
            e,
            GlobalTransform2D {
                position: Vec2::new(5.0, 6.0),
                ..Default::default()
            },
        );

        let handle = make_audio_handle();
        let mut voice_id: u32 = 0;
        let status =
            unsafe { acacia_audio_source2d_play(entity, handle, std::ptr::null(), &mut voice_id) };
        assert_eq!(status, StatusCode::Ok);

        let source = world.get_component::<AudioSource2D>(e).unwrap();
        assert_eq!(source.instances, vec![VoiceId(voice_id)]);
        let state = world.resource::<AudioState>();
        assert_eq!(
            state
                .tracked_audio_sources
                .get(&key(e, AudioSourceDomain::Source2D)),
            Some(&vec![VoiceId(voice_id)])
        );
        assert!(!state
            .tracked_audio_sources
            .contains_key(&key(e, AudioSourceDomain::Source3D)));

        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice {
                volume,
                pitch,
                pan,
                spatial,
                ..
            } => {
                assert_eq!(volume, 0.45);
                assert_eq!(pitch, 0.9);
                assert_eq!(pan, -0.2);
                let spatial = spatial.unwrap();
                assert_eq!(spatial.position, Vec3::new(5.0, 6.0, 0.0));
                assert_eq!(spatial.min_distance, 2.0);
                assert_eq!(spatial.max_distance, 24.0);
                assert!(matches!(
                    spatial.attenuation_model,
                    AttenuationModel::Inverse
                ));
            }
            other => panic!("expected PlayVoice command, got {other:?}"),
        }

        clear_world_ptr();
    }

    #[test]
    fn source_stop_all_only_clears_matching_domain() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, AudioSource3D::default());
        world.add_component(e, AudioSource2D::default());
        world.add_component(
            e,
            GlobalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                ..Default::default()
            },
        );
        world.add_component(
            e,
            GlobalTransform2D {
                position: Vec2::new(2.0, 0.0),
                ..Default::default()
            },
        );

        let handle = make_audio_handle();
        let mut voice3d: u32 = 0;
        let mut voice2d: u32 = 0;
        assert_eq!(
            unsafe { acacia_audio_source3d_play(entity, handle, std::ptr::null(), &mut voice3d) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_audio_source2d_play(entity, handle, std::ptr::null(), &mut voice2d) },
            StatusCode::Ok
        );

        while rx.try_recv().is_ok() {}

        assert_eq!(acacia_audio_source2d_stop_all(entity, 50), StatusCode::Ok);

        let mut stop_count = 0;
        while let Ok(command) = rx.try_recv() {
            if matches!(command, AudioCommand::StopVoice { .. }) {
                stop_count += 1;
            }
        }
        assert_eq!(stop_count, 1);

        assert_eq!(
            world.get_component::<AudioSource3D>(e).unwrap().instances,
            vec![VoiceId(voice3d)]
        );
        assert!(world
            .get_component::<AudioSource2D>(e)
            .unwrap()
            .instances
            .is_empty());

        let state = world.resource::<AudioState>();
        assert_eq!(state.voice_pool.virtual_count(), 1);
        assert_eq!(
            state
                .tracked_audio_sources
                .get(&key(e, AudioSourceDomain::Source3D)),
            Some(&vec![VoiceId(voice3d)])
        );
        assert!(!state
            .tracked_audio_sources
            .contains_key(&key(e, AudioSourceDomain::Source2D)));

        clear_world_ptr();
    }
}
