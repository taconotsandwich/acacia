use super::{
    AudioCommandCaptureLog, AudioCommandDisposition, GraphInputApplication, GraphInputDisposition,
    RecordedAudioCommand, RecordedGraphInput, RecordedSource,
};
use crate::{AudioError, GraphSignal, GraphValue};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(crate) struct ReplayContext {
    pub(crate) analyzers: super::analyzers::AnalyzerReplayRegistry,
    pub(super) streams: super::stream::StreamReplayRegistry,
    pub(super) decision_failure: Arc<AtomicBool>,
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
    inputs: BTreeMap<u64, Vec<ReplayInput>>,
    failed: Arc<AtomicBool>,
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
    cursor: usize,
    failed: Arc<AtomicBool>,
}

impl ReplayGraphInputs {
    pub(crate) fn next(
        &mut self,
        tick: u64,
        dsp_sample: u64,
    ) -> Option<(usize, Option<GraphValue>)> {
        let next = self.inputs.get(self.cursor)?;
        if next.application.sample_index > tick {
            return None;
        }
        if next.application.sample_index != tick || next.application.dsp_sample != dsp_sample {
            self.failed.store(true, Ordering::Relaxed);
            return None;
        }
        self.cursor += 1;
        Some((next.input, next.value))
    }
}

impl GraphReplayRegistry {
    pub(super) fn new(log: &AudioCommandCaptureLog) -> Result<Self, AudioError> {
        let mut layouts = BTreeMap::new();
        let mut register = |graph: &super::RecordedGraph| -> Result<(), AudioError> {
            graph.validate(log.sample_rate)?;
            let layout = graph
                .definition
                .validate()
                .map_err(AudioError::InvalidGraph)?;
            if layouts.insert(graph.id, layout).is_some() {
                return Err(super::replay::invalid("duplicate recorded graph identity"));
            }
            Ok(())
        };
        if let Some(checkpoint) = &log.checkpoint {
            for voice in checkpoint
                .active
                .iter()
                .chain(&checkpoint.scheduled)
                .flatten()
            {
                if let RecordedSource::Graph { graph } = &voice.voice.playback.source {
                    register(graph)?;
                }
            }
        }
        for record in &log.commands {
            if record.disposition != AudioCommandDisposition::Dispatched {
                continue;
            }
            match &record.command {
                RecordedAudioCommand::Playback { playback } => {
                    if let RecordedSource::Graph { graph } = &playback.source {
                        register(graph)?;
                    }
                }
                RecordedAudioCommand::GraphReplacement { replacement } => {
                    register(&replacement.graph)?
                }
                RecordedAudioCommand::Group { group } => {
                    for voice in &group.voices {
                        if let RecordedSource::Graph { graph } = &voice.source {
                            register(graph)?;
                        }
                    }
                }
                RecordedAudioCommand::Transition { transition } => {
                    for voice in &transition.voices {
                        if let RecordedSource::Graph { graph } = &voice.playback.source {
                            register(graph)?;
                        }
                    }
                }
                _ => {}
            }
        }
        let mut inputs: BTreeMap<u64, Vec<ReplayInput>> =
            layouts.keys().map(|id| (*id, Vec::new())).collect();
        for (sequence, record) in log.graph_inputs.iter().enumerate() {
            validate_record(record, sequence)?;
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
            if let Some(application) = record.application {
                inputs
                    .get_mut(&record.graph_id)
                    .expect("registered graph")
                    .push(ReplayInput {
                        input: record.input,
                        value: record.value,
                        application,
                    });
            }
        }
        for events in inputs.values_mut() {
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
            inputs: inputs.into_boxed_slice(),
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
