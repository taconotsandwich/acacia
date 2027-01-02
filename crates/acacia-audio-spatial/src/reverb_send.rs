use acacia_audio_core::AudioError;
use acacia_core::{SettingOverride, SettingRange};
use acacia_derive::ZoneOverride;
use acacia_ecs::Resource;
use acacia_zone::ZoneType;

/// Maximum distinct reverb buses mixed concurrently across active audio send zones.
pub const MAX_REVERB_BUSES: usize = 8;

/// Bitmask covering all [`crate::MAX_LISTENERS`] listener slots (`0..8`).
pub const MAX_LISTENER_MASK: u32 = (1 << crate::MAX_LISTENERS) - 1;

/// Zone override describing a normalized audio reverb send contribution.
#[derive(Debug, Clone, PartialEq, ZoneOverride)]
#[zone_override(type_name = "acacia.audio.ReverbSend", resolve_mode = Normalized)]
#[non_exhaustive]
pub struct AudioReverbSend {
    #[zone_field(blend = Step, name_scope = "audio.bus")]
    pub bus: SettingOverride<String>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: None })]
    pub level: SettingOverride<f32>,
    #[zone_field(blend = Step, range = SettingRange { min: Some(0.0), max: Some(255.0) })]
    pub listener_mask: SettingOverride<u32>,
    #[zone_field(blend = Lerp, units = "seconds", range = SettingRange { min: Some(0.0), max: Some(60.0) })]
    pub fade_seconds: SettingOverride<f32>,
}

impl AudioReverbSend {
    /// Replaces [`Self::bus`].
    pub fn with_bus(mut self, bus: SettingOverride<String>) -> Self {
        self.bus = bus;
        self
    }

    /// Replaces [`Self::level`].
    pub fn with_level(mut self, level: SettingOverride<f32>) -> Self {
        self.level = level;
        self
    }

    /// Replaces [`Self::listener_mask`].
    pub fn with_listener_mask(mut self, listener_mask: SettingOverride<u32>) -> Self {
        self.listener_mask = listener_mask;
        self
    }

    /// Replaces [`Self::fade_seconds`].
    pub fn with_fade_seconds(mut self, fade_seconds: SettingOverride<f32>) -> Self {
        self.fade_seconds = fade_seconds;
        self
    }
}

impl Default for AudioReverbSend {
    fn default() -> Self {
        Self {
            bus: SettingOverride::inherit(String::new()),
            level: SettingOverride::inherit(1.0),
            listener_mask: SettingOverride::inherit(MAX_LISTENER_MASK),
            fade_seconds: SettingOverride::inherit(0.05),
        }
    }
}

pub(crate) fn invalid_send(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "audio reverb send",
        reason,
    }
}

impl AudioReverbSend {
    /// Validate numeric send parameters without checking bus name presence.
    pub(crate) fn validate_numeric(&self) -> Result<(), AudioError> {
        if !self.level.value.is_finite() || self.level.value < 0.0 {
            return Err(invalid_send("level must be finite and non-negative"));
        }
        if self.listener_mask.value > MAX_LISTENER_MASK {
            return Err(invalid_send(
                "listener_mask cannot reference bits beyond 8 listener slots",
            ));
        }
        if !self.fade_seconds.value.is_finite() || !(0.0..=60.0).contains(&self.fade_seconds.value) {
            return Err(invalid_send("fade_seconds must be finite and in 0..=60"));
        }
        Ok(())
    }

    /// Validate all fields required when publishing an enabled send for playback.
    pub(crate) fn validate_for_playback(&self) -> Result<(), AudioError> {
        if self.bus.value.trim().is_empty() {
            return Err(invalid_send("enabled audio reverb send requires a non-empty bus name"));
        }
        self.validate_numeric()
    }
}

/// Cached typed binding for audio zone overrides registered on a world.
#[derive(Clone)]
pub struct AudioZoneBindings {
    pub reverb_send: ZoneType<AudioReverbSend>,
}

impl Resource for AudioZoneBindings {}
