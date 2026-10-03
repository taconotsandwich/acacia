use std::sync::{Arc, Mutex};

pub(crate) type ReclaimSender = rtrb::Producer<Reclaim>;

#[derive(Clone, Debug)]
pub(crate) struct ReclaimReceiver(Arc<Mutex<rtrb::Consumer<Reclaim>>>);

impl ReclaimReceiver {
    pub(crate) fn try_recv(&self) -> Result<Reclaim, rtrb::PopError> {
        self.0.try_lock().map_err(|_| rtrb::PopError::Empty)?.pop()
    }
}

use super::diagnostics::AudioDiagnostics;
use super::state::ActiveVoice;
use super::voice_table::MAX_VIRTUAL_VOICES;
use crate::command::{AudioCommand, SpatialParams};

const RECLAIM_QUEUE_SPARE: usize = 64;

#[derive(Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "retiring a voice must not allocate a box on the callback"
)]
pub(crate) enum Reclaim {
    Midi(Box<crate::midi::sampler::Sampler>),
    CommandTimeline(Arc<crate::command_capture::timeline::Timeline>),
    ReverbZones(Box<crate::PreparedReverbZones>),
    MixMatrix(crate::ChannelMixMatrix),
    TimeStretch(Box<crate::voice::time_stretch::PreparedTimeStretch>),
    TimeStretchRoutes([Option<crate::voice::stream::StreamPlaybackRoute>; 2]),
    Voice(ActiveVoice),
    Command(AudioCommand),
    Spatial(SpatialParams),
    AutomationCurve(crate::AutomationCurve),
    SnapshotMix(super::snapshot_ramp::SnapshotMix),
    VoicePreset {
        effects: crate::dsp::chain::EffectChain,
        send_automation: [crate::AutomationCurve; crate::voice::routing::MAX_VOICE_SENDS],
    },
    Effect(crate::dsp::chain::PreparedEffect),
    Analyzer(Box<dyn crate::mixer::analysis::AudioAnalyzer>),
    Graph(Box<crate::mixer::graph::BusGraph>),
    SourceGraph(Box<crate::source_graph::runtime::replacement::GraphReplacement>),
    Compensation(Box<super::compensation::LatencyCompensation>),
    StreamSource(crate::voice::stream::StreamingVoiceSource),
    RuntimeUpdate(Box<crate::transport::RuntimeUpdate>),
}

#[derive(Debug)]
pub(crate) struct Reclaimer {
    sender: ReclaimSender,
    pending: Box<[Option<Reclaim>]>,
    diagnostics: AudioDiagnostics,
    voice_reserve: usize,
}

impl Reclaimer {
    pub(crate) fn new(
        sender: ReclaimSender,
        virtual_voices: usize,
        diagnostics: AudioDiagnostics,
    ) -> Self {
        let mut pending = Vec::with_capacity(reclaim_capacity(virtual_voices));
        pending.resize_with(reclaim_capacity(virtual_voices), || None);
        Self {
            sender,
            pending: pending.into_boxed_slice(),
            diagnostics,
            voice_reserve: 4 * virtual_voices.clamp(1, MAX_VIRTUAL_VOICES),
        }
    }

    pub(crate) fn prepare_command(&mut self) -> bool {
        self.prepare_objects(2)
    }

    pub(crate) fn prepare_objects(&mut self, objects: usize) -> bool {
        self.retry_pending();
        // Keep room for every active and scheduled voice even if the worker
        // stops draining, plus replacement voices and their transition payloads,
        // as well as every object the command can retire. Pending replacements
        // together cannot exceed the retained voice capacity.
        let available = self.pending.iter().filter(|slot| slot.is_none()).count();
        if available >= self.voice_reserve + objects {
            true
        } else {
            self.diagnostics.record_reclaim_overflow();
            false
        }
    }

    pub(crate) fn retry_pending(&mut self) {
        if self.sender.is_abandoned() {
            return;
        }
        for slot in &mut self.pending {
            let Some(reclaim) = slot.take() else {
                continue;
            };
            match self.sender.push(reclaim) {
                Ok(()) => {}
                Err(rtrb::PushError::Full(reclaim)) => {
                    *slot = Some(reclaim);
                    break;
                }
            }
        }
    }

    pub(crate) fn defer(&mut self, reclaim: Reclaim) {
        let reclaim = if self.sender.is_abandoned() {
            reclaim
        } else {
            match self.sender.push(reclaim) {
                Ok(()) => return,
                Err(rtrb::PushError::Full(reclaim)) => reclaim,
            }
        };
        let slot = self
            .pending
            .iter_mut()
            .find(|slot| slot.is_none())
            .expect("command admission reserves voice reclamation capacity");
        *slot = Some(reclaim);
    }
}

pub(crate) fn reclaim_channel(virtual_voices: usize) -> (ReclaimSender, ReclaimReceiver) {
    let (sender, receiver) = rtrb::RingBuffer::new(reclaim_capacity(virtual_voices));
    (sender, ReclaimReceiver(Arc::new(Mutex::new(receiver))))
}

pub(crate) fn drain_reclaims(receiver: &ReclaimReceiver) -> usize {
    let mut drained = 0;
    while let Ok(reclaim) = receiver.try_recv() {
        match reclaim {
            Reclaim::Midi(sampler) => drop(sampler),
            Reclaim::CommandTimeline(timeline) => drop(timeline),
            Reclaim::ReverbZones(zones) => drop(zones),
            Reclaim::MixMatrix(matrix) => drop(matrix),
            Reclaim::TimeStretch(processor) => drop(processor),
            Reclaim::TimeStretchRoutes(routes) => drop(routes),
            Reclaim::Voice(voice) => drop(voice),
            Reclaim::Command(command) => drop(command),
            Reclaim::Spatial(spatial) => drop(spatial),
            Reclaim::AutomationCurve(curve) => drop(curve),
            Reclaim::SnapshotMix(mix) => drop(mix),
            Reclaim::Effect(effect) => drop(effect),
            Reclaim::VoicePreset {
                effects,
                send_automation,
            } => drop((effects, send_automation)),
            Reclaim::Analyzer(analyzer) => drop(analyzer),
            Reclaim::Graph(graph) => drop(graph),
            Reclaim::SourceGraph(graph) => drop(graph),
            Reclaim::Compensation(compensation) => drop(compensation),
            Reclaim::StreamSource(stream) => drop(stream),
            Reclaim::RuntimeUpdate(update) => drop(update),
        }
        drained += 1;
    }
    drained
}

fn reclaim_capacity(virtual_voices: usize) -> usize {
    4 * virtual_voices.clamp(1, MAX_VIRTUAL_VOICES) + RECLAIM_QUEUE_SPARE
}
