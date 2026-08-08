use std::sync::Arc;

use crate::command::SpatialParams;
use crate::spatial::attenuation::AttenuationModel;
use crate::{AudioClip, BusId, VoiceId};
use acacia_core::AssetId;
use acacia_loader::Handle;
use glam::Vec3;

/// Clip data and playback settings embedded in a component for play-on-start.
#[derive(Debug, Clone)]
pub struct PlayOnStartClip {
    pub clip_data: Arc<[f32]>,
    pub clip_sample_rate: u32,
    pub clip_channels: u16,
    pub volume: f32,
    pub pitch: f32,
    pub looping: bool,
    pub priority: u8,
    pub bus: BusId,
    pub spatial: Option<SpatialParams>,
}

#[derive(Debug, Clone)]
pub struct AudioSourceSettings {
    pub sound_id: Option<AssetId>,
    pub sound: Option<Handle<AudioClip>>,
    pub instances: Vec<VoiceId>,
    pub bus: BusId,
    pub volume: f32,
    pub pitch: f32,
    pub pan: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub attenuation_model: AttenuationModel,
    pub loop_enabled: bool,
    /// If true, automatically send a PlayVoice command when the component is
    /// first added to an entity (play-on-start behaviour).
    pub play_on_start: bool,
    /// Clip to play when `play_on_start` is true. If `None` and
    /// `play_on_start` is true, the system is a no-op for this component.
    pub play_on_start_clip: Option<PlayOnStartClip>,
}

impl Default for AudioSourceSettings {
    fn default() -> Self {
        Self {
            sound_id: None,
            sound: None,
            instances: Vec::new(),
            bus: BusId(0),
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: AttenuationModel::InverseSquared,
            loop_enabled: false,
            play_on_start: false,
            play_on_start_clip: None,
        }
    }
}

impl AudioSourceSettings {
    pub fn spatial_params_at(&self, position: Vec3) -> SpatialParams {
        self.spatial_params_at_with_velocity(position, Vec3::ZERO)
    }

    pub fn spatial_params_at_with_velocity(&self, position: Vec3, velocity: Vec3) -> SpatialParams {
        SpatialParams {
            position,
            velocity,
            min_distance: self.min_distance,
            max_distance: self.max_distance,
            attenuation_model: self.attenuation_model.clone(),
        }
    }
}

#[derive(Debug, Clone, Default)]
#[cfg_attr(
    feature = "dimension-3d",
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioSource3D",
        category = Audio,
        dimension = Requires3D
    )
)]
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

#[derive(Debug, Clone, Default)]
#[cfg_attr(
    feature = "dimension-2d",
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioSource2D",
        category = Audio,
        dimension = Requires2D
    )
)]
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
#[derive(Debug, Clone)]
#[cfg_attr(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioListener3D",
        category = Audio,
        dimension = Requires3D
    )
)]
pub struct AudioListener3D {
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Volume",
            group = crate::node_descriptors::listener::ListenerVolumeKey
        )
    )]
    pub volume: f32,
}

impl Default for AudioListener3D {
    fn default() -> Self {
        Self { volume: 1.0 }
    }
}

/// The volume every voice a 2D listener hears is scaled by.
#[derive(Debug, Clone)]
#[cfg_attr(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioListener2D",
        category = Audio,
        dimension = Requires2D
    )
)]
pub struct AudioListener2D {
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Volume",
            group = crate::node_descriptors::listener::ListenerVolumeKey
        )
    )]
    pub volume: f32,
}

impl Default for AudioListener2D {
    fn default() -> Self {
        Self { volume: 1.0 }
    }
}

impl acacia_ecs::Component for AudioSource3D {
    fn name() -> &'static str {
        "AudioSource3D"
    }
}

impl acacia_ecs::Component for AudioSource2D {
    fn name() -> &'static str {
        "AudioSource2D"
    }
}

impl acacia_ecs::Component for AudioListener3D {
    fn name() -> &'static str {
        "AudioListener3D"
    }
}

impl acacia_ecs::Component for AudioListener2D {
    fn name() -> &'static str {
        "AudioListener2D"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::Component;

    #[test]
    fn component_default_has_no_instances() {
        let e = AudioSource3D::default();
        assert!(e.instances.is_empty());
    }

    #[test]
    fn component_default_has_playback_properties() {
        let e = AudioSource3D::default();
        assert!(e.sound_id.is_none());
        assert!(e.sound.is_none());
        assert_eq!(e.bus, BusId(0));
        assert_eq!(e.volume, 1.0);
        assert_eq!(e.pitch, 1.0);
        assert_eq!(e.pan, 0.0);
        assert_eq!(e.min_distance, 1.0);
        assert_eq!(e.max_distance, 100.0);
        assert!(matches!(
            e.attenuation_model,
            AttenuationModel::InverseSquared
        ));
        assert!(!e.loop_enabled);
    }

    #[test]
    fn component_spatial_params_use_stored_properties() {
        let e = AudioSource3D {
            settings: AudioSourceSettings {
                min_distance: 2.0,
                max_distance: 30.0,
                attenuation_model: AttenuationModel::Logarithmic,
                ..AudioSourceSettings::default()
            },
        };
        let spatial = e.spatial_params_at(Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(spatial.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(spatial.min_distance, 2.0);
        assert_eq!(spatial.max_distance, 30.0);
        assert!(matches!(
            spatial.attenuation_model,
            AttenuationModel::Logarithmic
        ));
    }

    #[test]
    fn component_spatial_params_with_velocity_carries_velocity() {
        let e = AudioSource3D::default();
        let spatial =
            e.spatial_params_at_with_velocity(Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0));
        assert_eq!(spatial.position, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(spatial.velocity, Vec3::new(0.0, 2.0, 0.0));
    }

    #[test]
    fn listener_default_volume_is_one() {
        let r = AudioListener3D::default();
        assert_eq!(r.volume, 1.0);
    }

    #[test]
    fn component_clone() {
        let mut e = AudioSource3D::default();
        e.instances.push(VoiceId(1));
        e.instances.push(VoiceId(2));
        let e2 = e.clone();
        assert_eq!(e2.instances.len(), 2);
    }

    #[test]
    fn audio_source_3d_name() {
        assert_eq!(AudioSource3D::name(), "AudioSource3D");
    }

    #[test]
    fn audio_source_2d_name() {
        assert_eq!(AudioSource2D::name(), "AudioSource2D");
    }

    #[test]
    fn audio_listener_3d_name() {
        assert_eq!(AudioListener3D::name(), "AudioListener3D");
    }

    #[test]
    fn audio_listener_2d_name() {
        assert_eq!(AudioListener2D::name(), "AudioListener2D");
    }
}
