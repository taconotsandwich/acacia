//! The `VideoClip` asset and its runtime loader.
//!
//! For the foundational slice a clip is fully decoded into RGBA frames at load
//! time (GIF is intra-only and small). The loader is the home of the
//! codec-specific decode step; runtime playback only indexes the baked frames.

use std::sync::Arc;

use acacia_core::{Asset, Resource};
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::AssetError;

use crate::decode::avi::AviDecoder;
use crate::decode::gif::GifDecoder;
use crate::decode::{VideoAudioTrack, VideoCodec, VideoDecoder, VideoFrame};

/// The pixel backing of a [`VideoClip`].
///
/// Small intra-only sources (GIF, AVI, baked AVID) decode every frame to RGBA at
/// load time; a compressed delivery container (WebM/MP4) keeps its raw bytes and
/// is decoded on demand so it need not materialize every frame in RAM.
#[derive(Clone)]
pub enum VideoSource {
    /// Fully decoded frames held in RAM (GIF, AVI, baked AVID).
    Eager(Arc<[VideoFrame]>),
    /// Raw compressed container bytes (WebM/MP4), decoded on demand.
    Compressed(Arc<[u8]>),
}

/// A video asset, ready to be presented frame-by-frame.
#[derive(Clone)]
pub struct VideoClip {
    /// Pixel backing: eager RGBA frames, or compressed container bytes.
    pub source: VideoSource,
    /// Number of frames in presentation order.
    pub frame_count: usize,
    pub width: u32,
    pub height: u32,
    pub frame_rate: f32,
    pub duration: f64,
    pub codec: VideoCodec,
    /// Decoded audio track, if the container carried one (e.g. PCM in AVI).
    pub audio: Option<VideoAudioTrack>,
}

impl Resource for VideoClip {}
impl Asset for VideoClip {}

impl std::fmt::Debug for VideoClip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let source = match self.source {
            VideoSource::Eager(_) => "eager",
            VideoSource::Compressed(_) => "compressed",
        };
        f.debug_struct("VideoClip")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("frame_rate", &self.frame_rate)
            .field("duration", &self.duration)
            .field("codec", &self.codec)
            .field("frame_count", &self.frame_count)
            .field("source", &source)
            .field("audio", &self.audio)
            .finish()
    }
}

impl VideoClip {
    /// The eager RGBA frames, or `None` for a [`VideoSource::Compressed`] clip
    /// (whose frames are decoded on demand by the streaming consumer).
    pub fn frames(&self) -> Option<&[VideoFrame]> {
        match &self.source {
            VideoSource::Eager(frames) => Some(frames),
            VideoSource::Compressed(_) => None,
        }
    }

    /// The raw compressed container bytes for a [`VideoSource::Compressed`] clip
    /// (`None` for an eager clip). Symmetric with [`Self::frames`]; a streaming
    /// consumer feeds these to a decoder to pull frames on demand.
    pub fn compressed_bytes(&self) -> Option<&[u8]> {
        match &self.source {
            VideoSource::Compressed(bytes) => Some(bytes),
            VideoSource::Eager(_) => None,
        }
    }

    /// The first frame to present as a still poster. An eager clip returns its
    /// first decoded frame; a compressed clip decodes just its first frame via
    /// the ffmpeg backend (feature `codec-ffmpeg`).
    pub fn poster_frame(&self) -> Option<VideoFrame> {
        match &self.source {
            VideoSource::Eager(frames) => frames.first().cloned(),
            #[cfg(feature = "codec-ffmpeg")]
            VideoSource::Compressed(bytes) => {
                let mut decoder = crate::decode::ffmpeg::FfmpegDecoder::from_bytes(bytes).ok()?;
                decoder.next_frame().ok().flatten()
            }
            #[cfg(not(feature = "codec-ffmpeg"))]
            VideoSource::Compressed(_) => None,
        }
    }

