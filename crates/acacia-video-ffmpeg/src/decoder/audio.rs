use std::time::Instant;

use ffmpeg_next as ff;

use acacia_video::{VideoAudioCodec, VideoAudioMetadata, VideoAudioTrack, VideoError};

const MAX_DECODED_AUDIO_BYTES: usize = 512 * 1024 * 1024;

/// Owned audio decode state, built before the packet loop so it never borrows
/// the input context. `samples` accumulates interleaved f32 PCM.
struct AudioState {
    index: usize,
    decoder: ff::decoder::Audio,
    resampler: ff::software::resampling::context::Context,
    sample_rate: u32,
    channels: u16,
    tb_num: i32,
    tb_den: i32,
    start_pts: i64,
    video_start_seconds: f64,
    samples: Vec<f32>,
}

/// Decode the entire audio track from `ictx` (Input A), consuming the context.
/// Returns `None` when the container carries no audio or produced no samples.
pub(super) fn decode_all_audio(
    mut ictx: ff::format::context::Input,
    video_start_seconds: f64,
    video_duration: f64,
    deadline: Option<Instant>,
) -> Result<Option<VideoAudioTrack>, VideoError> {
    let Some(mut audio) = build_audio_state(&ictx, video_start_seconds)? else {
        return Ok(None);
    };
    let input_index = audio.index;
    validate_audio_duration_limit(video_duration, audio.sample_rate, audio.channels)
        .map_err(|error| crate::stream_error("audio", input_index, error))?;

    loop {
        crate::check_deadline(deadline, None)?;
        let mut packet = ff::Packet::empty();
        match packet.read(&mut ictx) {
            Ok(()) if packet.stream() == audio.index => {
                audio.decoder.send_packet(&packet).map_err(|e| {
                    crate::stream_error(
                        "audio",
                        input_index,
                        VideoError::Decode(format!("send_packet: {e}")),
                    )
                })?;
                drain_audio(&mut audio)
                    .map_err(|error| crate::stream_error("audio", input_index, error))?;
            }
            Ok(()) => {}
            Err(ff::Error::Eof) => break,
            Err(error) => {
                return Err(crate::stream_error(
                    "audio",
                    input_index,
                    VideoError::Decode(format!("demux read: {error}")),
                ))
            }
        }
    }
    crate::check_deadline(deadline, None)?;

    audio.decoder.send_eof().map_err(|e| {
        crate::stream_error(
            "audio",
            input_index,
            VideoError::Decode(format!("send_eof: {e}")),
        )
    })?;
    drain_audio(&mut audio).map_err(|error| crate::stream_error("audio", input_index, error))?;
    flush_audio_resampler(&mut audio)
        .map_err(|error| crate::stream_error("audio", input_index, error))?;

    if audio.samples.is_empty() {
        Ok(None)
    } else {
        fit_audio_to_video_duration(
            &mut audio.samples,
            audio.sample_rate,
            audio.channels,
            video_duration,
        )
        .map_err(|error| crate::stream_error("audio", input_index, error))?;
        Ok(Some(VideoAudioTrack {
            samples: audio.samples.into(),
            sample_rate: audio.sample_rate,
            channels: audio.channels,
        }))
    }
}

/// Build the audio decode state from the best audio stream, if any. Everything
/// returned owns its state, so the caller can then mutably borrow `ictx` for the
/// packet loop.
fn build_audio_state(
    ictx: &ff::format::context::Input,
    video_start_seconds: f64,
) -> Result<Option<AudioState>, VideoError> {
    let Some(stream) = ictx.streams().best(ff::media::Type::Audio) else {
        return Ok(None);
    };
    let index = stream.index();
    let time_base = stream.time_base();
    let start_pts = if stream.start_time() == ff::ffi::AV_NOPTS_VALUE {
        0
    } else {
        stream.start_time()
    };
    let params = stream.parameters();
    let codec = params.id();
    let decoder = ff::codec::context::Context::from_parameters(params)
        .map_err(|e| {
            crate::stream_error(
                "audio",
                index,
                VideoError::Decode(format!("codec context: {e}")),
            )
        })?
        .decoder()
        .audio()
        .map_err(|error| {
            crate::input_decoder_open_error("audio", index, codec, "open decoder", error)
        })?;

    let sample_rate = decoder.rate();
    let channels = decoder.channels();
    if sample_rate == 0 || channels == 0 {
        return Err(crate::stream_error(
            "audio",
            index,
            VideoError::Unsupported("invalid sample rate or channel count".into()),
        ));
    }
    let decoded_layout = decoder.channel_layout();
    let layout = if decoded_layout.is_empty() {
        ff::ChannelLayout::default(i32::from(channels))
    } else {
        decoded_layout
    };
    // Target: interleaved f32 at the source rate/layout (Opus and AAC decode to
    // planar f32, so a planar->packed resample is required regardless).
    let resampler = ff::software::resampling::context::Context::get(
        decoder.format(),
        layout,
        sample_rate,
        ff::format::Sample::F32(ff::format::sample::Type::Packed),
        layout,
        sample_rate,
    )
    .map_err(|e| {
        crate::stream_error(
            "audio",
            index,
            VideoError::Decode(format!("resampler: {e}")),
        )
    })?;

    Ok(Some(AudioState {
        index,
        decoder,
        resampler,
        sample_rate,
        channels,
        tb_num: time_base.numerator(),
        tb_den: time_base.denominator(),
        start_pts,
        video_start_seconds,
        samples: Vec::new(),
    }))
}

