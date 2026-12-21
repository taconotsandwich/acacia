//! Compressed video asset and runtime loader.
//!
//! The asset loader copies the complete compressed payload into shared memory.
//! Playback and posters read ranges from that allocation without spooling a
//! file or copying it per decoder. Inspecting
//! media the engine cannot play -- probe, validate, the editor's thumbnail --
//! is `acacia-video-ffmpeg`'s job and is not reachable from here. Video packets
//! remain compressed until a presented surface asks for frames or samples.

use std::sync::Arc;

use acacia_core::{Asset, Resource};
use acacia_loader::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

use crate::decode::budget::DecodeThreads;
use crate::decode::registry::{DecodeOptions, DecodeRequest, Selection};
use crate::decode::{VideoAudioMetadata, VideoDecoder, VideoFrame, default_registry, open_canonical};
use crate::format::{VideoCodec, VideoContainer};
use crate::source::{MemorySource, VideoSource};

/// Source extensions claimed by the video importer.
pub const IMPORTABLE_VIDEO_EXTENSIONS: &[&str] = &[
    "avi", "flv", "gif", "m2ts", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg", "ogv", "webm", "wmv",
];

/// Runtime loader extensions: the containers an engine backend can actually
/// open, and nothing else.
///
/// This is a narrower list than [`IMPORTABLE_VIDEO_EXTENSIONS`] on purpose, and
/// the two answer different questions. The importer's list is what an author
/// may hand the editor -- arbitrary media, which import transcodes to the
/// canonical profile. This one is what a *player* can load, so it names only
/// what `open_canonical` demuxes: Matroska, WebM, and MP4.
///
/// It once carried the importer's whole list, `.gif` included. That claimed
/// twelve formats the engine has never decoded -- a `.avi` routed here reached
/// a decoder that refused it, so the extension bought an obscure error in place
/// of the asset server's own "no loader for this". Animated GIF is now an
/// importer-owned video source, but no backend decodes the author bytes.
///
/// The editor still shows a poster frame for every format FFmpeg reads. That is
/// `acacia-video-ffmpeg`'s reach rather than the engine's, and asking this list
/// for it was how one list came to answer both.
pub const VIDEO_LOADER_EXTENSIONS: &[&str] = &["mkv", "mp4", "webm"];

/// Container metadata obtained without decoding the complete audio payload.
#[derive(Clone, Debug)]
pub struct VideoMetadata {
    pub frame_count: Option<usize>,
    pub width: u32,
    pub height: u32,
    pub frame_rate: f32,
    pub duration: f64,
    pub codec: VideoCodec,
    pub container: VideoContainer,
    pub audio: Option<VideoAudioMetadata>,
}

impl VideoMetadata {
    /// Everything an opened decoder already knows, in one record.
    ///
    /// Public because the editor's FFmpeg decoder answers the same trait and
    /// reports the same metadata, and it lives in another crate: a clip is the
    /// engine's asset type, while this is what any decoder can say about any
    /// container -- including one no engine backend would accept.
    pub fn from_decoder(decoder: &dyn VideoDecoder) -> Self {
        let (width, height) = decoder.dimensions();
        Self {
            frame_count: decoder.frame_count(),
            width,
            height,
            frame_rate: decoder.frame_rate(),
            duration: decoder.duration(),
            codec: decoder.codec(),
            container: decoder.container(),
            audio: decoder.audio_metadata(),
        }
    }
}

/// Compressed video metadata and shared source backing.
#[derive(Clone)]
pub struct VideoClip {
    /// The compressed bytes, however they are stored. Shared by every
    /// decoder opened over this clip.
    source: Arc<dyn VideoSource>,
    /// Exact frame count when the container provides one.
    pub(crate) frame_count: Option<usize>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) frame_rate: f32,
    pub(crate) duration: f64,
    /// The video codec, in the engine's vocabulary rather than a backend's.
    pub(crate) codec: VideoCodec,
    /// The container the clip's streams are packed in.
    pub(crate) container: VideoContainer,
    /// The compressed soundtrack's description. Samples stay in `source` and
    /// are decoded into each playback's fixed streaming voice.
    audio: Option<VideoAudioMetadata>,
}

impl Resource for VideoClip {}
impl Asset for VideoClip {
    const TYPE_NAME: &'static str = "acacia.video.videoclip";
}

impl std::fmt::Debug for VideoClip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoClip")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("frame_rate", &self.frame_rate)
            .field("duration", &self.duration)
            .field("codec", &self.codec)
            .field("container", &self.container)
            .field("frame_count", &self.frame_count)
            .field("audio", &self.audio)
            .finish()
    }
}

impl VideoClip {
    /// Exact frame count when the container provides one.
    pub const fn frame_count(&self) -> Option<usize> {
        self.frame_count
    }

