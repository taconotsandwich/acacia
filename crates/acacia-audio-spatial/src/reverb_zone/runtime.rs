use super::{MAX_REVERB_BUSES, MAX_REVERB_ZONES, ReverbZone, invalid};
use crate::{ListenerSet, MAX_LISTENERS};
use acacia_audio_core::{AudioError, BusId};

#[derive(Debug, Clone)]
pub struct PreparedReverbZones {
    pub(crate) zones: Vec<ReverbZone>,
    pub(crate) buses: [Option<BusId>; MAX_REVERB_BUSES],
    pub(crate) fades: [f32; MAX_REVERB_BUSES],
}

impl Default for PreparedReverbZones {
    fn default() -> Self {
        Self {
            zones: Vec::new(),
            buses: [None; MAX_REVERB_BUSES],
            fades: [0.0; MAX_REVERB_BUSES],
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ZoneMix {
    pub buses: [Option<BusId>; MAX_REVERB_BUSES],
    pub levels: [[f32; MAX_REVERB_BUSES]; MAX_LISTENERS],
    pub fades: [f32; MAX_REVERB_BUSES],
}

impl PreparedReverbZones {}

pub trait PreparedReverbZonesInternal: Sized {
    fn recorded(&self) -> super::RecordedReverbZones<&[ReverbZone]>;
    fn prepare(
        zones: impl Iterator<Item = ReverbZone>,
        previous: &Self,
    ) -> Result<Self, AudioError>;

    fn clear(&mut self);

    fn mix(&self, listeners: &ListenerSet) -> ZoneMix;
}

impl PreparedReverbZonesInternal for PreparedReverbZones {
    fn recorded(&self) -> super::RecordedReverbZones<&[ReverbZone]> {
        super::RecordedReverbZones {
            zones: &self.zones,
            buses: self.buses,
            fades: self.fades,
        }
    }
    fn prepare(
        zones: impl Iterator<Item = ReverbZone>,
        previous: &Self,
    ) -> Result<Self, AudioError> {
        let mut zones: Vec<_> = zones.collect();
        if zones.len() > MAX_REVERB_ZONES {
            return Err(invalid("at most 64 reverb zones are supported"));
        }
        for zone in &zones {
            zone.validate()?;
        }
        zones.sort_by_key(|zone| std::cmp::Reverse(zone.priority));
        let mut buses = previous.buses;
        for zone in &zones {
            if buses.contains(&Some(zone.bus)) {
                continue;
            }
            let slot = buses
                .iter()
                .position(Option::is_none)
                .or_else(|| {
                    buses
                        .iter()
                        .position(|bus| !zones.iter().any(|zone| Some(zone.bus) == *bus))
                })
                .ok_or_else(|| {
                    invalid("reverb zones support at most eight distinct return buses")
                })?;
            buses[slot] = Some(zone.bus);
        }
        let fades = std::array::from_fn(|slot| {
            zones
                .iter()
                .filter(|zone| Some(zone.bus) == buses[slot])
                .map(|zone| zone.fade_seconds)
                .reduce(f32::max)
                .unwrap_or(previous.fades[slot])
        });
        Ok(Self {
            zones,
            buses,
            fades,
        })
    }

    fn clear(&mut self) {
        self.zones.clear();
        self.buses.fill(None);
        self.fades.fill(0.0);
    }

    fn mix(&self, listeners: &ListenerSet) -> ZoneMix {
        let mut mix = ZoneMix {
            buses: self.buses,
            fades: self.fades,
            ..Default::default()
        };
        for (listener, value) in listeners.iter().filter(|(_, value)| value.enabled) {
            let mut weights = [0.0; MAX_REVERB_ZONES];
            for (weight, zone) in weights.iter_mut().zip(&self.zones) {
                *weight = zone.weight(value.state.position, listener);
            }
            let mut levels = [0.0f64; MAX_REVERB_BUSES];
            let mut remaining = 1.0;
            let mut first = 0;
            while first < self.zones.len() && remaining > 0.0 {
                let priority = self.zones[first].priority;
                let mut end = first + 1;
                while end < self.zones.len() && self.zones[end].priority == priority {
                    end += 1;
                }
                let coverage: f64 = weights[first..end].iter().sum();
                let scale = remaining / coverage.max(1.0);
                for (zone, weight) in self.zones[first..end].iter().zip(&weights[first..end]) {
                    let slot = self
                        .buses
                        .iter()
                        .position(|bus| *bus == Some(zone.bus))
                        .expect("prepared return bus");
                    levels[slot] += weight * scale * f64::from(zone.level);
                }
                remaining *= 1.0 - coverage.min(1.0);
                first = end;
            }
            mix.levels[listener] = levels.map(|level| level.min(f64::from(f32::MAX)) as f32);
        }
        mix
    }
}
