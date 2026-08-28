//! Reading a container's packets out of a byte source.
//!
//! FFmpeg's demuxer opens paths, which is why the engine used to spool every
//! clip to a temporary file before it could be decoded. This
//! one reads a [`VideoSource`] directly, so a clip that lives as a byte range
//! inside a packed archive is demuxed where it lies.
//!
//! What comes out is deliberately small: the two tracks the canonical profile
//! has, and their packets in storage order. Deciding what to do with a packet
//! belongs to the decoder, not here.

use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

use symphonia::core::codecs::audio::well_known::{
    CODEC_ID_AAC, CODEC_ID_FLAC, CODEC_ID_MP3, CODEC_ID_OPUS, CODEC_ID_VORBIS,
};
use symphonia::core::codecs::video::well_known::{
    CODEC_ID_AV1, CODEC_ID_H264, CODEC_ID_HEVC, CODEC_ID_VP8, CODEC_ID_VP9,
};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase};

use super::obu;
use crate::decode::{InterruptFlag, VideoAudioMetadata, VideoError};
use crate::format::{VideoAudioCodec, VideoCodec, VideoContainer};
use crate::source::VideoSource;

/// A [`VideoSource`] presented as the `Read + Seek` stream Symphonia wants.
///
/// The cursor lives here rather than in the source: sources are shared between
/// a clip's decoders and read positionally for that reason, so each demuxer
/// needs its own position.
struct SourceReader {
    source: Arc<dyn VideoSource>,
    position: u64,
    size: u64,
    interrupt: Arc<InterruptFlag>,
}

impl SourceReader {
    fn new(source: Arc<dyn VideoSource>, interrupt: Arc<InterruptFlag>) -> Self {
        let size = source.size();
        Self {
            source,
            position: 0,
            size,
            interrupt,
        }
    }
}

impl Read for SourceReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        // The one place a decoder can wait for something outside itself.
        // `VideoSource` is a public trait, so a caller's own reader may block
        // for as long as it likes, and refusing here is what bounds every loop
        // Symphonia runs -- probe, seek, and packet read alike -- without
        // threading a check through each of them.
        //
        // Deliberately not `ErrorKind::Interrupted`: that kind means *retry*
        // by long convention, which is the opposite of what this says.
        if self.interrupt.is_set() {
            return Err(std::io::Error::other("video decode was interrupted"));
        }
        let read = self
            .source
            .read_at(self.position, buf)
            .map_err(std::io::Error::other)?;
        self.position += read as u64;
        Ok(read)
    }
}

impl Seek for SourceReader {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        // Seeking past the end is legal and reads nothing, which is how
        // `File` behaves; seeking before the start is an error, which is also
        // how `File` behaves.
        let target = match from {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(delta) => self.size.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
        };
        let Some(target) = target else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek before the start of the video source",
            ));
        };
        self.position = target;
        Ok(target)
    }
}

impl MediaSource for SourceReader {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.size)
    }
}

/// The video track a demuxer found, described without opening the codec.
#[derive(Clone, Debug)]
pub(crate) struct VideoTrack {
    pub id: u32,
    pub codec: VideoCodec,
    pub width: u32,
    pub height: u32,
    /// Seconds per timestamp tick, or `None` when the container states none.
    pub time_base: Option<TimeBase>,
    /// Track length in timebase ticks, where the container states one.
    pub duration_ticks: Option<u64>,
}

/// The audio track a demuxer found, if there is one.
#[derive(Clone, Debug)]
pub(crate) struct AudioTrack {
    pub id: u32,
    pub metadata: VideoAudioMetadata,
    /// The codec's private setup bytes -- `OpusHead` for the canonical
    /// profile, which is where the pre-skip lives. Symphonia leaves the
    /// track's `delay` empty for Matroska, so this is the only place the
    /// encoder's priming sample count is stated.
    pub extra_data: Option<Vec<u8>>,
    pub time_base: Option<TimeBase>,
}

