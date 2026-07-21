//! The engine-native baked video format (`AVID`).
//!
//! A baked clip stores frames already decoded to RGBA, so the runtime loads it
//! with a single parse and zero codec work (mirroring how `AAUD` wraps imported
//! audio). The importer ([`acacia_import`]) produces this blob from a source
//! container; the runtime [`crate::clip::VideoClipLoader`] content-sniffs the
//! `AVID` magic and parses it back into a [`VideoClip`].
//!
//! Layout (all integers little-endian):
//! ```text
//!   [0:4]   magic b"AVID"
//!   [4:8]   version (u32)
//!   [8:12]  width (u32)
//!   [12:16] height (u32)
//!   [16:20] frame_rate (f32 bits)
//!   [20:28] duration (f64 bits)
//!   [28:32] codec (u32; Gif=0, Mjpeg=1)
//!   [32:36] frame_count (u32)
//!   [36:40] audio_present (u32; 0 or 1)
//!   [40:44] audio_sample_rate (u32)
//!   [44:48] audio_channels (u32)
//!   [48:56] audio_sample_count (u64)
//!   then frame_count * { pts(f64) dur(f64) rgba(width*height*4) }
//!   then (if audio_present) audio_sample_count * f32 samples
//! ```

use std::sync::Arc;

use acacia_loader::AssetError;

use crate::clip::{VideoClip, VideoSource};
use crate::decode::{VideoAudioTrack, VideoCodec, VideoFrame};

/// Four-byte magic identifying a baked video blob.
pub const BAKED_MAGIC: &[u8; 4] = b"AVID";
/// Baked format version.
pub const BAKED_VIDEO_V1: u32 = 1;
/// Fixed header length (before the frame table).
const HEADER_LEN: usize = 56;

fn codec_to_u32(codec: VideoCodec) -> u32 {
    match codec {
        VideoCodec::Gif => 0,
        VideoCodec::Mjpeg => 1,
        VideoCodec::Av1 => 2,
        VideoCodec::H264 => 3,
    }
}

fn codec_from_u32(v: u32) -> Option<VideoCodec> {
    match v {
        0 => Some(VideoCodec::Gif),
        1 => Some(VideoCodec::Mjpeg),
        2 => Some(VideoCodec::Av1),
        3 => Some(VideoCodec::H264),
        _ => None,
    }
}

/// Serialize a decoded clip into an `AVID` blob.
///
/// Baked AVID is raw RGBA, so only an eager clip can be baked; a compressed clip
/// has no materialized frames and is never baked in this path.
pub fn write_baked(clip: &VideoClip) -> Vec<u8> {
    let frames = clip
        .frames()
        .expect("write_baked requires an eager clip; compressed clips are never baked");
    let frame_bytes = (clip.width as usize) * (clip.height as usize) * 4;
    let audio_count = clip.audio.as_ref().map_or(0, |a| a.samples.len());
    let mut out =
        Vec::with_capacity(HEADER_LEN + frames.len() * (16 + frame_bytes) + audio_count * 4);

    out.extend_from_slice(BAKED_MAGIC);
    out.extend_from_slice(&BAKED_VIDEO_V1.to_le_bytes());
    out.extend_from_slice(&clip.width.to_le_bytes());
    out.extend_from_slice(&clip.height.to_le_bytes());
    out.extend_from_slice(&clip.frame_rate.to_le_bytes());
    out.extend_from_slice(&clip.duration.to_le_bytes());
    out.extend_from_slice(&codec_to_u32(clip.codec).to_le_bytes());
    out.extend_from_slice(&(frames.len() as u32).to_le_bytes());

    match &clip.audio {
        Some(track) => {
            out.extend_from_slice(&1u32.to_le_bytes());
            out.extend_from_slice(&track.sample_rate.to_le_bytes());
            out.extend_from_slice(&u32::from(track.channels).to_le_bytes());
            out.extend_from_slice(&(track.samples.len() as u64).to_le_bytes());
        }
        None => {
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u64.to_le_bytes());
        }
    }

    for frame in frames.iter() {
        out.extend_from_slice(&frame.pts.to_le_bytes());
        out.extend_from_slice(&frame.duration.to_le_bytes());
        out.extend_from_slice(&frame.rgba);
    }

    if let Some(track) = &clip.audio {
        for sample in track.samples.iter() {
            out.extend_from_slice(&sample.to_le_bytes());
        }
    }

    out
}

/// Cursor over a baked blob that never reads out of bounds.
struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let slice = self.buf.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
}

fn err(msg: &str) -> AssetError {
    AssetError::Deserialize(msg.to_string())
}

