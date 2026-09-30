use super::{RecordedEffectChain, RecordedInitialFade, effects::BorrowedEffectChain};
use crate::{
    AudioConfig, AudioError, AutomationCurve, AutomationPoint, mixer::RenderLimits,
    mixer::graph::BusGraph,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedBus<E = RecordedEffectChain, P = Vec<AutomationPoint>> {
    pub volume: f32,
    pub fade: RecordedInitialFade,
    pub muted: bool,
    pub soloed: bool,
    pub paused: bool,
    pub effects: E,
    pub gain_automation: P,
    pub analyzers: Vec<Option<super::RecordedAnalyzer>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedVca {
    pub volume: f32,
    pub fade: RecordedInitialFade,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedBusGraph<C = AudioConfig, E = RecordedEffectChain, P = Vec<AutomationPoint>> {
    pub config: C,
    pub limits: RenderLimits,
    pub buses: Vec<RecordedBus<E, P>>,
    pub vcas: Vec<RecordedVca>,
    pub send_automation: Vec<P>,
}

pub(super) type BorrowedBusGraph<'a> =
    RecordedBusGraph<&'a AudioConfig, BorrowedEffectChain<'a>, &'a [AutomationPoint]>;

impl<'a> BorrowedBusGraph<'a> {
    pub(super) fn capture(graph: &'a BusGraph) -> Option<Self> {
        let config = graph.recording_config()?;
        if graph.buses.len() != graph.layout.routes.len() || graph.vcas.len() != config.vcas.len() {
            return None;
        }
        let mut buses = Vec::with_capacity(graph.buses.len());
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
                || !bus.snapshot.layers.is_empty()
                || bus.modulators.iter().any(Option::is_some)
                || bus.duck_gain != 1.0
                || bus.mix_buffer.len() < graph.limits.sample_capacity()
            {
                return None;
            }
            buses.push(RecordedBus {
                volume: bus.volume,
                fade: RecordedInitialFade::capture(&bus.fade)?,
                muted: bus.muted,
                soloed: bus.soloed,
                paused: bus.paused,
                effects: BorrowedEffectChain::capture(&bus.effects)?,
                gain_automation: bus.gain_automation.points(),
                analyzers: bus
                    .analyzers
                    .iter()
                    .map(|analyzer| match analyzer {
                        Some(analyzer) => {
                            Some(Some(super::RecordedAnalyzer::capture(analyzer.as_ref())?))
                        }
                        None => Some(None),
                    })
                    .collect::<Option<_>>()?,
            });
        }
        let vcas = graph
            .vcas
            .iter()
            .zip(&config.vcas)
            .map(|(vca, config)| {
                (vca.name == config.name).then_some(RecordedVca {
                    volume: vca.volume,
                    fade: RecordedInitialFade::capture(&vca.fade)?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            config,
            limits: graph.limits,
            buses,
            vcas,
            send_automation: graph
                .send_automation
                .iter()
                .map(AutomationCurve::points)
                .collect(),
        })
    }
}

impl RecordedBusGraph {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        if self.config.sample_rate == 0
            || self.config.sample_rate > 384000
            || self.limits.max_frames > 8192
            || self.limits != self.limits.normalized()
        {
            return Err(super::replay::invalid("invalid recorded bus graph format"));
        }
        let layout = crate::mixer::topology::GraphLayout::from_config(&self.config)?;
        if self.buses.len() != layout.routes.len()
            || self.vcas.len() != self.config.vcas.len()
            || self.send_automation.len() != layout.sends.len()
        {
            return Err(super::replay::invalid("invalid recorded bus graph shape"));
        }
        for bus in &self.buses {
            if !bus.volume.is_finite() {
                return Err(super::replay::invalid("invalid recorded bus volume"));
            }
            bus.fade.validate()?;
            bus.effects.validate()?;
            if bus.analyzers.len() != crate::mixer::analysis::MAX_BUS_ANALYZERS {
                return Err(super::replay::invalid("invalid bus analyzer count"));
            }
            for analyzer in bus.analyzers.iter().flatten() {
                analyzer.validate()?;
            }
            AutomationCurve::new(&bus.gain_automation)?.validate_range(0.0, f32::MAX)?;
        }
        for curve in &self.send_automation {
            AutomationCurve::new(curve)?.validate_range(0.0, f32::MAX)?;
        }
        for vca in &self.vcas {
            if !vca.volume.is_finite() {
                return Err(super::replay::invalid("invalid recorded VCA volume"));
            }
            vca.fade.validate()?;
        }
        Ok(())
    }

    pub(super) fn prepare(
        self,
        analyzers: &mut super::analyzers::AnalyzerReplayRegistry,
    ) -> Result<Box<BusGraph>, AudioError> {
        self.validate()?;
        let mut graph = BusGraph::from_config(&self.config, &self.limits)?;
        for (bus, recorded) in graph.buses.iter_mut().zip(self.buses) {
            bus.volume = recorded.volume;
            bus.fade = recorded.fade.prepare();
            bus.muted = recorded.muted;
            bus.soloed = recorded.soloed;
            bus.paused = recorded.paused;
            bus.effects = recorded.effects.prepare()?;
            bus.gain_automation = AutomationCurve::new(&recorded.gain_automation)?;
            for (slot, analyzer) in bus.analyzers.iter_mut().zip(recorded.analyzers) {
                *slot = analyzer
                    .map(|analyzer| analyzers.prepare(analyzer))
                    .transpose()?;
            }
        }
        for (curve, points) in graph.send_automation.iter_mut().zip(self.send_automation) {
            *curve = AutomationCurve::new(&points)?;
        }
        for (vca, recorded) in graph.vcas.iter_mut().zip(self.vcas) {
            vca.volume = recorded.volume;
            vca.fade = recorded.fade.prepare();
        }
        Ok(Box::new(graph))
    }
}