/// One packet of coded bytes, timed in seconds.
#[derive(Clone, Debug)]
pub(crate) struct Packet {
    pub data: Vec<u8>,
    /// Presentation timestamp, seconds from the start of the track. `None`
    /// when the track has no timebase to convert its ticks with.
    pub pts: Option<f64>,
    /// How long the packet's frames are shown, in seconds, when stated.
    pub duration: Option<f64>,
}

/// A container opened over a [`VideoSource`].
pub(crate) struct Demuxer {
    reader: Box<dyn FormatReader>,
    /// Kept so the reader can be built again from byte zero. Symphonia's
    /// Matroska reader walks the element tree from wherever it stands, and at
    /// end of stream it has nothing left to climb -- `seek` there fails with
    /// "the element is not an ancestor of the current element". Reopening is
    /// the only way back, and it is what makes a seek after playback ends work.
    source: Arc<dyn VideoSource>,
    /// The format hint, kept for the same reason.
    extension: Option<String>,
    /// Shared with every reader this demuxer builds, so an interrupt outlives
    /// a restart.
    interrupt: Arc<InterruptFlag>,
    container: VideoContainer,
    video: VideoTrack,
    audio: Option<AudioTrack>,
    /// One packet read early to answer a question about it -- frame duration,
    /// which the decoder needs before it decodes anything. Held here so the
    /// read is not lost.
    peeked: Option<Packet>,
    /// Track duration where the container states one, else the whole stream's.
    duration: Option<f64>,
    /// Presentation times of the video packets a decoder can start on,
    /// ascending. Filled in as packets go past, so ordinary playback builds it
    /// for free and a scrub backwards costs nothing extra.
    random_access: Vec<f64>,
    /// How far into the stream `random_access` is known to be complete.
    scanned_to: Option<f64>,
}

impl Demuxer {
    /// Open `source`, requiring it to hold at least one video track.
    ///
    /// The filename extension is a hint only. A source read out of a packed
    /// archive has no name, so format detection has to work from the bytes,
    /// and passing a hint just saves Symphonia trying the other readers first.
    pub(crate) fn open(
        source: Arc<dyn VideoSource>,
        interrupt: Arc<InterruptFlag>,
    ) -> Result<Self, VideoError> {
        if source.size() == 0 {
            return Err(VideoError::Empty);
        }

        let extension = source
            .path()
            .and_then(|path| path.extension())
            .and_then(|extension| extension.to_str())
            .map(str::to_owned);

        let reader = probe(
            Arc::clone(&source),
            extension.as_deref(),
            Arc::clone(&interrupt),
        )?;

        let container = container_of(reader.format_info().short_name);
        let video = video_track(reader.as_ref())?;
        let audio = audio_track(reader.as_ref());

        let duration = duration_of(reader.as_ref(), &video);

        Ok(Self {
            reader,
            source,
            extension,
            interrupt,
            container,
            video,
            audio,
            peeked: None,
            duration,
            random_access: Vec::new(),
            scanned_to: None,
        })
    }

    /// Stream length in seconds, where the container states one.
    ///
    /// Matroska states it on the segment rather than the track, and MP4 states
    /// it on both, so this is not always the video track's own answer.
    pub(crate) fn duration(&self) -> Option<f64> {
        self.duration
    }

    pub(crate) fn container(&self) -> &VideoContainer {
        &self.container
    }

    pub(crate) fn video(&self) -> &VideoTrack {
        &self.video
    }

    pub(crate) fn audio(&self) -> Option<&AudioTrack> {
        self.audio.as_ref()
    }

    /// The next packet on the video track, skipping every other track.
    pub(crate) fn next_video_packet(&mut self) -> Result<Option<Packet>, VideoError> {
        if let Some(packet) = self.peeked.take() {
            return Ok(Some(packet));
        }
        self.read_video_packet()
    }

