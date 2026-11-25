//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

#[cfg(feature = "test-support")]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* pub $kind $($rest)*};
}
#[cfg(not(feature = "test-support"))]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* $vis $kind $($rest)*};
}

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

use acacia_audio_capture_api::document::CaptureDocument;
use acacia_audio_capture_api::{
    AudioCommandApplication, AudioCommandCaptureLog, AudioCommandCaptureOptions,
    AudioCommandCaptureStatus, AudioCommandDisposition, AudioCommandRecord, Timeline,
};
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_source_graph::{GraphInputDisposition, RecordedGraphInput};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use acacia_audio_core::AudioError;
use acacia_audio_mixer::AudioCommand;

#[cfg(feature = "test-support")]
pub mod analyzers;
#[cfg(not(feature = "test-support"))]
pub(crate) mod analyzers;
#[cfg(feature = "test-support")]
pub mod checkpoint;
#[cfg(not(feature = "test-support"))]
pub(crate) mod checkpoint;
mod mixer_state;
#[cfg(feature = "test-support")]
pub mod observations;
#[cfg(not(feature = "test-support"))]
mod observations;
pub use mixer_state::{RecordedMixerState, RecordedMixerVoice};
mod spatial_voice;
pub use checkpoint::RecordedGroupCheckpoint;
pub use spatial_voice::{RecordedSpatialListener, RecordedSpatialVoice};
#[cfg(feature = "test-support")]
pub mod stream;
#[cfg(not(feature = "test-support"))]
pub(crate) mod stream;
pub use analyzers::{RecordedAnalyzer, RecordedAnalyzerCommand, RecordedAnalyzerDefinition};

#[cfg(feature = "test-support")]
pub mod commands;
#[cfg(not(feature = "test-support"))]
mod commands;
use acacia_audio_capture_api::{
    RecordedAnalyzerObservation, RecordedDecision, RecordedFade, RecordedStream,
    RecordedStreamObservation, RecordedStreamReplacement,
};
#[cfg(feature = "test-support")]
pub mod transition_voice;
#[cfg(not(feature = "test-support"))]
pub(crate) mod transition_voice;
pub use transition_voice::{
    RecordedPendingSeek, RecordedPendingStop, RecordedPreparedVoice, RecordedReverbSends,
    RecordedStreamRoute, RecordedVoiceTransport,
};
#[cfg(feature = "test-support")]
pub mod transition;
#[cfg(not(feature = "test-support"))]
pub(crate) mod transition;
pub use commands::RecordedAudioCommand;
pub use transition::{
    RecordedTransition, RecordedTransitionBridge, RecordedTransitionBridgeState,
    RecordedTransitionCheckpoint,
};
#[cfg(feature = "test-support")]
pub mod source;
#[cfg(not(feature = "test-support"))]
mod source;
pub use source::{RecordedPlayback, RecordedSource, RecordedTimeStretch, RecordedVoiceStart};
#[cfg(feature = "test-support")]
pub mod effects;
#[cfg(not(feature = "test-support"))]
pub(crate) mod effects;
pub use effects::{RecordedEffect, RecordedEffectChain, RecordedEffectParameter};
#[cfg(feature = "test-support")]
pub mod prepared;
#[cfg(not(feature = "test-support"))]
mod prepared;
pub use prepared::RecordedPreparedCommand;
#[cfg(feature = "test-support")]
pub mod bus_graph;
#[cfg(not(feature = "test-support"))]
pub(crate) mod bus_graph;
pub use bus_graph::{RecordedBus, RecordedBusGraph, RecordedVca};
#[cfg(feature = "test-support")]
pub mod mixer;
#[cfg(not(feature = "test-support"))]
mod mixer;
pub use mixer::RecordedMixerCommand;
#[cfg(feature = "test-support")]
pub mod group;
#[cfg(not(feature = "test-support"))]
mod group;
pub use group::RecordedVoiceGroup;
#[cfg(feature = "test-support")]
pub mod graph;
#[cfg(not(feature = "test-support"))]
mod graph;
#[cfg(feature = "test-support")]
pub mod graph_inputs;
#[cfg(not(feature = "test-support"))]
pub(crate) mod graph_inputs;
pub use graph::{RecordedGraph, RecordedGraphReplacement};
#[cfg(feature = "test-support")]
pub mod graph_replacement;
#[cfg(not(feature = "test-support"))]
mod graph_replacement;
pub use graph_replacement::RecordedGraphReplacementState;
#[cfg(feature = "test-support")]
pub mod graph_clips;
#[cfg(not(feature = "test-support"))]
mod graph_clips;
pub use graph_clips::{RecordedGraphAsset, RecordedGraphClip, RecordedGraphClipSource};
#[cfg(feature = "test-support")]
pub mod graph_replay;
#[cfg(not(feature = "test-support"))]
pub(crate) mod graph_replay;
#[cfg(feature = "test-support")]
pub mod schedule;
#[cfg(not(feature = "test-support"))]
mod schedule;
#[cfg(feature = "test-support")]
pub mod spatializers;
#[cfg(not(feature = "test-support"))]
pub(crate) mod spatializers;
pub use schedule::{
    RecordedSnapshotLayer, RecordedSnapshotMix, RecordedSnapshotRamp, RecordedTimedCommand,
};
pub use spatializers::RecordedSpatializers;
#[cfg(feature = "test-support")]
pub mod replay;
#[cfg(not(feature = "test-support"))]
mod replay;
pub use replay::AudioCommandReplay;

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(bound = "")]
pub struct MixerCaptureDocument<
    H: acacia_audio_clock::ports::ControlHost = acacia_audio_source_graph::MixerHost,
