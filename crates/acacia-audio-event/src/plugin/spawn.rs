use acacia_audio_mixer::state::options::{AudioPlacement, AudioPlayOptions};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::{ToGlam, ToScript};
#[cfg(feature = "dimension-3d")]
use acacia_core::{Quaternion, Vector3};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_core::{AudioClip, AudioError};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_device::state::internal::AudioStateInternal as _;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_device::{Audio, AudioSourceDomain, AudioSourceKey, AudioState};
#[cfg(feature = "dimension-2d")]
use acacia_audio_mixer::components::AudioSource2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::components::AudioSource3D;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_mixer::components::AudioSourceComponent;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::Entity;

/// Options for spawning an audio source through [`spawn_2d`] or [`spawn_3d`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct AudioSpawnOptions {
    pub placement: Option<AudioPlacement>,
    pub auto_play: bool,
    pub auto_destroy: bool,
    pub playback: AudioPlayOptions,
}

impl AudioSpawnOptions {
    /// Replaces [`Self::placement`].
    pub fn with_placement(mut self, placement: AudioPlacement) -> Self {
        self.placement = Some(placement);
        self
    }

    /// Replaces [`Self::auto_play`].
    pub fn with_auto_play(mut self, auto_play: bool) -> Self {
        self.auto_play = auto_play;
        self
    }

    /// Replaces [`Self::auto_destroy`].
    pub fn with_auto_destroy(mut self, auto_destroy: bool) -> Self {
        self.auto_destroy = auto_destroy;
        self
    }

    /// Replaces [`Self::playback`].
    pub fn with_playback(mut self, playback: AudioPlayOptions) -> Self {
        self.playback = playback;
        self
    }
}

impl Default for AudioSpawnOptions {
    fn default() -> Self {
        Self {
            placement: None,
            auto_play: true,
            auto_destroy: false,
            playback: AudioPlayOptions::default(),
        }
    }
}

/// Where a 2D source is to be spawned, or why `options` cannot be spawned.
#[cfg(feature = "dimension-2d")]
pub(crate) fn target_2d(
    options: &AudioSpawnOptions,
    is_alive: impl Fn(Entity) -> bool,
) -> Result<SpawnTarget<glam::Vec2>, AudioError> {
    if options.playback.placement.is_some() {
        return Err(AudioError::InvalidParameter {
            name: "placement",
            reason: "spawned audio source owns voice placement",
        });
    }
    Ok(match options.placement {
        None => SpawnTarget::Create(glam::Vec2::ZERO),
        Some(AudioPlacement::At2D(position)) => {
            if !position.is_finite() {
                return Err(AudioError::InvalidParameter {
                    name: "position",
                    reason: "must be finite",
                });
            }
            SpawnTarget::Create(position.to_glam())
        }
        Some(AudioPlacement::Attached2D(entity)) => {
            if !is_alive(entity) {
                return Err(AudioError::InvalidParameter {
                    name: "entity",
                    reason: "attached entity is not alive",
                });
            }
            SpawnTarget::Attach(entity)
        }
        #[cfg(feature = "dimension-3d")]
        Some(AudioPlacement::At3D(_) | AudioPlacement::Attached3D(_)) => {
            return Err(AudioError::InvalidParameter {
                name: "placement",
                reason: "spawn_2d requires a 2D placement",
            });
        }
    })
}

