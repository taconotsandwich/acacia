use super::playhead::SegmentPlayhead;
use crate::event::EventInstance;
use acacia_audio_core::AudioError;
use acacia_audio_device::state::AudioStateInternal as _;
use acacia_audio_device::{AudioState, clock::beat_clock::BeatClock};
use acacia_audio_device::{event::stinger::MusicSync, event::tempo::TimelineTempo};
use acacia_audio_mixer::clock::beat_clock::BeatClockInternal;
use acacia_audio_mixer::{clock::Quantization, clock::ScheduledTime};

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
    let Some(playhead) = playhead(instance, audio, beat) else {
        return Ok(None);
    };
    let ticks = beat.ticks_per_quarter_note();
    playhead
        .arrival(|from| tempo.next_line_seconds(from, quantization, ticks))
        .map(|sample| Some(sample.into()))
        .ok_or_else(|| AudioError::InvalidEvent("no grid line inside the loop region".into()))
}

/// The sample a segment hands over on for `sync`. `MusicSync::Immediate` leaves
/// the choice to `quantization`. None means not yet: the event is paused or its
/// clip has not loaded.
pub(in crate::event) fn music_boundary(
    instance: &EventInstance,
    sync: &MusicSync,
    quantization: Quantization,
    audio: &AudioState,
    beat: &mut BeatClock,
) -> Result<Option<ScheduledTime>, AudioError> {
    match sync {
        MusicSync::Immediate => grid_boundary(instance, quantization, audio, beat),
        MusicSync::NextBeat => grid_boundary(instance, Quantization::NextBeat, audio, beat),
        MusicSync::NextBar => grid_boundary(instance, Quantization::NextBar, audio, beat),
        MusicSync::NextCue { name } => next_cue(instance, name, audio, beat),
        MusicSync::ExitCue => exit_cue(instance, audio, beat),
    }
}

fn grid_boundary(
    instance: &EventInstance,
    quantization: Quantization,
    audio: &AudioState,
    beat: &mut BeatClock,
) -> Result<Option<ScheduledTime>, AudioError> {
    if quantization == Quantization::Immediate {
        return Ok(Some(beat.clock_sample().into()));
    }
    match &instance.definition.timeline.tempo {
        Some(tempo) => local_boundary(instance, tempo, quantization, audio, beat),
        None => beat.schedule_quantized(audio, quantization).map(Some),
    }
}

/// The first marker called `name` that the segment reaches from here.
fn next_cue(
    instance: &EventInstance,
    name: &str,
    audio: &AudioState,
    beat: &BeatClock,
) -> Result<Option<ScheduledTime>, AudioError> {
    let markers = &instance.definition.timeline.markers;
    if !markers.iter().any(|marker| marker.name == name) {
        return Err(AudioError::InvalidEvent(format!(
            "no marker named '{name}' to sync on"
        )));
    }
    let Some(playhead) = playhead(instance, audio, beat) else {
        return Ok(None);
    };
    markers
        .iter()
        .filter(|marker| marker.name == name)
        .filter_map(|marker| playhead.reach(f64::from(marker.position_seconds)))
        .min()
        .map(|sample| Some(sample.into()))
        .ok_or_else(|| {
            AudioError::InvalidEvent(format!("the segment does not reach marker '{name}' again"))
        })
}

/// Where the segment leaves. Without an authored exit that is the end of its
/// clip, or of the pass when it loops. An exit it has already passed means now.
fn exit_cue(
    instance: &EventInstance,
    audio: &AudioState,
    beat: &BeatClock,
) -> Result<Option<ScheduledTime>, AudioError> {
    let Some(clip_end) = clip_seconds(instance) else {
        return Ok(None);
    };
    let Some(playhead) = playhead(instance, audio, beat) else {
        return Ok(None);
    };
    let authored = instance
        .definition
        .timeline
        .cues
        .as_ref()
        .and_then(|cues| cues.exit_seconds);
    let exit = match (authored, playhead.loop_end()) {
        (Some(exit), _) => exit.min(clip_end),
        (None, Some(end)) => end,
        (None, None) => clip_end,
    };
    match playhead.reach(exit) {
        Some(sample) => Ok(Some(sample.into())),
        None if playhead.loop_end().is_some() => Err(AudioError::InvalidEvent(
            "the exit cue is outside the loop region".into(),
        )),
        None => Ok(Some(playhead.now().into())),
    }
}

/// How long the clip the event is playing runs. None until it has loaded.
fn clip_seconds(instance: &EventInstance) -> Option<f64> {
    if let Some(clip) = &instance.programmer_clip {
        return Some(clip.duration);
    }
    if let Some(clip) = instance
        .pending_clip
        .as_ref()
        .and_then(|handle| handle.get())
    {
        return Some(clip.duration);
    }
    instance
        .pending_layers
        .iter()
        .filter_map(|handle| handle.get())
        .map(|clip| clip.duration)
        .reduce(f64::max)
}

fn playhead(
    instance: &EventInstance,
    audio: &AudioState,
    beat: &BeatClock,
) -> Option<SegmentPlayhead> {
    SegmentPlayhead::of(
        instance,
        beat.clock_sample(),
        beat.sample_rate(),
        u64::from(audio.runtime_config().buffer_size),
    )
}