>(std::marker::PhantomData<H>);

type MixerCheckpointVoice<GraphDefinition> =
    RecordedPreparedVoice<RecordedPlayback<GraphDefinition>>;
pub(crate) type MixerCheckpoint<GraphDefinition> = RecordedMixerState<
    RecordedBusGraph,
    Vec<Option<RecordedMixerVoice<MixerCheckpointVoice<GraphDefinition>>>>,
    Vec<Option<RecordedSpatialVoice>>,
    acacia_audio_spatial::reverb_zone::RecordedReverbZones,
    acacia_audio_core::SpeakerLayout,
    Vec<u8>,
    Vec<RecordedGroupCheckpoint>,
    Vec<Option<RecordedTransition<Vec<MixerCheckpointVoice<GraphDefinition>>>>>,
>;

/// The engine's capture envelope for one queued command.
type Envelope =
    acacia_audio_capture_api::CapturedCommand<AudioCommand, acacia_audio_mixer::mixer::MixerEngine>;

impl<H: acacia_audio_clock::ports::ControlHost> CaptureDocument for MixerCaptureDocument<H> {
    type AnalyzerObservation = RecordedAnalyzerObservation;
    type Checkpoint =
        MixerCheckpoint<acacia_audio_source_graph::definition::SourceGraphDefinition<H>>;
    type Command =
        RecordedAudioCommand<acacia_audio_source_graph::definition::SourceGraphDefinition<H>>;
    type Config = acacia_audio_mixer::AudioConfig;
    type GraphInput = RecordedGraphInput;
    type StreamObservation = RecordedStreamObservation;
}

/// Control-thread capture. Stopping seals new commands and render blocks;
/// inputs to an already rendering graph remain captured until its block finishes.
/// Pending receipts can still settle and be observed with `snapshot` afterward.
pub struct AudioCommandCapture {
    #[cfg(feature = "test-support")]
    pub slot: Arc<CaptureSlot>,
    #[cfg(not(feature = "test-support"))]
    slot: Arc<CaptureSlot>,
    #[cfg(feature = "test-support")]
    pub shared: Arc<Shared>,
    #[cfg(not(feature = "test-support"))]
    shared: Arc<Shared>,
}

impl AudioCommandCapture {
    pub fn stop(&self) {
        self.slot.stop(&self.shared, false);
    }

    pub fn snapshot(&self) -> AudioCommandCaptureLog<MixerCaptureDocument> {
        let data = self
            .shared
            .data
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut status = data.status.clone();
        let (render_blocks, pending, missed) = self.shared.timeline.snapshot();
        status.pending_render_blocks = pending;
        status.missed_render_blocks = missed;
        let commands = data
            .records
            .iter()
            .map(|record| {
                let (disposition, application) = record.receipt.read();
                match disposition {
                    AudioCommandDisposition::Queued => status.queued += 1,
                    AudioCommandDisposition::Dispatched => status.dispatched += 1,
                    AudioCommandDisposition::Rejected => status.rejected += 1,
                    AudioCommandDisposition::Discarded => status.discarded += 1,
                }
                let mut command = record.command.decode();
                if let (RecordedAudioCommand::Group { group }, Some(observed)) =
                    (&mut command, &record.group)
                {
                    group.gate = observed.recorded();
                }
                if let (RecordedAudioCommand::Transition { transition }, Some(observed)) =
                    (&mut command, &record.transition)
                {
                    observed.update(transition);
                }
                AudioCommandRecord::<MixerCaptureDocument> {
                    sequence: record.sequence,
                    submitted_dsp_sample: record.sample,
                    command,
                    disposition,
                    application,
                }
            })
            .collect();
        let graph_inputs = graph_inputs::snapshot(&data, &mut status);
        let inputs = self.shared.inputs.snapshot();
        status.input_bytes = inputs.bytes;
        status.missed_input_observations = inputs.missed;
        status.pending_input_observations = inputs.pending;
        let (checkpoint_status, checkpoint_bytes, checkpoint) = self.shared.checkpoint.snapshot();
        status.checkpoint = checkpoint_status;
        status.checkpoint_bytes = checkpoint_bytes;
        AudioCommandCaptureLog {
            checkpoint,
            stream_observations: inputs.streams,
            analyzer_observations: inputs.analyzers,
            sample_rate: self.shared.sample_rate,
            start_dsp_sample: self.shared.start_sample,
            runtime_generation: self.shared.generation,
            config: self.shared.config.clone(),
            status,
            commands,
            graph_inputs,
            render_blocks,
        }
    }
}

