use std::time::Duration;

use super::{bus::Bus, state::ActiveVoice, topology::GraphLayout};
use acacia_audio_effects::cost::CpuCost;

/// Wall time per mixer processing block. Exclusive cost covers this bus's
/// effects, fader, meters, and outgoing routing. Inclusive cost also covers
/// upstream voices and buses, including sends and sidechain dependencies.
/// A shared dependency is counted only once in each destination's total.
/// Routes describe configured dependencies, including muted and solo-excluded
/// buses that still process. Global mixer bookkeeping is not attributed to a bus.
/// Values reset when the bus graph or its processing format is rebuilt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BusCpuCost {
    pub exclusive: CpuCost,
    pub inclusive: CpuCost,
}
test_access! {

#[derive(Debug)]
pub(crate) struct RenderProfile {
    windows: [(u64, u64); 64],
    reachable: [u64; 64],
    exclusive: [u64; 64],
    inclusive: [u64; 64],
    count: usize,
    recording: bool,
}
}

impl Default for RenderProfile {
    fn default() -> Self {
        Self {
            windows: [(0, 0); 64],
            reachable: [0; 64],
            exclusive: [0; 64],
            inclusive: [0; 64],
            count: 0,
            recording: false,
        }
    }
}

impl RenderProfile {
    test_access! {
        pub(crate) fn begin(&mut self, layout: &GraphLayout, buses: &[Bus]) {
            self.recording = true;
            self.count = layout.routes.len();
            self.exclusive.fill(0);
            self.inclusive.fill(0);
            for (index, bus) in buses.iter().enumerate().take(self.count) {
                self.reachable[index] = 1 << index;
                self.windows[index] = (
                    bus.meter.exclusive_cost.window(),
                    bus.meter.inclusive_cost.window(),
                );
            }
            for &source in layout.order[..self.count].iter().rev() {
                let source = usize::from(source);
                if let Some(parent) = layout.routes[source].parent {
                    self.reachable[source] |= self.reachable[usize::from(parent)];
                }
                for send in layout.sends.iter().flatten() {
                    if usize::from(send.source) == source && send.level > 0.0 {
                        self.reachable[source] |= self.reachable[usize::from(send.target)];
                    }
                }
                for (target, route) in layout.routes.iter().enumerate() {
                    if route
                        .sidechain
                        .is_some_and(|duck| duck.key_bus == layout.routes[source].id)
                    {
                        self.reachable[source] |= self.reachable[target];
                    }
                }
            }
        }
    }

    test_access! {

        pub(crate) fn begin_if_needed(&mut self, layout: &GraphLayout, buses: &[Bus]) {
            if !self.recording {
                self.begin(layout, buses);
            }
        }
    }

    test_access! {

        pub(crate) fn voice(&mut self, voice: &ActiveVoice, layout: &GraphLayout, elapsed: Duration) {
            let primary = layout.index(voice.bus).unwrap_or(0);
            let mut destinations = self.reachable[primary];
            for send in voice.all_sends().filter(|send| send.level > 0.0) {
                if let Some(target) = layout.index(send.bus) {
                    destinations |= self.reachable[target];
                }
            }
            self.add(destinations, nanos(elapsed));
        }
    }

    test_access! {

        pub(crate) fn bus(&mut self, index: usize, elapsed: Duration) {
            let cost = nanos(elapsed);
            self.exclusive[index] = cost;
            self.add(self.reachable[index], cost);
        }
    }

    fn add(&mut self, destinations: u64, cost: u64) {
        for index in 0..self.count {
            if destinations & (1 << index) != 0 {
                self.inclusive[index] = self.inclusive[index].saturating_add(cost);
            }
        }
    }
    test_access! {

        pub(crate) fn publish(&mut self, buses: &[Bus]) {
            for (index, bus) in buses.iter().enumerate() {
                bus.meter.exclusive_cost.record(
                    self.windows[index].0,
                    Duration::from_nanos(self.exclusive[index]),
                );
                bus.meter.inclusive_cost.record(
                    self.windows[index].1,
                    Duration::from_nanos(self.inclusive[index]),
                );
            }
            self.recording = false;
        }
    }
}

fn nanos(elapsed: Duration) -> u64 {
    elapsed.as_nanos().min(u128::from(u64::MAX)) as u64
}
