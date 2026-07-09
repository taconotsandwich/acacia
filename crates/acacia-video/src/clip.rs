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

/// A decoded video, ready to be presented frame-by-frame.
#[derive(Clone)]
pub struct VideoClip {
    /// All frames, in presentation order, with cumulative `pts`.
    pub frames: Arc<[VideoFrame]>,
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
        f.debug_struct("VideoClip")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("frame_rate", &self.frame_rate)
            .field("duration", &self.duration)
            .field("codec", &self.codec)
            .field("frames", &self.frames.len())
            .field("audio", &self.audio)
            .finish()
    }
}

impl VideoClip {
    /// Build a clip from a decoder, baking all of its frames (and audio track).
    pub fn from_decoder<D: VideoDecoder>(decoder: &D, codec: VideoCodec) -> VideoClip {
        let (width, height) = decoder.dimensions();
        VideoClip {
            frames: decoder.collect_frames().into(),
            width,
            height,
            frame_rate: decoder.frame_rate(),
            duration: decoder.duration(),
            codec,
            audio: decoder.audio(),
        }
    }

    /// Decode a GIF byte stream into a clip.
    pub fn from_gif_bytes(bytes: &[u8]) -> Result<VideoClip, AssetError> {
        let decoder = GifDecoder::new(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(VideoClip::from_decoder(&decoder, VideoCodec::Gif))
    }

    /// Decode a Motion-JPEG AVI byte stream (with optional PCM audio) into a clip.
    pub fn from_avi_bytes(bytes: &[u8]) -> Result<VideoClip, AssetError> {
        let decoder = AviDecoder::new(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(VideoClip::from_decoder(&decoder, VideoCodec::Mjpeg))
    }

    /// Decode an H.264 Annex-B byte stream into a clip (feature `codec-h264`).
    #[cfg(feature = "codec-h264")]
    pub fn from_h264_bytes(bytes: &[u8]) -> Result<VideoClip, AssetError> {
        let decoder = crate::decode::h264::H264Decoder::new(bytes)
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(VideoClip::from_decoder(&decoder, VideoCodec::H264))
    }

    /// Decode an AV1 stream (IVF or raw temporal units) into a clip
    /// (feature `codec-av1`).
    #[cfg(feature = "codec-av1")]
    pub fn from_av1_bytes(bytes: &[u8]) -> Result<VideoClip, AssetError> {
        let decoder = crate::decode::av1::Av1Decoder::new(bytes)
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(VideoClip::from_decoder(&decoder, VideoCodec::Av1))
    }

    /// Decode a video from an in-memory container, dispatching on content magic
    /// rather than extension: baked `AVID`, GIF, AVI/Motion-JPEG, and — when the
    /// `codec-*` features are enabled — IVF/AV1 or H.264 Annex-B.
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
        // IVF container -> AV1 (the dav1d path).
        #[cfg(feature = "codec-av1")]
        if bytes.starts_with(b"DKIF") {
            return VideoClip::from_av1_bytes(bytes);
        }
        // Annex-B start code -> H.264 (the openh264 path).
        #[cfg(feature = "codec-h264")]
        if bytes.starts_with(&[0, 0, 0, 1]) || bytes.starts_with(&[0, 0, 1]) {
            return VideoClip::from_h264_bytes(bytes);
        }
        Err(AssetError::Deserialize(
            "unrecognized video container (expected AVID, GIF, AVI/Motion-JPEG, IVF/AV1, or H.264)"
                .into(),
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
        assert_eq!(clip.frames.len(), 2);
        assert!((clip.duration - 0.2).abs() < 1e-3);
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
        assert_eq!(clip.frames.len(), 2);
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
        assert_eq!(reloaded.frames.len(), decoded.frames.len());
        assert_eq!(reloaded.width, decoded.width);
        assert_eq!(reloaded.frames[0].rgba, decoded.frames[0].rgba);
    }
}
