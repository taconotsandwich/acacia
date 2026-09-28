use super::source::{SourceRenderResult, effective_source_rate, render_source, voice_doppler};
use super::*;

pub(super) fn render_playback_rate_source(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    listener: &ListenerState,
    speed_of_sound: f32,
    scratch: &mut RenderScratch,
) -> SourceRenderResult {
    if !matches!(voice.sample_source, VoiceSampleSource::Stream(_)) {
        return render_playback_rate_block(voice, shape, listener, speed_of_sound, scratch);
    }
    scratch.playback_rate_source.clear();
    let frames = if voice.state == VoiceState::Stopping {
        shape.frames.min(voice.fade.remaining_samples() as usize)
    } else {
        shape.frames
    };
    let base_playback_rate = voice.playback_rate;
    let doppler = voice_doppler(voice, listener, speed_of_sound);
    let mut finished = false;
    let mut underruns = 0;
    for frame in 0..frames {
        let before = voice.modulators;
        let tape_before = voice.tape.clone();
        let tape = voice.tape.advance();
        let modulated = crate::voice::modulation::evaluate(
            &mut voice.modulators,
            crate::ModulationTarget::PlaybackRate,
            f64::from(base_playback_rate),
            shape.sample_rate,
            &scratch.sidechain_inputs,
            frame,
        );
        let playback_rate = (modulated * f64::from(doppler))
            .clamp(1.0 / 16.0, f64::from(shape.max_playback_rate))
            as f32;
        let rates =
            [effective_source_rate(voice.clip_sample_rate, playback_rate) * f64::from(tape)];
        let result = render_source(
            voice,
            RenderCallbackShape {
                control_frame: shape.control_frame + frame,
                frames: 1,
                sample_count: shape.channels,
                dsp_sample: shape.dsp_sample.saturating_add(frame as u64),
                ..shape
            },
            listener,
            speed_of_sound,
            scratch,
            Some(&rates),
        );

        match result {
            SourceRenderResult::Finished => {
                finished = true;
                break;
            }
            SourceRenderResult::Skipped => {
                // Stream flushes may invalidate this source sample. Keep phase
                // until a sample can be rendered from the new generation.
                voice.modulators = before;
                voice.tape = tape_before;
                if frame == 0 {
                    return SourceRenderResult::Skipped;
                }
            }
            SourceRenderResult::Rendered {
                finished: ended,
                underrun_frames,
            } => {
                finished = ended;
                underruns += underrun_frames;
                scratch
                    .playback_rate_source
                    .extend(scratch.channel_matched.iter().map(|sample| sample * tape));
                if finished {
                    break;
                }
            }
        }
        scratch
            .playback_rate_source
            .resize((frame + 1) * shape.channels, 0.0);
    }
    std::mem::swap(
        &mut scratch.playback_rate_source,
        &mut scratch.channel_matched,
    );
    SourceRenderResult::Rendered {
        finished,
        underrun_frames: underruns,
    }
}

fn render_playback_rate_block(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    listener: &ListenerState,
    speed_of_sound: f32,
    scratch: &mut RenderScratch,
) -> SourceRenderResult {
    let mut rates = std::mem::take(&mut scratch.playback_rates);
    rates.clear();
    scratch.tape_gains.clear();
    let doppler = voice_doppler(voice, listener, speed_of_sound);
    let frames = if voice.state == VoiceState::Stopping {
        shape.frames.min(voice.fade.remaining_samples() as usize)
    } else {
        shape.frames
    };
    for frame in 0..frames {
        let modulated = crate::voice::modulation::evaluate(
            &mut voice.modulators,
            crate::ModulationTarget::PlaybackRate,
            f64::from(voice.playback_rate),
            shape.sample_rate,
            &scratch.sidechain_inputs,
            frame,
        );
        let playback_rate = (modulated * f64::from(doppler))
            .clamp(1.0 / 16.0, f64::from(shape.max_playback_rate))
            as f32;
        let tape = voice.tape.advance();
        scratch.tape_gains.push(tape);
        rates.push(effective_source_rate(voice.clip_sample_rate, playback_rate) * f64::from(tape));
    }
    let result = render_source(
        voice,
        shape,
        listener,
        speed_of_sound,
        scratch,
        Some(&rates),
    );
    for (frame, samples) in scratch
        .channel_matched
        .chunks_mut(shape.channels)
        .enumerate()
    {
        let gain = scratch.tape_gains[frame];
        for sample in samples {
            *sample *= gain;
        }
    }
    scratch.playback_rates = rates;
    result
}
