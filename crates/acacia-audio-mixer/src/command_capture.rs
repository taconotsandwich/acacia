use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use serde::{Deserialize, Serialize};

use crate::AudioCommand;
use acacia_audio_core::AudioError;

#[cfg(feature = "test-support")]
pub mod analyzers;
#[cfg(not(feature = "test-support"))]
pub(crate) mod analyzers;
#[cfg(feature = "test-support")]
pub mod checkpoint;
#[cfg(not(feature = "test-support"))]
pub(crate) mod checkpoint;
#[cfg(feature = "test-support")]
pub mod observations;
#[cfg(not(feature = "test-support"))]
mod observations;
#[cfg(feature = "test-support")]
pub mod storage;
#[cfg(not(feature = "test-support"))]
mod storage;
pub use crate::mixer::state::checkpoint::{RecordedMixerState, RecordedMixerVoice};
pub use crate::spatial::{
    occlusion::RecordedOcclusionFilter,
    voice::{RecordedSpatialListener, RecordedSpatialVoice},
};
pub use checkpoint::{AudioCheckpointStatus, RecordedGroupCheckpoint};
#[cfg(feature = "test-support")]
pub mod stream;
#[cfg(not(feature = "test-support"))]
pub(crate) mod stream;
pub use analyzers::{
    AnalyzerRecording, RecordedAnalyzer, RecordedAnalyzerBlock, RecordedAnalyzerCommand,
    RecordedAnalyzerDefinition, RecordedAnalyzerEvent, RecordedAnalyzerObservation,
    RecordedClipWrite, RecordedFileWrite,
};
pub use stream::{
    RecordedStream, RecordedStreamEvent, RecordedStreamObservation, RecordedStreamReadStatus,
    RecordedStreamReplacement,
};

#[cfg(feature = "test-support")]
pub mod commands;
#[cfg(not(feature = "test-support"))]
mod commands;
#[cfg(feature = "test-support")]
pub mod decision;
#[cfg(not(feature = "test-support"))]
pub(crate) mod decision;
pub mod json;
pub use decision::RecordedDecision;
#[cfg(feature = "test-support")]
pub mod transition_voice;
#[cfg(not(feature = "test-support"))]
pub(crate) mod transition_voice;
pub use transition_voice::{
    RecordedFade, RecordedPendingSeek, RecordedPendingStop, RecordedPreparedVoice,
    RecordedReverbSends, RecordedStreamRoute, RecordedVoiceTransport,
};
#[cfg(feature = "test-support")]
pub mod transition;
#[cfg(not(feature = "test-support"))]
pub(crate) mod transition;
pub use crate::event::transition_status::RecordedTransitionProgress;
pub use commands::RecordedAudioCommand;
pub use transition::{
    RecordedTransition, RecordedTransitionBridge, RecordedTransitionBridgeState,
    RecordedTransitionCheckpoint,
};
#[cfg(feature = "test-support")]
pub mod receipt;
#[cfg(not(feature = "test-support"))]
pub(crate) mod receipt;
pub use receipt::CapturedCommand;
#[cfg(feature = "test-support")]
pub mod timeline;
#[cfg(not(feature = "test-support"))]
pub(crate) mod timeline;
pub use timeline::AudioRecordedRenderBlock;
#[cfg(feature = "test-support")]
pub mod source;
#[cfg(not(feature = "test-support"))]
mod source;
pub use crate::midi::sampler::recording::RecordedMidiSampler;
pub use source::{RecordedPlayback, RecordedSource, RecordedTimeStretch, RecordedVoiceStart};
#[cfg(feature = "test-support")]
pub mod effects;
#[cfg(not(feature = "test-support"))]
mod effects;
#[cfg(feature = "test-support")]
pub mod processor_snapshot;
#[cfg(not(feature = "test-support"))]
pub(crate) mod processor_snapshot;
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
pub use bus_graph::{
    RecordedBus, RecordedBusGraph, RecordedModulator, RecordedSidechainHistory, RecordedVca,
};
#[cfg(feature = "test-support")]
pub mod mixer;
#[cfg(not(feature = "test-support"))]
mod mixer;
pub use mixer::{RecordedMixerCommand, RecordedReverbZones};
#[cfg(feature = "test-support")]
pub mod group;
#[cfg(not(feature = "test-support"))]
mod group;
pub use group::{RecordedGroupGate, RecordedVoiceGroup};
#[cfg(feature = "test-support")]
pub mod graph_inputs;
#[cfg(not(feature = "test-support"))]
pub(crate) mod graph_inputs;
pub use graph_inputs::{GraphInputApplication, GraphInputDisposition, RecordedGraphInput};
#[cfg(feature = "test-support")]
pub mod graph;
#[cfg(not(feature = "test-support"))]
mod graph;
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
    RecordedDeadline, RecordedDeadlineUpdate, RecordedScheduledTime, RecordedSnapshotLayer,
    RecordedSnapshotMix, RecordedSnapshotRamp, RecordedTimedCommand,
};
pub use spatializers::RecordedSpatializers;
#[cfg(feature = "test-support")]
pub mod replay;
#[cfg(not(feature = "test-support"))]
mod replay;
pub use replay::AudioCommandReplay;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AudioCommandCaptureOptions {
    pub max_checkpoint_bytes: usize,
    pub max_input_bytes: usize,
    pub max_commands: usize,
    pub max_payload_bytes: usize,
    pub max_render_blocks: usize,
}

