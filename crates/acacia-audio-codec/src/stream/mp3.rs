use std::io::{Cursor, Read, Seek, SeekFrom};

use symphonia::core::codecs::audio::well_known::CODEC_ID_MP3;
use symphonia::core::formats::{FormatReader, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, ReadBytes};
use symphonia_bundle_mp3::MpaReader;

use super::probe::AudioProbe;
use acacia_audio_core::error::decode_error;
use acacia_audio_core::{AudioCodec, AudioError};

// The demuxer otherwise estimates a no-Xing stream's frame count from its
// bitrate and trims playback against that estimate, which truncates VBR files.
// Keep seeking available while withholding the length used for that estimate.
struct UnestimatedSource<'a>(Box<dyn MediaSource + 'a>);

impl Read for UnestimatedSource<'_> {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(output)
    }
}

impl Seek for UnestimatedSource<'_> {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(position)
    }
}

impl MediaSource for UnestimatedSource<'_> {
    fn is_seekable(&self) -> bool {
        self.0.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

pub(super) fn open_reader<'a>(
    source: Box<dyn MediaSource + 'a>,
) -> Result<MpaReader<'a>, AudioError> {
    MpaReader::try_new(
        MediaSourceStream::new(
            Box::new(UnestimatedSource(source)),
            symphonia::core::io::MediaSourceStreamOptions {
                buffer_len: super::decoder::storage::MEDIA_BUFFER_BYTES,
            },
        ),
        Default::default(),
    )
    .map_err(mp3_error)
}

#[cfg(feature = "mp3")]
pub(super) fn reader_storage_bytes() -> usize {
    size_of::<UnestimatedSource<'static>>() + size_of::<MpaReader<'static>>()
}

fn mp3_error(error: impl std::fmt::Display) -> AudioError {
    AudioError::Decode(format!("MP3: {error}"))
}

pub(super) fn probe_mp3(bytes: &[u8]) -> Result<AudioProbe, AudioError> {
    let reader = open_reader(Box::new(Cursor::new(bytes)))?;
    let track = reader
        .default_track(TrackType::Audio)
        .ok_or_else(|| decode_error("MP3 audio track is missing"))?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or_else(|| decode_error("MP3 audio parameters are missing"))?;
    if params.codec != CODEC_ID_MP3 {
        return Err(decode_error("MPEG audio payload is not MP3 (Layer III)"));
    }
    let sample_rate = params.sample_rate.unwrap_or(0);
    let channels = params.channels.as_ref().map_or(0, |c| c.count()) as u16;
    if sample_rate == 0 || !(1..=2).contains(&channels) {
        return Err(decode_error("MP3 sample rate or channel count is invalid"));
    }
    let declared_frames = track.num_frames;
    let discard = u64::from(track.delay.unwrap_or(0)) + u64::from(track.padding.unwrap_or(0));

    // The reader exposes its source position on ownership transfer. Capture the
    // first audio frame's offset, then reconstruct it using the same demuxer.
    // Matching its packets to the original bytes detects resynchronization and
    // partial final frames that MPEG's otherwise tolerant EOF handling accepts.
    let mut source = Box::new(reader).into_inner();
    let mut offset = source.pos() as usize;
    source.seek(SeekFrom::Start(0)).map_err(mp3_error)?;
    let mut reader = MpaReader::try_new(source, Default::default()).map_err(mp3_error)?;
    let mut packet_count = 0u64;
    let mut previous_pts = None;
    let mut block_frames = None;
    let mut first_duration = 0;
    while let Some(packet) = reader.next_packet().map_err(mp3_error)? {
        let end = offset
            .checked_add(packet.data.len())
            .ok_or_else(|| decode_error("MP3 frame length overflows the input"))?;
        if bytes.get(offset..end) != Some(packet.data.as_ref()) {
            return Err(decode_error(
                "MP3 audio frames are corrupt or discontinuous",
            ));
        }
        offset = end;
        if let Some(previous) = previous_pts {
            let frames = packet
                .pts
                .duration_from(previous)
                .filter(|duration| duration.get() > 0)
                .ok_or_else(|| decode_error("MP3 frame timestamps are invalid"))?
                .get();
            if block_frames.is_some_and(|expected| expected != frames) {
                return Err(decode_error("MP3 stream changes frame duration"));
            }
            block_frames = Some(frames);
        } else {
            first_duration = packet.dur.get();
        }
        previous_pts = Some(packet.pts);
        packet_count += 1;
    }
    let tail = bytes
        .get(offset..)
        .ok_or_else(|| decode_error("MP3 audio offset exceeds the input"))?;
    if !(tail.is_empty() || tail.len() == 128 && tail.starts_with(b"TAG")) {
        return Err(decode_error(
            "MP3 has a truncated frame or invalid trailing data",
        ));
    }
    if packet_count == 0 {
        return Err(decode_error("MP3 stream has no complete audio frames"));
    }
    // Timestamp spacing is the untrimmed block duration. It is independent of
    // how the demuxer represents encoder delay/padding in packet durations.
    let frames_per_packet = block_frames.unwrap_or(first_duration);
    let total_frames = packet_count
        .checked_mul(frames_per_packet)
        .and_then(|frames| frames.checked_sub(discard))
        .filter(|frames| *frames > 0)
        .ok_or_else(|| decode_error("MP3 frame count or gapless padding is invalid"))?;
    if declared_frames.is_some_and(|expected| expected != total_frames) {
        return Err(decode_error(
            "MP3 declared frame count does not match complete audio frames",
        ));
    }
    Ok(AudioProbe {
        codec: AudioCodec::Mp3,
        sample_rate,
        channels,
        total_frames: Some(total_frames),
    })
}
