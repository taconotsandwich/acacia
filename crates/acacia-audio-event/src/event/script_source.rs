//! What a script plays through source components, and the sources it spawns.

use acacia_audio_clock::AudioFade;
use acacia_audio_core::{AudioClip, AudioError, AudioVoiceId};
use acacia_audio_device::engine::access::{loader_handle, write_audio};
use acacia_audio_device::engine::{sources, voice_handle};
use acacia_audio_device::handles::AudioVoice;
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_device::{Audio, AudioSourceDomain, AudioSourceKey, AudioState};
#[cfg(feature = "dimension-2d")]
use acacia_audio_mixer::components::AudioSource2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::components::AudioSource3D;
use acacia_audio_mixer::components::{AudioSourceComponent, AudioSourceSettings};
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_core::Entity;
#[cfg(feature = "dimension-2d")]
use acacia_core::NodePose2D;
#[cfg(feature = "dimension-3d")]
use acacia_core::NodePose3D;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_loader::Handle;
use acacia_node::NodeDimension;
use acacia_script_host::ctx::{AssetHandle, ScriptCtx, SpawnOptions, SpawnPlacement, World};
use acacia_script_host::engine::{component_is_active, push_world_command};
use glam::{Quat, Vec3};

use crate::plugin::AudioSpawnOptions;
use crate::plugin::source_start::play_source;
use crate::plugin::spawn::SpawnTarget;

/// The voices of an `AudioSource2D` or `AudioSource3D` on a node, the twins of
/// the C# members of the same names. What a component plays with is read and
/// changed on the component, through `ctx.get_on` and `ctx.get_on_mut`.
///
/// Declared-access scripts declare `write` of the component they use and
/// `resource_write(Audio)`; `play` also reads the node's `WorldTransform2D` or
/// `WorldTransform3D`.
pub trait AudioSourceScriptExt: crate::engine::Sealed + Sized {
    /// Assign the sound [`play`](Self::play) plays. It has to be loaded.
    fn set_sound(&mut self, sound: &AssetHandle<AudioClip>) -> Result<(), AudioError>;

    /// Take the assigned sound away.
    fn clear_sound(&mut self);

    /// Play the assigned sound from the source on `entity`: as the component
    /// says with `None`, or else as `options` says, whose placement stays
    /// unset because the source is the place.
    fn play(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        options: Option<&AudioPlayOptions>,
    ) -> Result<AudioVoice, AudioError>;

