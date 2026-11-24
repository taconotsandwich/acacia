use crate::{AudioCommand, StreamingVoiceConsumer};
use acacia_audio_capture_api::{
    RecordedStream, RecordedStreamEvent, RecordedStreamObservation, RecordedStreamReadStatus,
    RecordedStreamReplacement,
};
use acacia_audio_core::AudioError;
use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};

use super::observations::InputCaptureBuffer;
#[cfg(feature = "test-support")]
pub mod replay;
#[cfg(not(feature = "test-support"))]
mod replay;
pub(super) use replay::StreamReplayRegistry;

pub(super) fn capture_replacement(command: &AudioCommand) -> Option<RecordedStreamReplacement> {
    let AudioCommand::ReplaceStream {
        voice_id,
        stream,
        release,
        start_frame,
        looping,
        loop_region,
        offset_seconds,
    } = command
    else {
        return None;
    };
    Some(RecordedStreamReplacement {
        voice_id: *voice_id,
        stream: capture_stream(stream)?,
        release: match release {
            Some(release) => Some(capture_stream(release)?),
            None => None,
        },
        start_frame: *start_frame,
        looping: *looping,
        loop_region: loop_region.clone(),
        offset_seconds: *offset_seconds,
    })
}

pub(super) fn prepare_replacement(
    replacement: RecordedStreamReplacement,
    streams: &mut StreamReplayRegistry,
) -> Result<AudioCommand, AudioError> {
    replacement.validate()?;
    Ok(AudioCommand::ReplaceStream {
        voice_id: replacement.voice_id,
        stream: streams.prepare(replacement.stream)?,
        release: replacement
            .release
            .map(|release| streams.prepare(release))
            .transpose()?,
        start_frame: replacement.start_frame,
        looping: replacement.looping,
        loop_region: replacement.loop_region,
        offset_seconds: replacement.offset_seconds,
    })
}
test_access! {

#[derive(Debug, Clone)]
pub(crate) struct StreamTrace {
    pub(crate) id: u64,
    capture: Option<Arc<InputCaptureBuffer>>,
    replay: Option<Arc<StreamReplay>>,
}
}

#[derive(Debug)]
struct StreamReplay {
    events: acacia_audio_core::memory::buffer::DspBuffer<RecordedStreamEvent>,
    cursor: AtomicUsize,
    failed: Arc<acacia_audio_capture_api::ReplayFailure>,
    _storage: acacia_audio_core::memory::MemoryReservation,
    _pcm: acacia_audio_core::memory::MemoryReservation,
}

impl StreamTrace {
    test_access! {
        pub(crate) fn capture(buffer: &Arc<InputCaptureBuffer>) -> Self {
            static NEXT_STREAM: AtomicU64 = AtomicU64::new(1);
            Self {
                id: NEXT_STREAM.fetch_add(1, Ordering::Relaxed),
                capture: Some(Arc::clone(buffer)),
                replay: None,
            }
        }
    }

    pub(crate) fn record(&self, event: RecordedStreamEvent<&[f32]>) {
        if let Some(buffer) = &self.capture {
            buffer.record_stream(self.id, event);
        }
    }

    pub(crate) fn is_replay(&self) -> bool {
        self.replay.is_some()
    }

    pub(crate) fn next(&self) -> Option<&RecordedStreamEvent> {
        let replay = self.replay.as_ref()?;
        let cursor = replay.cursor.fetch_add(1, Ordering::Relaxed);
        let event = replay.events.get(cursor);
        if event.is_none() {
            self.fail();
        }
        event
    }

    pub(crate) fn fail(&self) {
        if let Some(replay) = &self.replay {
            replay.failed.mark_failed();
        }
    }
}