/// Parse an `AVID` blob back into a clip. Returns a deserialize error (never
/// panics) on truncated or malformed input.
pub fn parse_baked(bytes: &[u8]) -> Result<VideoClip, AssetError> {
    if bytes.len() < HEADER_LEN || &bytes[0..4] != BAKED_MAGIC {
        return Err(err("not an AVID baked video blob"));
    }
    let mut r = Reader::new(bytes);
    let _magic = r.take(4);
    let version = r.u32().ok_or_else(|| err("truncated AVID header"))?;
    if version != BAKED_VIDEO_V1 {
        return Err(err("unsupported AVID version; expected v1"));
    }
    let width = r.u32().ok_or_else(|| err("truncated AVID header"))?;
    let height = r.u32().ok_or_else(|| err("truncated AVID header"))?;
    let frame_rate = r.f32().ok_or_else(|| err("truncated AVID header"))?;
    let duration = r.f64().ok_or_else(|| err("truncated AVID header"))?;
    let codec = codec_from_u32(r.u32().ok_or_else(|| err("truncated AVID header"))?)
        .ok_or_else(|| err("unknown AVID codec"))?;
    let frame_count = r.u32().ok_or_else(|| err("truncated AVID header"))? as usize;
    let audio_present = r.u32().ok_or_else(|| err("truncated AVID header"))? != 0;
    let audio_rate = r.u32().ok_or_else(|| err("truncated AVID header"))?;
    let audio_channels = r.u32().ok_or_else(|| err("truncated AVID header"))?;
    let audio_count = r.u64().ok_or_else(|| err("truncated AVID header"))? as usize;

    let frame_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| err("AVID frame dimensions overflow"))?;

    let mut frames = Vec::with_capacity(frame_count);
    for _ in 0..frame_count {
        let pts = r.f64().ok_or_else(|| err("truncated AVID frame timing"))?;
        let frame_duration = r.f64().ok_or_else(|| err("truncated AVID frame timing"))?;
        let rgba = r
            .take(frame_bytes)
            .ok_or_else(|| err("truncated AVID frame pixels"))?
            .to_vec();
        frames.push(VideoFrame {
            rgba,
            width,
            height,
            pts,
            duration: frame_duration,
        });
    }

    let audio = if audio_present {
        let mut samples = Vec::with_capacity(audio_count);
        for _ in 0..audio_count {
            samples.push(r.f32().ok_or_else(|| err("truncated AVID audio"))?);
        }
        Some(VideoAudioTrack {
            samples: samples.into(),
            sample_rate: audio_rate,
            channels: u16::try_from(audio_channels)
                .map_err(|_| err("AVID audio channel count out of range"))?,
        })
    } else {
        None
    };

    Ok(VideoClip {
        source: VideoSource::Eager(Arc::from(frames)),
        frame_count,
        width,
        height,
        frame_rate,
        duration,
        codec,
        audio,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_clip(with_audio: bool) -> VideoClip {
        let frames: Vec<VideoFrame> = (0..3)
            .map(|i| VideoFrame {
                rgba: vec![(i * 40) as u8; 2 * 2 * 4],
                width: 2,
                height: 2,
                pts: i as f64 * 0.1,
                duration: 0.1,
            })
            .collect();
        let frame_count = frames.len();
        VideoClip {
            source: VideoSource::Eager(frames.into()),
            frame_count,
            width: 2,
            height: 2,
            frame_rate: 10.0,
            duration: 0.3,
            codec: VideoCodec::Mjpeg,
            audio: with_audio.then(|| VideoAudioTrack {
                samples: Arc::from(vec![0.1f32, -0.2, 0.3, -0.4]),
                sample_rate: 48_000,
                channels: 2,
            }),
        }
    }

    #[test]
    fn roundtrip_without_audio() {
        let clip = sample_clip(false);
        let bytes = write_baked(&clip);
        assert_eq!(&bytes[0..4], BAKED_MAGIC);
        let parsed = parse_baked(&bytes).expect("parses");
        assert_eq!(parsed.width, 2);
        assert_eq!(parsed.height, 2);
        assert_eq!(parsed.frame_count, 3);
        assert_eq!(parsed.codec, VideoCodec::Mjpeg);
        assert!((parsed.duration - 0.3).abs() < 1e-9);
        assert!(parsed.audio.is_none());
        assert_eq!(
            parsed.frames().unwrap()[1].rgba,
            clip.frames().unwrap()[1].rgba
        );
        assert!((parsed.frames().unwrap()[2].pts - 0.2).abs() < 1e-9);
    }

    #[test]
    fn roundtrip_with_audio() {
        let clip = sample_clip(true);
        let bytes = write_baked(&clip);
        let parsed = parse_baked(&bytes).expect("parses");
        let audio = parsed.audio.expect("audio present");
        assert_eq!(audio.sample_rate, 48_000);
        assert_eq!(audio.channels, 2);
        assert_eq!(&*audio.samples, &[0.1f32, -0.2, 0.3, -0.4]);
    }

    #[test]
    fn truncated_blob_errors_without_panic() {
        let bytes = write_baked(&sample_clip(true));
        for cut in [4, HEADER_LEN, HEADER_LEN + 8, bytes.len() - 1] {
            assert!(parse_baked(&bytes[..cut]).is_err());
        }
    }

    #[test]
    fn rejects_bad_magic() {
        assert!(
            parse_baked(b"NOPEnot a real blob.............................................")
                .is_err()
        );
    }
}
