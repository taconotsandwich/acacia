use super::{RecordedAnalyzer, RecordedBus, RecordedBusGraph, RecordedVca};
use crate::{analyzers::BorrowedAnalyzer, effects::BorrowedEffectChain};
use acacia_audio_analysis::MAX_BUS_ANALYZERS;
use acacia_audio_capture_api::RecordedFade;
use acacia_audio_clock::clock::deadline::ReplaySchedule;
use acacia_audio_clock::{AutomationCurve, AutomationPoint};
use acacia_audio_core::AudioError;
use acacia_audio_mixer::mixer::graph::BusGraph;
use acacia_audio_mixer::mixer::sidechain::SidechainHistory;
use acacia_audio_mixer::mixer::topology::GraphLayout;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_mixer::mixer::{bus::Bus, snapshot_ramp::SnapshotMix};
use acacia_audio_mixer::processor_snapshot::BorrowedSnapshot;
use acacia_audio_voice::voice::modulation::{ModulatorInternal, RecordedModulator};
use serde::{Serialize, Serializer, ser::SerializeSeq};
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

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "command replay",
        reason,
    }
}

impl RecordedBusGraph {
    test_access! {
        pub(crate) fn validate(&self) -> Result<(), AudioError> {
            if self.config.sample_rate == 0
                || self.config.sample_rate > 384000
                || self.limits.max_frames > 8192
                || self.limits != self.limits.normalized()
            {
                return Err(invalid("invalid recorded bus graph format"));
            }
            GraphLayout::with_config(&self.config, |mut layout| {
                layout.restore_recorded(&self.sends, &self.sidechains)?;
                if self.buses.len() != layout.routes.len()
                    || self.vcas.len() != self.config.vcas.len()
                    || self.send_automation.len() != layout.sends.len()
                {
                    return Err(invalid("invalid recorded bus graph shape"));
                }
                Ok(())
            })?;
            for bus in &self.buses {
                if !bus.volume.is_finite() || !(0.0..=1.0).contains(&bus.duck_gain) {
                    return Err(invalid("invalid recorded bus volume"));
                }
                bus.fade.validate()?;
                bus.effects.validate()?;
                bus.snapshot.validate()?;
                bus.sidechain_levels
                    .validate(self.limits.max_frames, self.limits.out_channels)?;
                for modulator in bus.modulators.iter().flatten() {
                    modulator.validate()?;
                    modulator.definition.validate_bus()?;
                }
                if bus.analyzers.len() != acacia_audio_analysis::MAX_BUS_ANALYZERS {
                    return Err(invalid("invalid bus analyzer count"));
                }
                for analyzer in bus.analyzers.iter().flatten() {
                    analyzer.validate()?;
                }
                AutomationCurve::validate_points_range(&bus.gain_automation, 0.0, f32::MAX)?;
                if let Some(config) = &bus.hdr {
                    config.validate()?;
                }
                if !(bus.hdr_reduction_db.is_finite() && bus.hdr_reduction_db >= 0.0) {
                    return Err(invalid("invalid recorded HDR window"));
                }
            }
            for curve in &self.send_automation {
                AutomationCurve::validate_points_range(curve, 0.0, f32::MAX)?;
            }
            for vca in &self.vcas {
                if !vca.volume.is_finite() {
                    return Err(invalid("invalid recorded VCA volume"));
                }
                vca.fade.validate()?;
            }
            Ok(())
        }
    }

    test_access! {
        pub(crate) fn prepare(
            self,
            analyzers: &mut crate::analyzers::AnalyzerReplayRegistry,
            schedule: &mut ReplaySchedule,
        ) -> Result<Box<BusGraph>, AudioError> {
            self.validate()?;
            let memory = analyzers.memory().clone();
            let mut graph = BusGraph::from_config(&self.config, &self.limits, &memory)?;
            graph
                .layout
                .restore_recorded(&self.sends, &self.sidechains)?;
            for (index, (bus, recorded)) in graph.buses.iter_mut().zip(self.buses).enumerate() {
                graph
                    .hdr
                    .restore(index, recorded.hdr, recorded.hdr_reduction_db);
                bus.volume = recorded.volume;
                bus.fade = recorded.fade.prepare();
                bus.muted = recorded.muted;
                bus.soloed = recorded.soloed;
                bus.paused = recorded.paused;
                bus.effects = recorded.effects.prepare(&memory)?;
                bus.gain_automation = AutomationCurve::new(&recorded.gain_automation, &memory)?;
                bus.snapshot = recorded.snapshot.prepare(schedule, &memory)?;
                bus.duck_gain = recorded.duck_gain;
                bus.sidechain_levels = SidechainHistory::from_recorded(recorded.sidechain_levels, &memory)?;
                for (slot, modulator) in bus.modulators.iter_mut().zip(recorded.modulators) {
                    *slot = modulator.map(RecordedModulator::prepare).transpose()?;
                }
                for (slot, analyzer) in bus.analyzers.iter_mut().zip(recorded.analyzers) {
                    *slot = analyzer
                        .map(|analyzer| analyzers.prepare(analyzer))
                        .transpose()?;
                }
            }
            for (curve, points) in graph.send_automation.iter_mut().zip(self.send_automation) {
                *curve = AutomationCurve::new(&points, &memory)?;
            }
            for (vca, recorded) in graph.vcas.iter_mut().zip(self.vcas) {
                vca.volume = recorded.volume;
                vca.fade = recorded.fade.prepare();
            }
            Ok(graph)
        }
    }
}

impl<'a> BorrowedBus<'a> {
    test_access! {
        fn capture(
            bus: &'a Bus,
            hdr: Option<acacia_audio_mixer::HdrConfig>,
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
