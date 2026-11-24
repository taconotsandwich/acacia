use super::{
    AudioCommandCaptureLog, AudioCommandDisposition, GraphInputApplication, GraphInputDisposition,
    RecordedAudioCommand, RecordedGraphInput, RecordedSource,
};

use crate::source_graph::runtime::prepare::storage::Storage;

use crate::{GraphSignal, GraphValue};
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{
    MemoryReservation, arc_storage_bytes, buffer::DspBuffer, vector::DspVec,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
test_access! {

pub(crate) struct ReplayContext {
#[cfg(feature="test-support")]
    pub analyzers: super::analyzers::AnalyzerReplayRegistry,
#[cfg(not(feature="test-support"))]
    pub(crate) analyzers: super::analyzers::AnalyzerReplayRegistry,
#[cfg(feature="test-support")]
    pub streams: super::stream::StreamReplayRegistry,
#[cfg(not(feature="test-support"))]
    pub(super) streams: super::stream::StreamReplayRegistry,
#[cfg(feature="test-support")]
    pub decision_failure: Arc<ReplayFailure>,
#[cfg(not(feature="test-support"))]
    pub(crate) decision_failure: Arc<ReplayFailure>,
#[cfg(feature="test-support")]
    pub schedule: acacia_audio_clock::clock::deadline::ReplaySchedule,
#[cfg(not(feature="test-support"))]
    pub(crate) schedule: acacia_audio_clock::clock::deadline::ReplaySchedule,
#[cfg(feature="test-support")]
    pub graphs: GraphReplayRegistry,
#[cfg(not(feature="test-support"))]
    pub(super) graphs: GraphReplayRegistry,
}
}

impl ReplayContext {
    pub(super) fn failed(&self) -> bool {
        self.graphs.failed()
            || self.analyzers.failed()
            || self.streams.failed()
            || self.decision_failure.value.load(Ordering::Relaxed)
    }
}
test_access! {

#[derive(Debug)]
pub(crate) struct ReplayFailure {
#[cfg(feature="test-support")]
    pub value: AtomicBool,
#[cfg(not(feature="test-support"))]
    pub(crate) value: AtomicBool,
    _storage: MemoryReservation,
}
}

impl ReplayFailure {
    test_access! {
        pub(super) fn new(memory: &acacia_audio_core::AudioMemory) -> Result<Arc<Self>, AudioError> {
            let storage = memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Dsp,
                arc_storage_bytes::<Self>() as u64,
            )?;
            Ok(Arc::new(Self {
                value: AtomicBool::new(false),
                _storage: storage,
            }))
        }
    }
}
test_access! {

pub(super) struct GraphReplayRegistry {
#[cfg(feature="test-support")]
    pub memory: acacia_audio_core::AudioMemory,
#[cfg(not(feature="test-support"))]
    pub(super) memory: acacia_audio_core::AudioMemory,
    inputs: DspBuffer<Option<(u64, GraphInputs)>>,
    failed: Arc<ReplayFailure>,
}
}

struct GraphInputs {
    applications: DspBuffer<ReplayInput>,
    recorded: DspBuffer<RecordedGraphInput>,
}

#[derive(Debug, Clone, Copy)]
struct ReplayInput {
    input: usize,
    value: Option<GraphValue>,
    application: GraphInputApplication,
}

#[derive(Debug)]
pub(crate) struct ReplayGraphInputs {
    inputs: DspBuffer<ReplayInput>,
    recorded: DspBuffer<RecordedGraphInput>,
    cursor: usize,
    failed: Arc<ReplayFailure>,
}

impl ReplayGraphInputs {
    fn next(
        &mut self,
        tick: u64,
        dsp_sample: u64,
        order: u64,
    ) -> Option<(usize, Option<GraphValue>)> {
        let next = self.inputs.get(self.cursor)?;
        if next.application.sample_index > tick {
            return None;
        }
        if next.application.sample_index != tick
            || next.application.dsp_sample != dsp_sample
            || next.application.order < order
        {
            self.failed.value.store(true, Ordering::Relaxed);
            return None;
        }
        if next.application.order > order {
            return None;
        }
        self.cursor += 1;
        Some((next.input, next.value))
    }
    test_access! {

        pub(crate) fn apply(
            &mut self,
            tick: u64,
            dsp_sample: u64,
            order: &mut u64,
            mut set: impl FnMut(usize, Option<GraphValue>),
        ) {
            while let Some((index, value)) = self.next(tick, dsp_sample, *order) {
                set(index, value);
                *order += 1;
            }
        }
    }