impl Default for AudioCommandCaptureOptions {
    fn default() -> Self {
        Self {
            max_checkpoint_bytes: 16 * 1024 * 1024,
            max_input_bytes: 16 * 1024 * 1024,
            max_commands: 4096,
            max_payload_bytes: 16 * 1024 * 1024,
            max_render_blocks: 65536,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioCommandDisposition {
    Queued,
    /// The mixer dispatched the command; a voice may still reject its start.
    Dispatched,
    /// The mixer rejected the command's prepared shape before dispatch.
    Rejected,
    /// The queue/runtime dropped the command before dispatch.
    Discarded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioCommandApplication {
    pub mixer: u64,
    pub order: u64,
    pub render_block: u64,
    /// Valid output frames requested, including blocks rendered while paused.
    pub render_frame: u64,
    pub dsp_sample: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioCommandRecord {
    pub sequence: u64,
    pub submitted_dsp_sample: u64,
    pub command: RecordedAudioCommand,
    pub disposition: AudioCommandDisposition,
    pub application: Option<AudioCommandApplication>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AudioCommandCaptureStatus {
    pub checkpoint: AudioCheckpointStatus,
    pub checkpoint_bytes: usize,
    pub input_bytes: usize,
    pub missed_input_observations: usize,
    pub pending_input_observations: bool,
    pub recording: bool,
    pub accepted_commands: u64,
    pub missed_commands: u64,
    pub accepted_graph_inputs: u64,
    pub missed_graph_inputs: u64,
    pub queued_graph_inputs: usize,
    pub applied_graph_inputs: usize,
    pub discarded_graph_inputs: usize,
    pub payload_bytes: usize,
    pub queued: usize,
    pub dispatched: usize,
    pub rejected: usize,
    pub discarded: usize,
    pub unavailable: usize,
    pub runtime_changed: bool,
    pub pending_render_blocks: usize,
    pub missed_render_blocks: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioCommandCaptureLog {
    pub checkpoint: Option<RecordedMixerState>,
    pub analyzer_observations: Vec<RecordedAnalyzerObservation>,
    pub stream_observations: Vec<RecordedStreamObservation>,
    pub sample_rate: u32,
    pub start_dsp_sample: u64,
    pub runtime_generation: u64,
    pub config: crate::AudioConfig,
    pub status: AudioCommandCaptureStatus,
    pub commands: Vec<AudioCommandRecord>,
    pub graph_inputs: Vec<RecordedGraphInput>,
    pub render_blocks: Vec<AudioRecordedRenderBlock>,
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

    pub fn snapshot(&self) -> AudioCommandCaptureLog {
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
                AudioCommandRecord {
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
    group: Option<Arc<crate::voice::group::GroupStart>>,
    sequence: u64,
    sample: u64,
    command: commands::EncodedCommand,
    receipt: Arc<receipt::Receipt>,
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
    config: crate::mixer::graph::config::PreparedConfig,
#[cfg(feature="test-support")]
    pub timeline: Arc<timeline::Timeline>,
#[cfg(not(feature="test-support"))]
    timeline: Arc<timeline::Timeline>,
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
        config: &crate::AudioConfig,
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
        let storage = storage::reserve::<Shared, (PendingRecord, graph_inputs::PendingGraphInput)>(
            options.max_commands,
            memory,
        )?;
        let begin_storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Recording,
            size_of::<CapturedCommand>() as u64,
        )?;
        let config = crate::mixer::graph::config::PreparedConfig::new(config, memory)?;
        let timeline = Arc::new(timeline::Timeline::new(options.max_render_blocks, memory)?);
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
        let begin = AudioCommand::Captured(Box::new(CapturedCommand {
            command: None,
            checkpoint: Some(Arc::clone(&shared.checkpoint)),
            receipt: Arc::clone(&shared.checkpoint.receipt),
            timeline: Arc::clone(&shared.timeline),
            _storage: begin_storage,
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

    #[allow(clippy::result_large_err)]
    pub(crate) fn submit(
        &self,
        mut command: AudioCommand,
        sample: u64,
        send: impl FnOnce(AudioCommand) -> Result<(), AudioCommand>,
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
                let receipt = receipt::Receipt::new(&shared.memory).ok()?;
                let storage = shared
                    .memory
                    .reserve(
                        acacia_audio_core::AudioMemoryCategory::Recording,
                        size_of::<CapturedCommand>() as u64,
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
        let wrapped = AudioCommand::Captured(Box::new(CapturedCommand {
            checkpoint: None,
            command: Some(command),
            receipt: Arc::clone(&receipt),
            timeline: Arc::clone(&shared.timeline),
            _storage: storage,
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

pub trait AudioCommandCaptureInternal: Sized {
    #[cfg(feature = "ffi")]
    fn memory(&self) -> &acacia_audio_core::AudioMemory;
}

impl AudioCommandCaptureInternal for AudioCommandCapture {
    #[cfg(feature = "ffi")]
    fn memory(&self) -> &acacia_audio_core::AudioMemory {
        &self.shared.memory
    }
}
