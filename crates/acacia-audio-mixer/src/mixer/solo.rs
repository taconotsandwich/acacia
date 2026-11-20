use super::{graph::BusGraph, topology::GraphLayout, voice_table::VoiceTable};
test_access! {



/// Routing masks for additive bus solo. Unselected paths keep processing for
/// sidechains, meters, and uninterrupted playback, but cannot enter the solo
/// output paths. Shared effect tails retain their normal history.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct SoloRouting {
    selected: u64,
    upstream: u64,
    downstream: u64,
}
}

impl SoloRouting {
    pub(crate) fn prepare(graph: &BusGraph, voices: &VoiceTable) -> Self {
        if !graph.buses.iter().any(|bus| bus.soloed) {
            return Self::default();
        }
        let mut selected = 0;
        // Selecting a group includes its descendants, even when they also
        // feed sends outside the group's tree.
        for index in 0..graph.buses.len() {
            let mut ancestor = index;
            loop {
                if graph.buses[ancestor].soloed {
                    selected |= bit(index);
                    break;
                }
                let Some(parent) = graph.layout.routes[ancestor].parent else {
                    break;
                };
                ancestor = usize::from(parent);
            }
        }
        let mut routing = Self {
            selected,
            upstream: selected,
            downstream: selected,
        };
        let order = &graph.layout.order[..graph.buses.len()];
        // Keep every input path to a selected return or group.
        for &index in order.iter().rev() {
            edges(&graph.layout, usize::from(index), |target| {
                if routing.upstream & bit(target) != 0 {
                    routing.upstream |= bit(usize::from(index));
                }
            });
        }
        // Sends attached directly to selected voices also keep their returns.
        for voice in voices.slots().iter().flatten() {
            let primary = graph.layout.index(voice.bus).unwrap_or(0);
            if selected & bit(primary) == 0 {
                continue;
            }
            for send in voice.all_sends().filter(|send| send.level > 0.0) {
                if let Some(target) = graph.layout.index(send.bus) {
                    routing.downstream |= bit(target);
                }
            }
        }
        for &index in order {
            if routing.downstream & bit(usize::from(index)) == 0 {
                continue;
            }
            edges(&graph.layout, usize::from(index), |target| {
                routing.downstream |= bit(target)
            });
        }
        routing
    }

    pub(crate) fn voice_route(self, primary: usize, target: usize) -> bool {
        self.selected == 0
            || self.upstream & bit(target) != 0
            || self.selected & bit(primary) != 0
            || self.downstream & bit(target) == 0
    }

    pub(crate) fn bus_route(self, source: usize, target: usize) -> bool {
        self.selected == 0
            || self.downstream & bit(source) != 0
            || self.upstream & bit(target) != 0
            || self.downstream & bit(target) == 0
    }
}

fn bit(index: usize) -> u64 {
    1 << index
}

fn edges(layout: &GraphLayout, source: usize, mut visit: impl FnMut(usize)) {
    if let Some(parent) = layout.routes[source].parent {
        visit(usize::from(parent));
    }
    for send in layout.sends.iter().flatten() {
        if usize::from(send.source) == source && send.level > 0.0 {
            visit(usize::from(send.target));
        }
    }
}