#[cfg(feature = "dimension-2d")]
pub fn spawn_2d(
    world: &mut acacia_ecs::World,
    sound: acacia_loader::Handle<AudioClip>,
    options: &AudioSpawnOptions,
) -> Result<Entity, AudioError> {
    let target = target_2d(options, |entity| world.is_alive(entity))?;
    let clip = if options.auto_play {
        if world.get_resource::<Audio>().is_none() {
            return Err(AudioError::InvalidParameter {
                name: "audio",
                reason: "audio state is unavailable",
            });
        }
        Some(
            sound
                .get()
                .ok_or(AudioError::InvalidParameter {
                    name: "sound",
                    reason: "audio clip is not loaded",
                })?
                .clone(),
        )
    } else {
        None
    };

    world.register_component::<AudioSource2D>("AudioSource2D");
    let (entity, owned) = match target {
        SpawnTarget::Create(position) => {
            let entity = acacia_node::create_node(world, acacia_node::NodeDimension::D2);
            if let Some(mut transform) = world.get_component_mut::<acacia_ecs::Transform2D>(entity) {
                transform.set_local_position(position.to_script());
            }
            if let Some(mut transform) = world.get_component_mut::<acacia_ecs::WorldTransform2D>(entity) {
                *transform =
                    acacia_ecs::engine::world_transform_2d(position, transform.rotation(), transform.scale().to_glam());
            }
            let mut source = AudioSource2D::default();
            source.settings_mut().sound_id = Some(sound.id());
            source.settings_mut().sound = Some(sound);
            world.add_component(entity, source);
            (entity, true)
        }
        SpawnTarget::Attach(entity) => {
            if let Some(mut source) = world.get_component_mut::<AudioSource2D>(entity) {
                source.settings_mut().sound_id = Some(sound.id());
                source.settings_mut().sound = Some(sound);
            } else {
                let mut source = AudioSource2D::default();
                source.settings_mut().sound_id = Some(sound.id());
                source.settings_mut().sound = Some(sound);
                world.add_component(entity, source);
            }
            (entity, false)
        }
    };

    if let Some(clip) = clip {
        let (position, rotation) = world
            .get_component::<acacia_ecs::WorldTransform2D>(entity)
            .map(|t| {
                (
                    t.position().to_glam().extend(0.0),
                    glam::Quat::from_rotation_z(t.rotation()),
                )
            })
            .or_else(|| {
                world.get_component::<acacia_ecs::Transform2D>(entity).map(|t| {
                    (
                        t.local_position().to_glam().extend(0.0),
                        glam::Quat::from_rotation_z(t.local_rotation()),
                    )
                })
            })
            .unwrap_or((glam::Vec3::ZERO, glam::Quat::IDENTITY));
        let mut playback = options.playback.clone();
        playback.placement = Some(AudioPlacement::Attached2D(entity));
        let key = AudioSourceKey {
            entity,
            domain: AudioSourceDomain::Source2D,
        };
        let play_result = {
            let mut audio = world.resource_mut::<Audio>();
            let state = AudioState::of_mut(&mut audio);
            state
                .observe_source_pose(key, position, rotation)
                .and_then(|()| state.play(&clip, &playback))
        };
        let voice_id = match play_result {
            Ok(id) => id,
            Err(error) => {
                if owned {
                    world.despawn(entity);
                }
                return Err(error);
            }
        };
        if let Some(mut source) = world.get_component_mut::<AudioSource2D>(entity) {
            source.settings_mut().instances.push(voice_id);
        }
        if owned && options.auto_destroy && !playback.looping && playback.loop_region.is_none() && clip.duration > 0.0 {
            world.push_delayed_destroy_recursive(entity, clip.duration as f32);
        }
    }

    Ok(entity)
}

/// Where a 3D source is to be spawned, or why `options` cannot be spawned.
#[cfg(feature = "dimension-3d")]
pub(crate) fn target_3d(
    options: &AudioSpawnOptions,
    is_alive: impl Fn(Entity) -> bool,
) -> Result<SpawnTarget<glam::Vec3>, AudioError> {
    if options.playback.placement.is_some() {
        return Err(AudioError::InvalidParameter {
            name: "placement",
            reason: "spawned audio source owns voice placement",
        });
    }
    Ok(match options.placement {
        None => SpawnTarget::Create(glam::Vec3::ZERO),
        Some(AudioPlacement::At3D(position)) => {
            if !position.is_finite() {
                return Err(AudioError::InvalidParameter {
                    name: "position",
                    reason: "must be finite",
                });
            }
            SpawnTarget::Create(position.to_glam())
        }
        Some(AudioPlacement::Attached3D(entity)) => {
            if !is_alive(entity) {
                return Err(AudioError::InvalidParameter {
                    name: "entity",
                    reason: "attached entity is not alive",
                });
            }
            SpawnTarget::Attach(entity)
        }
        #[cfg(feature = "dimension-2d")]
        Some(AudioPlacement::At2D(_) | AudioPlacement::Attached2D(_)) => {
            return Err(AudioError::InvalidParameter {
                name: "placement",
                reason: "spawn_3d requires a 3D placement",
            });
        }
    })
}