/// Drain every currently-decodable audio frame, resampling each to interleaved
/// f32 and appending it to the accumulator.
fn drain_audio(audio: &mut AudioState) -> Result<(), VideoError> {
    let mut decoded = ff::frame::Audio::empty();
    loop {
        match audio.decoder.receive_frame(&mut decoded) {
            Ok(()) => {}
            Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => break,
            Err(ff::Error::Eof) => break,
            Err(error) => return Err(VideoError::Decode(format!("receive_frame: {error}"))),
        }
        let pts = decoded.pts();
        let mut out = ff::frame::Audio::empty();
        audio
            .resampler
            .run(&decoded, &mut out)
            .map_err(|e| VideoError::Decode(format!("resample: {e}")))?;
        append_audio_output(audio, &out, pts)?;
    }
    Ok(())
}

fn flush_audio_resampler(audio: &mut AudioState) -> Result<(), VideoError> {
    while let Some(delay) = audio.resampler.delay() {
        let output = *audio.resampler.output();
        let output_samples = usize::try_from(delay.output.max(1))
            .map_err(|_| VideoError::Decode("resampler delay is too large".into()))?;
        let mut out = ff::frame::Audio::new(output.format, output_samples, output.channel_layout);
        let delay = audio
            .resampler
            .flush(&mut out)
            .map_err(|e| VideoError::Decode(format!("resampler flush: {e}")))?;
        append_audio_output(audio, &out, None)?;
        if delay.is_none() {
            break;
        }
    }
    Ok(())
}

fn append_audio_output(
    audio: &mut AudioState,
    out: &ff::frame::Audio,
    pts: Option<i64>,
) -> Result<(), VideoError> {
    if out.samples() == 0 {
        return Ok(());
    }

    let channels = usize::from(audio.channels);
    let sample_count = out
        .samples()
        .checked_mul(channels)
        .ok_or_else(|| VideoError::Decode("decoded audio frame is too large".into()))?;
    ensure_audio_sample_limit(sample_count)?;
    let byte_count = sample_count
        .checked_mul(std::mem::size_of::<f32>())
        .ok_or_else(|| VideoError::Decode("decoded audio byte count overflow".into()))?;
    let bytes = out
        .data(0)
        .get(..byte_count)
        .ok_or_else(|| VideoError::Decode("decoded audio frame is truncated".into()))?;
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(sample_count)
        .map_err(|_| VideoError::Decode("decoded audio frame allocation is too large".into()))?;
    for value in bytes.chunks_exact(std::mem::size_of::<f32>()) {
        samples.push(f32::from_ne_bytes(
            value.try_into().expect("f32 chunk has exact width"),
        ));
    }

    let mut skip_samples = 0;
    if let Some(target_frame) = pts
        .or((audio.samples.is_empty()).then_some(audio.start_pts))
        .and_then(|timestamp| audio_target_frame(audio, timestamp))
    {
        let current_frame = audio.samples.len() / channels;
        if let Ok(target_frame) = usize::try_from(target_frame) {
            if target_frame > current_frame {
                let silence_samples = (target_frame - current_frame)
                    .checked_mul(channels)
                    .ok_or_else(|| VideoError::Decode("audio timestamp gap is too large".into()))?;
                let total = audio
                    .samples
                    .len()
                    .checked_add(silence_samples)
                    .ok_or_else(|| VideoError::Decode("decoded audio size overflow".into()))?;
                ensure_audio_sample_limit(total)?;
                audio.samples.try_reserve(silence_samples).map_err(|_| {
                    VideoError::Decode("audio timestamp gap allocation is too large".into())
                })?;
                audio.samples.resize(total, 0.0);
            } else {
                skip_samples = (current_frame - target_frame).saturating_mul(channels);
            }
        } else if target_frame < 0 {
            let overlap_frames = usize::try_from(
                (current_frame as u128).saturating_add(i128::from(target_frame).unsigned_abs()),
            )
            .unwrap_or(usize::MAX);
            skip_samples = overlap_frames.saturating_mul(channels);
        } else {
            return Err(VideoError::Decode("audio timestamp is too large".into()));
        }
    }
    if skip_samples < samples.len() {
        let appended = samples.len() - skip_samples;
        let total = audio
            .samples
            .len()
            .checked_add(appended)
            .ok_or_else(|| VideoError::Decode("decoded audio size overflow".into()))?;
        ensure_audio_sample_limit(total)?;
        audio.samples.extend_from_slice(&samples[skip_samples..]);
    }
    Ok(())
}

