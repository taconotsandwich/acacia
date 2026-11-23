use crate::event::EventInstance;
use crate::event::instance::EventVoice;
use acacia_audio_device::event::instrument::InstrumentInternal as _;
use acacia_audio_mixer::{voice::monitor::PlaybackState, voice::monitor::VoiceMonitor};

/// A playing segment's position and the output sample it holds there, so any
/// later clip position converts to the sample the segment reaches it on.
///
/// The voice's own record gives that sample: where it started plus what it has
/// played. Neither depends on the blocks that rendered it or on when an update
/// runs, which pairing its position with the clock would.
pub(in crate::event) struct SegmentPlayhead {
    reached: u64,
    position: f64,
    speed: f64,
    rate: f64,
    loop_region: Option<(f64, f64)>,
}

impl SegmentPlayhead {
    /// None while the segment is paused and so has no arrival time yet.
    pub fn of(
        instance: &EventInstance,
        clock: u64,
        rate: u32,
        block_frames: u64,
    ) -> Option<SegmentPlayhead> {
        if instance.paused() {
            return None;
        }
        let rate = f64::from(rate);
        let started = instance
            .start_at
            .as_ref()
            .map(acacia_audio_mixer::clock::ScheduledTime::dsp_sample);
        let (reached, position, speed) = if instance.definition.instrument.timeline_follows_output()
        {
            let reached = match started {
                Some(started) if instance.played_seconds > 0.0 => continuous(
                    started,
                    instance.played_seconds,
                    1.0,
                    rate,
                    clock,
                    block_frames,
                ),
                started => started.map_or(clock, |started| started.max(clock)),
            };
            (reached, instance.timeline, 1.0)
        } else if let Some(voice) = source_voices(instance)
            .iter()
            .find(|voice| !voice.monitor.read().state.is_terminal())
        {
            let status = voice.monitor.read();
            if status.state == PlaybackState::Paused {
                return None;
            }
            let (played, position) = consistent_progress(&voice.monitor);
            let speed = f64::from(voice.playback_rate) * f64::from(voice.time_stretch.tempo);
            let reached = if played == 0.0 {
                started.map_or(clock, |started| started.max(clock))
            } else if status.state == PlaybackState::Playing {
                continuous(status.dsp_sample, played, speed, rate, clock, block_frames)
            } else {
                clock
            };
            (reached, position, speed)
        } else {
            (clock, instance.timeline, 1.0)
        };
        Some(SegmentPlayhead {
            reached,
            position,
            speed,
            rate,
            loop_region: loop_seconds(instance, rate),
        })
    }

    /// The sample the segment next reaches the position `next` picks, given the
    /// position to search from. None when playback can never reach one.
    pub fn arrival(&self, next: impl Fn(f64) -> Option<f64>) -> Option<u64> {
        let Some((start, end)) = self.loop_region else {
            return Some(self.after(next(self.position)? - self.position));
        };
        let position = if self.position >= end {
            start + (self.position - start) % (end - start)
        } else {
            self.position
        };
        if let Some(found) = next(position).filter(|found| *found < end) {
            return Some(self.after(found - position));
        }
        let found = next(start).filter(|found| *found < end)?;
        Some(self.after(end - position + found - start))
    }

    /// The sample the segment next reaches the clip position `cue`, where a loop's
    /// end counts as a position of its own. None when playback never reaches it:
    /// behind a playhead that does not loop, or outside the loop.
    pub fn reach(&self, cue: f64) -> Option<u64> {
        let Some((start, end)) = self.loop_region else {
            return (cue >= self.position).then(|| self.after(cue - self.position));
        };
        if cue > end {
            return None;
        }
        let position = if self.position >= end {
            start + (self.position - start) % (end - start)
        } else {
            self.position
        };
        if cue >= position {
            return Some(self.after(cue - position));
        }
        (cue >= start).then(|| self.after(end - position + cue - start))
    }

    /// The sample the segment holds its current position on.
    pub fn now(&self) -> u64 {
        self.reached
    }

    pub fn loop_end(&self) -> Option<f64> {
        self.loop_region.map(|(_, end)| end)
    }

    fn after(&self, seconds: f64) -> u64 {
        self.reached
            .saturating_add(frames(seconds, self.speed, self.rate))
    }
}

/// Output frames that play `seconds` of source. The bias keeps float noise from
/// flipping a line that falls on exactly half a frame.
fn frames(seconds: f64, speed: f64, rate: f64) -> u64 {
    (seconds * rate / speed + 1e-6).round().max(0.0) as u64
}

/// The sample a voice running since `started` has reached. The clock lags it by
/// at most the block being rendered. Any other gap means the voice did not run
/// continuously at this speed, because it paused, stalled or changed rate, and
/// the clock is then the only measure left.
fn continuous(
    started: u64,
    played: f64,
    speed: f64,
    rate: f64,
    clock: u64,
    block_frames: u64,
) -> u64 {
    let reached = started.saturating_add(frames(played, speed, rate));
    if (clock..=clock.saturating_add(block_frames)).contains(&reached) {
        reached
    } else {
        clock
    }
}

/// The renderer publishes played and position separately, so read until a block
/// has not landed between them.
fn consistent_progress(monitor: &VoiceMonitor) -> (f64, f64) {
    loop {
        let played = monitor.played_seconds();
        let position = monitor.position_seconds();
        if played == monitor.played_seconds() && position == monitor.position_seconds() {
            return (played, position);
        }
    }
}

/// The voices still sounding the segment. A prepared jump has already moved
/// `voices` to its destination, which holds no position until it starts.
fn source_voices(instance: &EventInstance) -> &[EventVoice] {
    let mut request = instance.transition.as_ref();
    while let Some(pending) = request {
        match &pending.previous {
            Some(previous) => request = Some(previous),
            None if pending.start.is_some() => return &pending.old,
            None => break,
        }
    }
    &instance.voices
}

/// The loop the voice wraps in, on the same source frames it uses.
fn loop_seconds(instance: &EventInstance, rate: f64) -> Option<(f64, f64)> {
    let region = instance
        .definition
        .timeline
        .loop_region
        .as_ref()
        .filter(|_| !instance.key_off)?;
    let clip_rate = instance
        .pending_clip
        .as_ref()
        .and_then(|handle| handle.get())
        .map(|clip| f64::from(clip.sample_rate))
        .or(instance
            .programmer_clip
            .as_ref()
            .map(|clip| f64::from(clip.sample_rate)))
        .unwrap_or(rate);
    let seconds = |value: f32| (f64::from(value) * clip_rate).round() / clip_rate;
    let (start, end) = (seconds(region.start), seconds(region.end));
    (end > start).then_some((start, end))
}
