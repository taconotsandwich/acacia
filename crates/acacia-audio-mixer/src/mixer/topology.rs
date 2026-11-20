use std::ops::DerefMut;

use crate::config::SendTap;

use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, BusId};

pub mod config;
pub mod preset;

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
pub struct BusRoute {
    pub id: BusId,
    pub parent: Option<u16>,
    pub vca: Option<u16>,
    pub sidechain: Option<SidechainDuck>,
}

#[derive(Debug, PartialEq)]
pub struct GraphLayout<R = DspBuffer<BusRoute>, S = DspBuffer<Option<BusSend>>> {
    #[cfg(feature = "test-support")]
    pub routes: R,
    #[cfg(not(feature = "test-support"))]
    pub(crate) routes: R,
    #[cfg(feature = "test-support")]
    pub sends: S,
    #[cfg(not(feature = "test-support"))]
    pub(crate) sends: S,
    #[cfg(feature = "test-support")]
    pub order: [u16; MAX_BUSES],
    #[cfg(not(feature = "test-support"))]
    pub(crate) order: [u16; MAX_BUSES],
}

impl<R, S> GraphLayout<R, S>
where
    R: DerefMut<Target = [BusRoute]>,
    S: DerefMut<Target = [Option<BusSend>]>,
{
    pub fn index(&self, id: BusId) -> Option<usize> {
        self.routes.iter().position(|r| r.id == id)
    }
    test_access! {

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
            let mut routes = [BusRoute {
                id: BusId(0),
                parent: None,
                vca: None,
                sidechain: None,
            }; MAX_BUSES];
            let mut candidate_sends = [None; MAX_CONFIG_SENDS + MAX_DYNAMIC_SENDS];
            let mut restored = GraphLayout {
                routes: &mut routes[..self.routes.len()],
                sends: &mut candidate_sends[..self.sends.len()],
                order: self.order,
            };
            restored.routes.copy_from_slice(&self.routes);
            restored.sends.copy_from_slice(sends);
            for (route, sidechain) in restored.routes.iter_mut().zip(sidechains) {
                route.sidechain = *sidechain;
            }
            if !restored.reorder() {
                return Err(invalid("recorded routing contains a cycle"));
            }
            self.routes.copy_from_slice(restored.routes);
            self.sends.copy_from_slice(restored.sends);
            self.order = restored.order;
            Ok(())
        }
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
test_access! {

fn invalid(message: &str) -> AudioError {
    AudioError::InvalidBus(message.into())
}
}

fn validate_gain(db: f32) -> Result<(), AudioError> {
    if db.is_finite() && crate::config::db_to_linear(db).is_finite() {
        Ok(())
    } else {
        Err(invalid("bus and VCA gains must be finite"))
    }
}

pub trait GraphRoutingInternal {
    fn routes(&self) -> &[BusRoute];
    fn sends(&self) -> &[Option<BusSend>];
    fn copy(&self, memory: &acacia_audio_core::AudioMemory) -> Result<GraphLayout, AudioError>;
    fn send_index(&self, source: BusId, target: BusId, tap: SendTap) -> Option<usize>;
}
impl<R, S> GraphRoutingInternal for GraphLayout<R, S>
where
    R: DerefMut<Target = [BusRoute]>,
    S: DerefMut<Target = [Option<BusSend>]>,
{
    fn routes(&self) -> &[BusRoute] {
        &self.routes
    }
    fn sends(&self) -> &[Option<BusSend>] {
        &self.sends
    }

    fn copy(&self, memory: &acacia_audio_core::AudioMemory) -> Result<GraphLayout, AudioError> {
        Ok(GraphLayout {
            routes: DspBuffer::copy_from(&self.routes, memory)?,
            sends: DspBuffer::copy_from(&self.sends, memory)?,
            order: self.order,
        })
    }

    fn send_index(&self, source: BusId, target: BusId, tap: SendTap) -> Option<usize> {
        let source = self.index(source)? as u16;
        let target = self.index(target)? as u16;
        self.sends.iter().position(|send| {
            send.is_some_and(|send| {
                send.source == source && send.target == target && send.tap == tap
            })
        })
    }
}