    /// Coded picture width in pixels.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Coded picture height in pixels.
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Nominal frame rate in frames per second.
    pub const fn frame_rate(&self) -> f32 {
        self.frame_rate
    }

    /// Clip duration in seconds.
    pub const fn duration(&self) -> f64 {
        self.duration
    }

    /// Load compressed container bytes through the engine's own decoder.
    ///
    /// Copies the borrowed payload once into owned memory. Budget its complete
    /// compressed size for the clip lifetime, plus the caller's input during
    /// loading and bounded decoder buffers. Clones share the owned allocation.
    pub(crate) fn from_bytes_internal(bytes: &[u8]) -> Result<Self, AssetError> {
        if bytes.is_empty() {
            return Err(AssetError::Deserialize("video file is empty".into()));
        }

        let bytes = match crate::artifact::parse_canonical_video_artifact(bytes) {
            Some(result) => result?,
            None => bytes,
        };

        let source: Arc<dyn VideoSource> = MemorySource::new(bytes);
        let decoder = open_canonical(Arc::clone(&source)).map_err(asset_error)?;
        let metadata = VideoMetadata::from_decoder(decoder.as_ref());
        Ok(Self {
            source,
            frame_count: metadata.frame_count,
            width: metadata.width,
            height: metadata.height,
            frame_rate: metadata.frame_rate,
            duration: metadata.duration,
            codec: metadata.codec,
            container: metadata.container,
            audio: metadata.audio,
        })
    }

    #[cfg(any(test, feature = "counter-benchmarks"))]
    pub(crate) fn from_test_source(source: Arc<dyn VideoSource>, metadata: VideoMetadata) -> Self {
        Self {
            source,
            frame_count: metadata.frame_count,
            width: metadata.width,
            height: metadata.height,
            frame_rate: metadata.frame_rate,
            duration: metadata.duration,
            codec: metadata.codec,
            container: metadata.container,
            audio: metadata.audio,
        }
    }

    /// The compressed bytes behind this clip.
    ///
    /// Backend-neutral on purpose: this is what a decoder is opened over, and
    /// what lets the choice of decoder stop being baked into the asset type.
    pub(crate) fn source_internal(&self) -> &Arc<dyn VideoSource> {
        &self.source
    }

    pub(crate) fn metadata_internal(&self) -> VideoMetadata {
        VideoMetadata {
            frame_count: self.frame_count,
            width: self.width,
            height: self.height,
            frame_rate: self.frame_rate,
            duration: self.duration,
            codec: self.codec.clone(),
            container: self.container.clone(),
            audio: self.audio.clone(),
        }
    }

    /// Open a video-only stream over this clip's shared compressed source.
    ///
    /// Returns which backend served it alongside the decoder: the choice is
    /// per device, so "why is this machine on the software path?" has to be
    /// answerable from the playback state rather than from a log line.
    pub(crate) fn open_decoder(
        &self,
        threads: DecodeThreads,
    ) -> Result<(Box<dyn VideoDecoder>, Selection), crate::decode::VideoError> {
        let request = DecodeRequest::new(self.codec.clone(), self.container.clone(), self.width, self.height);
        #[cfg(feature = "audio")]
        let request = request.with_audio(self.audio.as_ref().map(|audio| audio.codec.clone()));
        Ok(default_registry()?.open(
            &request,
            Arc::clone(&self.source),
            DecodeOptions {
                threads,
                ..DecodeOptions::default()
            },
        )?)
    }

    /// The clip's compressed soundtrack description, or `None` when silent.
    ///
    /// Samples are deliberately absent: playback decodes them on its worker
    /// only as the fixed mixer ring makes room. A caller asking whether sound
    /// exists or which format it has therefore pays for no PCM allocation.
    pub(crate) fn audio_internal(&self) -> Option<&VideoAudioMetadata> {
        self.audio.as_ref()
    }

    /// Decode the first frame for editor thumbnails and still previews.
    ///
    /// One thread, and not on the surface budget: this decodes exactly one
    /// frame and is thrown away, so it neither needs threads nor competes for
    /// room with a clip that is playing.
    pub(crate) fn poster_frame_internal(&self) -> Option<VideoFrame> {
        let (mut decoder, _) = self.open_decoder(DecodeThreads::default()).ok()?;
        decoder.next_frame().ok().flatten()
    }
}

fn asset_error(error: crate::decode::VideoError) -> AssetError {
    AssetError::Deserialize(error.to_string())
}

/// Runtime loader for the containers the engine can play.
pub struct VideoClipLoader;

impl AssetLoader for VideoClipLoader {
    type Asset = VideoClip;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<VideoClip, AssetError> {
        VideoClip::from_bytes_internal(bytes)
    }

    fn extensions(&self) -> &[&str] {
        VIDEO_LOADER_EXTENSIONS
    }
}

#[cfg(test)]
#[path = "tests/clip/mod.rs"]
mod tests;