#[cfg(feature = "dimension-3d")]
pub fn spawn_3d(
    world: &mut acacia_ecs::World,
    sound: acacia_loader::Handle<AudioClip>,
    options: &AudioSpawnOptions,
) -> Result<Entity, AudioError> {
    let target = target_3d(options, |entity| world.is_alive(entity))?;
    let clip = if options.auto_play {
        if world.get_resource::<Audio>().is_none() {
            return Err(AudioError::InvalidParameter {
                name: "audio",
                reason: "audio state is unavailable",
            });
        }
        Some(
            sound
                .get()
                .ok_or(AudioError::InvalidParameter {
                    name: "sound",
                    reason: "audio clip is not loaded",
                })?
                .clone(),
        )
    } else {
        None
    };

    world.register_component::<AudioSource3D>("AudioSource3D");
    let (entity, owned) = match target {
        SpawnTarget::Create(position) => {
            let entity = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
            if let Some(mut transform) = world.get_component_mut::<acacia_ecs::Transform3D>(entity) {
                transform.set_local_position(position.to_script());
            }
            if let Some(mut transform) = world.get_component_mut::<acacia_ecs::WorldTransform3D>(entity) {
                *transform = acacia_ecs::engine::world_transform_3d(
                    position,
                    transform.rotation().to_glam(),
                    transform.scale().to_glam(),
                );
            }
            let mut source = AudioSource3D::default();
            source.settings_mut().sound_id = Some(sound.id());
            source.settings_mut().sound = Some(sound);
            world.add_component(entity, source);
            (entity, true)
        }
        SpawnTarget::Attach(entity) => {
            if let Some(mut source) = world.get_component_mut::<AudioSource3D>(entity) {
                source.settings_mut().sound_id = Some(sound.id());
                source.settings_mut().sound = Some(sound);
            } else {
                let mut source = AudioSource3D::default();
                source.settings_mut().sound_id = Some(sound.id());
                source.settings_mut().sound = Some(sound);
                world.add_component(entity, source);
            }
            (entity, false)
        }
    };

    if let Some(clip) = clip {
        let (position, rotation) = world
            .get_component::<acacia_ecs::WorldTransform3D>(entity)
            .map(|t| (t.position(), t.rotation()))
            .or_else(|| {
                world
                    .get_component::<acacia_ecs::Transform3D>(entity)
                    .map(|t| (t.local_position(), t.local_rotation()))
            })
            .unwrap_or((Vector3::ZERO, Quaternion::IDENTITY));
        let mut playback = options.playback.clone();
        playback.placement = Some(AudioPlacement::Attached3D(entity));
        let key = AudioSourceKey {
            entity,
            domain: AudioSourceDomain::Source3D,
        };
        let play_result = {
            let mut audio = world.resource_mut::<Audio>();
            let state = AudioState::of_mut(&mut audio);
            state
                .observe_source_pose(key, position.to_glam(), rotation.to_glam())
                .and_then(|()| state.play(&clip, &playback))
        };
        let voice_id = match play_result {
            Ok(id) => id,
            Err(error) => {
                if owned {
                    world.despawn(entity);
                }
                return Err(error);
            }
        };
        if let Some(mut source) = world.get_component_mut::<AudioSource3D>(entity) {
            source.settings_mut().instances.push(voice_id);
        }
        if owned && options.auto_destroy && !playback.looping && playback.loop_region.is_none() && clip.duration > 0.0 {
            world.push_delayed_destroy_recursive(entity, clip.duration as f32);
        }
    }

    Ok(entity)
}

/// A new node at a place, or the node the source is attached to.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) enum SpawnTarget<P> {
    Create(P),
    Attach(Entity),
}