    /// The next packet on the audio track, skipping every other track.
    ///
    /// Draining audio moves this demuxer's cursor past the video packets it
    /// walks over, so a caller that wants both opens two demuxers over the one
    /// shared source rather than interleaving on a single cursor.
    pub(crate) fn next_audio_packet(&mut self) -> Result<Option<Packet>, VideoError> {
        let Some(audio) = self.audio.as_ref() else {
            return Ok(None);
        };
        let (id, time_base) = (audio.id, audio.time_base);
        loop {
            let packet = self
                .reader
                .next_packet()
                .map_err(|error| VideoError::Decode(format!("read packet: {error}")))?;
            let Some(packet) = packet else {
                return Ok(None);
            };
            if packet.track_id != id {
                continue;
            }
            return Ok(Some(Packet {
                pts: time_base.map(|base| seconds(base, packet.pts.get())),
                duration: time_base.map(|base| seconds(base, packet.dur.get() as i64)),
                data: packet.data.into_vec(),
            }));
        }
    }

    /// Read the next video packet without consuming it.
    pub(crate) fn peek_video_packet(&mut self) -> Result<Option<&Packet>, VideoError> {
        if self.peeked.is_none() {
            self.peeked = self.read_video_packet()?;
        }
        Ok(self.peeked.as_ref())
    }

    /// Position the reader so the next packet is one a decoder can start on,
    /// at or before `time` seconds.
    ///
    /// The caller decodes forward from there and discards what it does not
    /// want, which is the only way to reach a frame that is not itself a
    /// keyframe. Landing *on* a startable packet is this method's job rather
    /// than the caller's, because neither the container nor Symphonia will say
    /// where those packets are: Symphonia's packets carry no keyframe flag and
    /// its Matroska seek is frame-accurate, so asking it for a time lands on
    /// whatever frame covers that time. Feeding a decoder from there fails.
    ///
    /// So the index in `random_access` answers instead, and where it does not
    /// yet reach, the packets between are read to extend it. Playing forward
    /// fills it in as a side effect, so scrubbing inside what has been played
    /// costs nothing; seeking far past it reads the compressed bytes in
    /// between once, without decoding any of them.
    pub(crate) fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        let time = if time.is_finite() {
            time.max(0.0)
        } else {
            return Err(VideoError::Decode(format!("seek to {time}s: out of range")));
        };

        self.peeked = None;
        self.index_past(time)?;
        let target = self.random_access_at_or_before(time);
        self.position_at(target)?;

