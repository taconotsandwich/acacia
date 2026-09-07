#[cfg(feature = "dimension-2d")]
use crate::AudioSource2D;
#[cfg(feature = "dimension-3d")]
use crate::AudioSource3D;
use crate::{
    AttenuationModel, AudioClip, AudioSourceComponent, AudioSourceDomain, AudioSourceKey,
    AudioSourceSettings, AudioState, Fade, Placement, VoiceId,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::FfiAudioSource;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use glam::Vec3;

use crate::ffi::{
    resolve_audio_clip_asset, resolve_audio_clip_handle, resolve_play_options,
    status_from_audio_error, FfiAudioPlayOptions,
};
use acacia_scripting_core::assets::typed_asset_handle;

#[cfg(feature = "dimension-3d")]
const AUDIO_SOURCE3D_KEY: &str = "acacia.audio_source3d.value";
#[cfg(feature = "dimension-2d")]
const AUDIO_SOURCE2D_KEY: &str = "acacia.audio_source2d.value";

pub(super) trait AudioSourceFfiDomain {
    type Component: AudioSourceComponent;

    const COMPONENT_NAME: &'static str;
    const REGISTERED_NAME: &'static str;
    const OVERLAY_KEY: &'static str;
    const DOMAIN: AudioSourceDomain;

    fn position(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Vec3;
    fn placement(position: Vec3) -> Placement;
}

#[cfg(feature = "dimension-3d")]
pub(super) struct AudioSource3DDomain;

#[cfg(feature = "dimension-3d")]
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

    fn placement(position: Vec3) -> Placement {
        Placement::At3D(position)
    }
}

#[cfg(feature = "dimension-2d")]
pub(super) struct AudioSource2DDomain;

#[cfg(feature = "dimension-2d")]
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

    fn placement(position: Vec3) -> Placement {
        Placement::At2D(glam::Vec2::new(position.x, position.y))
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

pub(super) fn audio_source_add<D: AudioSourceFfiDomain>(entity: FfiEntity) -> StatusCode {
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

pub(super) unsafe fn audio_source_play<D: AudioSourceFfiDomain>(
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
            match resolve_audio_clip_asset(clip) {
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
        let mut resolved =
            match unsafe { resolve_play_options(options, Some(&component_defaults), true) } {
                Ok(options) => options,
                Err(error) => return status_from_audio_error(error),
            };
        resolved.placement = Some(D::placement(position));

        match world.resource_mut::<AudioState>().play(&clip, &resolved) {
            Ok(voice_id) => {
                world
                    .resource_mut::<AudioState>()
                    .tracked_audio_sources
                    .entry(source_key::<D>(e))
                    .or_default()
                    .push(voice_id);
                if let Some(component) = world.get_component_mut::<D::Component>(e) {
                    component.settings_mut().instances.push(voice_id);
                }
                unsafe { *out_voice_id = voice_id.0 };
                StatusCode::Ok
            }
            Err(error) => status_from_audio_error(error),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

pub(super) fn audio_source_set_sound<D: AudioSourceFfiDomain>(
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

pub(super) fn audio_source_clear_sound<D: AudioSourceFfiDomain>(entity: FfiEntity) -> StatusCode {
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

pub(super) fn audio_source_has_sound<D: AudioSourceFfiDomain>(entity: FfiEntity) -> u8 {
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

pub(super) fn update_all_source_voices<D: AudioSourceFfiDomain>(
    entity: FfiEntity,
    should_update: impl Fn(crate::VoiceState) -> bool,
    update: impl Fn(&mut AudioState, VoiceId) -> Result<(), crate::AudioError>,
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
            if !should_update(state.voice_state(voice_id)) {
                continue;
            }
            if let Err(error) = update(state, voice_id) {
                return status_from_audio_error(error);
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

pub(super) fn audio_source_get<D: AudioSourceFfiDomain>(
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
    source.bus = crate::BusId(data.bus_id);
    source.pitch = data.pitch;
    source.pan = data.pan;
    source.min_distance = data.min_distance;
    source.max_distance = data.max_distance;
    source.attenuation_model =
        attenuation_model_from_ffi(data.falloff_model, &source.attenuation_model);
    source.loop_enabled = data.loop_enabled != 0;
}

pub(super) fn audio_source_set<D: AudioSourceFfiDomain>(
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

pub(super) fn audio_source_stop_all<D: AudioSourceFfiDomain>(
    entity: FfiEntity,
    fade_ms: u32,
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

        let mut stopped = Vec::new();
        let mut stop_error = None;
        {
            let state = world.resource_mut::<AudioState>();
            for vid in &voice_ids {
                if let Err(error) = state.stop(*vid, Fade::linear(fade_ms as f32 / 1_000.0)) {
                    stop_error = Some(error);
                    break;
                }
                state.voice_pool.free(*vid);
                stopped.push(*vid);
            }
            let key = source_key::<D>(e);
            if let Some(tracked) = state.tracked_audio_sources.get_mut(&key) {
                tracked.retain(|voice_id| !stopped.contains(voice_id));
                if tracked.is_empty() {
                    state.tracked_audio_sources.remove(&key);
                }
            }
        }

        let Some(component) = world.get_component_mut::<D::Component>(e) else {
            set_last_error(&format!("{} disappeared unexpectedly", D::COMPONENT_NAME));
            return StatusCode::InternalError;
        };
        component
            .settings_mut()
            .instances
            .retain(|voice_id| !stopped.contains(voice_id));
        stop_error.map_or(StatusCode::Ok, status_from_audio_error)
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