fn audio_target_frame(audio: &AudioState, timestamp: i64) -> Option<i64> {
    if audio.tb_den == 0 {
        return None;
    }
    let absolute_seconds = timestamp as f64 * audio.tb_num as f64 / audio.tb_den as f64;
    let frame = (absolute_seconds - audio.video_start_seconds) * f64::from(audio.sample_rate);
    (frame.is_finite() && frame >= i64::MIN as f64 && frame <= i64::MAX as f64)
        .then(|| frame.round() as i64)
}

fn fit_audio_to_video_duration(
    samples: &mut Vec<f32>,
    sample_rate: u32,
    channels: u16,
    duration: f64,
) -> Result<(), VideoError> {
    if !duration.is_finite() || duration <= 0.0 {
        return Ok(());
    }
    let target_frames = duration * f64::from(sample_rate);
    if target_frames > usize::MAX as f64 {
        return Err(VideoError::Decode(
            "video duration is too large for decoded audio".into(),
        ));
    }
    let target_samples = (target_frames.round() as usize)
        .checked_mul(usize::from(channels))
        .ok_or_else(|| VideoError::Decode("decoded audio size overflow".into()))?;
    ensure_audio_sample_limit(target_samples)?;
    if target_samples > samples.len() {
        samples
            .try_reserve(target_samples - samples.len())
            .map_err(|_| VideoError::Decode("decoded audio allocation is too large".into()))?;
    }
    samples.resize(target_samples, 0.0);
    Ok(())
}

fn validate_audio_duration_limit(
    duration: f64,
    sample_rate: u32,
    channels: u16,
) -> Result<(), VideoError> {
    if !duration.is_finite() || duration <= 0.0 {
        return Ok(());
    }
    let samples = duration * f64::from(sample_rate) * f64::from(channels);
    if !samples.is_finite() || samples > (MAX_DECODED_AUDIO_BYTES / 4) as f64 {
        return Err(VideoError::Unsupported(format!(
            "decoded audio exceeds the {} MiB per-clip limit",
            MAX_DECODED_AUDIO_BYTES / (1024 * 1024)
        )));
    }
    Ok(())
}

fn ensure_audio_sample_limit(samples: usize) -> Result<(), VideoError> {
    if samples > MAX_DECODED_AUDIO_BYTES / std::mem::size_of::<f32>() {
        return Err(VideoError::Unsupported(format!(
            "decoded audio exceeds the {} MiB per-clip limit",
            MAX_DECODED_AUDIO_BYTES / (1024 * 1024)
        )));
    }
    Ok(())
}

pub(super) fn probe_audio_metadata(
    ictx: &ff::format::context::Input,
) -> Result<Option<VideoAudioMetadata>, VideoError> {
    let Some(stream) = ictx.streams().best(ff::media::Type::Audio) else {
        return Ok(None);
    };
    let parameters = stream.parameters();
    let codec_id = parameters.id();
    let codec = VideoAudioCodec::from_backend_name(codec_id.name());
    let decoder = ff::codec::context::Context::from_parameters(parameters)
        .map_err(|e| {
            crate::stream_error(
                "audio",
                stream.index(),
                VideoError::Decode(format!("metadata codec context: {e}")),
            )
        })?
        .decoder()
        .audio()
        .map_err(|error| {
            crate::input_decoder_open_error(
                "audio",
                stream.index(),
                codec_id,
                "open metadata decoder",
                error,
            )
        })?;
    let sample_rate = decoder.rate();
    let channels = decoder.channels();
    if sample_rate == 0 || channels == 0 {
        return Err(crate::stream_error(
            "audio",
            stream.index(),
            VideoError::Unsupported("invalid sample rate or channel count".into()),
        ));
    }
    Ok(Some(VideoAudioMetadata {
        codec,
        sample_rate,
        channels,
    }))
}
