use crate::ffi_types::{FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint};
use acacia_audio_clock::AudioFade;
use acacia_audio_core::{AudioClip, AudioVoiceId};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_device::state::source_tracking::AudioSourceTrackingBoundary2Internal as _;
use acacia_audio_device::{AudioSourceDomain, AudioSourceKey, AudioState};
#[cfg(feature = "dimension-2d")]
use acacia_audio_mixer::components::AudioSource2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::components::AudioSource3D;
use acacia_audio_mixer::components::AudioSourceComponent;
use acacia_audio_mixer::state::options::AudioPlacement;
use acacia_ecs::Active;
use acacia_ffi_abi::{ArgError, In, Out};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
#[cfg(feature = "dimension-2d")]
use acacia_scripting_core::ffi::transform2d::world::world_transform_2d;
#[cfg(feature = "dimension-3d")]
use acacia_scripting_core::ffi::transform3d::world::world_transform_3d;
use acacia_scripting_core::script_commands;
use glam::Vec3;

use crate::device::{
    clip::resolve_audio_clip_asset, clip::resolve_audio_clip_handle, options::FfiAudioPlayOptions,
    options::resolve_play_options,
};
use crate::events::status_from_audio_error;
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
    const CURVE_KEY: &'static str;
    const DOMAIN: AudioSourceDomain;

    fn position(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Vec3;
    fn rotation(world: &acacia_ecs::World, entity: acacia_core::Entity) -> glam::Quat;
    fn placement(entity: acacia_core::Entity) -> AudioPlacement;
}

#[cfg(feature = "dimension-3d")]
pub(super) struct AudioSource3DDomain;

#[cfg(feature = "dimension-3d")]
impl AudioSourceFfiDomain for AudioSource3DDomain {
    type Component = AudioSource3D;

    const COMPONENT_NAME: &'static str = "AudioSource3D";
    const REGISTERED_NAME: &'static str = "AudioSource3D";
    const OVERLAY_KEY: &'static str = AUDIO_SOURCE3D_KEY;
    const CURVE_KEY: &'static str = "acacia.audio_source3d.attenuation";
    const DOMAIN: AudioSourceDomain = AudioSourceDomain::Source3D;

