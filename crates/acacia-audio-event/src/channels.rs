//! Speaker layouts and channel matrices, which acacia-audio-core owns, and
//! the ambisonic soundfield renderer.

pub use acacia_audio_core::channels::{
    AmbisonicFormat, ChannelMixMatrix, MAX_AUDIO_CHANNELS, PreparedMixMatrix, Speaker,
    SpeakerLayout,
};

pub mod ambisonics {
    pub use acacia_audio_core::channels::AmbisonicFormat;
}
