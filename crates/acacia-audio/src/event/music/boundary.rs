use super::playhead::SegmentPlayhead;
use crate::event::{EventInstance, TimelineTempo};
use crate::{AudioError, AudioState, BeatClock, Quantization, ScheduledTime};

/// The next line of the event's own grid, as a plain sample that never touches
/// the shared `TempoMap`. None while the event is paused: it has no arrival time
/// until it resumes.
pub(in crate::event) fn local_boundary(
    instance: &EventInstance,
    tempo: &TimelineTempo,
    quantization: Quantization,
    audio: &AudioState,
    beat: &BeatClock,
) -> Result<Option<ScheduledTime>, AudioError> {
    let Some(playhead) = SegmentPlayhead::of(
        instance,
        beat.clock_sample(),
        beat.sample_rate(),
        u64::from(audio.runtime_config().buffer_size),
    ) else {
        return Ok(None);
    };
    let ticks = beat.ticks_per_quarter_note();
    playhead
        .arrival(|from| tempo.next_line_seconds(from, quantization, ticks))
        .map(|sample| Some(sample.into()))
        .ok_or_else(|| AudioError::InvalidEvent("no grid line inside the loop region".into()))
}
