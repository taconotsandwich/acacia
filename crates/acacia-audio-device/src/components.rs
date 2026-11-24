use acacia_audio_core::{AudioClip, BusId, VoiceId};
use acacia_audio_spatial::SpatialParams;
use acacia_audio_spatial::spatial::attenuation::AttenuationModel;
use acacia_core::AssetId;
use acacia_loader::Handle;
use glam::Vec3;

#[derive(Debug, Clone)]
pub struct AudioSourceSettings {
    pub listeners: acacia_audio_spatial::spatial::listeners::ListenerSelection,
    pub sound_id: Option<AssetId>,
    pub sound: Option<Handle<AudioClip>>,
    pub instances: Vec<VoiceId>,
    pub bus: BusId,
    pub volume: f32,
    pub playback_rate: f32,
    /// Initial processing settings for new voices. Live voices keep their
    /// own tempo, transposition and prepared quality.
    pub time_stretch: acacia_audio_mixer::voice::time_stretch::TimeStretchOptions,
    pub pan: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub attenuation_model: AttenuationModel,
    pub cone: Option<acacia_audio_spatial::spatial::cone::DirectionalCone>,
    pub occlusion: acacia_audio_spatial::spatial::occlusion::OcclusionParams,
    pub loop_enabled: bool,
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
            bus: BusId(0),
            volume: 1.0,
            playback_rate: 1.0,
            time_stretch: Default::default(),
            pan: 0.0,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: AttenuationModel::InverseSquared,
            cone: None,
            occlusion: Default::default(),
            loop_enabled: false,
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
    pub settings: AudioSourceSettings,
}

impl std::ops::Deref for AudioSource3D {
    type Target = AudioSourceSettings;

    fn deref(&self) -> &Self::Target {
        &self.settings
    }
}

impl std::ops::DerefMut for AudioSource3D {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.settings
    }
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
    pub settings: AudioSourceSettings,
}

impl std::ops::Deref for AudioSource2D {
    type Target = AudioSourceSettings;

    fn deref(&self) -> &Self::Target {
        &self.settings
    }
}

impl std::ops::DerefMut for AudioSource2D {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.settings
    }
}

pub trait AudioSourceComponent: acacia_ecs::Component + Clone + Default {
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

/// The volume every voice a 3D listener hears is scaled by.
///
/// `acacia-node` is only in the graph on the dimension features, so the derive
/// that generates this component's registration is spelled on the same
/// condition as the module that registers it.
#[derive(Debug, Clone, acacia_ecs::Component)]
#[cfg_attr(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioListener3D",
        icon = acacia_node::EditorIcons::SPEAKER_WAVE,
        category = Audio,
        dimension = Requires3D
    )
)]
#[component(enableable)]
pub struct AudioListener3D {
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Index",
            group = crate::node_descriptors::listener::ListenerIndexKey
        )
    )]
    pub index: u8,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Weight",
            group = crate::node_descriptors::listener::ListenerGainKey
        )
    )]
    pub weight: f32,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Volume",
            group = crate::node_descriptors::listener::ListenerGainKey
        )
    )]
    pub volume: f32,
}

impl Default for AudioListener3D {
    fn default() -> Self {
        Self {
            index: 0,
            weight: 1.0,
            volume: 1.0,
        }
    }
}

/// The volume every voice a 2D listener hears is scaled by.
#[derive(Debug, Clone, acacia_ecs::Component)]
#[cfg_attr(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioListener2D",
        icon = acacia_node::EditorIcons::SPEAKER_WAVE,
        category = Audio,
        dimension = Requires2D
    )
)]
#[component(enableable)]
pub struct AudioListener2D {
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Index",
            group = crate::node_descriptors::listener::ListenerIndexKey
        )
    )]
    pub index: u8,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Weight",
            group = crate::node_descriptors::listener::ListenerGainKey
        )
    )]
    pub weight: f32,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Volume",
            group = crate::node_descriptors::listener::ListenerGainKey
        )
    )]
    pub volume: f32,
}

impl Default for AudioListener2D {
    fn default() -> Self {
        Self {
            index: 0,
            weight: 1.0,
            volume: 1.0,
        }
    }
}

#[cfg(test)]
#[path = "tests/components/mod.rs"]
pub(crate) mod tests;
