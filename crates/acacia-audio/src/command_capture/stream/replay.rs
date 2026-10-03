use super::*;
use crate::command_capture::{
    AudioCommandDisposition, AudioCommandRecord, RecordedAudioCommand, RecordedSource,
};
use std::collections::BTreeMap;

pub(in crate::command_capture) struct StreamReplayRegistry {
    traces: BTreeMap<u64, (RecordedStream, StreamTrace)>,
    progress: Vec<Arc<StreamReplay>>,
    failed: Arc<AtomicBool>,
}

impl StreamReplayRegistry {
    pub(in crate::command_capture) fn new(
        commands: &[AudioCommandRecord],
        observations: Vec<RecordedStreamObservation>,
        checkpoint: Option<&crate::RecordedMixerState>,
    ) -> Result<Self, AudioError> {
        let mut formats = BTreeMap::new();
        let mut register = |stream: &RecordedStream| -> Result<(), AudioError> {
            stream.validate()?;
            if formats.insert(stream.id, *stream).is_some() {
                return Err(super::super::replay::invalid(
                    "duplicate recorded stream identity",
                ));
            }
            Ok(())
        };
        if let Some(checkpoint) = checkpoint {
            for voice in checkpoint
                .active
                .iter()
                .chain(&checkpoint.scheduled)
                .flatten()
            {
                register_voice(&voice.voice, &mut register)?;
            }
        }
        for command in commands
            .iter()
            .filter(|record| record.disposition == AudioCommandDisposition::Dispatched)
        {
            match &command.command {
                RecordedAudioCommand::Playback { playback } => {
                    register_source(&playback.source, &mut register)?
                }
                RecordedAudioCommand::Group { group } => {
                    for voice in &group.voices {
                        register_source(&voice.source, &mut register)?;
                    }
                }
                RecordedAudioCommand::Transition { transition } => {
                    for voice in &transition.voices {
                        register_voice(voice, &mut register)?;
                    }
                }
                _ => {}
            }
        }
        for command in commands
            .iter()
            .filter(|record| record.disposition == AudioCommandDisposition::Dispatched)
        {
            if let RecordedAudioCommand::GraphReplacement { replacement } = &command.command {
                register_graph(&replacement.graph, &mut register)?;
            }
            if let RecordedAudioCommand::StreamReplacement { replacement } = &command.command {
                register(&replacement.stream)?;
                if let Some(release) = &replacement.release {
                    register(release)?;
                }
            }
        }
        let mut events: BTreeMap<_, Vec<_>> = formats
            .iter()
            .map(|(id, format)| {
                // Prepared voices claimed their streams before recording began.
                // Rebuild that initial state through the same claim path.
                let initial = format
                    .claimed_cursor
                    .map(|cursor| RecordedStreamEvent::Claim {
                        generation: cursor.generation,
                        consumed: cursor.consumed_frames,
                    });
                (*id, initial.into_iter().collect())
            })
            .collect();
        for observation in observations {
            let format = formats.get(&observation.stream).ok_or_else(|| {
                super::super::replay::invalid("stream observation requires an unrecorded source")
            })?;
            validate(&observation.event, *format)?;
            events
                .get_mut(&observation.stream)
                .expect("registered source")
                .push(observation.event);
        }
        let failed = Arc::new(AtomicBool::new(false));
        let traces: BTreeMap<_, _> = formats
            .into_iter()
            .map(|(id, format)| {
                let events = events.remove(&id).expect("registered source");
                let trace = StreamTrace {
                    id,
                    capture: None,
                    replay: Some(Arc::new(StreamReplay {
                        events: events.into_boxed_slice(),
                        cursor: AtomicUsize::new(0),
                        failed: Arc::clone(&failed),
                    })),
                };
                (id, (format, trace))
            })
            .collect();
        let progress = traces
            .values()
            .map(|(_, trace)| Arc::clone(trace.replay.as_ref().expect("replay trace")))
            .collect();
        Ok(Self {
            traces,
            progress,
            failed,
        })
    }

