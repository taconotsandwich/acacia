use std::path::Path;

use ffmpeg_next as ff;

use crate::av1;

/// Codec and container properties measured from one author-media source.
pub(super) struct AuthorInspection {
    /// Normalized container family reported by FFmpeg's content probe.
    pub(super) container: &'static str,
    /// Video codec identifier, absent for the audio-only negative.
    pub(super) video_codec: Option<ff::codec::Id>,
    /// Audio codec identifier, absent for silent sources.
    pub(super) audio_codec: Option<ff::codec::Id>,
    /// Pixel format of decoded video, absent when there is no video.
    pub(super) pixel_format: Option<ff::format::Pixel>,
    /// AV1 sequence profile number, absent for other codecs or missing video.
    pub(super) av1_profile: Option<u8>,
    /// Number of frames returned by the decoder.
    pub(super) video_frames: usize,
}

/// Inspect and decode a complete small author fixture.
pub(super) fn inspect(path: &Path) -> Result<AuthorInspection, String> {
    let mut input = ff::format::input(path)
        .map_err(|error| format!("open {} for author inspection: {error}", path.display()))?;
    let container = container_name(input.format().name())?;
    let audio_codec = input
        .streams()
        .best(ff::media::Type::Audio)
        .map(|stream| stream.parameters().id());
    let video = input.streams().best(ff::media::Type::Video).map(|stream| {
        (
            stream.index(),
            stream.parameters().id(),
            stream.parameters(),
        )
    });
    let Some((video_index, video_codec, parameters)) = video else {
        return Ok(AuthorInspection {
            container,
            video_codec: None,
            audio_codec,
            pixel_format: None,
            av1_profile: None,
            video_frames: 0,
        });
    };

    let mut decoder = ff::codec::context::Context::from_parameters(parameters)
        .and_then(|context| context.decoder().video())
        .map_err(|error| format!("open {} video decoder: {error}", path.display()))?;
    let mut pixel_format = (decoder.format() != ff::format::Pixel::None).then(|| decoder.format());
    let mut av1_profile = None;
    let mut video_frames = 0;
    for (stream, packet) in input.packets() {
        if stream.index() != video_index {
            continue;
        }
        if video_codec == ff::codec::Id::AV1 && av1_profile.is_none() {
            av1_profile = av1::sequence_profile(packet.data().unwrap_or_default())?;
        }
        decoder
            .send_packet(&packet)
            .map_err(|error| format!("send {} video packet: {error}", path.display()))?;
        receive_frames(&mut decoder, &mut pixel_format, &mut video_frames, path)?;
    }
    decoder
        .send_eof()
        .map_err(|error| format!("finish {} video decoder: {error}", path.display()))?;
    receive_frames(&mut decoder, &mut pixel_format, &mut video_frames, path)?;

    Ok(AuthorInspection {
        container,
        video_codec: Some(video_codec),
        audio_codec,
        pixel_format,
        av1_profile,
        video_frames,
    })
}

fn receive_frames(
    decoder: &mut ff::decoder::Video,
    pixel_format: &mut Option<ff::format::Pixel>,
    video_frames: &mut usize,
    path: &Path,
) -> Result<(), String> {
    let mut frame = ff::frame::Video::empty();
    loop {
        match decoder.receive_frame(&mut frame) {
            Ok(()) => {
                *pixel_format = Some(frame.format());
                *video_frames += 1;
            }
            Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => return Ok(()),
            Err(ff::Error::Eof) => return Ok(()),
            Err(error) => {
                return Err(format!(
                    "receive decoded video frame from {}: {error}",
                    path.display()
                ))
            }
        }
    }
}

fn container_name(names: &str) -> Result<&'static str, String> {
    let names = names.to_ascii_lowercase();
    if names.split(',').any(|name| name.trim() == "webm") {
        return Ok("WebM");
    }
    if names.split(',').any(|name| name.trim() == "mp4") {
        return Ok("MP4");
    }
    if names.trim() == "gif" {
        return Ok("GIF");
    }
    Err(format!(
        "unexpected author fixture container family {names}"
    ))
}
