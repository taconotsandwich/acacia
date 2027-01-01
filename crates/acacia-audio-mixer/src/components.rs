use acacia_audio_core::engine::Validate;
use acacia_audio_core::{AudioBusId, AudioClip, AudioError, AudioVoiceId};
use acacia_audio_spatial::SpatialParams;
use acacia_audio_spatial::spatial::attenuation::{AudioAttenuation, AudioAttenuationMode};
use acacia_audio_spatial::spatial::cone::AudioCone;
use acacia_audio_spatial::spatial::listeners::AudioListenerSelection;
use acacia_audio_spatial::spatial::occlusion::AudioOcclusion;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use acacia_core::AssetId;
use acacia_loader::Handle;
use glam::Vec3;

#[derive(Debug, Clone)]
pub struct AudioSourceSettings {
    pub listeners: AudioListenerSelection,
    pub sound_id: Option<AssetId>,
    pub sound: Option<Handle<AudioClip>>,
    pub instances: Vec<AudioVoiceId>,
    pub bus: AudioBusId,
    pub volume: f32,
    pub playback_rate: f32,
    /// Initial processing settings for new voices. Live voices keep their
    /// own tempo, transposition and prepared quality.
    pub time_stretch: AudioTimeStretchOptions,
    pub pan: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub attenuation_model: AudioAttenuationMode,
    pub cone: Option<AudioCone>,
    pub occlusion: AudioOcclusion,
    pub looping: bool,
    /// Start the assigned clip once it is loaded and this source is active.
    pub play_on_start: bool,
}

impl Default for AudioSourceSettings {
    fn default() -> Self {
        Self {
            listeners: Default::default(),
            sound_id: None,
            sound: None,
            instances: Vec::new(),
            bus: AudioBusId::MASTER,
            volume: 1.0,
            playback_rate: 1.0,
            time_stretch: Default::default(),
            pan: 0.0,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: AudioAttenuationMode::InverseSquared,
            cone: None,
            occlusion: Default::default(),
            looping: false,
            play_on_start: false,
        }
    }
}

impl AudioSourceSettings {
    pub fn spatial_params_at(
        &self,
        position: Vec3,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<acacia_audio_spatial::PreparedSpatialParams, acacia_audio_core::AudioError> {
        self.spatial_params_at_with_velocity(position, Vec3::ZERO, memory)
    }

    pub fn spatial_params_at_with_velocity(
        &self,
        position: Vec3,
        velocity: Vec3,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<acacia_audio_spatial::PreparedSpatialParams, acacia_audio_core::AudioError> {
        Ok(SpatialParams {
            position,
            velocity,
            min_distance: self.min_distance,
            max_distance: self.max_distance,
            attenuation_model: acacia_audio_spatial::spatial::PreparedAttenuation::copy(
                &self.attenuation_model,
                memory,
            )?,
            cone: self.cone,
            occlusion: self.occlusion,
        })
    }
}

#[derive(Debug, Clone, Default, acacia_ecs::Component)]
#[cfg_attr(
    feature = "dimension-3d",
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioSource3D",
        icon = acacia_node::EditorIcons::MUSICAL_NOTE,
        category = Audio,
        dimension = Requires3D
    )
)]
#[component(enableable)]
pub struct AudioSource3D {
    #[cfg_attr(
        feature = "dimension-3d",
        node_component(group = crate::node_descriptors::AudioSourceSettingsFields)
    )]
    settings: AudioSourceSettings,
}

#[derive(Debug, Clone, Default, acacia_ecs::Component)]
#[cfg_attr(
    feature = "dimension-2d",
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioSource2D",
        icon = acacia_node::EditorIcons::MUSICAL_NOTE,
        category = Audio,
        dimension = Requires2D
    )
)]
#[component(enableable)]
pub struct AudioSource2D {
    #[cfg_attr(
        feature = "dimension-2d",
        node_component(group = crate::node_descriptors::AudioSourceSettingsFields)
    )]
    settings: AudioSourceSettings,
}

/// The settings behind a source component, for the engine code that plays,
/// authors and inspects it. A script reads and changes them through the
/// component's own calls, which refuse a value a voice could not play.
pub trait AudioSourceComponent: acacia_ecs::Component + Clone + Default + From<AudioSourceSettings> {
    fn settings(&self) -> &AudioSourceSettings;
    fn settings_mut(&mut self) -> &mut AudioSourceSettings;
}

impl AudioSourceComponent for AudioSource3D {
    fn settings(&self) -> &AudioSourceSettings {
        &self.settings
    }

    fn settings_mut(&mut self) -> &mut AudioSourceSettings {
        &mut self.settings
    }
}

impl AudioSourceComponent for AudioSource2D {
    fn settings(&self) -> &AudioSourceSettings {
        &self.settings
    }

    fn settings_mut(&mut self) -> &mut AudioSourceSettings {
        &mut self.settings
    }
}

