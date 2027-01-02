//! What a surface asks of the mixer for its sound.
//!
//! Held on the surface rather than on the session, for the reason the
//! generation and the last failure are: a source change replaces the session,
//! and a game that turned a surface down does not expect the next clip to come
//! back at full volume. It is also why these are readable on a surface that has
//! no session at all -- one still loading, or one whose source failed.
//!
//! Nothing here talks to the mixer. The session's audio route reads these on
//! its next tick and sends whatever the running voice does not already match,
//! which is what keeps one owner of each number.

#[cfg(feature = "audio")]
use acacia_audio::{AudioBusId, AudioPriority};

/// The sound settings for one video surface.
///
/// The bus and the priority exist only in a build with the `audio` feature,
/// the one that has a mixer to name them.
///
/// The defaults are what the routing hardcoded before this existed, so a
/// surface nobody configures sounds exactly as it did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoAudioSettings {
    volume: f32,
    muted: bool,
    enabled: bool,
    #[cfg(feature = "audio")]
    bus: AudioBusId,
    #[cfg(feature = "audio")]
    priority: AudioPriority,
}

impl Default for VideoAudioSettings {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
            enabled: true,
            #[cfg(feature = "audio")]
            bus: AudioBusId::MASTER,
            #[cfg(feature = "audio")]
            priority: AudioPriority::new(200),
        }
    }
}

impl VideoAudioSettings {
    /// Linear gain, one being the clip as it was authored.
    ///
    /// Not capped at one: boosting a quiet clip is a real ask, and the mixer is
    /// where clipping is decided. Negative and non-finite values are refused
    /// rather than passed on, the same way a negative rate is.
    pub fn volume(self) -> f32 {
        self.volume
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = if volume.is_finite() { volume.max(0.0) } else { 0.0 };
    }

    /// Whether the surface is silenced while still holding its voice.
    pub fn muted(self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    /// Whether the surface routes audio to the mixer at all.
    ///
    /// Distinct from [`Self::muted`], and the difference is what the video
    /// clock follows. A muted surface keeps its voice and stays locked to the
    /// mixer's sample cursor, so unmuting is silent-to-audible with the picture
    /// where it was. A disabled one has no voice to occupy a mixer slot, so the
    /// clock falls back to engine time -- which is also the audio-less case a
    /// silent clip and a build without the `audio` feature already take.
    pub fn enabled(self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// The mixer bus the voice plays on.
    #[cfg(feature = "audio")]
    pub fn bus(self) -> AudioBusId {
        self.bus
    }

    #[cfg(feature = "audio")]
    pub fn set_bus(&mut self, bus: AudioBusId) {
        self.bus = bus;
    }

    /// What the voice is worth when the mixer runs out of them.
    #[cfg(feature = "audio")]
    pub fn priority(self) -> AudioPriority {
        self.priority
    }

    #[cfg(feature = "audio")]
    pub fn set_priority(&mut self, priority: AudioPriority) {
        self.priority = priority;
    }

    /// The gain the mixer should be running this voice at, or `None` when the
    /// surface should hold no voice at all.
    ///
    /// Mute is a gain rather than an absence on purpose: a voice playing
    /// silently is still advancing the sample cursor the video clock follows.
    pub fn mixer_volume(self) -> Option<f32> {
        if !self.enabled {
            return None;
        }
        Some(if self.muted { 0.0 } else { self.volume })
    }
}

#[cfg(test)]
#[path = "tests/audio_settings/mod.rs"]
mod tests;