    pub(crate) fn finish_sample(&self, tick: u64) {
        if self
            .inputs
            .get(self.cursor)
            .is_some_and(|next| next.application.sample_index <= tick)
        {
            self.failed.value.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn restore_position(
        &mut self,
        tick: u64,
        order: u64,
    ) -> Result<(), acacia_audio_effects::DspSnapshotError> {
        for event in &self.inputs {
            if (event.application.sample_index < tick) != (event.application.order < order) {
                return Err(acacia_audio_effects::DspSnapshotError::InvalidState);
            }
        }
        self.cursor = self
            .inputs
            .partition_point(|event| event.application.sample_index < tick);
        Ok(())
    }

    pub(crate) fn contains_pending(
        &self,
        id: u64,
        at: u64,
        input: usize,
        value: Option<GraphValue>,
        tick: u64,
    ) -> Result<bool, acacia_audio_effects::DspSnapshotError> {
        let Ok(index) = self.recorded.binary_search_by_key(&id, |record| record.id) else {
            return Ok(false);
        };
        let record = &self.recorded[index];
        let equal = match (record.value, value) {
            (Some(GraphValue::Float(a)), Some(GraphValue::Float(b))) => a.to_bits() == b.to_bits(),
            (a, b) => a == b,
        };
        if record.at != at
            || record.input != input
            || !equal
            || record
                .application
                .is_some_and(|application| application.sample_index < tick)
        {
            return Err(acacia_audio_effects::DspSnapshotError::InvalidState);
        }
        Ok(true)
    }
}

impl GraphReplayRegistry {
    test_access! {
        pub(super) fn new(
            log: &AudioCommandCaptureLog,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, AudioError> {
            let mut layouts = DspVec::default();
            let mut register = |graph: &super::RecordedGraph| -> Result<(), AudioError> {
                let index = match layouts.binary_search_by_key(&graph.id, |(id, _, _)| *id) {
                    Ok(_) => return Err(super::replay::invalid("duplicate recorded graph identity")),
                    Err(index) => index,
                };
                let insertion = layouts.prepare_insert(index, 1, memory)?;
                let storage = Storage::admit(&graph.definition, memory)?;
                graph.validate(log.sample_rate)?;
                let layout = graph
                    .definition
                    .validate(None)
                    .map_err(AudioError::InvalidGraph)?;
                insertion.commit(std::iter::once((graph.id, layout, storage)));
                Ok(())
            };
            if let Some(checkpoint) = &log.checkpoint {
                for voice in checkpoint.voices() {
                    register_source(&voice.playback.source, &mut register)?;
                }
            }
            for record in &log.commands {
                if record.disposition != AudioCommandDisposition::Dispatched {
                    continue;
                }
                match &record.command {
                    RecordedAudioCommand::Playback { playback } => {
                        register_source(&playback.source, &mut register)?;
                    }
                    RecordedAudioCommand::GraphReplacement { replacement } => {
                        register(&replacement.graph)?
                    }
                    RecordedAudioCommand::Group { group } => {
                        for voice in &group.voices {
                            register_source(&voice.source, &mut register)?;
                        }
                    }
                    RecordedAudioCommand::Transition { transition } => {
                        for voice in &transition.voices {
                            register_source(&voice.playback.source, &mut register)?;
                        }
                    }
                    _ => {}
                }
            }
            let mut identities = DspBuffer::try_from_fn(log.graph_inputs.len(), memory, |index| {
                let record = &log.graph_inputs[index];
                validate_record(record, index)?;
                Ok(record.id)
            })?;
            identities.sort_unstable();
            if identities.windows(2).any(|pair| pair[0] == pair[1]) {
                return Err(super::replay::invalid(
                    "duplicate recorded graph input identity",
                ));
            }
            drop(identities);
            for record in &log.graph_inputs {
                let Ok(index) = layouts.binary_search_by_key(&record.graph_id, |(id, _, _)| *id) else {
                    if record.disposition == GraphInputDisposition::Applied {
                        return Err(super::replay::invalid(
                            "graph input requires an unrecorded graph",
                        ));
                    }
                    continue;
                };
                if layouts[index]
                    .1
                    .inputs
                    .get(record.input)
                    .map(|pin| pin.signal)
                    != Some(
                        record
                            .value
                            .map_or(GraphSignal::Trigger, GraphValue::signal),
                    )
                {
                    return Err(super::replay::invalid(
                        "recorded graph input has an invalid pin or type",
                    ));
                }
            }
            let inputs = DspBuffer::try_from_fn(layouts.len(), memory, |index| {
                let id = layouts[index].0;
                let mut records = log
                    .graph_inputs
                    .iter()
                    .filter(|record| record.graph_id == id);
                let mut recorded = DspBuffer::try_from_fn(records.clone().count(), memory, |_| {
                    Ok(records.next().expect("counted graph inputs").clone())
                })?;
                let mut events = recorded.iter().filter_map(|record| {
                    record.application.map(|application| ReplayInput {
                        input: record.input,
                        value: record.value,
                        application,
                    })
                });
                let mut applications = DspBuffer::try_from_fn(events.clone().count(), memory, |_| {
                    Ok(events.next().expect("counted graph applications"))
                })?;
                applications.sort_unstable_by_key(|event| event.application.order);
                let mut tick = 0;
                let mut previous_order = None;
                for event in applications.iter() {
                    if previous_order.is_some_and(|order| event.application.order <= order)
                        || event.application.sample_index < tick
                    {
                        return Err(super::replay::invalid(
                            "graph input history is incomplete or unordered",
                        ));
                    }
                    tick = event.application.sample_index;
                    previous_order = Some(event.application.order);
                }
                recorded.sort_unstable_by_key(|record| record.id);
                Ok(Some((
                    id,
                    GraphInputs {
                        applications,
                        recorded,
                    },
                )))
            })?;
            Ok(Self {
                memory: memory.clone(),
                inputs,
                failed: ReplayFailure::new(memory)?,
            })
        }
    }

    pub(super) fn take(&mut self, id: u64) -> Result<ReplayGraphInputs, AudioError> {
        let (_, inputs) = self
            .inputs
            .iter_mut()
            .find(|entry| entry.as_ref().is_some_and(|(key, _)| *key == id))
            .and_then(Option::take)
            .ok_or_else(|| super::replay::invalid("graph replay identity already consumed"))?;
        Ok(ReplayGraphInputs {
            inputs: inputs.applications,
            recorded: inputs.recorded,
            cursor: 0,
            failed: Arc::clone(&self.failed),
        })
    }

    pub(super) fn failed(&self) -> bool {
        self.failed.value.load(Ordering::Relaxed)
    }
}

fn validate_record(record: &RecordedGraphInput, sequence: usize) -> Result<(), AudioError> {
    if record.sequence != sequence as u64
        || record.id == 0
        || record.graph_id == 0
        || matches!(record.value, Some(GraphValue::Float(value)) if !value.is_finite())
    {
        return Err(super::replay::invalid("invalid recorded graph input"));
    }
    match (record.disposition, record.application) {
        (GraphInputDisposition::Applied, Some(at)) if at.dsp_sample >= record.at => Ok(()),
        (GraphInputDisposition::Queued | GraphInputDisposition::Discarded, None) => Ok(()),
        _ => Err(super::replay::invalid(
            "graph input outcome and receipt disagree",
        )),
    }
}

fn register_source(
    source: &RecordedSource,
    register: &mut impl FnMut(&super::RecordedGraph) -> Result<(), AudioError>,
) -> Result<(), AudioError> {
    if let RecordedSource::Graph { graph, replacement } = source {
        register(graph)?;
        if let Some(replacement) = replacement {
            register(&replacement.graph)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/command_capture/graph_replay_memory.rs"]
mod memory_tests;