pub(super) fn attach(command: &mut AudioCommand, buffer: &Arc<InputCaptureBuffer>) {
    match command {
        AudioCommand::PlaySourceGraph { graph, .. } => {
            for renderer in graph.recording_renderers_mut() {
                trace_graph(renderer, Some(buffer));
            }
        }
        AudioCommand::ReplaceSourceGraph { replacement, .. } => {
            trace_graph(&mut replacement.renderer, Some(buffer));
        }
        AudioCommand::PlayStream {
            stream, release, ..
        }
        | AudioCommand::ReplaceStream {
            stream, release, ..
        } => {
            stream.capture_reads(StreamTrace::capture(buffer));
            if let Some(release) = release {
                release.capture_reads(StreamTrace::capture(buffer));
            }
        }
        AudioCommand::PlayGroup(group) => {
            for command in group.commands.iter_mut().flatten() {
                attach(command, buffer);
            }
        }
        AudioCommand::TransitionGroup(group) => {
            for voice in group.voices.iter_mut().flatten() {
                visit_voice_streams(voice, |stream| {
                    stream.capture_reads(StreamTrace::capture(buffer));
                    true
                });
            }
        }
        _ => {}
    }
}

pub(super) fn detach(command: &mut AudioCommand) {
    match command {
        AudioCommand::PlaySourceGraph { graph, .. } => {
            for renderer in graph.recording_renderers_mut() {
                trace_graph(renderer, None);
            }
        }
        AudioCommand::ReplaceSourceGraph { replacement, .. } => {
            trace_graph(&mut replacement.renderer, None);
        }
        AudioCommand::PlayStream {
            stream, release, ..
        }
        | AudioCommand::ReplaceStream {
            stream, release, ..
        } => {
            stream.clear_capture_reads();
            if let Some(release) = release {
                release.clear_capture_reads();
            }
        }
        AudioCommand::PlayGroup(group) => {
            for command in group.commands.iter_mut().flatten() {
                detach(command);
            }
        }
        AudioCommand::TransitionGroup(group) => {
            for voice in group.voices.iter_mut().flatten() {
                visit_voice_streams(voice, |stream| {
                    stream.clear_capture_reads();
                    true
                });
            }
        }
        _ => {}
    }
}

pub(super) fn visit_voice_streams(
    voice: &mut crate::mixer::state::ActiveVoice,
    mut visit: impl FnMut(&mut crate::voice::stream::StreamingVoiceSource) -> bool,
) -> bool {
    use crate::mixer::state::{VoiceSampleSource, playhead::SeekTarget};
    if let VoiceSampleSource::Stream(stream) = &mut voice.sample_source
        && !visit(stream)
    {
        return false;
    }
    if let VoiceSampleSource::Graph(graph) = &mut voice.sample_source {
        for renderer in graph.recording_renderers_mut() {
            for (_, clip) in renderer.recording_clips_mut() {
                if !clip.visit_stream_mut(&mut visit) {
                    return false;
                }
            }
        }
    }
    if let Some(stream) = &mut voice.release_source
        && !visit(stream)
    {
        return false;
    }
    if let Some(pending) = &mut voice.pending_seek
        && let SeekTarget::Stream(next) = &mut pending.target
    {
        if !visit(&mut next.stream) {
            return false;
        }
        if let Some(stream) = &mut next.release
            && !visit(stream)
        {
            return false;
        }
    }
    true
}

fn trace_graph(
    renderer: &mut crate::source_graph::runtime::GraphRenderer,
    buffer: Option<&Arc<InputCaptureBuffer>>,
) {
    for (_, clip) in renderer.recording_clips_mut() {
        clip.visit_stream_mut(&mut |stream| {
            if let Some(buffer) = buffer {
                stream.capture_reads(StreamTrace::capture(buffer));
            } else {
                stream.clear_capture_reads();
            }
            true
        });
    }
}

pub(super) fn capture_stream(stream: &StreamingVoiceConsumer) -> Option<RecordedStream> {
    let id = stream.recording_id()?;
    let monitor = stream.monitor();
    Some(RecordedStream {
        id,
        sample_rate: monitor.sample_rate(),
        channels: monitor.channels(),
        capacity_frames: monitor.capacity_frames(),
        decoded_capacity_frames: stream.decoded_capacity_frames(),
        claimed_cursor: None,
    })
}
