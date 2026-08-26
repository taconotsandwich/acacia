//! Compressed video asset and runtime loader.
//!
//! Every clip is probed and decoded through FFmpeg. Video packets remain
//! compressed until a presented surface asks for frames; audio is decoded once
//! at clip load because the mixer consumes a shared PCM buffer.

use std::path::Path;
use std::sync::Arc;

use acacia_core::{Asset, Resource};
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::AssetError;

use crate::decode::ffmpeg::{FfmpegDecoder, FfmpegSource};
use crate::decode::registry::{DecodeOptions, DecodeRequest, Selection};
use crate::decode::{
    default_registry, VideoAudioMetadata, VideoAudioTrack, VideoDecoder, VideoFrame,
};
use crate::format::{VideoCodec, VideoContainer};
use crate::source::{FileSource, MemorySource, VideoSource};

/// Source extensions claimed by the video importer.
pub const IMPORTABLE_VIDEO_EXTENSIONS: &[&str] = &[
    "avi", "flv", "m2ts", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg", "ogv", "webm", "wmv",
];

/// Runtime loader extensions. GIF remains loadable directly even though the
/// image importer owns `.gif` project sources.
pub const VIDEO_LOADER_EXTENSIONS: &[&str] = &[
    "avi", "flv", "gif", "m2ts", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg", "ogv", "webm", "wmv",
];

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

/// Compressed video metadata and shared source backing.
#[derive(Clone)]
pub struct VideoClip {
    /// The compressed bytes, however they are stored. Shared by every
    /// decoder opened over this clip.
    source: Arc<dyn VideoSource>,
    /// The path FFmpeg opens, derived from `source` once at load rather than
    /// once per surface. Transitional, and it leaves with the FFmpeg backend:
    /// a demuxer that reads the byte range needs neither the path nor the copy
    /// behind it.
    decode_source: Arc<FfmpegSource>,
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
    /// Decoded audio shared by every playback of this clip.
    pub audio: Option<VideoAudioTrack>,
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
    /// Probe compressed container bytes through FFmpeg.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AssetError> {
        if bytes.is_empty() {
            return Err(AssetError::Deserialize("video file is empty".into()));
        }

        let source: Arc<dyn VideoSource> = MemorySource::new(bytes);
        let decode_source = FfmpegSource::new(source.clone()).map_err(asset_error)?;
        let decoder = FfmpegDecoder::from_source(decode_source.clone(), cfg!(feature = "audio"))
            .map_err(asset_error)?;
        let metadata = metadata_from_decoder(&decoder);
        Ok(Self {
            source,
            decode_source,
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

    /// Validate the container and first video frame without decoding full PCM.
    pub fn probe(bytes: &[u8]) -> Result<VideoMetadata, AssetError> {
        if bytes.is_empty() {
            return Err(AssetError::Deserialize("video file is empty".into()));
        }
        Ok(metadata_from_decoder(&open_decoder(
            MemorySource::new(bytes),
            false,
        )?))
    }

    /// Probe a filesystem source without copying the complete container.
    pub fn probe_path(path: &Path) -> Result<VideoMetadata, AssetError> {
        let source = FileSource::open(path).map_err(asset_error)?;
        Ok(metadata_from_decoder(&open_decoder(source, false)?))
    }

    /// Decode every video packet and the complete audio stream, discarding
    /// frames after validation. Importers use this before preserving the source.
    pub fn validate(bytes: &[u8]) -> Result<VideoMetadata, AssetError> {
        if bytes.is_empty() {
            return Err(AssetError::Deserialize("video file is empty".into()));
        }
        validate_source(MemorySource::new(bytes))
    }

    /// Validate a filesystem source without first reading it into a second buffer.
    pub fn validate_path(path: &Path) -> Result<VideoMetadata, AssetError> {
        validate_source(FileSource::open(path).map_err(asset_error)?)
    }

    /// Decode only the first frame from raw container bytes.
    pub fn poster_frame_from_bytes(bytes: &[u8]) -> Result<VideoFrame, AssetError> {
        if bytes.is_empty() {
            return Err(AssetError::Deserialize("video file is empty".into()));
        }
        poster_frame_from_source(MemorySource::new(bytes))
    }

    /// Decode only the first frame from a filesystem source without copying it.
    pub fn poster_frame_from_path(path: &Path) -> Result<VideoFrame, AssetError> {
        poster_frame_from_source(FileSource::open(path).map_err(asset_error)?)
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
    ) -> Result<(Box<dyn VideoDecoder>, Selection), crate::decode::VideoError> {
        let request = DecodeRequest::new(
            self.codec.clone(),
            self.container.clone(),
            self.width,
            self.height,
        );
        Ok(default_registry()?.open(
            &request,
            self.decode_source.clone(),
            DecodeOptions::default(),
        )?)
    }

    /// Decode the first frame for editor thumbnails and still previews.
    pub fn poster_frame(&self) -> Option<VideoFrame> {
        let (mut decoder, _) = self.open_decoder().ok()?;
        decoder.next_frame().ok().flatten()
    }
}

fn validate_source(source: Arc<dyn VideoSource>) -> Result<VideoMetadata, AssetError> {
    let mut decoder = open_decoder(source, true)?;
    let metadata = metadata_from_decoder(&decoder);
    while decoder.next_frame().map_err(asset_error)?.is_some() {}
    Ok(metadata)
}

fn poster_frame_from_source(source: Arc<dyn VideoSource>) -> Result<VideoFrame, AssetError> {
    let mut decoder = open_decoder(source, false)?;
    decoder
        .next_frame()
        .map_err(asset_error)?
        .ok_or_else(|| asset_error(crate::decode::VideoError::Empty))
}

/// Open FFmpeg directly, for the paths that run before there is any metadata
/// to build a [`DecodeRequest`] from.
///
/// Load, validate, and poster all exist to *discover* what a clip is, so they
/// cannot ask the registry which backend decodes it. They are also the editor
/// and importer paths, which keep FFmpeg when the engine stops carrying it.
fn open_decoder(
    source: Arc<dyn VideoSource>,
    decode_audio: bool,
) -> Result<FfmpegDecoder, AssetError> {
    let source = FfmpegSource::new(source).map_err(asset_error)?;
    FfmpegDecoder::from_source(source, decode_audio).map_err(asset_error)
}

fn metadata_from_decoder(decoder: &dyn VideoDecoder) -> VideoMetadata {
    let (width, height) = decoder.dimensions();
    VideoMetadata {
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

fn asset_error(error: crate::decode::VideoError) -> AssetError {
    AssetError::Deserialize(error.to_string())
}

/// Runtime loader for FFmpeg-supported video containers.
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