    /// Build a clip by draining a decoder, baking all of its frames (and audio
    /// track) into a [`VideoSource::Eager`] source. Consumes the decoder because
    /// [`VideoDecoder::collect_frames`] streams it to the end.
    pub fn from_decoder<D: VideoDecoder>(
        mut decoder: D,
        codec: VideoCodec,
    ) -> Result<VideoClip, AssetError> {
        let (width, height) = decoder.dimensions();
        let frame_rate = decoder.frame_rate();
        let duration = decoder.duration();
        let audio = decoder.audio();
        let frames = decoder
            .collect_frames()
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        let frame_count = frames.len();
        Ok(VideoClip {
            source: VideoSource::Eager(frames.into()),
            frame_count,
            width,
            height,
            frame_rate,
            duration,
            codec,
            audio,
        })
    }

    /// Decode a GIF byte stream into a clip.
    pub fn from_gif_bytes(bytes: &[u8]) -> Result<VideoClip, AssetError> {
        let decoder = GifDecoder::new(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        VideoClip::from_decoder(decoder, VideoCodec::Gif)
    }

    /// Decode a Motion-JPEG AVI byte stream (with optional PCM audio) into a clip.
    pub fn from_avi_bytes(bytes: &[u8]) -> Result<VideoClip, AssetError> {
        let decoder = AviDecoder::new(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        VideoClip::from_decoder(decoder, VideoCodec::Mjpeg)
    }

    /// Load a compressed WebM/MP4 container (AV1/H.264 video plus Opus/AAC audio)
    /// as a [`VideoSource::Compressed`] clip via the `ffmpeg-next` backend
    /// (feature `codec-ffmpeg`). The backend probes metadata and eagerly decodes
    /// the audio, but the video is kept as raw container bytes to be streamed on
    /// demand rather than materialized at load time.
    #[cfg(feature = "codec-ffmpeg")]
    pub fn from_compressed_bytes(bytes: &[u8]) -> Result<VideoClip, AssetError> {
        let decoder = crate::decode::ffmpeg::FfmpegDecoder::from_bytes(bytes)
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        let (width, height) = decoder.dimensions();
        let frame_rate = decoder.frame_rate();
        let duration = decoder.duration();
        let frame_count = decoder.frame_count();
        let codec = decoder.codec();
        let audio = decoder.audio();
        drop(decoder);
        Ok(VideoClip {
            source: VideoSource::Compressed(bytes.to_vec().into()),
            frame_count,
            width,
            height,
            frame_rate,
            duration,
            codec,
            audio,
        })
    }

    /// Decode a video from an in-memory container, dispatching on content magic
    /// rather than extension: baked `AVID`, GIF, and AVI/Motion-JPEG. WebM and
    /// MP4 (AV1/H.264 + Opus/AAC) are also handled when the `codec-ffmpeg`
    /// feature is enabled.
    ///
    /// The extension-agnostic entry shared by the runtime [`VideoClipLoader`] and
    /// editor tooling (e.g. asset-browser poster-frame thumbnails). A baked blob
    /// is just parsed (no codec work); a raw container is fully decoded.
    pub fn from_bytes(bytes: &[u8]) -> Result<VideoClip, AssetError> {
        if bytes.starts_with(crate::baked::BAKED_MAGIC) {
            return crate::baked::parse_baked(bytes);
        }
        if bytes.starts_with(b"GIF8") {
            return VideoClip::from_gif_bytes(bytes);
        }
        if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"AVI " {
            return VideoClip::from_avi_bytes(bytes);
        }
        // WebM/Matroska EBML magic, or MP4/MOV `ftyp` box.
        #[cfg(feature = "codec-ffmpeg")]
        if bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
            || (bytes.len() >= 12 && &bytes[4..8] == b"ftyp")
        {
            return VideoClip::from_compressed_bytes(bytes);
        }
        Err(AssetError::Deserialize(
            "unrecognized video container (expected AVID, GIF, or AVI/Motion-JPEG)".into(),
        ))
    }
}

/// Runtime loader for video clips (`.gif` and Motion-JPEG `.avi`).
///
/// Dispatch is by content magic, not extension: `AssetServer::load_from_bytes`
/// (the path the UI uses) supplies no extension hint and rejects multiple
/// loaders registered for one asset type, so a single sniffing loader is the
/// correct integration.
pub struct VideoClipLoader;

impl AssetLoader for VideoClipLoader {
    type Asset = VideoClip;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<VideoClip, AssetError> {
        // Dispatch by content magic (the importer's baked AVID blob is just
        // parsed; raw GIF/AVI/etc. are decoded). Shared with editor tooling.
        VideoClip::from_bytes(bytes)
    }

    fn extensions(&self) -> &[&str] {
        // `.png` is intentionally omitted: it collides with the image loader.
        // `.bin` (the importer's baked output) is dispatched by asset type, not
        // extension, so it is not listed here.
        &["gif", "avi"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};

    fn tiny_gif() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            encoder.set_repeat(Repeat::Infinite).unwrap();
            for color in [Rgba([10, 20, 30, 255]), Rgba([200, 100, 50, 255])] {
                let image = RgbaImage::from_pixel(4, 4, color);
                let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1));
                encoder.encode_frame(frame).unwrap();
            }
        }
        bytes
    }

    #[test]
    fn loader_decodes_gif_into_clip() {
        let loader = VideoClipLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let clip = loader.load(&tiny_gif(), &mut ctx).expect("gif loads");

        assert_eq!(clip.width, 4);
        assert_eq!(clip.height, 4);
        assert_eq!(clip.codec, VideoCodec::Gif);
        assert_eq!(clip.frame_count, 2);
        assert!((clip.duration - 0.2).abs() < 1e-3);
        // An eager clip exposes frames, never compressed bytes.
        assert!(clip.frames().is_some());
        assert!(clip.compressed_bytes().is_none());
    }

    #[test]
    fn loader_rejects_unknown_container() {
        let loader = VideoClipLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        assert!(loader.load(b"definitely not a video", &mut ctx).is_err());
    }

    #[test]
    fn loader_sniffs_avi_mjpeg() {
        let pcm: Vec<i16> = (0..8).map(|i| i * 2000).collect();
        let avi = crate::decode::avi::tests::make_mjpeg_avi(
            &[[200, 100, 50], [50, 100, 200]],
            8,
            8,
            100_000,
            Some((&pcm, 8000, 1)),
        );
        let loader = VideoClipLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let clip = loader.load(&avi, &mut ctx).expect("avi loads");
        assert_eq!(clip.codec, VideoCodec::Mjpeg);
        assert_eq!(clip.frame_count, 2);
        assert!(clip.audio.is_some());
        assert_eq!(clip.audio.as_ref().unwrap().sample_rate, 8000);
    }

    #[test]
    fn loader_handles_video_extensions() {
        assert_eq!(VideoClipLoader.extensions(), &["gif", "avi"]);
    }

    #[test]
    fn loader_sniffs_baked_avid_blob() {
        // A clip decoded from a GIF, then baked, must load back via the AVID
        // fast path with identical frames (no re-decode).
        let loader = VideoClipLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let decoded = loader.load(&tiny_gif(), &mut ctx).expect("gif loads");

        let baked = crate::baked::write_baked(&decoded);
        assert_eq!(&baked[0..4], crate::baked::BAKED_MAGIC);

        let mut ctx2 = LoadContext::new(AssetId::new());
        let reloaded = loader.load(&baked, &mut ctx2).expect("baked loads");
        assert_eq!(reloaded.frame_count, decoded.frame_count);
        assert_eq!(reloaded.width, decoded.width);
        assert_eq!(
            reloaded.frames().unwrap()[0].rgba,
            decoded.frames().unwrap()[0].rgba
        );
    }

    #[cfg(feature = "codec-ffmpeg")]
    #[test]
    fn from_bytes_loads_webm_as_compressed() {
        const WEBM: &[u8] = include_bytes!("decode/fixtures/tiny_av1_opus.webm");
        let clip = VideoClip::from_bytes(WEBM).expect("webm loads");

        // Compressed: metadata + audio are probed, but the video frames are NOT
        // materialized (frames() is None until a streaming consumer decodes them).
        assert!(clip.frames().is_none(), "webm loads as a compressed source");
        assert!(
            clip.compressed_bytes().is_some(),
            "a compressed clip exposes its raw container bytes for streaming"
        );
        assert_eq!(clip.frame_count, 6);
        assert_eq!(clip.codec, VideoCodec::Av1);
        assert!(clip.audio.is_some(), "opus audio decoded eagerly");

        // The first frame is still decodable on demand as a poster.
        let poster = clip.poster_frame().expect("poster decodes");
        assert_eq!((poster.width, poster.height), (64, 64));
    }
}
