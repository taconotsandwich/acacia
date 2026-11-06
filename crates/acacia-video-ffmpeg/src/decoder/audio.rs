use std::time::Instant;

use ffmpeg_next as ff;

use acacia_video::{VideoAudioCodec, VideoAudioMetadata, VideoError};

/// Owned audio decode state, built before the packet loop so it never borrows
/// the input context. Validation holds only the current decoded and resampled
/// frames; each is discarded before the next one is received.
struct AudioValidationState {
    index: usize,
    decoder: ff::decoder::Audio,
    resampler: ff::software::resampling::context::Context,
    channels: u16,
}

/// Validate every audio packet and frame from `ictx`, consuming the context.
/// Resampled output is checked and discarded one frame at a time.
pub(super) fn validate_audio(
    mut ictx: ff::format::context::Input,
    deadline: Option<Instant>,
) -> Result<(), VideoError> {
    let Some(mut audio) = build_audio_validation_state(&ictx)? else {
        return Ok(());
    };
    let input_index = audio.index;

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
                drain_audio_frames(&mut audio, deadline)
                    .map_err(|error| crate::stream_error("audio", input_index, error))?;
            }
            Ok(()) => {}
            Err(ff::Error::Eof) => break,
            Err(error) => {
                return Err(crate::stream_error(
                    "audio",
                    input_index,
                    VideoError::Decode(format!("demux read: {error}")),
                ));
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
    drain_audio_frames(&mut audio, deadline)
        .map_err(|error| crate::stream_error("audio", input_index, error))?;
    flush_audio_resampler(&mut audio, deadline)
        .map_err(|error| crate::stream_error("audio", input_index, error))?;
    Ok(())
}

/// Build the audio decode state from the best audio stream, if any. Everything
/// returned owns its state, so the caller can then mutably borrow `ictx` for the
/// packet loop.
fn build_audio_validation_state(
    ictx: &ff::format::context::Input,
) -> Result<Option<AudioValidationState>, VideoError> {
    let Some(stream) = ictx.streams().best(ff::media::Type::Audio) else {
        return Ok(None);
    };
    let index = stream.index();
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

    Ok(Some(AudioValidationState {
        index,
        decoder,
        resampler,
        channels,
    }))
}

/// Drain every currently-decodable audio frame, resampling each to interleaved
/// f32 and discarding it after its layout has been validated.
fn drain_audio_frames(
    audio: &mut AudioValidationState,
    deadline: Option<Instant>,
) -> Result<(), VideoError> {
    let mut decoded = ff::frame::Audio::empty();
    loop {
        crate::check_deadline(deadline, None)?;
        match audio.decoder.receive_frame(&mut decoded) {
            Ok(()) => {}
            Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => break,
            Err(ff::Error::Eof) => break,
            Err(error) => return Err(VideoError::Decode(format!("receive_frame: {error}"))),
        }
        let mut out = ff::frame::Audio::empty();
        audio
            .resampler
            .run(&decoded, &mut out)
            .map_err(|e| VideoError::Decode(format!("resample: {e}")))?;
        validate_audio_output(audio, &out)?;
    }
    Ok(())
}

fn flush_audio_resampler(
    audio: &mut AudioValidationState,
    deadline: Option<Instant>,
) -> Result<(), VideoError> {
    while let Some(delay) = audio.resampler.delay() {
        crate::check_deadline(deadline, None)?;
        let output = *audio.resampler.output();
        let output_samples = usize::try_from(delay.output.max(1))
            .map_err(|_| VideoError::Decode("resampler delay is too large".into()))?;
        let mut out = ff::frame::Audio::new(output.format, output_samples, output.channel_layout);
        let delay = audio
            .resampler
            .flush(&mut out)
            .map_err(|e| VideoError::Decode(format!("resampler flush: {e}")))?;
        validate_audio_output(audio, &out)?;
        if delay.is_none() {
            break;
        }
    }
    Ok(())
}

fn validate_audio_output(
    audio: &AudioValidationState,
    out: &ff::frame::Audio,
) -> Result<(), VideoError> {
    if out.samples() == 0 {
        return Ok(());
    }

    let channels = usize::from(audio.channels);
    let sample_count = out
        .samples()
        .checked_mul(channels)
        .ok_or_else(|| VideoError::Decode("decoded audio frame is too large".into()))?;
    let byte_count = sample_count
        .checked_mul(std::mem::size_of::<f32>())
        .ok_or_else(|| VideoError::Decode("decoded audio byte count overflow".into()))?;
    out.data(0)
        .get(..byte_count)
        .ok_or_else(|| VideoError::Decode("decoded audio frame is truncated".into()))?;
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