    pub(in crate::command_capture) fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    pub(in crate::command_capture) fn complete(&self) -> bool {
        self.progress
            .iter()
            .all(|replay| replay.cursor.load(Ordering::Relaxed) == replay.events.len())
    }

    pub(in crate::command_capture) fn prepare(
        &mut self,
        recorded: RecordedStream,
    ) -> Result<StreamingVoiceConsumer, AudioError> {
        let (format, trace) = self
            .traces
            .remove(&recorded.id)
            .ok_or_else(|| super::super::replay::invalid("stream identity already consumed"))?;
        if format != recorded {
            return Err(super::super::replay::invalid(
                "stream recipe changed its format",
            ));
        }
        let (_, mut consumer) = crate::voice::stream::streaming_voice_with_capacity(
            format.sample_rate,
            format.channels,
            format.capacity_frames,
            None,
        )
        .ok_or_else(|| {
            super::super::replay::invalid("could not allocate recorded stream buffers")
        })?;
        consumer.capture_reads(trace);
        Ok(consumer)
    }
}

fn register_voice(
    voice: &crate::RecordedPreparedVoice,
    register: &mut impl FnMut(&RecordedStream) -> Result<(), AudioError>,
) -> Result<(), AudioError> {
    register_source(&voice.playback.source, register)?;
    if let Some(crate::RecordedPendingSeek::Stream {
        stream, release, ..
    }) = &voice.transport.seek
    {
        register(stream)?;
        if let Some(release) = release {
            register(release)?;
        }
    }
    Ok(())
}

fn register_source(
    source: &RecordedSource,
    register: &mut impl FnMut(&RecordedStream) -> Result<(), AudioError>,
) -> Result<(), AudioError> {
    if let RecordedSource::Stream { stream, release } = source {
        register(stream)?;
        if let Some(release) = release {
            register(release)?;
        }
    }
    if let RecordedSource::Graph { graph, replacement } = source {
        register_graph(graph, register)?;
        if let Some(replacement) = replacement {
            register_graph(&replacement.graph, register)?;
        }
    }
    Ok(())
}

fn register_graph(
    graph: &crate::command_capture::RecordedGraph,
    register: &mut impl FnMut(&RecordedStream) -> Result<(), AudioError>,
) -> Result<(), AudioError> {
    for (_, source) in &graph.clip_nodes {
        if let crate::command_capture::RecordedGraphClipSource::Stream { stream } = source {
            register(stream)?;
        }
    }
    Ok(())
}

fn validate(event: &RecordedStreamEvent, format: RecordedStream) -> Result<(), AudioError> {
    let valid = match event {
        RecordedStreamEvent::Rate {
            source_rate,
            frames,
            output_rate,
            maximum,
            result,
            ..
        } => {
            source_rate.is_finite()
                && *source_rate > 0.0
                && *frames <= 65536
                && *output_rate > 0
                && maximum.is_finite()
                && *maximum > 0.0
                && result.is_finite()
                && *result > 0.0
        }
        RecordedStreamEvent::Pull {
            requested,
            received,
            pcm_bits,
            status,
            changed,
            ended,
            ..
        } => {
            *received <= (*requested).min(format.capacity_frames)
                && *received <= pcm_bits.len() / usize::from(format.channels)
                && pcm_bits.len().is_multiple_of(usize::from(format.channels))
                && pcm_bits.len() / usize::from(format.channels) <= format.capacity_frames
                && (*status != RecordedStreamReadStatus::Flushed || (*received == 0 && !ended))
                && (!changed || *status == RecordedStreamReadStatus::Flushed)
                && (*status != RecordedStreamReadStatus::Ended || *ended)
        }
        _ => true,
    };
    if valid {
        Ok(())
    } else {
        Err(super::super::replay::invalid(
            "invalid recorded stream observation",
        ))
    }
}
