use crate::mixer::topology::config::GraphLayoutInternal;

use super::{RecordedAnalyzer, RecordedEffectChain, RecordedFade, RecordedSnapshotMix};
use crate::voice::modulation::ModulatorInternal;

use crate::{
    AudioConfig, AutomationCurve, AutomationPoint, MAX_MODULATORS, clock::deadline::ReplaySchedule,
    mixer::RenderLimits, mixer::graph::BusGraph,
};

use acacia_audio_core::AudioError;
use serde::{Deserialize, Serialize};

pub use crate::mixer::sidechain::RecordedSidechainHistory;
pub use crate::mixer::topology::{BusSend, SidechainDuck};
pub use crate::voice::modulation::RecordedModulator;

#[cfg(feature = "test-support")]
pub mod borrowed;
#[cfg(not(feature = "test-support"))]
mod borrowed;
pub(crate) use borrowed::BorrowedBusGraph;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedBus<
    E = RecordedEffectChain,
    P = Vec<AutomationPoint>,
    A = Vec<Option<RecordedAnalyzer>>,
    M = RecordedSnapshotMix,
    L = Vec<f32>,
> {
    pub volume: f32,
    pub fade: RecordedFade,
    pub muted: bool,
    pub soloed: bool,
    pub paused: bool,
    pub effects: E,
    pub gain_automation: P,
    pub analyzers: A,
    pub snapshot: M,
    pub modulators: [Option<RecordedModulator>; MAX_MODULATORS],
    pub duck_gain: f32,
    pub sidechain_levels: RecordedSidechainHistory<L>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hdr: Option<crate::HdrConfig>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hdr_reduction_db: f32,
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedVca {
    pub volume: f32,
    pub fade: RecordedFade,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedBusGraph<
    C = AudioConfig,
    B = Vec<RecordedBus>,
    V = Vec<RecordedVca>,
    S = Vec<Option<BusSend>>,
    D = Vec<Option<SidechainDuck>>,
    P = Vec<Vec<AutomationPoint>>,
> {
    pub config: C,
    pub limits: RenderLimits,
    pub buses: B,
    pub vcas: V,
    pub sends: S,
    pub sidechains: D,
    pub send_automation: P,
}

impl RecordedBusGraph {
    test_access! {
        pub(super) fn validate(&self) -> Result<(), AudioError> {
            if self.config.sample_rate == 0
                || self.config.sample_rate > 384000
                || self.limits.max_frames > 8192
                || self.limits != self.limits.normalized()
            {
                return Err(super::replay::invalid("invalid recorded bus graph format"));
            }
            crate::mixer::topology::GraphLayout::with_config(&self.config, |mut layout| {
                layout.restore_recorded(&self.sends, &self.sidechains)?;
                if self.buses.len() != layout.routes.len()
                    || self.vcas.len() != self.config.vcas.len()
                    || self.send_automation.len() != layout.sends.len()
                {
                    return Err(super::replay::invalid("invalid recorded bus graph shape"));
                }
                Ok(())
            })?;
            for bus in &self.buses {
                if !bus.volume.is_finite() || !(0.0..=1.0).contains(&bus.duck_gain) {
                    return Err(super::replay::invalid("invalid recorded bus volume"));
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
                if bus.analyzers.len() != crate::mixer::analysis::MAX_BUS_ANALYZERS {
                    return Err(super::replay::invalid("invalid bus analyzer count"));
                }
                for analyzer in bus.analyzers.iter().flatten() {
                    analyzer.validate()?;
                }
                AutomationCurve::validate_points_range(&bus.gain_automation, 0.0, f32::MAX)?;
                if let Some(config) = &bus.hdr {
                    config.validate()?;
                }
                if !(bus.hdr_reduction_db.is_finite() && bus.hdr_reduction_db >= 0.0) {
                    return Err(super::replay::invalid("invalid recorded HDR window"));
                }
            }
            for curve in &self.send_automation {
                AutomationCurve::validate_points_range(curve, 0.0, f32::MAX)?;
            }
            for vca in &self.vcas {
                if !vca.volume.is_finite() {
                    return Err(super::replay::invalid("invalid recorded VCA volume"));
                }
                vca.fade.validate()?;
            }
            Ok(())
        }
    }

    test_access! {

        pub(crate) fn prepare(
            self,
            analyzers: &mut super::analyzers::AnalyzerReplayRegistry,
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
                bus.sidechain_levels = recorded.sidechain_levels.prepare(&memory)?;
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
