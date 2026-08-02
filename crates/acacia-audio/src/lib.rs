pub mod clip;
pub mod clock;
pub mod command;
pub mod components;
pub mod config;
pub mod error;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod mixer;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod node_descriptors;
pub mod output;
pub mod plugin;
pub mod spatial;
pub mod state;
pub mod stream;
pub mod voice;

use serde::{Deserialize, Serialize};
use std::fmt;

#[cfg(test)]
mod test_allocation;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VoiceId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BusId(pub u32);

impl fmt::Display for VoiceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VoiceId({})", self.0)
    }
}

impl fmt::Display for BusId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BusId({})", self.0)
    }
}

pub use clip::{AudioClip, AudioClipData, AudioClipLoadType, AudioCodec};
pub use clock::DspClock;
pub use command::{AudioCommand, SpatialParams};
pub use components::{
    AudioListener2D, AudioListener3D, AudioSource2D, AudioSource3D, AudioSourceComponent,
    AudioSourceSettings,
};
pub use config::{AudioConfig, BusConfig};
pub use error::AudioError;
pub use mixer::{ActiveVoice, AudioMixerState, Bus};
#[cfg(feature = "dimension-2d")]
pub use node_descriptors::{
    register_audio_listener2d_descriptor, register_audio_source2d_descriptor,
};
#[cfg(feature = "dimension-3d")]
pub use node_descriptors::{
    register_audio_listener3d_descriptor, register_audio_source3d_descriptor,
};
pub use output::{audio_has_error, AudioOutputStream};
pub use plugin::{refresh_audio_mixer_state, stop_active_audio_voices, AudioPlugin};
pub use spatial::{
    attenuation::AttenuationModel,
    doppler::doppler_pitch,
    panning::{compute_pan_angle, constant_power_pan},
    ListenerState,
};
pub use state::{AudioClock, AudioSourceDomain, AudioSourceKey, AudioState};
pub use stream::decoder::AudioDecoder;
pub use voice::{
    fade::FadeState,
    pool::VoicePool,
    scoring::{compute_voice_score, VirtualVoice},
    source::{VoiceSource, VoiceState},
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn voice_id_copy_and_eq() {
        let a = VoiceId(42);
        let b = a;
        assert_eq!(a, b);
    }

    #[test]
    fn bus_id_copy_and_eq() {
        let a = BusId(1);
        let b = a;
        assert_eq!(a, b);
    }

    #[test]
    fn voice_id_hash_map_lookup() {
        let mut map = HashMap::new();
        map.insert(VoiceId(1), "first");
        map.insert(VoiceId(2), "second");
        assert_eq!(map.get(&VoiceId(1)), Some(&"first"));
        assert_eq!(map.get(&VoiceId(99)), None);
    }

    #[test]
    fn bus_id_hash_map_lookup() {
        let mut map = HashMap::new();
        map.insert(BusId(0), "master");
        map.insert(BusId(1), "sfx");
        assert_eq!(map.get(&BusId(0)), Some(&"master"));
        assert_eq!(map.get(&BusId(3)), None);
    }

    #[test]
    fn audio_error_display_variants() {
        let e = AudioError::UnsupportedFormat("mp3".into());
        assert!(e.to_string().contains("mp3"));

        let e = AudioError::Decode("bad frame".into());
        assert!(e.to_string().contains("bad frame"));

        let e = AudioError::SeekOutOfRange {
            requested: 100,
            total: 50,
        };
        assert!(e.to_string().contains("100"));
        assert!(e.to_string().contains("50"));

        let e = AudioError::NoVoiceSlot;
        assert!(e.to_string().contains("no voice slot"));

        let e = AudioError::InvalidBus("nonexistent".into());
        assert!(e.to_string().contains("nonexistent"));
    }

    #[test]
    fn voice_id_display() {
        assert_eq!(VoiceId(7).to_string(), "VoiceId(7)");
    }
}
