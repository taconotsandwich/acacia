use super::*;

use crate::mixer::reclaim::{Reclaim, Reclaimer};

use acacia_audio_clock::FadeShape;
use acacia_audio_voice::voice::stream::{StreamingVoiceConsumer, StreamingVoiceSource};

/// Gain ramp on either side of a seek. Two milliseconds keeps the jump
/// inaudible on sustained material and costs less latency than one small
/// render block.
const SEEK_RAMP_SECONDS: f64 = 0.002;
test_access! {

/// A freshly opened stream waiting to take over a streamed voice.
#[derive(Debug)]
pub(crate) struct StreamReplacement {
    pub stream: StreamingVoiceSource,
    pub release: Option<StreamingVoiceSource>,
    pub start_frame: u64,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub offset_seconds: f64,
}
}

test_access! {

#[derive(Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "queuing a stream replacement must not allocate a box on the callback"
)]
pub(crate) enum SeekTarget {
    Frame(u64),
    Midi(Box<acacia_audio_midi::sampler::Sampler>),
    Stream(StreamReplacement),
}
}

test_access! {

#[derive(Debug)]
pub(crate) struct PendingSeek {
    pub target: SeekTarget,
    pub at: u64,
}
}

pub(super) fn seek_ramp_frames(sample_rate: u32) -> u32 {
    (SEEK_RAMP_SECONDS * f64::from(sample_rate))
        .round()
        .max(1.0) as u32
}

fn discard_target(target: SeekTarget, reclaimer: &mut Reclaimer) {
    match target {
        SeekTarget::Midi(sampler) => reclaimer.defer(Reclaim::Midi(sampler)),
        SeekTarget::Stream(replacement) => {
            reclaimer.defer(Reclaim::StreamSource(replacement.stream));
            if let Some(release) = replacement.release {
                reclaimer.defer(Reclaim::StreamSource(release));
            }
        }
        SeekTarget::Frame(_) => {}
    }
}

impl ActiveVoice {
    pub(super) fn midi_source_mut(&mut self) -> Option<&mut acacia_audio_midi::sampler::Sampler> {
        if let Some(PendingSeek {
            target: SeekTarget::Midi(sampler),
            ..
        }) = &mut self.pending_seek
        {
            return Some(sampler);
        }
        match &mut self.sample_source {
            VoiceSampleSource::Midi(sampler) => Some(sampler),
            _ => None,
        }
    }

    fn replace_midi(
        &mut self,
        mut sampler: Box<acacia_audio_midi::sampler::Sampler>,
        reclaimer: &mut Reclaimer,
    ) {
        if let VoiceSampleSource::Midi(current) = &mut self.sample_source {
            if self.key_off {
                sampler.key_off();
            }
            self.playback_position = sampler.elapsed();
            std::mem::swap(current, &mut sampler);
            current.publish();
            self.resample_phase = 0.0;
            self.resample_history.clear();
            self.effects.reset();
            for tap in self.pcm.iter_mut().flatten() {
                tap.reset();
            }
            self.tail_remaining = None;
            self.routing_epoch = self.routing_epoch.wrapping_add(1);
            if let Some(monitor) = &self.monitor {
                monitor.rebase(
                    self.playback_position as f64 / f64::from(self.clip_sample_rate),
                    0.0,
                );
            }
        }
        reclaimer.defer(Reclaim::Midi(sampler));
    }
    pub(super) fn install_time_stretch(
        &mut self,
        prepared: &mut Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>,
    ) {
        if self.time_stretch.is_none()
            && let Some(mut next) = prepared.take()
        {
            let position = (self.playback_position / u64::from(self.clip_channels)) as f64
                + self.resample_phase;
            next.read_frame = position.floor() as u64;
            next.emitted_position = position;
            self.resample_phase = position.fract() / f64::from(next.options.tempo);
            self.resample_history.clear();
            self.time_stretch = Some(next);
        }
    }

    /// Move the cursor of a buffered voice. A looping voice wraps into its
    /// region; a non-looping voice at or past the end finishes on the next
    /// render.
    pub(super) fn seek_to(&mut self, mut frame: u64) {
        let channels = u64::from(self.clip_channels);
        let VoiceSampleSource::Buffer(clip_data) = &self.sample_source else {
            return;
        };
        if channels == 0 {
            return;
        }
        let total_frames = clip_data.len() as u64 / channels;
        if self.looping {
            let (start, end) = self.loop_bounds(total_frames);
            if frame >= end && end > start {
                frame = start + (frame - start) % (end - start);
            }
        } else {
            frame = frame.min(total_frames);
        }
        self.playback_position = frame.saturating_mul(channels);
        if let Some(processor) = &mut self.time_stretch {
            processor.reset(frame);
        }
        self.resample_phase = 0.0;
        self.resample_history.clear();
        self.effects.reset();
        for tap in self.pcm.iter_mut().flatten() {
            tap.reset();
        }
        self.tail_remaining = None;
        self.routing_epoch = self.routing_epoch.wrapping_add(1);
        if let Some(monitor) = &self.monitor {
            monitor.rebase(frame as f64 / f64::from(self.clip_sample_rate), 0.0);
        }
    }

