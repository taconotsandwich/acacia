use acacia_audio_core::AudioError;
use acacia_derive::ZoneOverride;
use acacia_ecs::{Resource, World};
use acacia_zone::{ZoneError, ZoneOverrideRegistry, ZoneRange, ZoneType, ZoneValue, Zones};

/// Maximum distinct reverb buses mixed concurrently across active audio send zones.
pub const MAX_REVERB_BUSES: usize = 8;

/// Bitmask covering all [`crate::MAX_LISTENERS`] listener slots (`0..8`).
pub const MAX_LISTENER_MASK: u32 = (1 << crate::MAX_LISTENERS) - 1;

/// Zone override describing a normalized audio reverb send contribution.
#[derive(Debug, Clone, PartialEq, ZoneOverride)]
#[zone_override(type_name = "acacia.audio.ReverbSend", resolve_mode = Normalized)]
pub struct AudioReverbSend {
    #[zone_field(blend = Step, name_scope = "audio.bus")]
    pub bus: ZoneValue<String>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: None })]
    pub level: ZoneValue<f32>,
    #[zone_field(blend = Step, range = ZoneRange { min: Some(0.0), max: Some(255.0) })]
    pub listener_mask: ZoneValue<u32>,
    #[zone_field(blend = Lerp, units = "seconds", range = ZoneRange { min: Some(0.0), max: Some(60.0) })]
    pub fade_seconds: ZoneValue<f32>,
}

impl Default for AudioReverbSend {
    fn default() -> Self {
        Self {
            bus: ZoneValue::inherit(String::new()),
            level: ZoneValue::inherit(1.0),
            listener_mask: ZoneValue::inherit(MAX_LISTENER_MASK),
            fade_seconds: ZoneValue::inherit(0.05),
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

/// Cached typed binding for audio zone overrides registered on a [`World`].
#[derive(Clone)]
pub struct AudioZoneBindings {
    pub reverb_send: ZoneType<AudioReverbSend>,
}

impl Resource for AudioZoneBindings {}

/// Registers `acacia-audio-spatial` zone override schemas into a zone registry.
pub struct ZoneOverrides;

impl ZoneOverrides {
    /// Ensure zone resources are installed and register audio zone override schemas on `world`.
    pub fn register(world: &mut World) {
        Zones::install(world);
        let binding = {
            let registry = world.resource::<ZoneOverrideRegistry>();
            Self::register_to(&registry).expect("acacia-audio-spatial zone schema")
        };
        world.insert_resource(AudioZoneBindings { reverb_send: binding });
    }

    /// Register audio zone override schemas directly on `registry`, returning the typed binding.
    pub fn register_to(registry: &ZoneOverrideRegistry) -> Result<ZoneType<AudioReverbSend>, ZoneError> {
        let batch = registry.begin_registration("acacia-audio-spatial")?;
        let binding = batch.register::<AudioReverbSend>()?;
        batch.commit()?;
        Ok(binding)
    }
}
