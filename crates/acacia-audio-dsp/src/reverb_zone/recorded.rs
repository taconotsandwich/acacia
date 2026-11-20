use super::{MAX_REVERB_BUSES, MAX_REVERB_ZONES, PreparedReverbZones, ReverbZone};
use acacia_audio_core::{AudioError, BusId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedReverbZones<Z = Vec<ReverbZone>> {
    pub zones: Z,
    pub buses: [Option<BusId>; MAX_REVERB_BUSES],
    pub fades: [f32; MAX_REVERB_BUSES],
}

pub trait RecordedReverbZonesInternal {
    fn validate(&self) -> Result<(), AudioError>;
    fn into_prepared(self) -> PreparedReverbZones;
}

impl RecordedReverbZonesInternal for RecordedReverbZones {
    fn validate(&self) -> Result<(), AudioError> {
        if self.zones.len() > MAX_REVERB_ZONES
            || self
                .zones
                .windows(2)
                .any(|pair| pair[0].priority < pair[1].priority)
            || self
                .fades
                .iter()
                .any(|fade| !fade.is_finite() || !(0.0..=60.0).contains(fade))
            || self
                .buses
                .iter()
                .enumerate()
                .any(|(index, bus)| bus.is_some() && self.buses[..index].contains(bus))
        {
            return Err(invalid("invalid recorded reverb zone routing"));
        }
        for zone in &self.zones {
            zone.validate()?;
            if !self.buses.contains(&Some(zone.bus)) {
                return Err(invalid("reverb zone has no recorded return slot"));
            }
        }
        Ok(())
    }

    fn into_prepared(self) -> PreparedReverbZones {
        PreparedReverbZones {
            zones: self.zones,
            buses: self.buses,
            fades: self.fades,
        }
    }
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "command replay",
        reason,
    }
}