    /// Swap in the replacement stream and play it from its first frame. The
    /// old sources go back to the worker for release.
    fn replace_stream(&mut self, replacement: StreamReplacement, reclaimer: &mut Reclaimer) {
        let StreamReplacement {
            stream,
            release,
            start_frame,
            looping,
            loop_region,
            offset_seconds,
        } = replacement;
        let channels = u64::from(stream.channels());
        self.clip_sample_rate = stream.sample_rate();
        self.clip_channels = stream.channels();
        let old = std::mem::replace(&mut self.sample_source, VoiceSampleSource::Stream(stream));
        if let VoiceSampleSource::Stream(old) = old {
            reclaimer.defer(Reclaim::StreamSource(old));
        }
        if let Some(old) = std::mem::replace(&mut self.release_source, release) {
            reclaimer.defer(Reclaim::StreamSource(old));
        }
        self.playback_position = start_frame.saturating_mul(channels);
        if let Some(processor) = &mut self.time_stretch {
            processor.reset(start_frame);
        }
        if self.time_stretch_routes.iter().any(Option::is_some) {
            reclaimer.defer(Reclaim::TimeStretchRoutes(std::mem::take(
                &mut self.time_stretch_routes,
            )));
        }
        self.resample_phase = 0.0;
        self.resample_history.clear();
        self.effects.reset();
        for tap in self.pcm.iter_mut().flatten() {
            tap.reset();
        }
        self.tail_remaining = None;
        self.routing_epoch = self.routing_epoch.wrapping_add(1);
        self.looping = looping;
        self.loop_region = loop_region;
        if let Some(monitor) = &self.monitor {
            monitor.rebase(
                start_frame as f64 / f64::from(self.clip_sample_rate),
                offset_seconds,
            );
        }
    }

    fn apply_seek_target(&mut self, target: SeekTarget, reclaimer: &mut Reclaimer) {
        match target {
            SeekTarget::Frame(frame) => self.seek_to(frame),
            SeekTarget::Midi(sampler) => self.replace_midi(sampler, reclaimer),
            SeekTarget::Stream(replacement) => self.replace_stream(replacement, reclaimer),
        }
    }

    /// Whether the pending target can take over. A replacement stream waits
    /// until the worker has primed its ring so the jump lands on audio.
    fn seek_target_ready(&self) -> bool {
        match &self.pending_seek {
            Some(PendingSeek {
                target: SeekTarget::Stream(replacement),
                ..
            }) => replacement.stream.is_primed(),
            _ => true,
        }
    }

    fn is_streamed(&self) -> bool {
        matches!(self.sample_source, VoiceSampleSource::Stream(_))
    }

    /// Replace the loop settings. A buffered voice takes any region inside
    /// the clip. A stream decodes its region on the worker, so only the flag
    /// moves here and a new region arrives as a replacement stream.
    pub(super) fn set_loop(&mut self, looping: bool, loop_region: Option<std::ops::Range<u64>>) {
        let channels = usize::from(self.clip_channels);
        if channels == 0 {
            return;
        }
        match &self.sample_source {
            VoiceSampleSource::Oscillator(_)
            | VoiceSampleSource::Granular(_)
            | VoiceSampleSource::Midi(_)
            | VoiceSampleSource::Graph(_) => {}
            VoiceSampleSource::Buffer(clip_data) => {
                let total_frames = (clip_data.len() / channels) as u64;
                if loop_region
                    .as_ref()
                    .is_some_and(|region| region.start >= region.end || region.end > total_frames)
                {
                    return;
                }
                let changed = self.looping != looping || self.loop_region != loop_region;
                self.looping = looping;
                self.loop_region = loop_region;
                if changed && let Some(processor) = &mut self.time_stretch {
                    // Buffered PCM can be reread from the audible cursor.
                    // Discard analysis of the old region, including EOF
                    // padding prepared ahead of the audible playhead.
                    let mut position = processor.emitted_position;
                    if looping {
                        let bounds = self.loop_region.clone().unwrap_or(0..total_frames);
                        if position >= bounds.end as f64 {
                            position = bounds.start as f64
                                + (position - bounds.start as f64)
                                    % (bounds.end - bounds.start) as f64;
                        }
                    }
                    processor.reset(position.floor() as u64);
                    processor.emitted_position = position;
                    self.playback_position =
                        (position.floor() as u64).saturating_mul(u64::from(self.clip_channels));
                    self.resample_phase = position.fract() / f64::from(processor.options.tempo);
                    self.resample_history.clear();
                }
            }
            VoiceSampleSource::Stream(_) => {
                self.looping = looping && self.loop_region.is_some();
                if let Some(PendingSeek {
                    target: SeekTarget::Stream(replacement),
                    ..
                }) = &mut self.pending_seek
                {
                    replacement.looping = looping && replacement.loop_region.is_some();
                }
            }
        }
    }

