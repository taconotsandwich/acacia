use crate::config::{AudioConfig, SendTap, SidechainConfig};
use crate::dsp::chain::MAX_EFFECTS;
use crate::{AudioError, BusId};

pub const MAX_BUSES: usize = 64;
pub const MAX_DYNAMIC_SENDS: usize = 32;
pub const MAX_CONFIG_SENDS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SidechainDuck {
    pub key_bus: BusId,
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
}

impl SidechainDuck {
    fn valid(self) -> bool {
        self.threshold_db.is_finite()
            && self.ratio.is_finite()
            && self.ratio >= 1.0
            && self.attack_ms.is_finite()
            && self.attack_ms >= 0.0
            && self.release_ms.is_finite()
            && self.release_ms >= 0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BusSend {
    pub source: u16,
    pub target: u16,
    pub level: f32,
    pub tap: SendTap,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BusRoute {
    pub id: BusId,
    pub parent: Option<u16>,
    pub vca: Option<u16>,
    pub sidechain: Option<SidechainDuck>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GraphLayout {
    pub routes: Box<[BusRoute]>,
    pub sends: Box<[Option<BusSend>]>,
    pub order: [u16; MAX_BUSES],
}

impl GraphLayout {
    pub fn from_config(config: &AudioConfig) -> Result<Self, AudioError> {
        if config.buses.len() >= MAX_BUSES
            || config.vcas.len() > MAX_BUSES
            || config.sends.len() > MAX_CONFIG_SENDS
        {
            return Err(invalid("graph exceeds bus, VCA or send capacity"));
        }
        let names: Vec<&str> = std::iter::once("Master")
            .chain(config.buses.iter().map(|b| b.name.as_str()))
            .collect();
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
            if vca.name.trim().is_empty() || config.vcas[..index].iter().any(|v| v.name == vca.name)
            {
                return Err(invalid("empty or duplicate VCA name"));
            }
            validate_gain(vca.volume_db)?;
        }
        validate_gain(config.master.volume_db)?;
        if config.master.effects.len() > MAX_EFFECTS {
            return Err(invalid("Master exceeds eight effect slots"));
        }
        let mut routes = vec![BusRoute {
            id: BusId(0),
            parent: None,
            vca: None,
            sidechain: None,
        }];
        let mut next_id = 1;
        for bus in &config.buses {
            validate_gain(bus.volume_db)?;
            if bus.effects.len() > MAX_EFFECTS {
                return Err(invalid("bus exceeds eight effect slots"));
            }
            while config.buses.iter().any(|b| b.id == Some(next_id)) {
                next_id += 1;
            }
            let id = bus.id.unwrap_or_else(|| {
                let id = next_id;
                next_id += 1;
                id
            });
            if routes.iter().any(|r| r.id == BusId(id)) {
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
            routes.push(BusRoute {
                id: BusId(id),
                parent: Some(parent),
                vca,
                sidechain: None,
            });
        }
        for (i, bus) in config.buses.iter().enumerate() {
            if let Some(SidechainConfig {
                key_bus,
                threshold_db,
                ratio,
                attack_ms,
                release_ms,
            }) = &bus.sidechain
            {
                let key = routes[resolve(key_bus)? as usize].id;
                let duck = SidechainDuck {
                    key_bus: key,
                    threshold_db: *threshold_db,
                    ratio: *ratio,
                    attack_ms: *attack_ms,
                    release_ms: *release_ms,
                };
                if !duck.valid() {
                    return Err(invalid("invalid sidechain parameters"));
                }
                routes[i + 1].sidechain = Some(duck);
            }
        }
        let mut sends = vec![None; config.sends.len() + MAX_DYNAMIC_SENDS];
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
        let mut layout = Self {
            routes: routes.into_boxed_slice(),
            sends: sends.into_boxed_slice(),
            order: [0; MAX_BUSES],
        };
        if !layout.reorder() {
            return Err(invalid("bus routing contains a cycle"));
        }
        Ok(layout)
    }

    pub fn index(&self, id: BusId) -> Option<usize> {
        self.routes.iter().position(|r| r.id == id)
    }

    pub(crate) fn restore_recorded(
        &mut self,
        sends: &[Option<BusSend>],
        sidechains: &[Option<SidechainDuck>],
    ) -> Result<(), AudioError> {
        if sends.len() != self.sends.len() || sidechains.len() != self.routes.len() {
            return Err(invalid("invalid recorded routing shape"));
        }
        for (index, send) in sends.iter().enumerate() {
            let Some(send) = send else { continue };
            if send.source as usize >= self.routes.len()
                || send.target as usize >= self.routes.len()
                || !send.level.is_finite()
                || send.level < 0.0
                || sends[..index].iter().flatten().any(|other| {
                    other.source == send.source
                        && other.target == send.target
                        && other.tap == send.tap
                })
            {
                return Err(invalid("invalid or duplicate recorded send"));
            }
        }
        if sidechains
            .iter()
            .flatten()
            .any(|duck| !duck.valid() || self.index(duck.key_bus).is_none())
        {
            return Err(invalid("invalid recorded sidechain"));
        }
        let mut restored = self.clone();
        restored.sends.copy_from_slice(sends);
        for (route, sidechain) in restored.routes.iter_mut().zip(sidechains) {
            route.sidechain = *sidechain;
        }
        if !restored.reorder() {
            return Err(invalid("recorded routing contains a cycle"));
        }
        *self = restored;
        Ok(())
    }

    // This runs on both sides of the queue. Every temporary is fixed on the stack.
    fn reorder(&mut self) -> bool {
        let mut edges = [0_u64; MAX_BUSES];
        for (i, route) in self.routes.iter().enumerate() {
            if let Some(parent) = route.parent {
                edges[i] |= 1_u64 << parent;
            }
            if let Some(duck) = route.sidechain {
                let Some(key) = self.index(duck.key_bus) else {
                    return false;
                };
                edges[key] |= 1_u64 << i;
            }
        }
        for send in self.sends.iter().flatten() {
            if send.level > 0.0 {
                edges[send.source as usize] |= 1_u64 << send.target;
            }
        }
        let mut indegree = [0_u16; MAX_BUSES];
        for edge in &edges[..self.routes.len()] {
            for (i, degree) in indegree[..self.routes.len()].iter_mut().enumerate() {
                *degree += u16::from(edge & (1_u64 << i) != 0);
            }
        }
        let mut visited = 0_u64;
        let mut order = [0_u16; MAX_BUSES];
        for slot in &mut order[..self.routes.len()] {
            let Some(index) =
                (0..self.routes.len()).find(|i| visited & (1_u64 << i) == 0 && indegree[*i] == 0)
            else {
                return false;
            };
            *slot = index as u16;
            visited |= 1_u64 << index;
            for (i, degree) in indegree[..self.routes.len()].iter_mut().enumerate() {
                if edges[index] & (1_u64 << i) != 0 {
                    *degree -= 1;
                }
            }
        }
        self.order = order;
        true
    }

    pub(crate) fn send_index(&self, source: BusId, target: BusId, tap: SendTap) -> Option<usize> {
        let source = self.index(source)? as u16;
        let target = self.index(target)? as u16;
        self.sends.iter().position(|send| {
            send.is_some_and(|send| {
                send.source == source && send.target == target && send.tap == tap
            })
        })
    }

    pub fn set_send(&mut self, source: BusId, target: BusId, level: f32, tap: SendTap) -> bool {
        if !level.is_finite() || level < 0.0 {
            return false;
        }
        let (Some(source), Some(target)) = (self.index(source), self.index(target)) else {
            return false;
        };
        if source == target || source == 0 {
            return false;
        }
        let existing = self.sends.iter().position(|s| {
            s.is_some_and(|s| {
                s.source as usize == source && s.target as usize == target && s.tap == tap
            })
        });
        if level == 0.0 && existing.is_none() {
            return true;
        }
        let Some(index) = existing.or_else(|| self.sends.iter().position(Option::is_none)) else {
            return false;
        };
        let old = self.sends[index];
        self.sends[index] = (level > 0.0).then_some(BusSend {
            source: source as u16,
            target: target as u16,
            level,
            tap,
        });
        if self.reorder() {
            true
        } else {
            self.sends[index] = old;
            false
        }
    }

    pub fn set_sidechain(&mut self, bus: BusId, duck: Option<SidechainDuck>) -> bool {
        let Some(index) = self.index(bus) else {
            return false;
        };
        if duck.is_some_and(|duck| !duck.valid() || self.index(duck.key_bus).is_none()) {
            return false;
        }
        let old = self.routes[index].sidechain;
        self.routes[index].sidechain = duck;
        if self.reorder() {
            true
        } else {
            self.routes[index].sidechain = old;
            false
        }
    }
}

fn invalid(message: &str) -> AudioError {
    AudioError::InvalidBus(message.into())
}

fn validate_gain(db: f32) -> Result<(), AudioError> {
    if db.is_finite() && crate::config::db_to_linear(db).is_finite() {
        Ok(())
    } else {
        Err(invalid("bus and VCA gains must be finite"))
    }
}
