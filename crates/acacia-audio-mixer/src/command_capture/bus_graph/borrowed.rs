use super::*;
use crate::command_capture::{
    analyzers::BorrowedAnalyzer, effects::BorrowedEffectChain, processor_snapshot::BorrowedSnapshot,
};
use crate::mixer::{analysis::MAX_BUS_ANALYZERS, bus::Bus, snapshot_ramp::SnapshotMix};
use serde::{Serializer, ser::SerializeSeq};
test_access! {

pub(crate) struct BorrowedBusGraph<'a>(&'a BusGraph, bool);
}

type BorrowedBus<'a> = RecordedBus<
    BorrowedEffectChain<'a>,
    &'a [AutomationPoint],
    [Option<BorrowedAnalyzer<'a>>; MAX_BUS_ANALYZERS],
    &'a SnapshotMix,
    &'a [f32],
>;

impl<'a> BorrowedBus<'a> {
    test_access! {
        fn capture(
            bus: &'a Bus,
            hdr: Option<crate::HdrConfig>,
            hdr_reduction_db: f32,
            checkpoint: bool,
        ) -> Option<Self> {
            let mut analyzers = std::array::from_fn(|_| None);
            for (slot, analyzer) in analyzers.iter_mut().zip(&bus.analyzers) {
                if let Some(analyzer) = analyzer {
                    let mut saved = RecordedAnalyzer::borrowed(analyzer.as_ref())?;
                    if checkpoint {
                        saved.history = Some(BorrowedSnapshot::empty());
                    }
                    *slot = Some(saved);
                }
            }
            Some(Self {
                volume: bus.volume,
                fade: RecordedFade::capture(&bus.fade)?,
                muted: bus.muted,
                soloed: bus.soloed,
                paused: bus.paused,
                effects: BorrowedEffectChain::capture(&bus.effects)?,
                gain_automation: bus.gain_automation.points(),
                analyzers,
                snapshot: &bus.snapshot,
                modulators: bus
                    .modulators
                    .map(|state| state.map(|state| state.snapshot())),
                duck_gain: bus.duck_gain,
                sidechain_levels: bus.sidechain_levels.snapshot(),
                hdr,
                hdr_reduction_db,
            })
        }
    }
}

impl<'a> BorrowedBusGraph<'a> {
    test_access! {
        pub(crate) fn capture(graph: &'a BusGraph) -> Option<Self> {
            let config = graph.recording_config();
            if graph.buses.len() != graph.layout.routes.len()
                || graph.buses.len() != config.buses.len() + 1
                || graph.vcas.len() != config.vcas.len()
                || graph.send_automation.len() != graph.layout.sends.len()
            {
                return None;
            }
            for (index, bus) in graph.buses.iter().enumerate() {
                let route = graph.layout.routes[index];
                let name = if index == 0 {
                    "Master"
                } else {
                    &config.buses[index - 1].name
                };
                if bus.id != route.id
                    || bus.name != name
                    || bus.parent
                        != route
                            .parent
                            .map(|parent| graph.layout.routes[parent as usize].id)
                    || !bus.children.iter().copied().eq(graph
                        .layout
                        .routes
                        .iter()
                        .filter(|child| child.parent == Some(index as u16))
                        .map(|child| child.id))
                    || bus.mix_buffer.len() < graph.limits.sample_capacity()
                {
                    return None;
                }
                BorrowedBus::capture(bus, None, 0.0, false)?;
            }
            for (vca, config) in graph.vcas.iter().zip(&config.vcas) {
                if vca.name != config.name {
                    return None;
                }
                RecordedFade::capture(&vca.fade)?;
            }
            Some(Self(graph, false))
        }
    }

    pub(crate) fn without_checkpoint_payloads(mut self) -> Self {
        self.1 = true;
        self
    }
}

impl Serialize for BorrowedBusGraph<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        RecordedBusGraph {
            config: self.0.recording_config(),
            limits: self.0.limits,
            buses: Buses(self.0, self.1),
            vcas: Vcas(self.0),
            sends: &*self.0.layout.sends,
            sidechains: Sidechains(self.0),
            send_automation: SendAutomation(self.0),
        }
        .serialize(serializer)
    }
}

struct Buses<'a>(&'a BusGraph, bool);
struct Vcas<'a>(&'a BusGraph);
struct Sidechains<'a>(&'a BusGraph);
struct SendAutomation<'a>(&'a BusGraph);

impl Serialize for Buses<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.buses.len()))?;
        for (index, bus) in self.0.buses.iter().enumerate() {
            let hdr = &self.0.hdr;
            let recorded =
                BorrowedBus::capture(bus, hdr.config(index), hdr.reduction_db(index), self.1)
                    .ok_or_else(|| serde::ser::Error::custom("bus state cannot be captured"))?;
            sequence.serialize_element(&recorded)?;
        }
        sequence.end()
    }
}

impl Serialize for Vcas<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.vcas.len()))?;
        for vca in &self.0.vcas {
            let fade = RecordedFade::capture(&vca.fade)
                .ok_or_else(|| serde::ser::Error::custom("VCA state cannot be captured"))?;
            sequence.serialize_element(&RecordedVca {
                volume: vca.volume,
                fade,
            })?;
        }
        sequence.end()
    }
}

impl Serialize for Sidechains<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.layout.routes.len()))?;
        for route in &self.0.layout.routes {
            sequence.serialize_element(&route.sidechain)?;
        }
        sequence.end()
    }
}

impl Serialize for SendAutomation<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.send_automation.len()))?;
        for curve in &self.0.send_automation {
            sequence.serialize_element(curve.points())?;
        }
        sequence.end()
    }
}
