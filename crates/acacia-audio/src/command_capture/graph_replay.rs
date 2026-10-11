use super::{
    AudioCommandCaptureLog, AudioCommandDisposition, GraphInputApplication, GraphInputDisposition,
    RecordedAudioCommand, RecordedGraphInput, RecordedSource,
};
use crate::{AudioError, GraphSignal, GraphValue};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(crate) struct ReplayContext {
    pub(crate) analyzers: super::analyzers::AnalyzerReplayRegistry,
    pub(super) streams: super::stream::StreamReplayRegistry,
    pub(crate) decision_failure: Arc<AtomicBool>,
    pub(crate) schedule: crate::clock::deadline::ReplaySchedule,
    pub(super) graphs: GraphReplayRegistry,
}

impl ReplayContext {
    pub(super) fn failed(&self) -> bool {
        self.graphs.failed()
            || self.analyzers.failed()
            || self.streams.failed()
            || self.decision_failure.load(Ordering::Relaxed)
    }
}

pub(super) struct GraphReplayRegistry {
    pub(super) memory: crate::AudioMemory,
    inputs: BTreeMap<u64, GraphInputs>,
    failed: Arc<AtomicBool>,
}

#[derive(Default)]
struct GraphInputs {
    applications: Vec<ReplayInput>,
    recorded: BTreeMap<u64, RecordedGraphInput>,
}

#[derive(Debug, Clone, Copy)]
struct ReplayInput {
    input: usize,
    value: Option<GraphValue>,
    application: GraphInputApplication,
}

#[derive(Debug)]
pub(crate) struct ReplayGraphInputs {
    inputs: Box<[ReplayInput]>,
    recorded: BTreeMap<u64, RecordedGraphInput>,
    cursor: usize,
    failed: Arc<AtomicBool>,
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
            self.failed.store(true, Ordering::Relaxed);
            return None;
        }
        if next.application.order > order {
            return None;
        }
        self.cursor += 1;
        Some((next.input, next.value))
    }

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

    pub(crate) fn finish_sample(&self, tick: u64) {
        if self
            .inputs
            .get(self.cursor)
            .is_some_and(|next| next.application.sample_index <= tick)
        {
            self.failed.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn restore_position(
        &mut self,
        tick: u64,
        order: u64,
    ) -> Result<(), crate::DspSnapshotError> {
        for event in &self.inputs {
            if (event.application.sample_index < tick) != (event.application.order < order) {
                return Err(crate::DspSnapshotError::InvalidState);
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
    ) -> Result<bool, crate::DspSnapshotError> {
        let Some(record) = self.recorded.get(&id) else {
            return Ok(false);
        };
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
            return Err(crate::DspSnapshotError::InvalidState);
        }
        Ok(true)
    }
}

impl GraphReplayRegistry {
    pub(super) fn new(
        log: &AudioCommandCaptureLog,
        memory: &crate::AudioMemory,
    ) -> Result<Self, AudioError> {
        let mut layouts = BTreeMap::new();
        let mut register = |graph: &super::RecordedGraph| -> Result<(), AudioError> {
            graph.validate(log.sample_rate)?;
            let layout = graph
                .definition
                .validate(None)
                .map_err(AudioError::InvalidGraph)?;
            if layouts.insert(graph.id, layout).is_some() {
                return Err(super::replay::invalid("duplicate recorded graph identity"));
            }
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
        let mut inputs: BTreeMap<u64, GraphInputs> = layouts
            .keys()
            .map(|id| (*id, GraphInputs::default()))
            .collect();
        let mut identities = BTreeSet::new();
        for (sequence, record) in log.graph_inputs.iter().enumerate() {
            validate_record(record, sequence)?;
            if !identities.insert(record.id) {
                return Err(super::replay::invalid(
                    "duplicate recorded graph input identity",
                ));
            }
            let Some(layout) = layouts.get(&record.graph_id) else {
                if record.disposition == GraphInputDisposition::Applied {
                    return Err(super::replay::invalid(
                        "graph input requires an unrecorded graph",
                    ));
                }
                continue;
            };
            if layout.inputs.get(record.input).map(|pin| pin.signal)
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
            let graph = inputs.get_mut(&record.graph_id).expect("registered graph");
            graph.recorded.insert(record.id, record.clone());
            if let Some(application) = record.application {
                graph.applications.push(ReplayInput {
                    input: record.input,
                    value: record.value,
                    application,
                });
            }
        }
        for graph in inputs.values_mut() {
            let events = &mut graph.applications;
            events.sort_by_key(|event| event.application.order);
            let mut tick = 0;
            let mut previous_order = None;
            for event in events.iter() {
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
        }
        Ok(Self {
            memory: memory.clone(),
            inputs,
            failed: Arc::new(AtomicBool::new(false)),
        })
    }

    pub(super) fn take(&mut self, id: u64) -> Result<ReplayGraphInputs, AudioError> {
        let inputs = self
            .inputs
            .remove(&id)
            .ok_or_else(|| super::replay::invalid("graph replay identity already consumed"))?;
        Ok(ReplayGraphInputs {
            inputs: inputs.applications.into_boxed_slice(),
            recorded: inputs.recorded,
            cursor: 0,
            failed: Arc::clone(&self.failed),
        })
    }

    pub(super) fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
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
