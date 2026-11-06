use std::fs;
use std::path::Path;

use ffmpeg_next as ff;

use crate::{av1, ebml};

/// Container and stream facts available without opening a decoder.
pub(super) struct MediaHeaderInspection {
    pub(super) container: &'static str,
    pub(super) video_codec: ff::codec::Id,
    pub(super) audio_codec: Option<ff::codec::Id>,
    pub(super) rotation_degrees_clockwise: Option<u16>,
    pub(super) pixel_aspect_ratio: (i32, i32),
    pub(super) metadata_comment_bytes: usize,
}

/// Properties observed from a generated media file rather than its source spec.
#[derive(Debug)]
pub(super) struct MediaInspection {
    /// Codec named by the video stream.
    pub(super) video_codec: ff::codec::Id,
    /// Video packets in container presentation order.
    pub(super) video_packets: Vec<PacketInspection>,
    /// Frames actually returned by the decoder.
    pub(super) video_frames: Vec<FrameInspection>,
    /// Clockwise track rotation obtained from display-matrix side data.
    pub(super) rotation_degrees_clockwise: Option<u16>,
    /// Sample aspect ratio reported by the decoder.
    pub(super) pixel_aspect_ratio: (i32, i32),
    /// Optional soundtrack description and relative start.
    pub(super) audio: Option<AudioInspection>,
    /// Bytes in the deliberately oversized comment metadata value.
    pub(super) metadata_comment_bytes: usize,
}

/// Container timing and random-access facts for one video packet.
#[derive(Debug)]
pub(super) struct PacketInspection {
    /// Presentation timestamp converted to milliseconds.
    pub(super) pts_ms: Option<i64>,
    /// Packet duration converted to milliseconds.
    pub(super) duration_ms: i64,
    /// Whether the container marks this as a key packet.
    pub(super) key: bool,
    /// Whether an AV1 frame header uses `show_existing_frame`.
    pub(super) shows_existing_frame: bool,
    /// Coded packet payload size, excluding its Matroska block header.
    pub(super) payload_bytes: usize,
}

/// Decoded frame properties needed by the fixture contract.
#[derive(Debug)]
pub(super) struct FrameInspection {
    /// Presentation timestamp converted to milliseconds.
    pub(super) pts_ms: Option<i64>,
    /// Dimensions of this decoded frame, which may change mid-stream.
    pub(super) dimensions: (u32, u32),
    /// Decoder output format, including its effective bit depth.
    pub(super) format: ff::format::Pixel,
    /// Range signalled in the AV1 frame header.
    pub(super) color_range: ff::color::Range,
    /// Primaries signalled in the AV1 frame header.
    pub(super) color_primaries: ff::color::Primaries,
}

/// Soundtrack properties read independently of the generation spec.
#[derive(Debug)]
pub(super) struct AudioInspection {
    /// Codec named by the audio stream.
    pub(super) codec: ff::codec::Id,
    /// Decoded channel count.
    pub(super) channels: u16,
    /// Declared sample rate.
    pub(super) sample_rate: u32,
    /// First decoded audio sample timestamp converted to milliseconds.
    pub(super) first_sample_ms: Option<i64>,
    /// First encoded audio packet timestamp when the decoder supplies no PTS.
    pub(super) first_packet_ms: Option<i64>,
}

