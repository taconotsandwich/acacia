use super::*;
use crate::command_capture::{AudioCommandDisposition, RecordedAudioCommand, RecordedSource};
use acacia_audio_capture_api::AudioCommandRecord;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{arc_storage_bytes, buffer::DspBuffer, vector::DspVec};
test_access! {

pub(in crate::command_capture) struct StreamReplayRegistry {
    memory: acacia_audio_core::AudioMemory,
    traces: DspBuffer<(Option<RecordedStream>, Arc<MixerStreamTrace>)>,
    failed: Arc<acacia_audio_capture_api::ReplayFailure>,
}
}

impl StreamReplayRegistry {
    test_access! {
        pub(in crate::command_capture) fn new(
            commands: &[AudioCommandRecord<crate::command_capture::MixerCaptureDocument>],
            mut observations: Vec<RecordedStreamObservation>,
            checkpoint: Option<&crate::RecordedMixerState>,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, AudioError> {
            let mut formats = DspVec::default();
            let mut register = |stream: &RecordedStream| -> Result<(), AudioError> {
                stream.validate()?;
                let index = match formats.binary_search_by_key(&stream.id, |(id, _)| *id) {
                    Ok(_) => {
                        return Err(super::super::replay::invalid(
                            "duplicate recorded stream identity",
                        ));
                    }
                    Err(index) => index,
                };
                formats
                    .prepare_insert(index, 1, memory)?
                    .commit(std::iter::once((stream.id, *stream)));
                Ok(())
            };
            if let Some(checkpoint) = checkpoint {
                for voice in checkpoint.voices() {
                    register_voice(voice, &mut register)?;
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
            for observation in &observations {
                let index = formats
                    .binary_search_by_key(&observation.stream, |(id, _)| *id)
                    .map_err(|_| {
                        super::super::replay::invalid(
                            "stream observation requires an unrecorded source",
                        )
                    })?;
                validate(&observation.event, formats[index].1)?;
            }
            let failed = acacia_audio_capture_api::ReplayFailure::new(memory)?;
            let traces = DspBuffer::try_from_fn(formats.len(), memory, |index| {
                let (id, format) = formats[index];
                let storage = memory.reserve(
                    acacia_audio_core::AudioMemoryCategory::Dsp,
                    arc_storage_bytes::<StreamReplay>() as u64,
                )?;
                let trace_storage = memory.reserve(
                    acacia_audio_core::AudioMemoryCategory::Dsp,
                    arc_storage_bytes::<MixerStreamTrace>() as u64,
                )?;
                let mut selected = observations
                    .iter()
                    .filter(|observation| observation.stream == id);
                let count = selected.clone().count();
                let pcm_bytes = selected.try_fold(0u64, |bytes, observation| {
                    let count = match &observation.event {
                        RecordedStreamEvent::Pull { pcm_bits, .. } => pcm_bits.capacity(),
                        _ => 0,
                    };
                    bytes
                        .checked_add((count as u64) * 4)
                        .ok_or_else(|| super::super::replay::invalid("stream replay PCM size overflow"))
                })?;
                let pcm = memory.reserve(acacia_audio_core::AudioMemoryCategory::Streams, pcm_bytes)?;
                let mut observations = observations
                    .iter_mut()
                    .filter(|observation| observation.stream == id);
                // Prepared voices claimed their streams before recording began.
                // Rebuild that initial state through the same claim path.
                let initial = format
                    .claimed_cursor
                    .map(|cursor| RecordedStreamEvent::Claim {
                        generation: cursor.generation,
                        consumed: cursor.consumed_frames,
                    });
                let mut initial = initial.into_iter();
                let events = DspBuffer::try_from_fn(count + initial.len(), memory, |_| {
                    Ok(initial.next().unwrap_or_else(|| {
                        std::mem::replace(
                            &mut observations
                                .next()
                                .expect("counted stream observations")
                                .event,
                            RecordedStreamEvent::Primed { value: false },
                        )
                    }))
                })?;
                Ok((
                    Some(format),
                    Arc::new(MixerStreamTrace {
                        id,
                        capture: None,
                        replay: Some(Arc::new(StreamReplay {
                            events,
                            cursor: AtomicUsize::new(0),
                            failed: Arc::clone(&failed),
                            _storage: storage,
                            _trace_storage: trace_storage,
                            _pcm: pcm,
                        })),
                    }),
                ))
            })?;
            Ok(Self {
                memory: memory.clone(),
                traces,
                failed,
            })
        }
    }

    pub(in crate::command_capture) fn failed(&self) -> bool {
        self.failed.failed()
    }

    pub(in crate::command_capture) fn complete(&self) -> bool {
        self.traces.iter().all(|(_, trace)| {
            let replay = trace.replay.as_ref().expect("stream replay trace");
            replay.cursor.load(Ordering::Relaxed) == replay.events.len()
        })
    }

    pub(in crate::command_capture) fn prepare(
        &mut self,
        recorded: RecordedStream,
    ) -> Result<StreamingVoiceConsumer, AudioError> {
        let (format, trace) = self
            .traces
            .iter_mut()
            .find(|(format, _)| format.is_some_and(|format| format.id == recorded.id))
            .ok_or_else(|| super::super::replay::invalid("stream identity already consumed"))?;
        if *format != Some(recorded) {
            return Err(super::super::replay::invalid(
                "stream recipe changed its format",
            ));
        }
        let (_, mut consumer) = acacia_audio_voice::voice::stream::streaming_voice_with_capacity(
            recorded.sample_rate,
            recorded.channels,
            recorded.capacity_frames,
            recorded.decoded_capacity_frames,
            None,
            Some(&self.memory),
        )?;
        *format = None;
        consumer.capture_reads(trace.clone());
        Ok(consumer)
    }
}

#[cfg(test)]
#[path = "../../tests/command_capture/stream_replay_memory.rs"]
mod memory_tests;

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
test_access! {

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
            *received <= (*requested).min(format.decoded_capacity_frames)
                && *received <= pcm_bits.len() / usize::from(format.channels)
                && pcm_bits.len().is_multiple_of(usize::from(format.channels))
                && pcm_bits.len() / usize::from(format.channels) <= format.decoded_capacity_frames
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
}