        // Whatever the container's own seek did, what the decoder is handed
        // next has to be startable. If it is not, the whole clip is replayed
        // from the beginning: slower, and always correct.
        if !self.next_is_startable()? {
            self.restart()?;
        }
        Ok(())
    }

    /// The latest indexed startable time at or before `time`, or the start.
    fn random_access_at_or_before(&self, time: f64) -> f64 {
        self.random_access
            .iter()
            .copied()
            .rev()
            .find(|point| *point <= time)
            .unwrap_or(0.0)
    }

    /// Extend the index until it covers `time`, discarding what it reads.
    fn index_past(&mut self, time: f64) -> Result<(), VideoError> {
        while self.scanned_to.is_none_or(|scanned| scanned < time) {
            if self.read_video_packet()?.is_none() {
                return Ok(());
            }
        }
        Ok(())
    }

    /// Put the reader where `target` is the next video packet.
    fn position_at(&mut self, target: f64) -> Result<(), VideoError> {
        if self.seek_reader(target).is_ok() {
            return Ok(());
        }
        // The reader may be somewhere it cannot seek from -- see `source`.
        self.restart()?;
        if target <= 0.0 {
            return Ok(());
        }
        self.seek_reader(target)
    }

    fn seek_reader(&mut self, target: f64) -> Result<(), VideoError> {
        let micros = (target * 1e6).round();
        if !micros.is_finite() || micros > i64::MAX as f64 {
            return Err(VideoError::Decode(format!(
                "seek to {target}s: out of range"
            )));
        }
        self.reader
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::from_micros(micros as i64),
                    track_id: Some(self.video.id),
                },
            )
            .map(|_| ())
            .map_err(|error| VideoError::Decode(format!("seek to {target}s: {error}")))
    }

    /// Build the reader again from byte zero. The index survives: it describes
    /// the file rather than the reader.
    fn restart(&mut self) -> Result<(), VideoError> {
        self.reader = probe(
            Arc::clone(&self.source),
            self.extension.as_deref(),
            Arc::clone(&self.interrupt),
        )?;
        self.peeked = None;
        Ok(())
    }

    fn next_is_startable(&mut self) -> Result<bool, VideoError> {
        Ok(self
            .peek_video_packet()?
            .is_some_and(|packet| obu::is_random_access_point(&packet.data)))
    }

    /// Read one video packet, recording what it says about the stream.
    fn read_video_packet(&mut self) -> Result<Option<Packet>, VideoError> {
        loop {
            let packet = self
                .reader
                .next_packet()
                .map_err(|error| VideoError::Decode(format!("read packet: {error}")))?;
            let Some(packet) = packet else {
                return Ok(None);
            };
            if packet.track_id != self.video.id {
                continue;
            }
            let packet = Packet {
                pts: self
                    .video
                    .time_base
                    .map(|base| seconds(base, packet.pts.get())),
                duration: self
                    .video
                    .time_base
                    .map(|base| seconds(base, packet.dur.get() as i64)),
                data: packet.data.into_vec(),
            };
            self.record(&packet);
            return Ok(Some(packet));
        }
    }

    /// Note where this packet sits, and whether a decoder could start on it.
    ///
    /// Only ever appends, so a region read twice -- which a seek backwards
    /// then a replay does -- does not duplicate what is already known.
    fn record(&mut self, packet: &Packet) {
        let Some(pts) = packet.pts else {
            return;
        };
        if self.scanned_to.is_some_and(|scanned| pts <= scanned) {
            return;
        }
        self.scanned_to = Some(pts);
        if obu::is_random_access_point(&packet.data) {
            self.random_access.push(pts);
        }
    }
}

/// Build a Symphonia reader over `source` from its first byte.
///
/// The filename extension is a hint only. A source read out of a packed
/// archive has no name, so format detection has to work from the bytes, and
/// passing a hint just saves Symphonia trying the other readers first.
fn probe(
    source: Arc<dyn VideoSource>,
    extension: Option<&str>,
    interrupt: Arc<InterruptFlag>,
) -> Result<Box<dyn FormatReader>, VideoError> {
    let mut hint = Hint::new();
    if let Some(extension) = extension {
        hint.with_extension(extension);
    }
    let stream = MediaSourceStream::new(
        Box::new(SourceReader::new(source, interrupt)),
        MediaSourceStreamOptions::default(),
    );
    symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|error| VideoError::Unsupported(format!("open container: {error}")))
}

/// Convert a tick count into seconds against a track's timebase.
fn seconds(base: TimeBase, ticks: i64) -> f64 {
    f64::from(base) * ticks as f64
}

/// The engine's name for what Symphonia opened.
fn container_of(short_name: &str) -> VideoContainer {
    match short_name {
        // Symphonia's Matroska reader accepts the whole family and reports one
        // name for it, exactly as FFmpeg's does. The family cannot distinguish
        // its members from the reader's name alone, so this reports the
        // canonical profile's container -- the same answer
        // `VideoContainer::from_backend_name` gives for FFmpeg's
        // `matroska,webm`, so the two backends agree on one file.
        "matroska" => VideoContainer::WebM,
        "isomp4" => VideoContainer::Mp4,
        other => VideoContainer::from_backend_name(other),
    }
}

