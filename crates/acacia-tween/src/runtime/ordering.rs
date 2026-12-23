use acacia_core::ClockId;

use crate::{TweenClock, TweenError, TweenUpdatePhase, capacity::filled, id::SlotId};

#[derive(Clone, Copy)]
struct Link {
    previous: SlotId,
    next: SlotId,
    domain: usize,
}
impl Default for Link {
    fn default() -> Self {
        Self {
            previous: SlotId::INVALID,
            next: SlotId::INVALID,
            domain: 0,
        }
    }
}

pub(super) struct DomainOrder {
    links: Vec<Link>,
    heads: Vec<SlotId>,
    tails: Vec<SlotId>,
    custom: Vec<ClockId>,
}
impl DomainOrder {
    pub fn new(capacity: usize) -> Result<Self, TweenError> {
        Ok(Self {
            links: filled(capacity, Link::default())?,
            heads: vec![SlotId::INVALID; Self::COUNT],
            tails: vec![SlotId::INVALID; Self::COUNT],
            custom: Vec::new(),
        })
    }
    pub const COUNT: usize = 12;

    fn builtin_domain(clock: TweenClock, phase: TweenUpdatePhase) -> Option<usize> {
        let clock_slot = match clock {
            TweenClock::Clock(id) if id.is_game() => 0,
            TweenClock::Clock(id) if id.is_real() => 1,
            TweenClock::Manual => 2,
            TweenClock::Clock(_) => return None,
        };
        Some(phase as usize * 3 + clock_slot)
    }

    pub fn domain_if_present(&self, clock: TweenClock, phase: TweenUpdatePhase) -> Option<usize> {
        if let Some(builtin) = Self::builtin_domain(clock, phase) {
            return Some(builtin);
        }
        let TweenClock::Clock(id) = clock else {
            return None;
        };
        self.custom
            .iter()
            .position(|existing| *existing == id)
            .map(|idx| Self::COUNT + idx * 4 + phase as usize)
    }

    pub fn ensure_domain(&mut self, clock: TweenClock, phase: TweenUpdatePhase) -> usize {
        if let Some(existing) = self.domain_if_present(clock, phase) {
            return existing;
        }
        let TweenClock::Clock(id) = clock else {
            unreachable!("Manual always maps to built-in domain");
        };
        let idx = self.custom.len();
        self.custom.push(id);
        self.heads.resize(Self::COUNT + (idx + 1) * 4, SlotId::INVALID);
        self.tails.resize(Self::COUNT + (idx + 1) * 4, SlotId::INVALID);
        Self::COUNT + idx * 4 + phase as usize
    }

    pub fn custom_clocks(&self) -> &[ClockId] {
        &self.custom
    }

    pub fn insert(&mut self, id: SlotId, clock: TweenClock, phase: TweenUpdatePhase) {
        let domain = self.ensure_domain(clock, phase);
        let previous = self.tails[domain];
        self.links[id.index as usize] = Link {
            previous,
            next: SlotId::INVALID,
            domain,
        };
        if previous == SlotId::INVALID {
            self.heads[domain] = id;
        } else {
            self.links[previous.index as usize].next = id;
        }
        self.tails[domain] = id;
    }
    pub fn remove(&mut self, id: SlotId) {
        let Link { previous, next, domain } = self.links[id.index as usize];
        if previous == SlotId::INVALID {
            self.heads[domain] = next;
        } else {
            self.links[previous.index as usize].next = next;
        }
        if next == SlotId::INVALID {
            self.tails[domain] = previous;
        } else {
            self.links[next.index as usize].previous = previous;
        }
        self.links[id.index as usize] = Link::default();
    }
    pub fn copy(&self, clock: TweenClock, phase: TweenUpdatePhase, output: &mut Vec<SlotId>) {
        output.clear();
        let Some(domain) = self.domain_if_present(clock, phase) else {
            return;
        };
        let mut id = self.heads[domain];
        while id != SlotId::INVALID {
            output.push(id);
            id = self.links[id.index as usize].next;
        }
    }
}
