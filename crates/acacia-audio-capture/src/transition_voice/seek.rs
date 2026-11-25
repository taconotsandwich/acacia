use super::*;
use crate::stream::StreamReplayRegistry;
use acacia_audio_capture_api::RecordedStream;
use acacia_audio_mixer::processor_snapshot::BorrowedSnapshot;

use acacia_audio_mixer::mixer::state::playhead::{PendingSeek, SeekTarget, StreamReplacement};

use acacia_audio_voice::voice::stream::StreamingVoiceSource;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedPendingSeek<
    S = Vec<u8>,
    M = Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
> {
    Midi {
        sampler: M,
        at: u64,
    },
    Frame {
        frame: u64,
        at: u64,
    },
    Stream {
        stream: RecordedStream,
        release: Option<RecordedStream>,
        source_snapshot: S,
        release_snapshot: Option<S>,
        start_frame: u64,
        looping: bool,
        loop_region: Option<std::ops::Range<u64>>,
        offset_seconds: f64,
        at: u64,
    },
}

impl<'a>
    RecordedPendingSeek<
        BorrowedSnapshot<'a>,
        acacia_audio_midi::sampler::recording::BorrowedMidiSampler<'a>,
    >
{
    test_access! {
        pub(super) fn capture(pending: &'a PendingSeek) -> Option<Self> {
            Some(match &pending.target {
                SeekTarget::Midi(sampler) => Self::Midi {
                    sampler: acacia_audio_midi::sampler::recording::BorrowedMidiSampler::capture(sampler),
                    at: pending.at,
                },
                SeekTarget::Frame(frame) => Self::Frame {
                    frame: *frame,
                    at: pending.at,
                },
                SeekTarget::Stream(next) => Self::Stream {
                    stream: next.stream.recorded_stream()?,
                    release: match &next.release {
                        Some(source) => Some(source.recorded_stream()?),
                        None => None,
                    },
                    source_snapshot: BorrowedSnapshot::stream(&next.stream).ok()?,
                    release_snapshot: next
                        .release
                        .as_ref()
                        .map(BorrowedSnapshot::stream)
                        .transpose()
                        .ok()?,
                    start_frame: next.start_frame,
                    looping: next.looping,
                    loop_region: next.loop_region.clone(),
                    offset_seconds: next.offset_seconds,
                    at: pending.at,
                },
            })
        }
    }
}

impl RecordedPendingSeek {
    test_access! {
        pub(super) fn validate(&self) -> Result<(), AudioError> {
            if let Self::Midi { sampler, .. } = self {
                sampler.validate(sampler.sample_rate())?;
            }
            if let Self::Stream {
                stream,
                release,
                release_snapshot,
                offset_seconds,
                loop_region,
                ..
            } = self
            {
                for stream in std::iter::once(stream).chain(release.as_ref()) {
                    stream.validate()?;
                    if stream.claimed_cursor.is_none() {
                        return Err(super::super::replay::invalid(
                            "pending seek requires a claimed stream",
                        ));
                    }
                }
                if release.is_some() != release_snapshot.is_some()
                    || !offset_seconds.is_finite()
                    || release.as_ref().is_some_and(|release| {
                        release.channels != stream.channels
                            || release.sample_rate != stream.sample_rate
                            || loop_region.is_none()
                    })
                    || loop_region.as_ref().is_some_and(|region| {
                        region.start >= region.end
                            || region.end > (usize::MAX / usize::from(stream.channels)) as u64
                    })
                {
                    return Err(super::super::replay::invalid("invalid pending stream seek"));
                }
            }
            Ok(())
        }
    }

    pub(super) fn prepare(
        self,
        rate: u32,
        context: &mut crate::graph_replay::ReplayContext,
    ) -> Result<PendingSeek, AudioError> {
        self.validate()?;
        let streams = &mut context.streams;
        Ok(match self {
            Self::Midi { sampler, at } => PendingSeek {
                target: SeekTarget::Midi(sampler.prepare(
                    rate,
                    &mut context.schedule,
                    &context.graphs.memory,
                )?),
                at,
            },
            Self::Frame { frame, at } => PendingSeek {
                target: SeekTarget::Frame(frame),
                at,
            },
            Self::Stream {
                stream,
                release,
                source_snapshot,
                release_snapshot,
                start_frame,
                looping,
                loop_region,
                offset_seconds,
                at,
            } => PendingSeek {
                target: SeekTarget::Stream(StreamReplacement {
                    stream: prepare_source(stream, &source_snapshot, streams)?,
                    release: release
                        .zip(release_snapshot)
                        .map(|(stream, snapshot)| prepare_source(stream, &snapshot, streams))
                        .transpose()?,
                    start_frame,
                    looping,
                    loop_region,
                    offset_seconds,
                }),
                at,
            },
        })
    }
}

fn prepare_source(
    recorded: RecordedStream,
    snapshot: &[u8],
    streams: &mut StreamReplayRegistry,
) -> Result<StreamingVoiceSource, AudioError> {
    let mut source = streams.prepare(recorded)?.claim();
    source
        .load_snapshot(snapshot)
        .map_err(|_| super::super::replay::invalid("invalid pending stream history"))?;
    Ok(source)
}