    /// Stop looping now and on any stream about to take over.
    pub(super) fn key_off(&mut self) {
        self.key_off = true;
        if let VoiceSampleSource::Midi(source) = &mut self.sample_source {
            source.key_off();
        }
        if let VoiceSampleSource::Granular(source) = &mut self.sample_source {
            source.key_off();
        }
        if let VoiceSampleSource::Graph(source) = &mut self.sample_source {
            source.begin_tail();
        }
        for modulator in self.modulators.iter_mut().flatten() {
            modulator.key_off();
        }
        self.set_loop(false, self.loop_region.clone());
        if let Some(PendingSeek {
            target: SeekTarget::Stream(replacement),
            ..
        }) = &mut self.pending_seek
        {
            replacement.looping = false;
        }
    }

    fn loop_bounds(&self, total_frames: u64) -> (u64, u64) {
        self.loop_region
            .as_ref()
            .map_or((0, total_frames), |region| (region.start, region.end))
    }
}

impl MixerEngine {
    pub(super) fn queue_midi_replacement(
        &mut self,
        voice_id: VoiceId,
        sampler: Box<acacia_audio_midi::sampler::Sampler>,
    ) {
        if self
            .voice_mut(&voice_id)
            .is_some_and(|voice| matches!(voice.sample_source, VoiceSampleSource::Midi(_)))
        {
            self.queue_transport(voice_id, SeekTarget::Midi(sampler));
        } else {
            self.reclaimer.defer(Reclaim::Midi(sampler));
        }
    }
    /// Seek a buffered voice. Streams move through `queue_stream_replacement`.
    pub(super) fn queue_seek(&mut self, voice_id: VoiceId, frame: u64) {
        if self
            .voice_mut(&voice_id)
            .is_some_and(|voice| voice.is_streamed())
        {
            return;
        }
        self.queue_transport(voice_id, SeekTarget::Frame(frame));
    }

    /// Claim the replacement stream for `voice_id` and queue the swap. A
    /// voice that already finished sends the claimed sources back to the
    /// worker.
    pub(super) fn queue_stream_replacement(
        &mut self,
        voice_id: VoiceId,
        stream: StreamingVoiceConsumer,
        release: Option<StreamingVoiceConsumer>,
        replacement: impl FnOnce(
            StreamingVoiceSource,
            Option<StreamingVoiceSource>,
        ) -> StreamReplacement,
    ) {
        let stream = stream.claim();
        let release = release.map(StreamingVoiceConsumer::claim);
        self.queue_transport(voice_id, SeekTarget::Stream(replacement(stream, release)));
    }

    /// Start the ramp down now and jump once it reaches silence. A second
    /// target before the jump replaces the first and keeps its time.
    fn queue_transport(&mut self, voice_id: VoiceId, target: SeekTarget) {
        let ramp = seek_ramp_frames(self.output_sample_rate);
        let now = self.clock.current_samples();
        if let Some(scheduled) = self.scheduled_voices.get_mut(&voice_id) {
            scheduled
                .voice
                .apply_seek_target(target, &mut self.reclaimer);
            return;
        }
        let Some(voice) = self.active_voices.get_mut(&voice_id) else {
            discard_target(target, &mut self.reclaimer);
            return;
        };
        let at = match voice.pending_seek.take() {
            Some(pending) => {
                discard_target(pending.target, &mut self.reclaimer);
                pending.at
            }
            None => {
                voice.seek_ramp = FadeState::new_transition(
                    voice.seek_ramp.current,
                    0.0,
                    ramp,
                    FadeShape::Linear,
                );
                now.saturating_add(u64::from(ramp))
            }
        };
        voice.pending_seek = Some(PendingSeek { target, at });
    }

    /// The next DSP sample at which a voice jumps, so the render splits its
    /// block there.
    pub(super) fn next_transport_sample(&self, now: u64) -> Option<u64> {
        self.active_voices
            .slots()
            .iter()
            .flatten()
            .filter_map(|voice| voice.pending_seek.as_ref().map(|pending| pending.at))
            .filter(|sample| *sample > now)
            .min()
    }

    pub(super) fn apply_transport_at(&mut self, sample: u64) {
        let ramp = seek_ramp_frames(self.output_sample_rate);
        let reclaimer = &mut self.reclaimer;
        for voice in self.active_voices.slots_mut().iter_mut().flatten() {
            let due = voice
                .pending_seek
                .as_ref()
                .is_some_and(|pending| pending.at <= sample);
            if !due || !voice.seek_target_ready() {
                continue;
            }
            let Some(pending) = voice.pending_seek.take() else {
                continue;
            };
            voice.apply_seek_target(pending.target, reclaimer);
            voice.seek_ramp = FadeState::new_fade_in(ramp, FadeShape::Linear);
        }
    }
}
