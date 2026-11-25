use super::source::{SourceRenderResult, effective_source_rate, voice_doppler};
use super::*;
use acacia_audio_voice::voice::time_stretch::PreparedTimeStretch;

#[cfg(feature = "test-support")]
pub mod progress;
#[cfg(not(feature = "test-support"))]
mod progress;
#[cfg(feature = "test-support")]
pub mod read;
#[cfg(not(feature = "test-support"))]
mod read;
test_access! {

pub(super) fn render(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    listener: &ListenerSet,
    speed_of_sound: f32,
    scratch: &mut RenderScratch,
    rates: Option<&[f64]>,
) -> SourceRenderResult {
    let mut processor = voice
        .time_stretch
        .take()
        .expect("prepared source processor");
    let result = render_prepared(
        voice,
        &mut processor,
        shape,
        listener,
        speed_of_sound,
        scratch,
        rates,
    );
    voice.time_stretch = Some(processor);
    result
}
}

fn render_prepared(
    voice: &mut ActiveVoice,
    processor: &mut PreparedTimeStretch,
    shape: RenderCallbackShape,
    listener: &ListenerSet,
    speed_of_sound: f32,
    scratch: &mut RenderScratch,
    rates: Option<&[f64]>,
) -> SourceRenderResult {
    scratch.clear();
    if let VoiceSampleSource::Stream(stream) = &mut voice.sample_source {
        match stream.synchronize_resample_generation() {
            Some(false) => {}
            changed => {
                reset_at_playhead(voice, processor);
                if changed.is_none() {
                    return SourceRenderResult::Skipped;
                }
            }
        }
    }
    let frames = source_frame_limit(voice, shape.frames);
    let channels = usize::from(voice.clip_channels);
    let playback_rate = (voice.playback_rate * voice_doppler(voice, listener, speed_of_sound))
        .clamp(1.0 / 16.0, shape.max_playback_rate);
    let base_rate = effective_source_rate(voice.clip_sample_rate, playback_rate);
    let mut underruns = 0;
    let mut publication = progress::Publication::default();
    let mut frame = 0;
    while frame < frames {
        let mut rate = rates.map_or(base_rate, |rates| rates[frame]);
        if rate == 0.0 {
            publication.flush(voice);
            scratch
                .channel_matched
                .extend(std::iter::repeat_n(0.0, shape.channels));
            frame += 1;
            continue;
        }
        if let VoiceSampleSource::Stream(stream) = &mut voice.sample_source {
            rate = stream.drift_source_rate(
                rate,
                1,
                shape.sample_rate,
                shape.dsp_sample + frame as u64,
                f64::from(voice.clip_sample_rate) * f64::from(shape.max_playback_rate),
            );
        }
        // A constant, native-rate buffer can consume a whole prepared span.
        // Keep per-sample evaluation for stream drift and automated controls.
        let batch = if matches!(voice.sample_source, VoiceSampleSource::Buffer(_))
            && rates.is_none()
            && scratch.transpositions.is_empty()
            && rate == f64::from(shape.sample_rate)
            && voice.resample_phase == 0.0
        {
            (frames - frame).min(acacia_audio_voice::voice::time_stretch::processor::PCM_CAPACITY)
        } else {
            1
        };
        let requested =
            streaming_input_frames(batch, voice.resample_phase, rate, shape.sample_rate);
        let mut invalidated = false;
        let transpose = scratch
            .transpositions
            .get(shape.control_frame + frame)
            .copied();
        processor.fill(requested, transpose, |read_frame, samples| {
            read::frame(voice, read_frame, &mut invalidated, samples)
        });
        if invalidated {
            publication.flush(voice);
            reset_at_playhead(voice, processor);
            break;
        }
        let available = processor.available_frames();
        let usable = if processor.ended() {
            available
        } else {
            available.saturating_sub(resample::filter_lookahead(
                rate,
                shape.sample_rate,
                voice.resample_phase,
            ))
        };
        let ready = batch.min(resample::available_output_frames(
            usable,
            voice.resample_phase,
            rate,
            shape.sample_rate,
        ));
        if ready == 0 {
            if !processor.ended()
                && let VoiceSampleSource::Stream(stream) = &mut voice.sample_source
            {
                let before = stream.underrun_frames();
                stream.record_resample_underrun(
                    frames - frame,
                    rate * f64::from(processor.options.tempo),
                    shape.sample_rate,
                );
                underruns += stream.underrun_frames().saturating_sub(before);
            }
            break;
        }
        let next = convert_source_format_into(
            processor.samples(),
            ResampleSpec {
                mix_matrix: voice
                    .ambisonic
                    .as_ref()
                    .map(|value| value.matrix())
                    .or(voice.mix_matrix.as_deref())
                    .or(voice.default_mix_matrix.as_deref()),
                render_samples: true,
                history: voice.resample_history.samples(),
                input_channels: channels,
                source_rate: rate.into(),
                output_rate: shape.sample_rate,
                source_phase: voice.resample_phase,
                output_channels: shape.channels,
                max_output_frames: ready,
            },
            &mut scratch.decoded,
            &mut scratch.resample,
        );
        let rendered = scratch.decoded.len() / shape.channels;
        let mut start = processor.input_position(voice.resample_phase);
        for offset in 0..rendered {
            let phase = if offset + 1 == rendered {
                next
            } else {
                (offset + 1) as f64
            };
            let end = processor.input_position(phase);
            publication.record(
                voice,
                processor,
                start,
                end,
                shape.dsp_sample + (frame + offset) as u64,
            );
            start = end;
        }
        let end = processor.input_position(next);
        processor.emitted_position = processor.mapping.position(end);
        voice.playback_position = (processor.emitted_position.floor() as u64)
            .saturating_mul(u64::from(voice.clip_channels));
        let consumed = (next.floor() as usize).min(available);
        voice
            .resample_history
            .advance(processor.samples(), consumed, channels);
        processor.discard(consumed);
        voice.resample_phase = next - consumed as f64;
        scratch.channel_matched.extend_from_slice(&scratch.decoded);
        frame += rendered;
    }
    publication.flush(voice);
    let finished = processor.ended() && processor.available_frames() == 0;
    if finished {
        voice.resample_phase = 0.0;
    }
    SourceRenderResult::Rendered {
        finished,
        underrun_frames: underruns,
    }
}

fn reset_at_playhead(voice: &mut ActiveVoice, processor: &mut PreparedTimeStretch) {
    processor.reset(voice.playback_position / u64::from(voice.clip_channels));
    voice.resample_phase = 0.0;
    voice.resample_history.clear();
}
