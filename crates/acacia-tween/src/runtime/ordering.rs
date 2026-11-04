use crate::{TweenClock, TweenUpdatePhase, id::SlotId};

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
    heads: [SlotId; Self::COUNT],
    tails: [SlotId; Self::COUNT],
}
impl DomainOrder {
    pub fn new(capacity: usize) -> Self {
        Self {
            links: vec![Link::default(); capacity],
            heads: [SlotId::INVALID; Self::COUNT],
            tails: [SlotId::INVALID; Self::COUNT],
        }
    }
    pub const COUNT: usize = 12;
    pub fn domain(clock: TweenClock, phase: TweenUpdatePhase) -> usize {
        phase as usize * 3 + clock as usize
    }
    pub fn insert(&mut self, id: SlotId, clock: TweenClock, phase: TweenUpdatePhase) {
        let domain = Self::domain(clock, phase);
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
        let Link {
            previous,
            next,
            domain,
        } = self.links[id.index as usize];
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
        let mut id = self.heads[Self::domain(clock, phase)];
        while id != SlotId::INVALID {
            output.push(id);
            id = self.links[id.index as usize].next;
        }
    }
}