    /// Stop every voice the source on `entity` plays.
    fn stop_all(ctx: &mut ScriptCtx<'_>, entity: Entity, fade: AudioFade) -> Result<(), AudioError>;

    /// Pause every voice the source on `entity` plays.
    fn pause_all(ctx: &mut ScriptCtx<'_>, entity: Entity) -> Result<(), AudioError>;

    /// Resume every paused voice of the source on `entity`.
    fn resume_all(ctx: &mut ScriptCtx<'_>, entity: Entity) -> Result<(), AudioError>;
}

/// Spawning a source on [`Audio`], the twins of C# `Audio.Spawn2D` and
/// `Audio.Spawn3D`.
///
/// Spawning changes the node tree, so a script that declares its access cannot
/// do it. The node and its component appear when the callback ends, and the
/// voice starts at once.
pub trait AudioSpawnScriptExt: crate::engine::Sealed {
    /// Put a 2D source for `sound` on a node of its own, or on the one
    /// `options` attaches it to, and answer that node.
    #[cfg(feature = "dimension-2d")]
    fn spawn_2d(
        ctx: &mut ScriptCtx<'_>,
        sound: &AssetHandle<AudioClip>,
        options: &AudioSpawnOptions,
    ) -> Result<Entity, AudioError>;

    /// [`spawn_2d`](Self::spawn_2d) with a 3D source.
    #[cfg(feature = "dimension-3d")]
    fn spawn_3d(
        ctx: &mut ScriptCtx<'_>,
        sound: &AssetHandle<AudioClip>,
        options: &AudioSpawnOptions,
    ) -> Result<Entity, AudioError>;
}

/// What differs between the source components of the two dimensions.
trait Source: AudioSourceComponent {
    const DOMAIN: AudioSourceDomain;
    const DIMENSION: NodeDimension;

    /// Where the node of a source is and how it is turned.
    fn pose(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<(Vec3, Quat)>;
}

#[cfg(feature = "dimension-2d")]
impl Source for AudioSource2D {
    const DOMAIN: AudioSourceDomain = AudioSourceDomain::Source2D;
    const DIMENSION: NodeDimension = NodeDimension::D2;

    fn pose(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<(Vec3, Quat)> {
        let transform = ctx.get_on::<acacia_ecs::WorldTransform2D>(entity)?;
        Some((
            transform.position().to_glam().extend(0.0),
            Quat::from_rotation_z(transform.rotation()),
        ))
    }
}

#[cfg(feature = "dimension-3d")]
impl Source for AudioSource3D {
    const DOMAIN: AudioSourceDomain = AudioSourceDomain::Source3D;
    const DIMENSION: NodeDimension = NodeDimension::D3;

    fn pose(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<(Vec3, Quat)> {
        let transform = ctx.get_on::<acacia_ecs::WorldTransform3D>(entity)?;
        Some((transform.position().to_glam(), transform.rotation().to_glam()))
    }
}

fn refused(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter { name: "source", reason }
}

fn settings<S: Source>(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<AudioSourceSettings, AudioError> {
    if !ctx.is_alive(entity) {
        return Err(refused("the node is not alive"));
    }
    ctx.get_on::<S>(entity)
        .map(|source| source.settings().clone())
        .ok_or_else(|| refused("the node has no such source component"))
}

fn assign(settings: &mut AudioSourceSettings, sound: Handle<AudioClip>) {
    settings.sound_id = Some(sound.id());
    settings.sound = Some(sound);
}

const fn key<S: Source>(entity: Entity) -> AudioSourceKey {
    AudioSourceKey {
        entity,
        domain: S::DOMAIN,
    }
}

/// Start `clip` on the source of `entity`, which stands at `pose`.
fn start<S: Source>(
    ctx: &mut ScriptCtx<'_>,
    entity: Entity,
    pose: Option<(Vec3, Quat)>,
    settings: &AudioSourceSettings,
    clip: &AudioClip,
    options: Option<&AudioPlayOptions>,
) -> Result<AudioVoiceId, AudioError> {
    let (position, rotation) = pose.unwrap_or((Vec3::ZERO, Quat::IDENTITY));
    write_audio(ctx, |state| {
        state.observe_source_pose(key::<S>(entity), position, rotation)?;
        play_source(state, key::<S>(entity), settings, clip, options)
    })
}

fn play<S: Source>(
    ctx: &mut ScriptCtx<'_>,
    entity: Entity,
    options: Option<&AudioPlayOptions>,
) -> Result<AudioVoice, AudioError> {
    if options.is_some_and(|options| options.placement.is_some()) {
        return Err(refused("the source owns the placement; leave it out of the options"));
    }
    let settings = settings::<S>(ctx, entity)?;
    if !component_is_active::<S>(ctx, entity) {
        return Err(refused("a disabled source cannot play"));
    }
    let sound = settings.sound.as_ref().ok_or_else(|| refused("no sound is assigned"))?;
    let clip = sound.get().ok_or_else(|| refused("the assigned sound is not loaded"))?;
    let pose = S::pose(ctx, entity);
    let voice = start::<S>(ctx, entity, pose, &settings, &clip, options)?;
    if let Some(source) = ctx.get_on_mut::<S>(entity) {
        source.settings_mut().instances.push(voice);
    }
    Ok(voice_handle(voice))
}

fn stop_all<S: Source>(ctx: &mut ScriptCtx<'_>, entity: Entity, fade: AudioFade) -> Result<(), AudioError> {
    let voices = settings::<S>(ctx, entity)?.instances;
    let (stopped, result) = write_audio(ctx, |state| {
        Ok(sources::stop_voices(state, key::<S>(entity), &voices, fade))
    })?;
    if let Some(source) = ctx.get_on_mut::<S>(entity) {
        source.settings_mut().instances.retain(|voice| !stopped.contains(voice));
    }
    result
}

fn update_all<S: Source>(
    ctx: &mut ScriptCtx<'_>,
    entity: Entity,
    update: fn(&mut AudioState, &[AudioVoiceId]) -> Result<(), AudioError>,
) -> Result<(), AudioError> {
    let voices = settings::<S>(ctx, entity)?.instances;
    write_audio(ctx, |state| update(state, &voices))
}

macro_rules! source_calls {
    ($($(#[$gate:meta])* $source:ident;)*) => {$(
        $(#[$gate])*
        impl AudioSourceScriptExt for $source {
            fn set_sound(&mut self, sound: &AssetHandle<AudioClip>) -> Result<(), AudioError> {
                let sound = loader_handle(sound, "audio clip asset")?;
                if sound.get().is_none() {
                    return Err(refused("the sound is not loaded"));
                }
                assign(self.settings_mut(), sound);
                Ok(())
            }

            fn clear_sound(&mut self) {
                let settings = self.settings_mut();
                settings.sound_id = None;
                settings.sound = None;
            }

            fn play(
                ctx: &mut ScriptCtx<'_>,
                entity: Entity,
                options: Option<&AudioPlayOptions>,
            ) -> Result<AudioVoice, AudioError> {
                play::<Self>(ctx, entity, options)
            }

            fn stop_all(ctx: &mut ScriptCtx<'_>, entity: Entity, fade: AudioFade) -> Result<(), AudioError> {
                stop_all::<Self>(ctx, entity, fade)
            }

            fn pause_all(ctx: &mut ScriptCtx<'_>, entity: Entity) -> Result<(), AudioError> {
                update_all::<Self>(ctx, entity, sources::pause_voices)
            }

            fn resume_all(ctx: &mut ScriptCtx<'_>, entity: Entity) -> Result<(), AudioError> {
                update_all::<Self>(ctx, entity, sources::resume_voices)
            }
        }
    )*};
}

source_calls! {
    #[cfg(feature = "dimension-2d")]
    AudioSource2D;
    #[cfg(feature = "dimension-3d")]
    AudioSource3D;
}

fn spawn<S: Source>(
    ctx: &mut ScriptCtx<'_>,
    sound: Handle<AudioClip>,
    options: &AudioSpawnOptions,
    target: SpawnTarget<(SpawnPlacement, Vec3)>,
) -> Result<Entity, AudioError> {
    let clip = options
        .auto_play
        .then(|| sound.get().ok_or_else(|| refused("the sound is not loaded")))
        .transpose()?;
    let (entity, pose, owned) = match target {
        SpawnTarget::Create((placement, position)) => {
            let options = SpawnOptions {
                placement: Some(placement),
                ..Default::default()
            };
            let entity = World::create_node(ctx, S::DIMENSION, options)
                .map_err(|_| refused("a node for the source could not be created here"))?;
            (entity, Some((position, Quat::IDENTITY)), true)
        }
        SpawnTarget::Attach(entity) => (entity, S::pose(ctx, entity), false),
    };
    let mut settings = settings::<S>(ctx, entity).unwrap_or_default();
    assign(&mut settings, sound);
    if let Some(clip) = clip {
        let playback = &options.playback;
        match start::<S>(ctx, entity, pose, &settings, &clip, Some(playback)) {
            Ok(voice) => settings.instances.push(voice),
            Err(error) => {
                if owned {
                    ctx.destroy(entity);
                }
                return Err(error);
            }
        }
        if owned && options.auto_destroy && !playback.looping && playback.loop_region.is_none() && clip.duration > 0.0 {
            ctx.destroy_delayed(entity, clip.duration as f32);
        }
    }
    if let Some(source) = ctx.get_on_mut::<S>(entity) {
        *source.settings_mut() = settings;
    } else {
        push_world_command(
            ctx,
            Box::new(move |world| {
                world.register_component::<S>(S::name());
                world.add_component(entity, S::from(settings));
            }),
        );
    }
    Ok(entity)
}

impl AudioSpawnScriptExt for Audio {
    #[cfg(feature = "dimension-2d")]
    fn spawn_2d(
        ctx: &mut ScriptCtx<'_>,
        sound: &AssetHandle<AudioClip>,
        options: &AudioSpawnOptions,
    ) -> Result<Entity, AudioError> {
        let sound = loader_handle(sound, "audio clip asset")?;
        let target = match crate::plugin::spawn::target_2d(options, |entity| ctx.is_alive(entity))? {
            SpawnTarget::Create(position) => {
                let pose = NodePose2D {
                    position: position.to_script(),
                    ..NodePose2D::IDENTITY
                };
                SpawnTarget::Create((SpawnPlacement::D2(pose), position.extend(0.0)))
            }
            SpawnTarget::Attach(entity) => SpawnTarget::Attach(entity),
        };
        spawn::<AudioSource2D>(ctx, sound, options, target)
    }

    #[cfg(feature = "dimension-3d")]
    fn spawn_3d(
        ctx: &mut ScriptCtx<'_>,
        sound: &AssetHandle<AudioClip>,
        options: &AudioSpawnOptions,
    ) -> Result<Entity, AudioError> {
        let sound = loader_handle(sound, "audio clip asset")?;
        let target = match crate::plugin::spawn::target_3d(options, |entity| ctx.is_alive(entity))? {
            SpawnTarget::Create(position) => {
                let pose = NodePose3D {
                    position: position.to_script(),
                    ..NodePose3D::IDENTITY
                };
                SpawnTarget::Create((SpawnPlacement::D3(pose), position))
            }
            SpawnTarget::Attach(entity) => SpawnTarget::Attach(entity),
        };
        spawn::<AudioSource3D>(ctx, sound, options, target)
    }
}