/// The calls a script makes on a source component. A change applies to the
/// voices the component starts afterwards.
macro_rules! source_calls {
    ($($source:ident)*) => {$(
        impl From<AudioSourceSettings> for $source {
            fn from(settings: AudioSourceSettings) -> Self {
                Self { settings }
            }
        }

        impl $source {
            /// Whether the component has a sound to play.
            pub fn has_sound(&self) -> bool {
                self.settings.sound.is_some()
            }

            /// Whether a voice the component started is still playing.
            pub fn is_playing(&self) -> bool {
                !self.settings.instances.is_empty()
            }

            /// The bus new voices play into.
            pub fn bus(&self) -> AudioBusId {
                self.settings.bus
            }

            pub fn set_bus(&mut self, bus: AudioBusId) {
                self.settings.bus = bus;
            }

            /// Listener slots the voices are heard through, and how they blend.
            pub fn listeners(&self) -> AudioListenerSelection {
                self.settings.listeners
            }

            pub fn set_listeners(&mut self, listeners: AudioListenerSelection) {
                self.settings.listeners = listeners;
            }

            /// Linear volume of new voices.
            pub fn volume(&self) -> f32 {
                self.settings.volume
            }

            /// Set the volume, finite and not negative.
            pub fn set_volume(&mut self, volume: f32) -> Result<(), AudioError> {
                in_range(volume.is_finite() && volume >= 0.0, "volume", "must be non-negative and finite")?;
                self.settings.volume = volume;
                Ok(())
            }

            /// Speed and pitch multiplier of new voices.
            pub fn playback_rate(&self) -> f32 {
                self.settings.playback_rate
            }

            /// Set the playback rate, finite and above zero.
            pub fn set_playback_rate(&mut self, rate: f32) -> Result<(), AudioError> {
                in_range(rate.is_finite() && rate > 0.0, "playback_rate", "must be positive and finite")?;
                self.settings.playback_rate = rate;
                Ok(())
            }

            /// Tempo, transposition and quality new voices start with.
            pub fn time_stretch(&self) -> AudioTimeStretchOptions {
                self.settings.time_stretch
            }

            pub fn set_time_stretch(&mut self, time_stretch: AudioTimeStretchOptions) -> Result<(), AudioError> {
                time_stretch.validate()?;
                self.settings.time_stretch = time_stretch;
                Ok(())
            }

            /// Stereo pan of new voices, from -1 to 1.
            pub fn pan(&self) -> f32 {
                self.settings.pan
            }

            pub fn set_pan(&mut self, pan: f32) -> Result<(), AudioError> {
                in_range((-1.0..=1.0).contains(&pan), "pan", "must be finite and in the range -1..=1")?;
                self.settings.pan = pan;
                Ok(())
            }

            /// Whether new voices loop.
            pub fn looping(&self) -> bool {
                self.settings.looping
            }

            pub fn set_looping(&mut self, looping: bool) {
                self.settings.looping = looping;
            }

            /// How new voices fall off with distance.
            pub fn attenuation(&self) -> AudioAttenuation {
                AudioAttenuation {
                    min_distance: self.settings.min_distance,
                    max_distance: self.settings.max_distance,
                    model: self.settings.attenuation_model.clone(),
                }
            }

            pub fn set_attenuation(&mut self, attenuation: AudioAttenuation) -> Result<(), AudioError> {
                attenuation.validate()?;
                self.settings.min_distance = attenuation.min_distance;
                self.settings.max_distance = attenuation.max_distance;
                self.settings.attenuation_model = attenuation.model;
                Ok(())
            }

            /// The cone new voices radiate in, or `None` when they radiate
            /// alike in every direction.
            pub fn cone(&self) -> Option<AudioCone> {
                self.settings.cone
            }

            pub fn set_cone(&mut self, cone: Option<AudioCone>) -> Result<(), AudioError> {
                cone.as_ref().map_or(Ok(()), AudioCone::validate)?;
                self.settings.cone = cone;
                Ok(())
            }

            /// How much of the direct and reflected sound is blocked, 0 to 1.
            pub fn occlusion(&self) -> f32 {
                self.settings.occlusion.occlusion
            }

            pub fn set_occlusion(&mut self, occlusion: f32) -> Result<(), AudioError> {
                let next = AudioOcclusion {
                    occlusion,
                    ..self.settings.occlusion
                };
                next.validate()?;
                self.settings.occlusion = next;
                Ok(())
            }

            /// How much of the direct sound alone is blocked, 0 to 1.
            pub fn obstruction(&self) -> f32 {
                self.settings.occlusion.obstruction
            }

            pub fn set_obstruction(&mut self, obstruction: f32) -> Result<(), AudioError> {
                let next = AudioOcclusion {
                    obstruction,
                    ..self.settings.occlusion
                };
                next.validate()?;
                self.settings.occlusion = next;
                Ok(())
            }
        }
    )*};
}

source_calls!(AudioSource2D AudioSource3D);

fn in_range(valid: bool, name: &'static str, reason: &'static str) -> Result<(), AudioError> {
    valid.then_some(()).ok_or(AudioError::InvalidParameter { name, reason })
}

#[cfg(test)]
#[path = "tests/components/mod.rs"]
pub(crate) mod tests;
