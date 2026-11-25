use super::*;

use acacia_audio_effects::cost::Stopwatch;

use acacia_audio_spatial::spatial::doppler::doppler_pitch;
use acacia_audio_spatial::spatial::panning::constant_power_pan;
#[cfg(feature = "test-support")]
pub mod bus_pass;
#[cfg(not(feature = "test-support"))]
mod bus_pass;
#[cfg(feature = "test-support")]
pub mod gains;
#[cfg(not(feature = "test-support"))]
mod gains;
#[cfg(feature = "test-support")]
pub mod graph_clip;
#[cfg(not(feature = "test-support"))]
pub(crate) mod graph_clip;
#[cfg(feature = "test-support")]
pub mod hdr;
#[cfg(not(feature = "test-support"))]
mod hdr;
#[cfg(feature = "test-support")]
pub mod output_pass;
#[cfg(not(feature = "test-support"))]
mod output_pass;
#[cfg(feature = "test-support")]
pub mod playback_rate;
#[cfg(not(feature = "test-support"))]
mod playback_rate;
pub mod reflections;
#[cfg(feature = "test-support")]
pub mod routing;
#[cfg(not(feature = "test-support"))]
mod routing;
#[cfg(feature = "test-support")]
pub mod source;
#[cfg(not(feature = "test-support"))]
mod source;
#[cfg(feature = "test-support")]
pub mod stream;
#[cfg(not(feature = "test-support"))]
mod stream;
#[cfg(feature = "test-support")]
pub mod time_stretch;
#[cfg(not(feature = "test-support"))]
mod time_stretch;
#[cfg(feature = "test-support")]
pub mod transposition;
#[cfg(not(feature = "test-support"))]
mod transposition;
#[cfg(feature = "test-support")]
pub mod voice_pass;
#[cfg(not(feature = "test-support"))]
mod voice_pass;
use acacia_audio_voice::voice::stream::StreamingReadStatus;

use acacia_audio_core::resample;
use resample::{ResampleSpec, convert_source_format_into, streaming_input_frames};

fn source_frame_limit(voice: &ActiveVoice, frames: usize) -> usize {
    let stop =
        (voice.state == VoiceState::Stopping).then_some(voice.fade.remaining_samples() as usize);
    let transition = voice
        .transition_out
        .then_some(voice.seek_ramp.remaining_samples() as usize);
    stop.into_iter().chain(transition).fold(frames, usize::min)
}
test_access! {

#[derive(Clone, Copy)]
struct RenderCallbackShape {
    render_samples: bool,
    frames: usize,
    channels: usize,
    stereo_pair: Option<[usize; 2]>,
    sample_rate: u32,
    sample_count: usize,
    max_playback_rate: f32,
    dsp_sample: u64,
    compensation_tail: usize,
    control_frame: usize,
}
}

impl MixerEngine {
    /// Render the requested callback without changing fixed buffer capacities.
    /// Oversized callbacks are processed as consecutive `max_frames` chunks.
    /// A rendered block records its wall time in the diagnostics.
    pub fn render(&mut self, output: &mut [f32], frames: usize, channels: usize, sample_rate: u32) {
        let cost_window = self.diagnostics.render_window();
        let stopwatch = Stopwatch::start();
        self.reclaimer.retry_pending();
        output.fill(0.0);
        if frames == 0
            || channels == 0
            || channels > self.render_limits.out_channels
            || sample_rate == 0
            || sample_rate != self.output_sample_rate
        {
            return;
        }

        let render_frames = frames.min(output.len() / channels);
        if self.command_position.stopped()
            && self.reclaimer.prepare_objects(1)
            && let Some(timeline) = self.command_position.retire()
        {
            self.reclaimer
                .defer(crate::mixer::reclaim::Reclaim::CommandTimeline(timeline));
        }
        let paused = self.clock.is_paused();
        let render_frame = self.command_position.frame();
        let ticket = self.command_position.begin_render(
            render_frames,
            channels,
            sample_rate,
            self.clock.current_samples(),
            paused,
            self.render_limits.max_frames,
        );
        if paused {
            self.command_position.finish_render(ticket);
            return;
        }
        let max_chunk_frames = self.render_limits.max_frames;
        let mut frame_offset = 0;
        while frame_offset < render_frames {
            let dispatch_sample = self.clock.current_samples() + frame_offset as u64;
            self.refresh_transition_times(dispatch_sample);
            let mut chunk_frames = (render_frames - frame_offset).min(max_chunk_frames);
            let boundaries = [
                self.scheduled_voices.next_dsp_sample(dispatch_sample),
                self.next_transport_sample(dispatch_sample),
                self.next_stop_sample(dispatch_sample),
                self.next_transition_sample(dispatch_sample),
            ];
            for next_sample in boundaries.into_iter().flatten() {
                let frames_until = next_sample.saturating_sub(dispatch_sample);
                if frames_until != 0 {
                    chunk_frames =
                        chunk_frames.min(usize::try_from(frames_until).unwrap_or(usize::MAX));
                }
            }
            let sample_start = frame_offset * channels;
            let sample_end = sample_start + chunk_frames * channels;
            self.render_chunk(
                &mut output[sample_start..sample_end],
                chunk_frames,
                channels,
                sample_rate,
                dispatch_sample,
                render_frame.saturating_add(frame_offset as u64),
            );
            frame_offset += chunk_frames;
        }
        self.reclaimer.retry_pending();
        self.diagnostics.record_render_cost(
            cost_window,
            stopwatch.elapsed(),
            render_frames,
            sample_rate,
        );
        self.command_position.finish_render(ticket);
    }

    fn render_chunk(
        &mut self,
        output: &mut [f32],
        frames: usize,
        channels: usize,
        sample_rate: u32,
        dispatch_sample: u64,
        render_frame: u64,
    ) {
        self.dispatch_scheduled_at(dispatch_sample);
        self.apply_transport_at(dispatch_sample);
        self.apply_stops_at(dispatch_sample);
        self.apply_transitions_at(dispatch_sample);
        self.prepare_groups(dispatch_sample, render_frame);
        self.select_physical_voices(dispatch_sample);
        self.prepare_reverb_zones(sample_rate);
        self.graph.solo =
            crate::mixer::solo::SoloRouting::prepare(&self.graph, &self.active_voices);
        self.graph
            .profile
            .begin(&self.graph.layout, &self.graph.buses);
        let sample_count = frames * channels;
        for bus in &mut self.graph.buses {
            bus.mix_buffer[..sample_count].fill(0.0);
        }

        if let Some(compensation) = &mut self.compensation {
            compensation.prepare(&self.graph, &self.active_voices, channels, sample_rate);
        }

        self.prepare_hdr(frames, sample_rate, dispatch_sample);
        self.sync_reflections();
        self.render_voice_pass(frames, channels, sample_rate, dispatch_sample);
        self.render_bus_pass(frames, channels, sample_rate, dispatch_sample);
        self.render_output_pass(output, sample_count);
    }
}