/// Inspect the container header and EBML geometry without requiring codec decoders.
pub(super) fn inspect_header(path: &Path) -> Result<MediaHeaderInspection, String> {
    let input = ff::format::input(path)
        .map_err(|error| format!("open {} for header inspection: {error}", path.display()))?;
    let names = input.format().name().to_ascii_lowercase();
    let container = names
        .split(',')
        .any(|name| name.trim() == "webm")
        .then_some("WebM")
        .ok_or_else(|| format!("{} has unexpected container family {names}", path.display()))?;
    let video_stream = input
        .streams()
        .best(ff::media::Type::Video)
        .ok_or_else(|| format!("{} has no video stream", path.display()))?;
    let video_codec = video_stream.parameters().id();
    let rotation_degrees_clockwise = stream_rotation(&video_stream);
    let audio_codec = input
        .streams()
        .best(ff::media::Type::Audio)
        .map(|stream| stream.parameters().id());
    let metadata = input.metadata();
    let metadata_comment_bytes = metadata
        .get("COMMENT")
        .or_else(|| metadata.get("comment"))
        .map(str::len)
        .unwrap_or(0);
    let container_bytes = fs::read(path)
        .map_err(|error| format!("read {} for geometry inspection: {error}", path.display()))?;
    let pixel_aspect_ratio = ebml::video_pixel_aspect_ratio(&container_bytes)
        .map_err(|error| format!("inspect {} pixel aspect ratio: {error}", path.display()))?;
    Ok(MediaHeaderInspection {
        container,
        video_codec,
        audio_codec,
        rotation_degrees_clockwise,
        pixel_aspect_ratio,
        metadata_comment_bytes,
    })
}

/// Inspect encoded video timing and frame-header facts without opening a decoder.
pub(super) fn inspect_video_packets(path: &Path) -> Result<Vec<PacketInspection>, String> {
    let mut input = ff::format::input(path)
        .map_err(|error| format!("open {} for packet inspection: {error}", path.display()))?;
    let video_stream = input
        .streams()
        .best(ff::media::Type::Video)
        .ok_or_else(|| format!("{} has no video stream", path.display()))?;
    let video_index = video_stream.index();
    let video_time_base = video_stream.time_base();
    let mut packets = Vec::new();
    for (stream, packet) in input.packets() {
        if stream.index() != video_index {
            continue;
        }
        packets.push(inspect_video_packet(&packet, video_time_base, path)?);
    }
    Ok(packets)
}

/// Open and decode one complete, unmodified fixture through FFmpeg.
///
/// The video and audio tracks are read in separate demux passes, each with its
/// own input context, which is how the shipping FFmpeg backend decodes them
/// too. Alternating an AV1 and an Opus decoder over one shared input context
/// leaves the AV1 decoder rejecting its next packet with "invalid data" on
/// libavcodec 61, whatever that packet holds.
pub(super) fn inspect(path: &Path) -> Result<MediaInspection, String> {
    let mut inspection = inspect_video(path)?;
    inspection.audio = inspect_audio(path)?;
    Ok(inspection)
}

/// Decode only the video stream so an unavailable audio decoder loses no evidence.
pub(super) fn inspect_video(path: &Path) -> Result<MediaInspection, String> {
    let mut input = ff::format::input(path)
        .map_err(|error| format!("open {} for property inspection: {error}", path.display()))?;
    let video_stream = input
        .streams()
        .best(ff::media::Type::Video)
        .ok_or_else(|| format!("{} has no video stream", path.display()))?;
    let video_index = video_stream.index();
    let video_codec = video_stream.parameters().id();
    let video_time_base = video_stream.time_base();
    let rotation_degrees_clockwise = stream_rotation(&video_stream);
    let mut video_decoder = ff::codec::context::Context::from_parameters(video_stream.parameters())
        .and_then(|context| context.decoder().video())
        .map_err(|error| format!("open {} AV1 decoder: {error}", path.display()))?;

    let metadata = input.metadata();
    let metadata_comment_bytes = metadata
        .get("COMMENT")
        .or_else(|| metadata.get("comment"))
        .map(str::len)
        .unwrap_or(0);
    let mut video_packets = Vec::new();
    let mut video_frames = Vec::new();
    for (stream, packet) in input.packets() {
        if stream.index() == video_index {
            video_packets.push(inspect_video_packet(&packet, video_time_base, path)?);
            video_decoder
                .send_packet(&packet)
                .map_err(|error| format!("send {} AV1 packet: {error}", path.display()))?;
            receive_video_frames(&mut video_decoder, video_time_base, &mut video_frames, path)?;
            continue;
        }
    }
    video_decoder
        .send_eof()
        .map_err(|error| format!("finish {} AV1 decoder: {error}", path.display()))?;
    receive_video_frames(&mut video_decoder, video_time_base, &mut video_frames, path)?;
    let container_bytes = fs::read(path)
        .map_err(|error| format!("read {} for geometry inspection: {error}", path.display()))?;
    let pixel_aspect_ratio = ebml::video_pixel_aspect_ratio(&container_bytes)
        .map_err(|error| format!("inspect {} pixel aspect ratio: {error}", path.display()))?;

    Ok(MediaInspection {
        video_codec,
        video_packets,
        video_frames,
        rotation_degrees_clockwise,
        pixel_aspect_ratio,
        audio: None,
        metadata_comment_bytes,
    })
}

