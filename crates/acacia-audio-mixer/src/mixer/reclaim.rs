use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::{Arc, Mutex};

use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

#[derive(Debug)]
pub struct ReclaimSender {
    producer: rtrb::Producer<Reclaim>,
    _storage: Arc<MemoryReservation>,
}

impl ReclaimSender {
    test_access! {
        #[allow(
            clippy::result_large_err,
            reason = "a full queue must return ownership without allocating on the callback"
        )]
        pub(crate) fn push(&mut self, value: Reclaim) -> Result<(), rtrb::PushError<Reclaim>> {
            self.producer.push(value)
        }
    }

    fn is_abandoned(&self) -> bool {
        self.producer.is_abandoned()
    }
}

#[derive(Debug)]
struct ReceiverData {
    consumer: Mutex<rtrb::Consumer<Reclaim>>,
    _shared_storage: Arc<MemoryReservation>,
    _storage: MemoryReservation,
}

#[derive(Clone, Debug)]
pub struct ReclaimReceiver(Option<Arc<ReceiverData>>);

impl ReclaimReceiver {
    pub fn empty() -> Self {
        Self(None)
    }

    pub(crate) fn try_recv(&self) -> Result<Reclaim, rtrb::PopError> {
        self.0
            .as_ref()
            .ok_or(rtrb::PopError::Empty)?
            .consumer
            .try_lock()
            .map_err(|_| rtrb::PopError::Empty)?
            .pop()
    }
}

use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;

use super::state::ActiveVoice;

use super::voice_table::MAX_VIRTUAL_VOICES;

use crate::command::AudioCommand;
use acacia_audio_spatial::PreparedSpatialParams;

const RECLAIM_QUEUE_SPARE: usize = 64;
test_access! {

#[derive(Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "retiring a voice must not allocate a box on the callback"
)]
pub(crate) enum Reclaim {
    Midi(Box<acacia_audio_midi::sampler::Sampler>),
    CommandTimeline(Arc<acacia_audio_capture_api::Timeline>),
    ReverbZones(Box<acacia_audio_spatial::PreparedReverbZones>),
    MixMatrix(acacia_audio_core::PreparedMixMatrix),
    TimeStretch(Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>),
    TimeStretchRoutes([Option<acacia_audio_voice::voice::stream::StreamPlaybackRoute>; 2]),
    Voice(ActiveVoice),
    Command(AudioCommand),
    Spatial(PreparedSpatialParams),
    AutomationCurve(acacia_audio_clock::AutomationCurve),
    SnapshotMix(super::snapshot_ramp::SnapshotMix),
    VoicePreset {
        effects: crate::dsp::chain::EffectChain,
        send_automation: [acacia_audio_clock::AutomationCurve; acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
    },
    Effect(crate::dsp::chain::PreparedEffect),
    Analyzer(Box<dyn acacia_audio_analysis::AudioAnalyzer>),
    Graph(Box<crate::mixer::graph::BusGraph>),
    SourceGraph(Box<acacia_audio_source_graph::runtime::replacement::GraphReplacement>),
    Compensation(Box<super::compensation::LatencyCompensation>),
    StreamSource(acacia_audio_voice::voice::stream::StreamingVoiceSource),
    RuntimeUpdate(Box<crate::mixer::runtime_update::RuntimeUpdate>),
}
}

test_access! {

#[derive(Debug)]
pub(crate) struct Reclaimer {
    sender: ReclaimSender,
    pending: Box<[Option<Reclaim>]>,
    diagnostics: AudioDiagnostics,
    voice_reserve: usize,
    _storage: MemoryReservation,
}
}

impl Reclaimer {
    pub(crate) fn new(
        sender: ReclaimSender,
        virtual_voices: usize,
        diagnostics: AudioDiagnostics,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let capacity = reclaim_capacity(virtual_voices);
        let storage = memory.reserve(
            AudioMemoryCategory::Dsp,
            storage_bytes::<Option<Reclaim>>(capacity)? as u64,
        )?;
        let mut pending = Vec::with_capacity(capacity);
        pending.resize_with(capacity, || None);
        Ok(Self {
            sender,
            pending: pending.into_boxed_slice(),
            diagnostics,
            voice_reserve: 4 * virtual_voices.clamp(1, MAX_VIRTUAL_VOICES),
            _storage: storage,
        })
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

pub fn reclaim_channel(
    virtual_voices: usize,
    memory: &AudioMemory,
) -> Result<(ReclaimSender, ReclaimReceiver), AudioError> {
    let capacity = reclaim_capacity(virtual_voices);
    let shared_bytes = storage_bytes::<Reclaim>(capacity)?
        .checked_add(arc_storage_bytes::<rtrb::RingBuffer<Reclaim>>())
        .and_then(|bytes| bytes.checked_add(arc_storage_bytes::<MemoryReservation>()))
        .ok_or_else(storage_overflow)?;
    let total = shared_bytes
        .checked_add(arc_storage_bytes::<ReceiverData>())
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or_else(storage_overflow)?;
    let mut storage = memory.reserve(AudioMemoryCategory::Dsp, total as u64)?;
    let shared = Arc::new(storage.split(shared_bytes as u64));
    let (producer, consumer) = rtrb::RingBuffer::new(capacity);
    let receiver = Arc::new(ReceiverData {
        consumer: Mutex::new(consumer),
        _shared_storage: Arc::clone(&shared),
        _storage: storage,
    });
    // Initialize the lazy pthread mutex on Apple hosts during preparation.
    drop(
        receiver
            .consumer
            .try_lock()
            .expect("new reclamation receiver"),
    );
    Ok((
        ReclaimSender {
            producer,
            _storage: shared,
        },
        ReclaimReceiver(Some(receiver)),
    ))
}

fn storage_bytes<T>(capacity: usize) -> Result<usize, AudioError> {
    capacity
        .checked_mul(size_of::<T>())
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or_else(storage_overflow)
}

fn storage_overflow() -> AudioError {
    AudioError::InvalidParameter {
        name: "reclamation storage",
        reason: "capacity exceeds the addressable range",
    }
}

pub fn drain_reclaims(receiver: &ReclaimReceiver) -> usize {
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

impl acacia_audio_voice::stream::reclaim::ReclaimDrainer for ReclaimReceiver {
    fn drain(&self) -> usize {
        drain_reclaims(self)
    }
}

fn reclaim_capacity(virtual_voices: usize) -> usize {
    4 * virtual_voices.clamp(1, MAX_VIRTUAL_VOICES) + RECLAIM_QUEUE_SPARE
}

#[cfg(test)]
#[path = "../tests/mixer/reclaim_memory.rs"]
mod memory_tests;
