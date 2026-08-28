//! What the importer refuses about a video source before it decodes any of it.
//!
//! Every limit here is judged against what the container *states*, read from
//! its headers by `acacia_video_ffmpeg::inspect_path`, because that is what a
//! decoder would size itself for. A file claiming 100000x100000 gets refused
//! on the claim; whether a frame that size exists in it is never asked, since
//! finding out means allocating for it.
//!
//! Two of the limits the plan asks for are deliberately not separate fields.
//! *Decoded frame bytes* is total pixels times a constant -- the one pixel
//! format this pipeline produces is planar YUV 4:2:0 at eight bits, which is
//! three bytes per two pixels -- so a byte limit would be [`VideoLimit::Pixels`]
//! restated in a second unit that could drift from the first. And *per-request
//! decode work* is not a fourth dimension either: it is the product of the
//! three that already exist, kept because a source can sit under every one of
//! them and still ask for a pass that never ends.

use std::fmt;

use acacia_video_ffmpeg::SourceInspection;

/// Which limit a source went over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoLimit {
    Width,
    Height,
    Pixels,
    FrameRate,
    Duration,
    Streams,
    AudioChannels,
    SampleRate,
    MetadataBytes,
    DecodeWork,
}

impl VideoLimit {
    /// What to call this in a message, in the words of the thing measured.
    fn subject(self) -> &'static str {
        match self {
            Self::Width => "picture width",
            Self::Height => "picture height",
            Self::Pixels => "picture size",
            Self::FrameRate => "frame rate",
            Self::Duration => "duration",
            Self::Streams => "stream count",
            Self::AudioChannels => "audio channel count",
            Self::SampleRate => "audio sample rate",
            Self::MetadataBytes => "metadata size",
            Self::DecodeWork => "decode work",
        }
    }

    /// The unit the number is in, written the way it is read aloud.
    fn unit(self) -> &'static str {
        match self {
            Self::Width | Self::Height => " pixels",
            Self::Pixels => " pixels per frame",
            Self::FrameRate => " frames per second",
            Self::Duration => " seconds",
            Self::Streams => " streams",
            Self::AudioChannels => " channels",
            Self::SampleRate => " Hz",
            Self::MetadataBytes => " bytes",
            Self::DecodeWork => " pixels over the whole clip",
        }
    }
}

impl fmt::Display for VideoLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.subject())
    }
}

/// One limit, the value that went over it, and the ceiling it went over.
///
/// Both numbers travel because either alone leaves the author guessing: the
/// ceiling without the claim does not say how far over the file is, and the
/// claim without the ceiling does not say what to aim for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoLimitExceeded {
    pub limit: VideoLimit,
    pub stated: f64,
    pub max: f64,
}

impl fmt::Display for VideoLimitExceeded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let unit = self.limit.unit();
        write!(
            f,
            "{} is {}{unit}, over the import limit of {}{unit}",
            self.limit, self.stated, self.max
        )
    }
}

impl std::error::Error for VideoLimitExceeded {}

/// The ceilings a source has to sit under to be imported.
///
/// The defaults are a ceiling on the absurd rather than a house style: media a
/// person would actually put in a game clears every one of them, and what they
/// stop is a file whose header describes work no import should start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoLimits {
    pub max_width: u32,
    pub max_height: u32,
    pub max_pixels: u64,
    pub max_frame_rate: f32,
    pub max_duration: f64,
    pub max_streams: usize,
    pub max_audio_channels: u16,
    pub max_sample_rate: u32,
    pub max_metadata_bytes: u64,
    /// Pixels a full decode would produce, summed over every frame.
    pub max_decode_work: f64,
}