/// Decode only the audio stream so an unavailable video decoder loses no evidence.
pub(super) fn inspect_audio(path: &Path) -> Result<Option<AudioInspection>, String> {
    let mut input = ff::format::input(path)
        .map_err(|error| format!("open {} for audio inspection: {error}", path.display()))?;
    let Some(mut audio) = AudioDecoderInspection::open(&input)? else {
        return Ok(None);
    };
    for (stream, packet) in input.packets() {
        audio.send_packet(stream.index(), &packet, path)?;
    }
    audio.finish(path).map(Some)
}

fn inspect_video_packet(
    packet: &ff::Packet,
    time_base: ff::Rational,
    path: &Path,
) -> Result<PacketInspection, String> {
    let payload = packet.data().unwrap_or_default();
    let shows_existing_frame = av1::parse(payload)
        .map_err(|error| format!("inspect {} AV1 packet: {error}", path.display()))?
        .iter()
        .any(|obu| obu.shows_existing_frame(payload));
    Ok(PacketInspection {
        pts_ms: packet.pts().and_then(|pts| timestamp_ms(pts, time_base)),
        duration_ms: duration_ms(packet.duration(), time_base)?,
        key: packet.is_key(),
        shows_existing_frame,
        payload_bytes: packet.size(),
    })
}

struct AudioDecoderInspection {
    decoder: ff::decoder::Audio,
    stream_index: usize,
    time_base: ff::Rational,
    codec: ff::codec::Id,
    channels: u16,
    sample_rate: u32,
    first_sample_ms: Option<i64>,
    first_packet_ms: Option<i64>,
}

impl AudioDecoderInspection {
    fn open(input: &ff::format::context::Input) -> Result<Option<Self>, String> {
        let Some(stream) = input.streams().best(ff::media::Type::Audio) else {
            return Ok(None);
        };
        let codec = stream.parameters().id();
        let stream_index = stream.index();
        let time_base = stream.time_base();
        let decoder = ff::codec::context::Context::from_parameters(stream.parameters())
            .and_then(|context| context.decoder().audio())
            .map_err(|error| format!("open Opus decoder for property inspection: {error}"))?;
        Ok(Some(Self {
            channels: decoder.channels(),
            sample_rate: decoder.rate(),
            decoder,
            stream_index,
            time_base,
            codec,
            first_sample_ms: None,
            first_packet_ms: None,
        }))
    }

    fn send_packet(
        &mut self,
        stream_index: usize,
        packet: &ff::Packet,
        path: &Path,
    ) -> Result<(), String> {
        if stream_index != self.stream_index {
            return Ok(());
        }
        if self.first_packet_ms.is_none() {
            self.first_packet_ms = packet
                .pts()
                .and_then(|pts| timestamp_ms(pts, self.time_base));
        }
        self.decoder
            .send_packet(packet)
            .map_err(|error| format!("send {} Opus packet: {error}", path.display()))?;
        self.receive_frames(path)
    }

