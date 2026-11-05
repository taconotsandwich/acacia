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
    pub(super) video: AuthorVideoInspection,
}

pub(super) enum AuthorVideoInspection {
    Absent,
    Decoded {
        pixel_format: Option<ff::format::Pixel>,
        av1_profile: Option<u8>,
        frames: usize,
    },
    MissingDecoder {
        codec: ff::codec::Id,
        packets: usize,
        av1_profile: Option<u8>,
    },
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
            video: AuthorVideoInspection::Absent,
        });
    };

    let mut decoder = match ff::codec::context::Context::from_parameters(parameters)
        .and_then(|context| context.decoder().video())
    {
        Ok(decoder) => Some(decoder),
        Err(ff::Error::DecoderNotFound) => None,
        Err(error) => return Err(format!("open {} video decoder: {error}", path.display())),
    };
    let mut pixel_format = decoder
        .as_ref()
        .filter(|decoder| decoder.format() != ff::format::Pixel::None)
        .map(ff::decoder::Video::format);
    let mut av1_profile = None;
    let mut video_packets = 0;
    let mut video_frames = 0;
    for (stream, packet) in input.packets() {
        if stream.index() != video_index {
            continue;
        }
        video_packets += 1;
        if video_codec == ff::codec::Id::AV1 && av1_profile.is_none() {
            av1_profile = av1::sequence_profile(packet.data().unwrap_or_default())?;
        }
        if let Some(decoder) = decoder.as_mut() {
            decoder
                .send_packet(&packet)
                .map_err(|error| format!("send {} video packet: {error}", path.display()))?;
            receive_frames(decoder, &mut pixel_format, &mut video_frames, path)?;
        }
    }
    let video = if let Some(mut decoder) = decoder {
        decoder
            .send_eof()
            .map_err(|error| format!("finish {} video decoder: {error}", path.display()))?;
        receive_frames(&mut decoder, &mut pixel_format, &mut video_frames, path)?;
        AuthorVideoInspection::Decoded {
            pixel_format,
            av1_profile,
            frames: video_frames,
        }
    } else {
        AuthorVideoInspection::MissingDecoder {
            codec: video_codec,
            packets: video_packets,
            av1_profile,
        }
    };

    Ok(AuthorInspection {
        container,
        video_codec: Some(video_codec),
        audio_codec,
        video,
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
                ));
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