impl Default for VideoLimits {
    fn default() -> Self {
        use acacia_video::decode::limits;

        Self {
            // 8K, which is past every display a game ships against and well
            // past anything worth decoding on a CPU.
            max_width: limits::MAX_WIDTH,
            max_height: limits::MAX_HEIGHT,
            // 8K's own area. Redundant against the two above at these
            // defaults, and deliberately kept: the area is what a decoder
            // allocates for, and raising either dimension -- which the importer
            // settings will allow -- stops the pair from bounding it. A 30000
            // by 1100 picture is 8K's area in a shape neither dimension limit
            // would object to.
            max_pixels: u64::from(limits::MAX_PIXELS_PER_FRAME),
            max_frame_rate: limits::MAX_FRAME_RATE,
            // Four hours. A cutscene is minutes; this is the length at which a
            // clip is a film rather than an asset.
            max_duration: limits::MAX_DURATION_SECONDS,
            // Video, audio, and room for the subtitle, chapter, and attachment
            // streams a real container carries alongside them.
            max_streams: limits::MAX_STREAMS,
            // 7.1, the widest layout the mixer has a bus arrangement for.
            max_audio_channels: limits::MAX_AUDIO_CHANNELS,
            max_sample_rate: limits::MAX_AUDIO_SAMPLE_RATE,
            max_metadata_bytes: limits::MAX_SOURCE_METADATA_BYTES,
            // About 4K60 for half an hour, or 1080p30 for four. The product is
            // its own limit because each of the three below it can be
            // unremarkable while the three together are not.
            max_decode_work: limits::MAX_DECODE_WORK,
        }
    }
}

impl VideoLimits {
    /// Judge a source's stated facts, reporting the first limit it goes over.
    ///
    /// The order is most specific first, so an 8K clip is told its picture is
    /// too large rather than told the product of three numbers is: a person can
    /// act on the dimension, and the product is what is left when no single
    /// number is the problem.
    pub fn check(&self, inspection: &SourceInspection) -> Result<(), VideoLimitExceeded> {
        let over =
            |limit: VideoLimit, stated: f64, max: f64| VideoLimitExceeded { limit, stated, max };

        if inspection.width > self.max_width {
            return Err(over(
                VideoLimit::Width,
                f64::from(inspection.width),
                f64::from(self.max_width),
            ));
        }
        if inspection.height > self.max_height {
            return Err(over(
                VideoLimit::Height,
                f64::from(inspection.height),
                f64::from(self.max_height),
            ));
        }
        let pixels = inspection.pixels();
        if pixels > self.max_pixels {
            return Err(over(
                VideoLimit::Pixels,
                pixels as f64,
                self.max_pixels as f64,
            ));
        }
        // Non-finite is refused rather than compared, here and for the
        // duration below. A NaN passes every `>` it is put through, so a
        // source stating one would clear each limit in turn and be judged only
        // by the product at the end; refusing it where it is read is what keeps
        // that from being load-bearing.
        if !inspection.frame_rate.is_finite() || inspection.frame_rate > self.max_frame_rate {
            return Err(over(
                VideoLimit::FrameRate,
                f64::from(inspection.frame_rate),
                f64::from(self.max_frame_rate),
            ));
        }
        if !inspection.duration.is_finite() || inspection.duration > self.max_duration {
            return Err(over(
                VideoLimit::Duration,
                inspection.duration,
                self.max_duration,
            ));
        }
        if inspection.streams > self.max_streams {
            return Err(over(
                VideoLimit::Streams,
                inspection.streams as f64,
                self.max_streams as f64,
            ));
        }
        if let Some(audio) = &inspection.audio {
            if audio.channels > self.max_audio_channels {
                return Err(over(
                    VideoLimit::AudioChannels,
                    f64::from(audio.channels),
                    f64::from(self.max_audio_channels),
                ));
            }
            if audio.sample_rate > self.max_sample_rate {
                return Err(over(
                    VideoLimit::SampleRate,
                    f64::from(audio.sample_rate),
                    f64::from(self.max_sample_rate),
                ));
            }
        }
        if inspection.metadata_bytes > self.max_metadata_bytes {
            return Err(over(
                VideoLimit::MetadataBytes,
                inspection.metadata_bytes as f64,
                self.max_metadata_bytes as f64,
            ));
        }
        // Last, and not only because it is the least specific: a source whose
        // duration or rate is nonsense has already been refused above, so the
        // product being judged here is one built from numbers that each looked
        // ordinary.
        let work = inspection.decode_work();
        if !work.is_finite() || work > self.max_decode_work {
            return Err(over(VideoLimit::DecodeWork, work, self.max_decode_work));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/video_limits/mod.rs"]
mod tests;