impl Drop for AudioCommandCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

struct PendingRecord {
    transition: Option<transition::TransitionObserver>,
    group: Option<Arc<acacia_audio_voice::voice::group::GroupStart>>,
    sequence: u64,
    sample: u64,
    command: commands::EncodedCommand,
    receipt: Arc<acacia_audio_capture_api::Receipt>,
}
test_access! {

struct Data {
    options: AudioCommandCaptureOptions,
    status: AudioCommandCaptureStatus,
    records: Vec<PendingRecord>,
    graph_inputs: Vec<graph_inputs::PendingGraphInput>,
}
}

test_access! {

struct Shared {
    checkpoint: Arc<checkpoint::Checkpoint>,
    inputs: Arc<observations::InputCaptureBuffer>,
    config: acacia_audio_mixer::mixer::graph::config::PreparedConfig,
#[cfg(feature="test-support")]
    pub timeline: Arc<Timeline>,
#[cfg(not(feature="test-support"))]
    timeline: Arc<Timeline>,
    sample_rate: u32,
    start_sample: u64,
    generation: u64,
    data: Mutex<Data>,
    memory: acacia_audio_core::AudioMemory,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

#[derive(Default)]
pub struct CaptureSlot {
    owner: Mutex<Weak<Shared>>,
}

impl CaptureSlot {
    pub fn start(
        self: &Arc<Self>,
        options: AudioCommandCaptureOptions,
        config: &acacia_audio_mixer::AudioConfig,
        memory: &acacia_audio_core::AudioMemory,
        start_sample: u64,
        generation: u64,
        send: impl FnOnce(AudioCommand) -> Result<(), AudioError>,
    ) -> Result<AudioCommandCapture, AudioError> {
        if !(1..=1_000_000).contains(&options.max_commands)
            || !(256..=256 * 1024 * 1024).contains(&options.max_checkpoint_bytes)
            || !(256..=256 * 1024 * 1024).contains(&options.max_input_bytes)
            || !(256..=256 * 1024 * 1024).contains(&options.max_payload_bytes)
            || !(1..=1_000_000).contains(&options.max_render_blocks)
        {
            return Err(AudioError::InvalidParameter {
                name: "command capture limits",
                reason: "requires 1..=1000000 commands/blocks and 256 bytes..=256 MiB",
            });
        }
        let mut owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        if owner
            .upgrade()
            .is_some_and(|shared| shared.timeline.active() || shared.timeline.has_inflight())
        {
            return Err(AudioError::InvalidParameter {
                name: "command capture",
                reason: "a capture is recording or finishing an in-flight render block",
            });
        }
        let storage = acacia_audio_capture_api::storage::reserve::<
            Shared,
            (PendingRecord, graph_inputs::PendingGraphInput),
        >(options.max_commands, memory)?;
        let begin_storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Recording,
            size_of::<Envelope>() as u64,
        )?;
        let config = acacia_audio_mixer::mixer::graph::config::PreparedConfig::new(config, memory)?;
        let timeline = Arc::new(Timeline::new(options.max_render_blocks, memory)?);
        let inputs = Arc::new(observations::InputCaptureBuffer::new(
            options.max_input_bytes,
            Arc::clone(&timeline),
            memory,
        )?);
        let shared = Arc::new(Shared {
            checkpoint: Arc::new(checkpoint::Checkpoint::new(
                options.max_checkpoint_bytes,
                Arc::clone(&inputs),
                memory,
            )?),
            inputs,
            timeline,
            sample_rate: config.sample_rate,
            config,
            start_sample,
            generation,
            data: Mutex::new(Data {
                options,
                status: AudioCommandCaptureStatus {
                    recording: true,
                    ..Default::default()
                },
                records: Vec::with_capacity(options.max_commands),
                graph_inputs: Vec::with_capacity(options.max_commands),
            }),
            memory: memory.clone(),
            _storage: storage,
        });
        let begin = AudioCommand::Captured(Box::new(Envelope {
            command: None,
            checkpoint: Some(shared.checkpoint.clone()),
            receipt: Arc::clone(&shared.checkpoint.receipt),
            timeline: Arc::clone(&shared.timeline),
            storage: begin_storage,
        }));
        send(begin)?;
        *owner = Arc::downgrade(&shared);
        Ok(AudioCommandCapture {
            slot: Arc::clone(self),
            shared,
        })
    }

    fn stop(&self, shared: &Arc<Shared>, runtime_changed: bool) {
        let _owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        shared.timeline.stop();
        let mut data = shared.data.lock().unwrap_or_else(PoisonError::into_inner);
        data.status.recording = false;
        data.status.runtime_changed |= runtime_changed;
    }

    pub fn retire(&self) {
        let shared = self
            .owner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .upgrade();
        if let Some(shared) =
            shared.filter(|shared| shared.timeline.active() || shared.timeline.has_inflight())
        {
            self.stop(&shared, true);
        }
    }
}

impl acacia_audio_capture_api::CommandRecorder<AudioCommand> for CaptureSlot {
    #[allow(clippy::result_large_err)]
    fn submit(
        &self,
        mut command: AudioCommand,
        sample: u64,
        send: &mut dyn FnMut(AudioCommand) -> Result<(), AudioCommand>,
    ) -> Result<(), AudioCommand> {
        // Only producers touch these locks. Keep ordering and queue admission
        // in the same critical section, including concurrent cloned sinks.
        let owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(shared) = owner.upgrade() else {
            return send(command);
        };
        if !shared.timeline.active() {
            return send(command);
        }
        let mut data = shared.data.lock().unwrap_or_else(PoisonError::into_inner);
        graph::prepare_capture(&mut command);
        stream::attach(&mut command, &shared.inputs);
        analyzers::attach(&mut command, Some(&shared.inputs));
        let encoded = (data.records.len() + data.graph_inputs.len() < data.options.max_commands)
            .then(|| {
                commands::encode(
                    &command,
                    data.options.max_payload_bytes - data.status.payload_bytes,
                    &shared.memory,
                )
            })
            .flatten()
            .and_then(|(recorded, bytes)| {
                let receipt = acacia_audio_capture_api::Receipt::new(&shared.memory).ok()?;
                let storage = shared
                    .memory
                    .reserve(
                        acacia_audio_core::AudioMemoryCategory::Recording,
                        size_of::<Envelope>() as u64,
                    )
                    .ok()?;
                Some((recorded, bytes, Arc::new(receipt), storage))
            });
        let Some((recorded, bytes, receipt, storage)) = encoded else {
            stream::detach(&mut command);
            analyzers::attach(&mut command, None);
            send(command)?;
            data.status.accepted_commands += 1;
            data.status.missed_commands += 1;
            return Ok(());
        };
        if recorded.kind == commands::Kind::Unavailable {
            stream::detach(&mut command);
            analyzers::attach(&mut command, None);
        }
        let group = match &command {
            AudioCommand::PlayGroup(group) if recorded.kind == commands::Kind::Group => {
                Some(Arc::clone(&group.start))
            }
            _ => None,
        };
        let transition = match &command {
            AudioCommand::TransitionGroup(group) if recorded.kind == commands::Kind::Transition => {
                Some(transition::TransitionObserver::capture(group))
            }
            _ => None,
        };
        let wrapped = AudioCommand::Captured(Box::new(Envelope {
            checkpoint: None,
            command: Some(command),
            receipt: Arc::clone(&receipt),
            timeline: Arc::clone(&shared.timeline),
            storage,
        }));
        if let Err(returned) = send(wrapped) {
            let mut returned = match returned {
                AudioCommand::Captured(mut returned) => returned
                    .command
                    .take()
                    .expect("queued command owns payload"),
                other => other,
            };
            stream::detach(&mut returned);
            analyzers::attach(&mut returned, None);
            return Err(returned);
        }
        let sequence = data.status.accepted_commands;
        data.status.accepted_commands += 1;
        data.status.payload_bytes += bytes;
        data.status.unavailable += usize::from(recorded.kind == commands::Kind::Unavailable);
        data.records.push(PendingRecord {
            transition,
            group,
            sequence,
            sample,
            command: recorded,
            receipt,
        });
        Ok(())
    }
}

impl acacia_audio_capture_api::AudioCommandCaptureInternal for AudioCommandCapture {
    #[cfg(feature = "ffi")]
    fn memory(&self) -> &acacia_audio_core::AudioMemory {
        &self.shared.memory
    }
}

pub mod host;
