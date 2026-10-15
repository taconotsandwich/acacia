//! Reading a container's packets out of a byte source.
//!
//! FFmpeg's demuxer opens paths, which is why the engine used to spool every
//! clip to a temporary file before it could be decoded. This reader accepts a
//! [`VideoSource`] directly, so a clip that lives as a byte range inside a
//! packed archive is demuxed where it lies.
//!
//! What comes out is deliberately small: the two tracks the canonical profile
//! has, and their packets in storage order. Deciding what to do with a packet
//! belongs to the decoder, not here.

use std::sync::Arc;

mod geometry;
mod header;
mod isomp4;
pub(crate) mod obu;
mod reader;
mod track;

#[cfg(feature = "audio")]
use symphonia::core::errors::{Error as SymphoniaError, SeekErrorKind};
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo};
use symphonia::core::units::{Time, TimeBase};

use self::track::{audio_track, duration_of, validate_reader_limits, video_track};
use crate::decode::{DisplayGeometry, InterruptFlag, VideoError};
use crate::format::VideoContainer;
use crate::source::VideoSource;

pub use track::{AudioTrack, VideoTrack};

/// One packet of coded bytes, timed in seconds.
#[derive(Clone, Debug)]
pub struct Packet {
    /// The packet's coded bytes in container storage order.
    pub data: Vec<u8>,
    /// Presentation timestamp, seconds from the start of the track. `None`
    /// when the track has no timebase to convert its ticks with.
    pub pts: Option<f64>,
    /// How long the packet's frames are shown, in seconds, when stated.
    pub duration: Option<f64>,
}

/// A packet reader for one video track and its optional audio track.
///
/// The reader accepts any [`VideoSource`], including a byte range with no
/// filesystem path. Its track descriptions are codec-independent so a decode
/// backend in another crate can feed the packets to software or hardware.
pub struct Demuxer {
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
    /// Whether this reader has answered end of stream.
    ///
    /// Some Symphonia readers accept a seek from EOF but leave their parser in
    /// an unusable state. Reopening before the seek is the portable operation;
    /// the random-access index survives because it describes the source.
    exhausted: bool,
}

impl Demuxer {
    /// Open `source`, requiring it to hold at least one video track.
    ///
    /// The filename extension is a hint only. A source read out of a packed
    /// archive has no name, so format detection has to work from the bytes,
    /// and passing a hint just saves Symphonia trying the other readers first.
    pub fn open(
        source: Arc<dyn VideoSource>,
        interrupt: Arc<InterruptFlag>,
    ) -> Result<Self, VideoError> {
        if source.size() == 0 {
            return Err(VideoError::Empty);
        }

        header::validate(source.as_ref(), interrupt.as_ref())?;

        let extension = source
            .path()
            .and_then(|path| path.extension())
            .and_then(|extension| extension.to_str())
            .map(str::to_owned);

        let reader = reader::probe(
            Arc::clone(&source),
            extension.as_deref(),
            Arc::clone(&interrupt),
        )?;

        let container = container_of(reader.format_info().short_name);
        validate_reader_limits(reader.as_ref())?;
        let geometry = if matches!(&container, VideoContainer::WebM) {
            geometry::read(source.as_ref(), interrupt.as_ref())
        } else {
            DisplayGeometry::default()
        };
        let video = video_track(
            reader.as_ref(),
            source.as_ref(),
            &container,
            interrupt.as_ref(),
            geometry,
        )?;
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
            exhausted: false,
        })
    }

    /// Stream length in seconds, where the container states one.
    ///
    /// Matroska states it on the segment rather than the track, and MP4 states
    /// it on both, so this is not always the video track's own answer.
    pub fn duration(&self) -> Option<f64> {
        self.duration
    }

    /// The container format selected while probing the source.
    pub fn container(&self) -> &VideoContainer {
        &self.container
    }

    /// The video track selected from the container.
    pub fn video(&self) -> &VideoTrack {
        &self.video
    }

    /// The selected audio track, when the container has one.
    pub fn audio(&self) -> Option<&AudioTrack> {
        self.audio.as_ref()
    }

    /// The next packet on the video track, skipping every other track.
    pub fn next_video_packet(&mut self) -> Result<Option<Packet>, VideoError> {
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
    #[cfg(feature = "audio")]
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
                self.exhausted = true;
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
    pub fn peek_video_packet(&mut self) -> Result<Option<&Packet>, VideoError> {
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
    pub fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        let time = if time.is_finite() {
            time.max(0.0)
        } else {
            return Err(VideoError::Decode(format!("seek to {time}s: out of range")));
        };

        self.peeked = None;
        self.index_past(time)?;
        let target = self.random_access_at_or_before(time);
        if self.exhausted {
            self.restart()?;
        }
        self.position_at(target)?;

        // Whatever the container's own seek did, what the decoder is handed
        // next has to be startable. If it is not, the whole clip is replayed
        // from the beginning: slower, and always correct.
        if !self.next_is_startable()? {
            self.restart()?;
        }
        Ok(())
    }

    /// Position the reader at the audio packet covering `time`.
    ///
    /// Audio packets need no random-access index: Opus can restart from any
    /// packet after its decoder state is reset. The caller trims the decoded
    /// packet prefix before `time`, because a packet spans an interval and a
    /// container seek returns the packet rather than a sample inside it.
    #[cfg(feature = "audio")]
    pub(crate) fn seek_audio(&mut self, time: f64) -> Result<bool, VideoError> {
        let time = if time.is_finite() {
            time.max(0.0)
        } else {
            return Err(VideoError::Decode(format!(
                "seek audio to {time}s: out of range"
            )));
        };
        let Some(audio_id) = self.audio.as_ref().map(|audio| audio.id) else {
            return Ok(false);
        };

        self.peeked = None;
        if time == 0.0 {
            self.restart()?;
            return Ok(true);
        }
        if self.seek_audio_reader(time, audio_id).is_ok() {
            return Ok(true);
        }
        self.restart()?;
        match self.seek_audio_reader(time, audio_id) {
            Ok(()) => Ok(true),
            Err(SymphoniaError::SeekError(SeekErrorKind::OutOfRange)) => Ok(false),
            Err(error) => Err(VideoError::Decode(format!(
                "seek audio to {time}s: {error}"
            ))),
        }
    }

    #[cfg(feature = "audio")]
    fn seek_audio_reader(&mut self, time: f64, track_id: u32) -> Result<(), SymphoniaError> {
        let micros = (time * 1e6).round();
        if !micros.is_finite() || micros > i64::MAX as f64 {
            return Err(SymphoniaError::SeekError(SeekErrorKind::OutOfRange));
        }
        self.reader
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::from_micros(micros as i64),
                    track_id: Some(track_id),
                },
            )
            .map(|_| ())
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
        while !self.exhausted && self.scanned_to.is_none_or(|scanned| scanned < time) {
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
        self.reader = reader::probe(
            Arc::clone(&self.source),
            self.extension.as_deref(),
            Arc::clone(&self.interrupt),
        )?;
        self.peeked = None;
        self.exhausted = false;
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
                self.exhausted = true;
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

/// Convert a tick count into seconds against a track's timebase.
///
/// Multiplied before it is divided. Reducing the timebase to a double first
/// rounds it once and then multiplies that error by the tick count, which on a
/// microsecond-based track puts a frame time one unit in the last place away
/// from the value the container states -- far enough for two backends reading
/// the same file to disagree about when a frame is shown.
fn seconds(base: TimeBase, ticks: i64) -> f64 {
    (f64::from(base.numer.get()) * ticks as f64) / f64::from(base.denom.get())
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