    fn finish(&mut self, path: &Path) -> Result<AudioInspection, String> {
        self.decoder
            .send_eof()
            .map_err(|error| format!("finish {} Opus decoder: {error}", path.display()))?;
        self.receive_frames(path)?;
        Ok(AudioInspection {
            codec: self.codec,
            channels: self.channels,
            sample_rate: self.sample_rate,
            first_sample_ms: self.first_sample_ms,
            first_packet_ms: self.first_packet_ms,
        })
    }

    fn receive_frames(&mut self, path: &Path) -> Result<(), String> {
        let mut frame = ff::frame::Audio::empty();
        loop {
            match self.decoder.receive_frame(&mut frame) {
                Ok(()) => {
                    if self.first_sample_ms.is_none() {
                        self.first_sample_ms = frame
                            .pts()
                            .and_then(|pts| timestamp_ms(pts, self.time_base));
                    }
                }
                Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => {
                    return Ok(());
                }
                Err(ff::Error::Eof) => return Ok(()),
                Err(error) => {
                    return Err(format!(
                        "receive decoded audio frame from {}: {error}",
                        path.display()
                    ));
                }
            }
        }
    }
}

fn receive_video_frames(
    decoder: &mut ff::decoder::Video,
    time_base: ff::Rational,
    frames: &mut Vec<FrameInspection>,
    path: &Path,
) -> Result<(), String> {
    let mut frame = ff::frame::Video::empty();
    loop {
        match decoder.receive_frame(&mut frame) {
            Ok(()) => {
                frames.push(FrameInspection {
                    pts_ms: frame.pts().and_then(|pts| timestamp_ms(pts, time_base)),
                    dimensions: (frame.width(), frame.height()),
                    format: frame.format(),
                    color_range: frame.color_range(),
                    color_primaries: frame.color_primaries(),
                });
            }
            Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => return Ok(()),
            Err(ff::Error::Eof) => return Ok(()),
            Err(error) => {
                return Err(format!(
                    "receive decoded frame from {}: {error}",
                    path.display()
                ));
            }
        }
    }
}

fn stream_rotation(stream: &ff::format::stream::Stream<'_>) -> Option<u16> {
    stream.side_data().find_map(|side_data| {
        if side_data.kind() != ff::codec::packet::side_data::Type::DisplayMatrix {
            return None;
        }
        let bytes = side_data.data();
        let a = fixed_matrix_entry(bytes, 0)?;
        let b = fixed_matrix_entry(bytes, 1)?;
        let degrees = f64::from(b).atan2(f64::from(a)).to_degrees();
        let normalized = degrees.rem_euclid(360.0).round() as u16;
        matches!(normalized, 0 | 90 | 180 | 270).then_some(normalized)
    })
}

fn fixed_matrix_entry(bytes: &[u8], index: usize) -> Option<f32> {
    let start = index.checked_mul(4)?;
    let value = i32::from_ne_bytes(bytes.get(start..start + 4)?.try_into().ok()?);
    Some(value as f32 / 65_536.0)
}

fn timestamp_ms(timestamp: i64, time_base: ff::Rational) -> Option<i64> {
    if timestamp == i64::MIN {
        return None;
    }
    scaled_ms(timestamp, time_base).ok()
}

fn duration_ms(duration: i64, time_base: ff::Rational) -> Result<i64, String> {
    scaled_ms(duration, time_base)
}

fn scaled_ms(value: i64, time_base: ff::Rational) -> Result<i64, String> {
    let numerator = i128::from(value) * i128::from(time_base.numerator()) * 1_000;
    let denominator = i128::from(time_base.denominator());
    if denominator <= 0 || numerator % denominator != 0 {
        return Err(format!(
            "timestamp {value} in time base {time_base} is not an exact millisecond"
        ));
    }
    i64::try_from(numerator / denominator)
        .map_err(|_| "timestamp does not fit milliseconds".to_owned())
}