fn video_track(reader: &dyn FormatReader) -> Result<VideoTrack, VideoError> {
    let track = reader
        .tracks()
        .iter()
        .find(|track| track.track_type() == Some(TrackType::Video))
        .ok_or_else(|| VideoError::Unsupported("container has no video track".into()))?;

    let Some(CodecParameters::Video(params)) = track.codec_params.as_ref() else {
        return Err(VideoError::Unsupported(
            "container states no codec for its video track".into(),
        ));
    };

    Ok(VideoTrack {
        id: track.id,
        codec: video_codec(params.codec),
        width: u32::from(params.width.unwrap_or(0)),
        height: u32::from(params.height.unwrap_or(0)),
        time_base: track.time_base,
        duration_ticks: track.duration.map(|duration| duration.get()),
    })
}

fn audio_track(reader: &dyn FormatReader) -> Option<AudioTrack> {
    let track = reader
        .tracks()
        .iter()
        .find(|track| track.track_type() == Some(TrackType::Audio))?;
    let Some(CodecParameters::Audio(params)) = track.codec_params.as_ref() else {
        return None;
    };
    Some(AudioTrack {
        id: track.id,
        extra_data: params.extra_data.as_ref().map(|data| data.to_vec()),
        time_base: track.time_base,
        metadata: VideoAudioMetadata {
            codec: audio_codec(params.codec),
            sample_rate: params.sample_rate.unwrap_or(0),
            channels: params
                .channels
                .as_ref()
                .map(|channels| channels.count() as u16)
                .unwrap_or(0),
        },
    })
}

/// Map Symphonia's codec id onto the engine's vocabulary.
///
/// Symphonia reports an unrecognised codec as the null id rather than as an
/// error, and its MP4 reader does not yet identify AV1, so an unknown id here
/// means "this demuxer could not name it" rather than "this file is not AV1".
/// The decoder finds out for certain by decoding, which is why nothing rejects
/// a clip on this value alone.
fn video_codec(codec: symphonia::core::codecs::video::VideoCodecId) -> VideoCodec {
    match codec {
        CODEC_ID_AV1 => VideoCodec::Av1,
        CODEC_ID_H264 => VideoCodec::H264,
        CODEC_ID_HEVC => VideoCodec::Hevc,
        CODEC_ID_VP8 => VideoCodec::Vp8,
        CODEC_ID_VP9 => VideoCodec::Vp9,
        other => VideoCodec::Other(format!("symphonia-video-{other:?}")),
    }
}

fn audio_codec(codec: symphonia::core::codecs::audio::AudioCodecId) -> VideoAudioCodec {
    match codec {
        CODEC_ID_OPUS => VideoAudioCodec::Opus,
        CODEC_ID_AAC => VideoAudioCodec::Aac,
        CODEC_ID_VORBIS => VideoAudioCodec::Vorbis,
        CODEC_ID_MP3 => VideoAudioCodec::Mp3,
        CODEC_ID_FLAC => VideoAudioCodec::Flac,
        other => VideoAudioCodec::Other(format!("symphonia-audio-{other:?}")),
    }
}

/// The stream's length in seconds, preferring what the container states.
///
/// The container's own duration spans every track, so a clip whose audio
/// outlasts its picture reports the length a viewer experiences rather than
/// stopping when the last frame decodes. The video track answers only where
/// the container states nothing, which is the ordinary Matroska case.
///
/// The order matters beyond taste: the FFmpeg backend reads the same two
/// numbers, and a conformance run finding the two backends disagreeing about a
/// clip's length would be reporting a difference in preference rather than in
/// decoding.
fn duration_of(reader: &dyn FormatReader, video: &VideoTrack) -> Option<f64> {
    let info = reader.media_info();
    let container = info
        .time_base
        .zip(info.duration)
        .map(|(base, duration)| seconds(base, duration.get() as i64))
        .filter(|duration| *duration > 0.0);
    container.or_else(|| {
        video
            .time_base
            .zip(video.duration_ticks)
            .map(|(base, ticks)| seconds(base, ticks as i64))
    })
}
