use super::*;
use acacia_audio_core::engine::RawId as _;

use crate::config::{AudioMixerSettings, AudioSidechainConfig};

use acacia_audio_effects::MAX_EFFECTS;

impl GraphLayout {}

pub trait GraphLayoutInternal: Sized {
    fn from_config(config: &AudioMixerSettings, memory: &acacia_audio_core::AudioMemory) -> Result<Self, AudioError>;

    fn with_config<T>(
        config: &AudioMixerSettings,
        inspect: impl FnOnce(GraphLayout<&mut [BusRoute], &mut [Option<BusSend>]>) -> Result<T, AudioError>,
    ) -> Result<T, AudioError>;
}

impl GraphLayoutInternal for GraphLayout {
    fn from_config(config: &AudioMixerSettings, memory: &acacia_audio_core::AudioMemory) -> Result<Self, AudioError> {
        Self::with_config(config, |layout| layout.copy(memory))
    }

    fn with_config<T>(
        config: &AudioMixerSettings,
        inspect: impl FnOnce(GraphLayout<&mut [BusRoute], &mut [Option<BusSend>]>) -> Result<T, AudioError>,
    ) -> Result<T, AudioError> {
        if config.buses.len() >= MAX_BUSES || config.vcas.len() > MAX_BUSES || config.sends.len() > MAX_CONFIG_SENDS {
            return Err(invalid("graph exceeds bus, VCA or send capacity"));
        }
        let mut names = [""; MAX_BUSES];
        names[0] = "Master";
        for (index, bus) in config.buses.iter().enumerate() {
            names[index + 1] = &bus.name;
        }
        let names = &names[..config.buses.len() + 1];
        for (index, name) in names.iter().enumerate() {
            if name.trim().is_empty() || names[..index].contains(name) {
                return Err(invalid("empty or duplicate bus path"));
            }
        }
        let resolve = |name: &str| {
            names
                .iter()
                .position(|n| *n == name)
                .map(|i| i as u16)
                .ok_or_else(|| invalid(&format!("unknown bus path '{name}'")))
        };
        for (index, vca) in config.vcas.iter().enumerate() {
            if vca.name.trim().is_empty() || config.vcas[..index].iter().any(|v| v.name == vca.name) {
                return Err(invalid("empty or duplicate VCA name"));
            }
            validate_gain(vca.volume_db)?;
        }
        validate_gain(config.master.volume_db)?;
        if config.master.effects.len() > MAX_EFFECTS {
            return Err(invalid("Master exceeds eight effect slots"));
        }
        let mut routes = [BusRoute {
            id: AudioBusId::MASTER,
            parent: None,
            vca: None,
            sidechain: None,
        }; MAX_BUSES];
        let mut next_id = 1;
        for (index, bus) in config.buses.iter().enumerate() {
            validate_gain(bus.volume_db)?;
            if bus.effects.len() > MAX_EFFECTS {
                return Err(invalid("bus exceeds eight effect slots"));
            }
            while config.buses.iter().any(|b| b.id == Some(next_id))
                || config.retired_buses.iter().any(|b| b.id == next_id)
            {
                next_id += 1;
            }
            let id = bus.id.unwrap_or_else(|| {
                let id = next_id;
                next_id += 1;
                id
            });
            if routes[..index + 1].iter().any(|r| r.id == AudioBusId::from_raw(id)) {
                return Err(invalid("duplicate bus id"));
            }
            let inferred = bus.name.rsplit_once('/').map(|(parent, _)| parent);
            let parent = resolve(bus.parent.as_deref().or(inferred).unwrap_or("Master"))?;
            let vca = bus
                .vca
                .as_ref()
                .map(|name| {
                    config
                        .vcas
                        .iter()
                        .position(|v| &v.name == name)
                        .map(|i| i as u16)
                        .ok_or_else(|| invalid(&format!("unknown VCA '{name}'")))
                })
                .transpose()?;
            routes[index + 1] = BusRoute {
                id: AudioBusId::from_raw(id),
                parent: Some(parent),
                vca,
                sidechain: None,
            };
        }
        for (i, bus) in config.buses.iter().enumerate() {
            if let Some(AudioSidechainConfig {
                key_bus,
                threshold_db,
                ratio,
                attack_seconds,
                release_seconds,
            }) = &bus.sidechain
            {
                let key = routes[resolve(key_bus)? as usize].id;
                let duck = SidechainDuck {
                    key_bus: key,
                    threshold_db: *threshold_db,
                    ratio: *ratio,
                    attack_ms: *attack_seconds * 1000.0,
                    release_ms: *release_seconds * 1000.0,
                };
                if !duck.valid() {
                    return Err(invalid("invalid sidechain parameters"));
                }
                routes[i + 1].sidechain = Some(duck);
            }
        }
        let mut sends = [None; MAX_CONFIG_SENDS + MAX_DYNAMIC_SENDS];
        for (i, send) in config.sends.iter().enumerate() {
            if !send.level.is_finite() || send.level < 0.0 {
                return Err(invalid("invalid send level"));
            }
            let source = resolve(&send.source)?;
            let target = resolve(&send.target)?;
            if sends[..i]
                .iter()
                .flatten()
                .any(|s: &BusSend| s.source == source && s.target == target && s.tap == send.tap)
            {
                return Err(invalid("duplicate send"));
            }
            sends[i] = Some(BusSend {
                source,
                target,
                level: send.level,
                tap: send.tap,
            });
        }
        let mut layout = GraphLayout {
            routes: &mut routes[..config.buses.len() + 1],
            sends: &mut sends[..config.sends.len() + MAX_DYNAMIC_SENDS],
            order: [0; MAX_BUSES],
        };
        if !layout.reorder() {
            return Err(invalid("bus routing contains a cycle"));
        }
        for effect in config
            .master
            .effects
            .iter()
            .chain(config.buses.iter().flat_map(|bus| &bus.effects))
        {
            if let Some(key) = effect.sidechain()
                && layout.index(key).is_none()
            {
                return Err(invalid("effect sidechain refers to an unknown bus"));
            }
        }
        inspect(layout)
    }
}
