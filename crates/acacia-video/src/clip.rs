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
use crate::decode::{VideoAudioMetadata, VideoAudioTrack, VideoFrame};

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
    pub codec: String,
    pub container: String,
    pub audio: Option<VideoAudioMetadata>,
}

/// Compressed video metadata and shared source backing.
#[derive(Clone)]
pub struct VideoClip {
    source: Arc<FfmpegSource>,
    /// Exact frame count when the container provides one.
    pub frame_count: Option<usize>,
    pub width: u32,
    pub height: u32,
    pub frame_rate: f32,
    pub duration: f64,
    /// FFmpeg codec name, such as `av1`, `h264`, `mjpeg`, or `gif`.
    pub codec: String,
    /// FFmpeg demuxer name selected for the container.
    pub container: String,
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

        let source = FfmpegSource::from_bytes(bytes).map_err(asset_error)?;
        let decoder = FfmpegDecoder::from_source(source.clone(), cfg!(feature = "audio"))
            .map_err(asset_error)?;
        let metadata = metadata_from_decoder(&decoder);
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

    /// Validate the container and first video frame without decoding full PCM.
    pub fn probe(bytes: &[u8]) -> Result<VideoMetadata, AssetError> {
        if bytes.is_empty() {
            return Err(AssetError::Deserialize("video file is empty".into()));
        }
        let source = FfmpegSource::from_bytes(bytes).map_err(asset_error)?;
        let decoder = FfmpegDecoder::from_source(source, false).map_err(asset_error)?;
        Ok(metadata_from_decoder(&decoder))
    }

    /// Probe a filesystem source without copying the complete container.
    pub fn probe_path(path: &Path) -> Result<VideoMetadata, AssetError> {
        let source = FfmpegSource::from_path(path).map_err(asset_error)?;
        let decoder = FfmpegDecoder::from_source(source, false).map_err(asset_error)?;
        Ok(metadata_from_decoder(&decoder))
    }

    /// Decode every video packet and the complete audio stream, discarding
    /// frames after validation. Importers use this before preserving the source.
    pub fn validate(bytes: &[u8]) -> Result<VideoMetadata, AssetError> {
        if bytes.is_empty() {
            return Err(AssetError::Deserialize("video file is empty".into()));
        }
        let source = FfmpegSource::from_bytes(bytes).map_err(asset_error)?;
        validate_source(source)
    }

    /// Validate a filesystem source without first reading it into a second buffer.
    pub fn validate_path(path: &Path) -> Result<VideoMetadata, AssetError> {
        let source = FfmpegSource::from_path(path).map_err(asset_error)?;
        validate_source(source)
    }

    /// Decode only the first frame from raw container bytes.
    pub fn poster_frame_from_bytes(bytes: &[u8]) -> Result<VideoFrame, AssetError> {
        if bytes.is_empty() {
            return Err(AssetError::Deserialize("video file is empty".into()));
        }
        let source = FfmpegSource::from_bytes(bytes).map_err(asset_error)?;
        poster_frame_from_source(source)
    }

    /// Decode only the first frame from a filesystem source without copying it.
    pub fn poster_frame_from_path(path: &Path) -> Result<VideoFrame, AssetError> {
        let source = FfmpegSource::from_path(path).map_err(asset_error)?;
        poster_frame_from_source(source)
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
    pub(crate) fn open_decoder(&self) -> Result<FfmpegDecoder, crate::decode::VideoError> {
        FfmpegDecoder::from_source(self.source.clone(), false)
    }

    /// Decode the first frame for editor thumbnails and still previews.
    pub fn poster_frame(&self) -> Option<VideoFrame> {
        let mut decoder = self.open_decoder().ok()?;
        decoder.next_frame().ok().flatten()
    }
}

fn validate_source(source: Arc<FfmpegSource>) -> Result<VideoMetadata, AssetError> {
    let mut decoder = FfmpegDecoder::from_source(source, true).map_err(asset_error)?;
    let metadata = metadata_from_decoder(&decoder);
    while decoder.next_frame().map_err(asset_error)?.is_some() {}
    Ok(metadata)
}

fn poster_frame_from_source(source: Arc<FfmpegSource>) -> Result<VideoFrame, AssetError> {
    let mut decoder = FfmpegDecoder::from_source(source, false).map_err(asset_error)?;
    decoder
        .next_frame()
        .map_err(asset_error)?
        .ok_or_else(|| asset_error(crate::decode::VideoError::Empty))
}

fn metadata_from_decoder(decoder: &FfmpegDecoder) -> VideoMetadata {
    let (width, height) = decoder.dimensions();
    VideoMetadata {
        frame_count: decoder.frame_count(),
        width,
        height,
        frame_rate: decoder.frame_rate(),
        duration: decoder.duration(),
        codec: decoder.codec().to_string(),
        container: decoder.container().to_string(),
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
mod tests {
    use super::*;
    use acacia_core::AssetId;

    const WEBM: &[u8] = include_bytes!("decode/fixtures/tiny_av1_opus.webm");

    #[test]
    fn loader_keeps_video_compressed_and_probes_metadata() {
        let loader = VideoClipLoader;
        let mut context = LoadContext::new(AssetId::new());
        let clip = loader.load(WEBM, &mut context).expect("webm loads");

        assert_eq!((clip.width, clip.height), (64, 64));
        assert_eq!(clip.codec, "av1");
        assert!(clip.container.contains("webm"));
        assert!(clip.duration > 0.0);
        #[cfg(feature = "audio")]
        assert!(clip.audio.is_some());
        #[cfg(not(feature = "audio"))]
        assert!(clip.audio.is_none());
        assert_eq!(
            clip.audio_metadata
                .as_ref()
                .map(|audio| audio.codec.as_str()),
            Some("opus")
        );

        let poster = clip.poster_frame().expect("poster decodes on demand");
        assert_eq!((poster.width, poster.height), (64, 64));
    }

    #[test]
    fn loader_rejects_unknown_and_legacy_avid_data() {
        let loader = VideoClipLoader;
        let mut context = LoadContext::new(AssetId::new());
        assert!(loader
            .load(b"definitely not a video", &mut context)
            .is_err());

        let mut context = LoadContext::new(AssetId::new());
        assert!(loader.load(b"AVID\x01\0\0\0legacy", &mut context).is_err());
    }

    #[test]
    fn loader_lists_supported_container_extensions() {
        assert_eq!(VideoClipLoader.extensions(), VIDEO_LOADER_EXTENSIONS);
    }

    #[test]
    fn lightweight_probe_validates_video_and_reports_audio_metadata() {
        let metadata = VideoClip::probe(WEBM).expect("probe succeeds");
        assert_eq!((metadata.width, metadata.height), (64, 64));
        let audio = metadata.audio.expect("audio metadata");
        assert_eq!(audio.codec, "opus");
        assert_eq!(audio.sample_rate, 48_000);
    }
}
