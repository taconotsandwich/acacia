use super::AudioState;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_spatial::PreparedReverbZonesInternal;
use acacia_audio_spatial::reverb_zone::{PreparedReverbZones, invalid};
use acacia_audio_spatial::{reverb_zone::ReverbZone, reverb_zone::ReverbZoneId};
use acacia_audio_voice::voice::source::VoiceState;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ZONE: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub(super) struct ReverbZoneRegistry {
    zones: Vec<(ReverbZoneId, ReverbZone)>,
    prepared: PreparedReverbZones,
}

impl ReverbZoneRegistry {
    pub(super) fn clear(&mut self) {
        self.zones.clear();
        self.prepared.clear();
    }
}

impl AudioState {
    pub fn add_reverb_zone(&mut self, zone: ReverbZone) -> Result<ReverbZoneId, AudioError> {
        let id = NEXT_ZONE
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                value.checked_add(1)
            })
            .map_err(|_| invalid("reverb zone identifiers are exhausted"))?;
        let id = ReverbZoneId(id);
        let mut zones = self.reverb_zones.zones.clone();
        zones.push((id, zone));
        self.publish_reverb_zones(zones)?;
        Ok(id)
    }

    pub fn reverb_zone(&self, id: ReverbZoneId) -> Result<ReverbZone, AudioError> {
        self.reverb_zones
            .zones
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, zone)| *zone)
            .ok_or_else(|| invalid("reverb zone is not active"))
    }

    pub fn reverb_zones(&self) -> impl ExactSizeIterator<Item = (ReverbZoneId, ReverbZone)> + '_ {
        self.reverb_zones.zones.iter().copied()
    }

    pub fn set_reverb_zone(
        &mut self,
        id: ReverbZoneId,
        zone: ReverbZone,
    ) -> Result<(), AudioError> {
        self.reverb_zone(id)?;
        let mut zones = self.reverb_zones.zones.clone();
        zones
            .iter_mut()
            .find(|(key, _)| *key == id)
            .expect("validated zone")
            .1 = zone;
        self.publish_reverb_zones(zones)
    }

    pub fn remove_reverb_zone(&mut self, id: ReverbZoneId) -> Result<(), AudioError> {
        self.reverb_zone(id)?;
        let mut zones = self.reverb_zones.zones.clone();
        zones.retain(|(key, _)| *key != id);
        self.publish_reverb_zones(zones)
    }

    fn publish_reverb_zones(
        &mut self,
        zones: Vec<(ReverbZoneId, ReverbZone)>,
    ) -> Result<(), AudioError> {
        acacia_audio_mixer::mixer::topology::GraphLayout::with_config(
            &self.runtime_config,
            |layout| {
                for (_, zone) in &zones {
                    if layout.index(zone.bus).is_none() {
                        return Err(AudioError::InvalidBus(zone.bus.0.to_string()));
                    }
                }
                Ok(())
            },
        )?;
        let prepared = PreparedReverbZones::prepare(
            zones.iter().map(|(_, zone)| *zone),
            &self.reverb_zones.prepared,
        )?;
        self.send_control(AudioCommand::SetReverbZones(Box::new(prepared.clone())))?;
        self.reverb_zones.zones = zones;
        self.reverb_zones.prepared = prepared;
        Ok(())
    }

    pub fn voice_reverb_level(&self, voice: VoiceId) -> Result<f32, AudioError> {
        if self.voice_state(voice) == VoiceState::Inactive {
            return Err(AudioError::NoVoiceSlot);
        }
        Ok(self.tracked(voice)?.reverb_level)
    }

    pub fn set_reverb_level(&mut self, voice: VoiceId, level: f32) -> Result<(), AudioError> {
        self.voice_reverb_level(voice)?;
        if !level.is_finite() || level < 0.0 {
            return Err(invalid("voice reverb level must be finite and nonnegative"));
        }
        self.send_control(AudioCommand::SetVoiceReverbLevel {
            voice_id: voice,
            level,
        })?;
        self.tracked_voices
            .get_mut(&voice)
            .expect("validated voice")
            .reverb_level = level;
        Ok(())
    }
}
