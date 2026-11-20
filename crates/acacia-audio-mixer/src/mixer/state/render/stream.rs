use super::*;

pub(super) enum StreamRenderResult {
    Finished,
    Skipped,
    Rendered {
        finished: bool,
        underrun_frames: u64,
        source_rate: f64,
    },
}

pub(super) fn render_stream(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    source_rate: f64,
    scratch: &mut RenderScratch,
) -> StreamRenderResult {
    let VoiceSampleSource::Stream(stream) = &mut voice.sample_source else {
        unreachable!()
    };
    let channels = usize::from(voice.clip_channels);
    let underruns_before = stream.underrun_frames();
    match stream.synchronize_resample_generation() {
        Some(true) => {
            voice.resample_phase = 0.0;
            voice.resample_history.clear();
        }
        Some(false) => {}
        None => {
            voice.resample_phase = 0.0;
            voice.resample_history.clear();
            return StreamRenderResult::Skipped;
        }
    }
    let source_rate = stream.drift_source_rate(
        source_rate,
        shape.frames,
        shape.sample_rate,
        shape.dsp_sample,
        f64::from(voice.clip_sample_rate) * f64::from(shape.max_playback_rate),
    );
    let input_frames = streaming_input_frames(
        shape.frames,
        voice.resample_phase,
        source_rate,
        shape.sample_rate,
    );
    let frame_channels = u64::from(voice.clip_channels);
    let start_frame = voice.playback_position / frame_channels;
    // Frames left before the release point. A span past `usize::MAX` is more
    // than one callback reads, so it saturates there.
    let until_release = voice
        .loop_region
        .as_ref()
        .filter(|_| !voice.looping)
        .map(|region| {
            usize::try_from(region.end.saturating_sub(start_frame)).unwrap_or(usize::MAX)
        });
    let body_frames = input_frames.min(until_release.unwrap_or(usize::MAX));
    let read = stream.pull_resample_input(body_frames);
    if read.status == StreamingReadStatus::Flushed || read.generation_changed {
        voice.resample_phase = 0.0;
        voice.resample_history.clear();
        return StreamRenderResult::Skipped;
    }
    let copied = (stream.resample_input().len() / channels).min(body_frames);
    scratch
        .decoded
        .extend_from_slice(&stream.resample_input()[..copied * channels]);
    let mut ended = read.status == StreamingReadStatus::Ended;
    if until_release == Some(copied) && copied < input_frames {
        if let Some(release) = &mut voice.release_source {
            match release.synchronize_resample_generation() {
                Some(false) => {}
                _ => {
                    voice.resample_phase = 0.0;
                    voice.resample_history.clear();
                    return StreamRenderResult::Skipped;
                }
            }
            let read = release.pull_resample_input(input_frames - copied);
            if read.status == StreamingReadStatus::Flushed || read.generation_changed {
                voice.resample_phase = 0.0;
                voice.resample_history.clear();
                return StreamRenderResult::Skipped;
            }
            let count = (release.resample_input().len() / channels).min(input_frames - copied);
            scratch
                .decoded
                .extend_from_slice(&release.resample_input()[..count * channels]);
            ended = read.status == StreamingReadStatus::Ended;
        } else {
            ended = true;
        }
    }
    if scratch.decoded.is_empty() {
        if ended {
            return StreamRenderResult::Finished;
        }
        stream.record_resample_underrun(shape.frames, source_rate, shape.sample_rate);
        return StreamRenderResult::Rendered {
            finished: false,
            underrun_frames: stream.underrun_frames() - underruns_before,
            source_rate,
        };
    }
    let usable = (scratch.decoded.len() / channels).saturating_sub(if ended {
        0
    } else {
        resample::filter_lookahead(source_rate, shape.sample_rate, voice.resample_phase)
    });
    let available_output = resample::available_output_frames(
        usable,
        voice.resample_phase,
        source_rate,
        shape.sample_rate,
    );
    convert_source_format_into(
        &scratch.decoded,
        ResampleSpec {
            mix_matrix: voice
                .ambisonic
                .as_ref()
                .map(|value| value.matrix())
                .or(voice.mix_matrix.as_deref())
                .or(voice.default_mix_matrix.as_deref()),
            render_samples: shape.render_samples,
            history: voice.resample_history.samples(),
            input_channels: channels,
            source_rate: source_rate.into(),
            output_rate: shape.sample_rate,
            source_phase: voice.resample_phase,
            output_channels: shape.channels,
            max_output_frames: shape.frames.min(available_output),
        },
        &mut scratch.channel_matched,
        &mut scratch.resample,
    );
    let rendered = scratch.channel_matched.len() / shape.channels;
    if !ended {
        stream.record_resample_underrun(
            shape.frames.saturating_sub(rendered),
            source_rate,
            shape.sample_rate,
        );
    }
    let underrun_frames = stream.underrun_frames() - underruns_before;
    let next_source = resample::snap_source_frame(
        voice.resample_phase + rendered as f64 * source_rate / f64::from(shape.sample_rate),
    );
    let consumed = (next_source.floor() as usize).min(scratch.decoded.len() / channels);
    let step = source_rate / f64::from(shape.sample_rate);
    let body_output = until_release.map_or(rendered, |remaining| {
        (((remaining as f64 - voice.resample_phase) / step)
            .ceil()
            .max(0.0) as usize)
            .min(rendered)
    });
    stream.stage_playback(
        shape.dsp_sample,
        body_output,
        voice.resample_phase,
        step,
        consumed.min(until_release.unwrap_or(usize::MAX)),
    );
    if let (Some(remaining), Some(release)) = (until_release, &voice.release_source) {
        release.stage_playback(
            shape.dsp_sample.saturating_add(body_output as u64),
            rendered - body_output,
            (voice.resample_phase + body_output as f64 * step - remaining as f64).max(0.0),
            step,
            consumed.saturating_sub(remaining),
        );
    }
    voice
        .resample_history
        .advance(&scratch.decoded, consumed, channels);
    voice.resample_phase = next_source - consumed as f64;
    let mut finished;
    if until_release.is_some_and(|remaining| consumed >= remaining) {
        let remaining = until_release.expect("release boundary");
        stream.discard_resample_input(remaining);
        if let Some(release) = &mut voice.release_source {
            release.discard_resample_input(consumed - remaining);
            std::mem::swap(stream, release);
            voice.loop_region = None;
            finished = stream.resample_input_drained();
        } else {
            finished = true;
        }
    } else {
        stream.discard_resample_input(consumed);
        finished = stream.resample_input_drained();
    }
    let mut next_frame = start_frame.saturating_add(consumed as u64);
    if voice.looping
        && let Some(region) = &voice.loop_region
    {
        if next_frame >= region.end {
            next_frame = region.start + (next_frame - region.start) % (region.end - region.start);
        }
        finished = false;
    }
    voice.playback_position = next_frame.saturating_mul(frame_channels);
    StreamRenderResult::Rendered {
        finished,
        underrun_frames,
        source_rate,
    }
}
