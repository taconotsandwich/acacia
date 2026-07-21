//! Pure-Rust Motion-JPEG / AVI decoder.
//!
//! Parses the common single-RIFF `AVI ` layout (an `hdrl` header list plus a
//! `movi` payload list), decoding each `MJPG` video chunk as a JPEG via the
//! `image` crate (pure-Rust `jpeg` codec, already enabled) and concatenating
//! any PCM (`WAVE_FORMAT_PCM`) audio stream into an interleaved f32 track. This
//! gives full-color video plus audio with no C dependencies. Unknown chunks are
//! skipped defensively; OpenDML extensions / multi-`movi` files are not handled.

use super::riff::{self, ChunkIter};
use super::{VideoAudioTrack, VideoDecoder, VideoError, VideoFrame};
use std::sync::Arc;

/// Parse the two ASCII digits that prefix a `movi` chunk id (e.g. `00dc` -> 0).
fn stream_index(id: &[u8; 4]) -> Option<u8> {
    if id[0].is_ascii_digit() && id[1].is_ascii_digit() {
        Some((id[0] - b'0') * 10 + (id[1] - b'0'))
    } else {
        None
    }
}

struct AudioFormat {
    stream: u8,
    channels: u16,
    sample_rate: u32,
    bits_per_sample: u16,
}

pub struct AviDecoder {
    frames: Vec<VideoFrame>,
    width: u32,
    height: u32,
    frame_rate: f32,
    duration: f64,
    audio: Option<VideoAudioTrack>,
    /// Presentation-order read position for [`VideoDecoder::next_frame`].
    cursor: usize,
}

impl AviDecoder {
    /// Decode an AVI (Motion-JPEG video, optional PCM audio) from its bytes.
    pub fn new(bytes: &[u8]) -> Result<Self, VideoError> {
        let (form, body) = riff::parse_riff(bytes)
            .ok_or_else(|| VideoError::Unsupported("not a RIFF file".into()))?;
        if &form != b"AVI " {
            return Err(VideoError::Unsupported("RIFF form is not AVI".into()));
        }

        let mut hdrl: Option<&[u8]> = None;
        let mut movi: Option<&[u8]> = None;
        for chunk in ChunkIter::new(body) {
            if let Some((list_form, list_body)) = chunk.list_contents() {
                match &list_form {
                    b"hdrl" => hdrl = Some(list_body),
                    b"movi" => movi = Some(list_body),
                    _ => {}
                }
            }
        }
        let hdrl = hdrl.ok_or_else(|| VideoError::Decode("AVI missing hdrl".into()))?;
        let movi = movi.ok_or_else(|| VideoError::Decode("AVI missing movi".into()))?;

        // --- Parse hdrl: avih + per-stream strl(strh,strf) -------------------
        let mut micro_per_frame: u32 = 0;
        let mut video_stream: Option<u8> = None;
        let mut frame_duration: f64 = 0.0;
        let mut audio_format: Option<AudioFormat> = None;
        let mut stream_idx: u8 = 0;

        for chunk in ChunkIter::new(hdrl) {
            if &chunk.id == b"avih" {
                micro_per_frame = riff::read_u32_le(chunk.data, 0).unwrap_or(0);
                continue;
            }
            let Some((form, strl)) = chunk.list_contents() else {
                continue;
            };
            if &form == b"strl" {
                let mut fcc_type = [0u8; 4];
                let mut scale: u32 = 0;
                let mut rate: u32 = 0;
                let mut strf: Option<&[u8]> = None;
                for sub in ChunkIter::new(strl) {
                    match &sub.id {
                        b"strh" if sub.data.len() >= 28 => {
                            fcc_type.copy_from_slice(&sub.data[0..4]);
                            scale = riff::read_u32_le(sub.data, 20).unwrap_or(0);
                            rate = riff::read_u32_le(sub.data, 24).unwrap_or(0);
                        }
                        b"strf" => strf = Some(sub.data),
                        _ => {}
                    }
                }
                match &fcc_type {
                    b"vids" => {
                        if video_stream.is_none() {
                            video_stream = Some(stream_idx);
                            if rate > 0 && scale > 0 {
                                frame_duration = f64::from(scale) / f64::from(rate);
                            }
                        }
                    }
                    b"auds" => {
                        if let Some(strf) = strf {
                            let format_tag = riff::read_u16_le(strf, 0).unwrap_or(0);
                            if format_tag == 1 {
                                // WAVE_FORMAT_PCM
                                audio_format = Some(AudioFormat {
                                    stream: stream_idx,
                                    channels: riff::read_u16_le(strf, 2).unwrap_or(1),
                                    sample_rate: riff::read_u32_le(strf, 4).unwrap_or(0),
                                    bits_per_sample: riff::read_u16_le(strf, 14).unwrap_or(16),
                                });
                            }
                        }
                    }
                    _ => {}
                }
                stream_idx = stream_idx.saturating_add(1);
            }
        }

        if frame_duration <= 0.0 {
            frame_duration = if micro_per_frame > 0 {
                f64::from(micro_per_frame) / 1_000_000.0
            } else {
                1.0 / 30.0
            };
        }

        // --- Parse movi: decode video JPEGs, gather PCM ----------------------
        let video_stream = video_stream.unwrap_or(0);
        let mut frames = Vec::new();
        let mut pcm_bytes: Vec<u8> = Vec::new();
        let mut pts = 0.0f64;
        let (mut width, mut height) = (0u32, 0u32);

        for chunk in ChunkIter::new(movi) {
            let Some(stream) = stream_index(&chunk.id) else {
                continue;
            };
            let suffix = &chunk.id[2..4];
            if stream == video_stream && (suffix == b"dc" || suffix == b"db") {
                let image =
                    image::load_from_memory_with_format(chunk.data, image::ImageFormat::Jpeg)
                        .map_err(|e| VideoError::Decode(e.to_string()))?
                        .to_rgba8();
                let (fw, fh) = image.dimensions();
                width = fw;
                height = fh;
                frames.push(VideoFrame {
                    rgba: image.into_raw(),
                    width: fw,
                    height: fh,
                    pts,
                    duration: frame_duration,
                });
                pts += frame_duration;
            } else if let Some(fmt) = &audio_format {
                if stream == fmt.stream && suffix == b"wb" {
                    pcm_bytes.extend_from_slice(chunk.data);
                }
            }
        }

        if frames.is_empty() {
            return Err(VideoError::Empty);
        }

        let audio = audio_format.and_then(|fmt| {
            if pcm_bytes.is_empty() {
                return None;
            }
            let samples = pcm_to_f32(&pcm_bytes, fmt.bits_per_sample)?;
            Some(VideoAudioTrack {
                samples: Arc::from(samples),
                sample_rate: fmt.sample_rate,
                channels: fmt.channels.max(1),
            })
        });

        Ok(Self {
            duration: pts,
            frame_rate: if pts > 0.0 {
                (frames.len() as f64 / pts) as f32
            } else {
                0.0
            },
            frames,
            width,
            height,
            audio,
            cursor: 0,
        })
    }
}

