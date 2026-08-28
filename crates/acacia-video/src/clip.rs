//! Compressed video asset and runtime loader.
//!
//! Load, play, and poster all go through the engine's own decoder and read the
//! container as a byte range, so a clip needs no path and no copy. Inspecting
//! media the engine cannot play -- probe, validate, the editor's thumbnail --
//! is `acacia-video-ffmpeg`'s job and is not reachable from here. Video packets
//! remain compressed until a presented surface asks for frames; audio is
//! decoded once at clip load because the mixer consumes a shared PCM buffer.

use std::sync::Arc;

use acacia_core::{Asset, Resource};
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::AssetError;

use crate::decode::budget::DecodeThreads;
use crate::decode::registry::{DecodeOptions, DecodeRequest, Selection};
use crate::decode::{
    default_registry, open_canonical, VideoAudioMetadata, VideoAudioTrack, VideoDecoder, VideoFrame,
};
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
    pub frame_count: Option<usize>,
    pub width: u32,
    pub height: u32,
    pub frame_rate: f32,
    pub duration: f64,
    /// The video codec, in the engine's vocabulary rather than a backend's.
    pub codec: VideoCodec,
    /// The container the clip's streams are packed in.
    pub container: VideoContainer,
    /// Decoded audio shared by every playback of this clip. Read through
    /// [`VideoClip::audio`], which is where the shape is explained.
    audio: Option<VideoAudioTrack>,
    /// Audio stream metadata retained separately from the PCM payload.
    pub audio_metadata: Option<VideoAudioMetadata>,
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
            .field("audio_metadata", &self.audio_metadata)
            .finish()
    }
}

impl VideoClip {
    /// Load compressed container bytes through the engine's own decoder.
    ///
    /// Nothing here touches the filesystem: the container is read as a byte
    /// range, which is what lets a clip decode straight out of a packed asset
    /// archive where it has no path of its own.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AssetError> {
        if bytes.is_empty() {
            return Err(AssetError::Deserialize("video file is empty".into()));
        }

        let source: Arc<dyn VideoSource> = MemorySource::new(bytes);
        let decoder =
            open_canonical(Arc::clone(&source), cfg!(feature = "audio")).map_err(asset_error)?;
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
            audio: decoder.audio(),
            audio_metadata: metadata.audio,
        })
    }

    #[cfg(test)]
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
            audio: None,
            audio_metadata: metadata.audio,
        }
    }

    /// The compressed bytes behind this clip.
    ///
    /// Backend-neutral on purpose: this is what a decoder is opened over, and
    /// what lets the choice of decoder stop being baked into the asset type.
    pub fn source(&self) -> &Arc<dyn VideoSource> {
        &self.source
    }

    pub fn metadata(&self) -> VideoMetadata {
        VideoMetadata {
            frame_count: self.frame_count,
            width: self.width,
            height: self.height,
            frame_rate: self.frame_rate,
            duration: self.duration,
            codec: self.codec.clone(),
            container: self.container.clone(),
            audio: self.audio_metadata.clone(),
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
        let request = DecodeRequest::new(
            self.codec.clone(),
            self.container.clone(),
            self.width,
            self.height,
        );
        Ok(default_registry()?.open(
            &request,
            Arc::clone(&self.source),
            DecodeOptions {
                threads,
                ..DecodeOptions::default()
            },
        )?)
    }

    /// The clip's decoded soundtrack, or `None` for a silent clip or a build
    /// without the `audio` feature.
    ///
    /// The whole track is materialised at load, which is not what the plan
    /// wanted and is not the decoder's doing. Every voice the mixer can start
    /// holds one `Arc<[f32]>` (`acacia_audio::mixer::state::Voice::clip_data`),
    /// and its `VoiceSource::Streaming` names how a clip was authored rather
    /// than how it is fed -- that path decodes to a full buffer too. So there is
    /// nowhere to stream *to*: sample buffers from the Opus decoder would be
    /// concatenated into the same allocation one call later.
    ///
    /// It is an accessor rather than the public field it used to be for what
    /// happens when that changes. A pull-based voice makes this answer a handle
    /// to a producer instead of a slice, and a public field would have had to be
    /// deleted to say so.
    pub fn audio(&self) -> Option<&VideoAudioTrack> {
        self.audio.as_ref()
    }

    /// Decode the first frame for editor thumbnails and still previews.
    ///
    /// One thread, and not on the surface budget: this decodes exactly one
    /// frame and is thrown away, so it neither needs threads nor competes for
    /// room with a clip that is playing.
    pub fn poster_frame(&self) -> Option<VideoFrame> {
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
        VideoClip::from_bytes(bytes)
    }

    fn extensions(&self) -> &[&str] {
        VIDEO_LOADER_EXTENSIONS
    }
}

#[cfg(test)]
#[path = "tests/clip/mod.rs"]
mod tests;
