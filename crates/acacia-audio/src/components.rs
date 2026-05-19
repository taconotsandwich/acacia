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
pub struct AudioComponent {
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

impl Default for AudioComponent {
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

impl AudioComponent {
    pub fn spatial_params_at(&self, position: Vec3) -> SpatialParams {
        SpatialParams {
            position,
            velocity: Vec3::ZERO,
            min_distance: self.min_distance,
            max_distance: self.max_distance,
            attenuation_model: self.attenuation_model.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioListener {
    pub volume: f32,
}

impl Default for AudioListener {
    fn default() -> Self {
        Self { volume: 1.0 }
    }
}

impl acacia_ecs::Component for AudioComponent {
    fn name() -> &'static str {
        "AudioComponent"
    }
}

impl acacia_ecs::Component for AudioListener {
    fn name() -> &'static str {
        "AudioListener"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::Component;

    #[test]
    fn component_default_has_no_instances() {
        let e = AudioComponent::default();
        assert!(e.instances.is_empty());
    }

    #[test]
    fn component_default_has_playback_properties() {
        let e = AudioComponent::default();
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
        let e = AudioComponent {
            min_distance: 2.0,
            max_distance: 30.0,
            attenuation_model: AttenuationModel::Logarithmic,
            ..Default::default()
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
    fn listener_default_volume_is_one() {
        let r = AudioListener::default();
        assert_eq!(r.volume, 1.0);
    }

    #[test]
    fn component_clone() {
        let mut e = AudioComponent::default();
        e.instances.push(VoiceId(1));
        e.instances.push(VoiceId(2));
        let e2 = e.clone();
        assert_eq!(e2.instances.len(), 2);
    }

    #[test]
    fn audio_component_name() {
        assert_eq!(AudioComponent::name(), "AudioComponent");
    }

    #[test]
    fn audio_listener_name() {
        assert_eq!(AudioListener::name(), "AudioListener");
    }
}