/// Convert raw little-endian PCM bytes to interleaved f32 in `[-1, 1]`.
fn pcm_to_f32(bytes: &[u8], bits_per_sample: u16) -> Option<Vec<f32>> {
    match bits_per_sample {
        16 => Some(
            bytes
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
                .collect(),
        ),
        8 => Some(bytes.iter().map(|&b| (b as f32 - 128.0) / 128.0).collect()),
        _ => None,
    }
}

impl VideoDecoder for AviDecoder {
    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    fn frame_rate(&self) -> f32 {
        self.frame_rate
    }
    fn duration(&self) -> f64 {
        self.duration
    }
    fn frame_count(&self) -> usize {
        self.frames.len()
    }
    fn audio(&self) -> Option<VideoAudioTrack> {
        self.audio.clone()
    }
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        let frame = self.frames.get(self.cursor).cloned();
        if frame.is_some() {
            self.cursor += 1;
        }
        Ok(frame)
    }
    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        self.cursor = super::frame_index_at(&self.frames, time);
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use image::ExtendedColorType;

    fn jpeg_solid(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(w, h, image::Rgb(rgb));
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95)
            .encode(image.as_raw(), w, h, ExtendedColorType::Rgb8)
            .unwrap();
        out
    }

    fn push_chunk(out: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(id);
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        if payload.len() % 2 == 1 {
            out.push(0);
        }
    }

    fn list(form: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(form);
        payload.extend_from_slice(body);
        let mut out = Vec::new();
        push_chunk(&mut out, b"LIST", &payload);
        out
    }

    fn avih(us_per_frame: u32, total_frames: u32, w: u32, h: u32) -> Vec<u8> {
        let mut v = vec![0u8; 56];
        v[0..4].copy_from_slice(&us_per_frame.to_le_bytes());
        v[16..20].copy_from_slice(&total_frames.to_le_bytes());
        v[32..36].copy_from_slice(&w.to_le_bytes());
        v[36..40].copy_from_slice(&h.to_le_bytes());
        v
    }

    fn vids_strl(scale: u32, rate: u32, len: u32) -> Vec<u8> {
        let mut strh = vec![0u8; 56];
        strh[0..4].copy_from_slice(b"vids");
        strh[4..8].copy_from_slice(b"MJPG");
        strh[20..24].copy_from_slice(&scale.to_le_bytes());
        strh[24..28].copy_from_slice(&rate.to_le_bytes());
        strh[32..36].copy_from_slice(&len.to_le_bytes());
        let mut strf = vec![0u8; 40]; // BITMAPINFOHEADER
        strf[16..20].copy_from_slice(b"MJPG"); // biCompression
        let mut body = Vec::new();
        push_chunk(&mut body, b"strh", &strh);
        push_chunk(&mut body, b"strf", &strf);
        list(b"strl", &body)
    }

    fn auds_strl(channels: u16, sample_rate: u32, bits: u16) -> Vec<u8> {
        let mut strh = vec![0u8; 56];
        strh[0..4].copy_from_slice(b"auds");
        strh[20..24].copy_from_slice(&1u32.to_le_bytes());
        strh[24..28].copy_from_slice(&sample_rate.to_le_bytes());
        let mut strf = vec![0u8; 18]; // WAVEFORMATEX
        strf[0..2].copy_from_slice(&1u16.to_le_bytes()); // wFormatTag = PCM
        strf[2..4].copy_from_slice(&channels.to_le_bytes());
        strf[4..8].copy_from_slice(&sample_rate.to_le_bytes());
        strf[14..16].copy_from_slice(&bits.to_le_bytes());
        let mut body = Vec::new();
        push_chunk(&mut body, b"strh", &strh);
        push_chunk(&mut body, b"strf", &strf);
        list(b"strl", &body)
    }

    pub(crate) fn make_mjpeg_avi(
        frames: &[[u8; 3]],
        w: u32,
        h: u32,
        us_per_frame: u32,
        pcm: Option<(&[i16], u32, u16)>,
    ) -> Vec<u8> {
        let mut hdrl_body = Vec::new();
        push_chunk(
            &mut hdrl_body,
            b"avih",
            &avih(us_per_frame, frames.len() as u32, w, h),
        );
        hdrl_body.extend_from_slice(&vids_strl(us_per_frame, 1_000_000, frames.len() as u32));
        if let Some((_, rate, ch)) = pcm {
            hdrl_body.extend_from_slice(&auds_strl(ch, rate, 16));
        }
        let hdrl = list(b"hdrl", &hdrl_body);

        let mut movi_body = Vec::new();
        for rgb in frames {
            push_chunk(&mut movi_body, b"00dc", &jpeg_solid(w, h, *rgb));
        }
        if let Some((samples, _, _)) = pcm {
            let mut pcm_bytes = Vec::new();
            for s in samples {
                pcm_bytes.extend_from_slice(&s.to_le_bytes());
            }
            push_chunk(&mut movi_body, b"01wb", &pcm_bytes);
        }
        let movi = list(b"movi", &movi_body);

        let mut payload = Vec::new();
        payload.extend_from_slice(b"AVI ");
        payload.extend_from_slice(&hdrl);
        payload.extend_from_slice(&movi);

        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }

    #[test]
    fn decodes_frames_with_timing() {
        let avi = make_mjpeg_avi(
            &[[255, 0, 0], [0, 255, 0], [0, 0, 255]],
            8,
            8,
            100_000,
            None,
        );
        let mut d = AviDecoder::new(&avi).expect("decodes");
        assert_eq!(d.dimensions(), (8, 8));
        assert_eq!(d.frame_count(), 3);
        assert!((d.duration() - 0.3).abs() < 1e-6);
        assert!((d.frame_rate() - 10.0).abs() < 0.1);
        assert!(d.audio().is_none());
        let f0 = d.next_frame().unwrap().expect("frame 0");
        assert_eq!(f0.rgba.len(), 8 * 8 * 4);
        // JPEG is lossy; a solid red frame stays close to red.
        assert!(f0.rgba[0] > 200 && f0.rgba[1] < 60 && f0.rgba[2] < 60);
    }

    #[test]
    fn extracts_pcm_audio() {
        let pcm: Vec<i16> = (0..16).map(|i| i * 1000).collect();
        let avi = make_mjpeg_avi(&[[10, 20, 30]], 8, 8, 100_000, Some((&pcm, 8000, 1)));
        let d = AviDecoder::new(&avi).expect("decodes");
        let audio = d.audio().expect("has audio");
        assert_eq!(audio.sample_rate, 8000);
        assert_eq!(audio.channels, 1);
        assert_eq!(audio.samples.len(), 16);
        assert!((audio.samples[1] - 1000.0 / 32768.0).abs() < 1e-4);
    }

    #[test]
    fn rejects_non_avi() {
        assert!(AviDecoder::new(b"not avi").is_err());
        // RIFF but WAVE form, not AVI.
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&4u32.to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        assert!(AviDecoder::new(&wav).is_err());
    }

    #[test]
    fn truncated_does_not_panic() {
        let avi = make_mjpeg_avi(&[[255, 0, 0], [0, 255, 0]], 8, 8, 100_000, None);
        for cut in 0..avi.len() {
            // Must never panic, regardless of where the file is truncated.
            let _ = AviDecoder::new(&avi[..cut]);
        }
    }
}