    fn position(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Vec3 {
        world_transform_3d(world, entity).map_or(Vec3::ZERO, |transform| transform.position())
    }

    fn rotation(world: &acacia_ecs::World, entity: acacia_core::Entity) -> glam::Quat {
        world_transform_3d(world, entity).map_or(glam::Quat::IDENTITY, |transform| transform.rotation())
    }

    fn placement(entity: acacia_core::Entity) -> AudioPlacement {
        AudioPlacement::Attached3D(entity)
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
    const CURVE_KEY: &'static str = "acacia.audio_source2d.attenuation";
    const DOMAIN: AudioSourceDomain = AudioSourceDomain::Source2D;

    fn position(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Vec3 {
        world_transform_2d(world, entity).map_or(Vec3::ZERO, |transform| {
            Vec3::new(transform.position().x, transform.position().y, 0.0)
        })
    }

    fn rotation(world: &acacia_ecs::World, entity: acacia_core::Entity) -> glam::Quat {
        world_transform_2d(world, entity).map_or(glam::Quat::IDENTITY, |transform| {
            glam::Quat::from_rotation_z(transform.rotation())
        })
    }

    fn placement(entity: acacia_core::Entity) -> AudioPlacement {
        AudioPlacement::Attached2D(entity)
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

#[allow(clippy::too_many_arguments)]
pub(super) fn audio_source_play<D: AudioSourceFfiDomain>(
    entity: FfiEntity,
    asset_handle: u64,
    options: In<'_, FfiAudioPlayOptions>,
    spatializer: &[u8],
    preset: Option<crate::device::preset::PresetInput<'_>>,
    markers: &[f32],
    concurrency: acacia_audio_core::AudioConcurrencyOptions,
    mix_matrix: Option<acacia_audio_core::AudioChannelMixMatrix>,
    ambisonic: In<'_, FfiAudioAmbisonicOptions>,
    curve: &[FfiAudioAttenuationPoint],
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    if out_voice_id.is_null() {
        return report("out_voice_id", ArgError::Null { len: None });
    }
    if options.is_some_and(|ffi| ffi.flags & crate::device::options::PLAY_OPT_PLACEMENT != 0) {
        set_last_error("audio source owns voice placement; omit placement from play options");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let component = match world.get_component::<D::Component>(e) {
            Some(component) => component,
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
                return StatusCode::ComponentNotFound;
            }
        };
        // A disabled source, or one on an inactive entity, stays silent: the
        // call is refused rather than starting a voice nothing owns.
        if world.query_one::<&D::Component, Active, ()>(e).is_none() {
            set_last_error(&format!("{} is disabled and cannot play", D::COMPONENT_NAME));
            return StatusCode::InvalidArgument;
        }
        let component_defaults = component.settings();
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
        let rotation = D::rotation(world, e);
        let mut resolved = match resolve_play_options(
            options,
            spatializer,
            preset,
            markers,
            concurrency,
            mix_matrix,
            ambisonic,
            curve,
            Some(crate::device::options::SourceDefaults {
                settings: component_defaults,
                overlay: script_commands::overlay_get_value(e, D::OVERLAY_KEY),
                curve: script_commands::overlay_get_value(e, D::CURVE_KEY),
            }),
            true,
            &acacia_audio_device::AudioState::of(&world.resource::<acacia_audio_device::Audio>()).memory(),
        ) {
            Ok(options) => options,
            Err(error) => return status_from_audio_error(error),
        };
        resolved.placement = Some(D::placement(e));
        drop(component);
        if let Err(error) = AudioState::of_mut(&mut world.resource_mut::<acacia_audio_device::Audio>())
            .observe_source_pose(source_key::<D>(e), position, rotation)
        {
            return status_from_audio_error(error);
        }

        match acacia_audio_device::AudioState::of_mut(&mut world.resource_mut::<acacia_audio_device::Audio>())
            .play(&clip, &resolved)
        {
            Ok(voice_id) => {
                if let Some(mut component) = world.get_component_mut::<D::Component>(e) {
                    component.settings_mut().instances.push(voice_id);
                }
                out_voice_id.write(voice_id.0);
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

pub(super) fn audio_source_set_sound<D: AudioSourceFfiDomain>(entity: FfiEntity, asset_handle: u64) -> StatusCode {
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
            Some(mut component) => {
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
            Some(mut component) => {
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
        world.get_component::<D::Component>(e).map(
            |component| {
                if component.settings().sound.is_some() { 1u8 } else { 0u8 }
            },
        )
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
    should_update: impl Fn(acacia_audio_voice::voice::source::AudioPlaybackState) -> bool,
    update: impl Fn(&mut AudioState, AudioVoiceId) -> Result<(), acacia_audio_core::AudioError>,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let voice_ids: Vec<AudioVoiceId> = match world.get_component::<D::Component>(e) {
            Some(component) => component.settings().instances.clone(),
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
                return StatusCode::ComponentNotFound;
            }
        };

        let mut audio = world.resource_mut::<acacia_audio_device::Audio>();
        let state = acacia_audio_device::AudioState::of_mut(&mut audio);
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

pub(super) fn audio_source_stop_all<D: AudioSourceFfiDomain>(entity: FfiEntity, fade_ms: u32) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let voice_ids: Vec<AudioVoiceId> = match world.get_component::<D::Component>(e) {
            Some(component) => component.settings().instances.clone(),
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
                return StatusCode::ComponentNotFound;
            }
        };

        let mut stopped = Vec::new();
        let mut stop_error = None;
        {
            let mut audio = world.resource_mut::<acacia_audio_device::Audio>();
            let state = acacia_audio_device::AudioState::of_mut(&mut audio);
            for vid in &voice_ids {
                if let Err(error) = state.stop(*vid, AudioFade::linear(fade_ms as f32 / 1_000.0)) {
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

        let Some(mut component) = world.get_component_mut::<D::Component>(e) else {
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
