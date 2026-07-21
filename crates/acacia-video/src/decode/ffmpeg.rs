//! Unified native decode backend built on `ffmpeg-next` (feature `codec-ffmpeg`).
//!
//! One backend demuxes a compressed container (WebM/MP4) and decodes its AV1 or
//! H.264 video plus Opus/AAC audio into the eager [`VideoDecoder`] model: every
//! video frame is scaled to packed RGBA8 by libswscale and the audio is
//! resampled to interleaved f32 PCM by libswresample, all up front. This links
//! FFmpeg's C libraries, so it is off by default; a plain build never sees it.
//!
//! Bytes are handed to FFmpeg through a transient temp file (in-memory AVIO
//! streaming is deferred to a later wave). The temp file is a decode buffer, not
//! an authored asset, and is deleted by a RAII guard on every exit path.

use std::path::{Path, PathBuf};

use ffmpeg_next as ff;

use super::{VideoAudioTrack, VideoCodec, VideoDecoder, VideoError, VideoFrame};

/// Frame rate assumed when the container reports none (avoids a zero divide).
const DEFAULT_FRAME_RATE: f32 = 30.0;

/// A fully-decoded clip: packed RGBA frames plus an optional interleaved-f32
/// audio track, demuxed and decoded from a compressed container via FFmpeg.
pub struct FfmpegDecoder {
    frames: Vec<VideoFrame>,
    audio: Option<VideoAudioTrack>,
    width: u32,
    height: u32,
    frame_rate: f32,
    duration: f64,
    codec: VideoCodec,
}

/// Deletes its path on drop, so the transient decode file is removed on any
/// early return, error, or panic inside [`FfmpegDecoder::from_bytes`].
struct TempFileGuard {
    path: PathBuf,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Owned audio decode state, built before the packet loop so it never borrows
/// the input context. `samples` accumulates interleaved f32 PCM.
struct AudioState {
    index: usize,
    decoder: ff::decoder::Audio,
    resampler: ff::software::resampling::context::Context,
    sample_rate: u32,
    channels: u16,
    samples: Vec<f32>,
}

impl FfmpegDecoder {
    /// Decode a compressed container from memory. The bytes are written to a
    /// unique temp file (cleaned up by [`TempFileGuard`]) and decoded from there.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, VideoError> {
        let path = std::env::temp_dir().join(format!("acacia-vid-{}.bin", uuid::Uuid::new_v4()));
        // Install the cleanup guard before writing so the file is removed even
        // if the write or decode fails.
        let _guard = TempFileGuard { path: path.clone() };
        std::fs::write(&path, bytes)
            .map_err(|e| VideoError::Decode(format!("temp file write: {e}")))?;
        Self::decode_path(&path)
    }

    /// Demux + decode the container at `path` into an eager clip.
    fn decode_path(path: &Path) -> Result<Self, VideoError> {
        ff::init().map_err(|e| VideoError::Decode(format!("ffmpeg init: {e}")))?;
        let mut ictx =
            ff::format::input(&path).map_err(|e| VideoError::Decode(format!("open input: {e}")))?;
        let container_secs = ictx.duration() as f64 / 1_000_000.0;

        // Video metadata + codec parameters. `parameters()` returns owned data,
        // so nothing here keeps borrowing `ictx` past the block.
        let (vindex, codec, tb_num, tb_den, frame_rate, vparams) = {
            let stream = ictx
                .streams()
                .best(ff::media::Type::Video)
                .ok_or_else(|| VideoError::Unsupported("no video stream".into()))?;
            let params = stream.parameters();
            let codec = match params.id() {
                ff::codec::Id::AV1 => VideoCodec::Av1,
                ff::codec::Id::H264 => VideoCodec::H264,
                other => return Err(VideoError::Unsupported(format!("video codec {other:?}"))),
            };
            let tb = stream.time_base();
            let afr = stream.avg_frame_rate();
            let frame_rate = if afr.denominator() == 0 {
                DEFAULT_FRAME_RATE
            } else {
                let r = afr.numerator() as f32 / afr.denominator() as f32;
                if r == 0.0 {
                    DEFAULT_FRAME_RATE
                } else {
                    r
                }
            };
            (
                stream.index(),
                codec,
                tb.numerator(),
                tb.denominator(),
                frame_rate,
                params,
            )
        };

        // Video decoder + RGBA scaler (both own their state).
        let mut vdec = ff::codec::context::Context::from_parameters(vparams)
            .map_err(|e| VideoError::Decode(format!("video codec context: {e}")))?
            .decoder()
            .video()
            .map_err(|e| VideoError::Decode(format!("video decoder: {e}")))?;
        let width = vdec.width();
        let height = vdec.height();
        let mut scaler = ff::software::scaling::context::Context::get(
            vdec.format(),
            width,
            height,
            ff::format::Pixel::RGBA,
            width,
            height,
            ff::software::scaling::flag::Flags::BILINEAR,
        )
        .map_err(|e| VideoError::Decode(format!("rgba scaler: {e}")))?;

        // Optional audio decoder + planar->packed f32 resampler.
        let mut audio_state = build_audio_state(&ictx)?;

        // Single demux pass: dispatch each packet by stream index, draining the
        // decoder after every packet.
        let frame_dt = 1.0 / frame_rate as f64;
        let mut frames: Vec<VideoFrame> = Vec::new();
        for (stream, packet) in ictx.packets() {
            if stream.index() == vindex {
                vdec.send_packet(&packet)
                    .map_err(|e| VideoError::Decode(format!("video send_packet: {e}")))?;
                drain_video(
                    &mut vdec,
                    &mut scaler,
                    width,
                    height,
                    tb_num,
                    tb_den,
                    frame_dt,
                    &mut frames,
                )?;
            } else if let Some(audio) = audio_state.as_mut() {
                if stream.index() == audio.index {
                    audio
                        .decoder
                        .send_packet(&packet)
                        .map_err(|e| VideoError::Decode(format!("audio send_packet: {e}")))?;
                    drain_audio(audio)?;
                }
            }
        }

        // Flush the decoders and drain the tail frames the container held back.
        vdec.send_eof()
            .map_err(|e| VideoError::Decode(format!("video send_eof: {e}")))?;
        drain_video(
            &mut vdec,
            &mut scaler,
            width,
            height,
            tb_num,
            tb_den,
            frame_dt,
            &mut frames,
        )?;
        if let Some(audio) = audio_state.as_mut() {
            audio
                .decoder
                .send_eof()
                .map_err(|e| VideoError::Decode(format!("audio send_eof: {e}")))?;
            drain_audio(audio)?;
        }

        if frames.is_empty() {
            return Err(VideoError::Empty);
        }

        let duration = if container_secs > 0.0 {
            container_secs
        } else {
            frames.len() as f64 / frame_rate as f64
        };

        let audio = audio_state.and_then(|a| {
            if a.samples.is_empty() {
                None
            } else {
                Some(VideoAudioTrack {
                    samples: a.samples.into(),
                    sample_rate: a.sample_rate,
                    channels: a.channels,
                })
            }
        });

        Ok(Self {
            frames,
            audio,
            width,
            height,
            frame_rate,
            duration,
            codec,
        })
    }

    /// The codec label the container's video stream decoded as.
    pub fn codec(&self) -> VideoCodec {
        self.codec
    }
}

/// Build the audio decode state from the best audio stream, if any. Everything
/// returned owns its state, so the caller can then mutably borrow `ictx` for the
/// packet loop.
fn build_audio_state(ictx: &ff::format::context::Input) -> Result<Option<AudioState>, VideoError> {
    let Some(stream) = ictx.streams().best(ff::media::Type::Audio) else {
        return Ok(None);
    };
    let index = stream.index();
    let params = stream.parameters();
    let decoder = ff::codec::context::Context::from_parameters(params)
        .map_err(|e| VideoError::Decode(format!("audio codec context: {e}")))?
        .decoder()
        .audio()
        .map_err(|e| VideoError::Decode(format!("audio decoder: {e}")))?;

    let sample_rate = decoder.rate();
    let channels = decoder.channels();
    let layout = decoder.channel_layout();
    // Target: interleaved f32 at the source rate/layout (Opus and AAC decode to
    // planar f32, so a planar->packed resample is required regardless).
    let resampler = ff::software::resampling::context::Context::get(
        decoder.format(),
        layout,
        sample_rate,
        ff::format::Sample::F32(ff::format::sample::Type::Packed),
        layout,
        sample_rate,
    )
    .map_err(|e| VideoError::Decode(format!("audio resampler: {e}")))?;

    Ok(Some(AudioState {
        index,
        decoder,
        resampler,
        sample_rate,
        channels,
        samples: Vec::new(),
    }))
}

/// Drain every currently-decodable video frame, scaling each to packed RGBA and
/// pushing it onto `frames`. `receive_frame` returning `Err` means the decoder
/// needs more input (EAGAIN) or hit EOF: either way, stop draining.
#[allow(clippy::too_many_arguments)]
fn drain_video(
    decoder: &mut ff::decoder::Video,
    scaler: &mut ff::software::scaling::context::Context,
    width: u32,
    height: u32,
    tb_num: i32,
    tb_den: i32,
    frame_dt: f64,
    frames: &mut Vec<VideoFrame>,
) -> Result<(), VideoError> {
    let mut decoded = ff::frame::Video::empty();
    while decoder.receive_frame(&mut decoded).is_ok() {
        // Presentation timestamp from the pre-scale frame; fall back to a
        // synthesized index-based stamp when the container omits one.
        let pts = match decoded.pts() {
            Some(ts) if tb_den != 0 => ts as f64 * tb_num as f64 / tb_den as f64,
            _ => frames.len() as f64 * frame_dt,
        };

        let mut rgba_frame = ff::frame::Video::empty();
        scaler
            .run(&decoded, &mut rgba_frame)
            .map_err(|e| VideoError::Decode(format!("rgba scale: {e}")))?;

        // libswscale rows carry padding: `stride(0)` may exceed `width * 4`.
        // Copy the meaningful `width * 4` bytes of each row to pack tightly.
        let stride = rgba_frame.stride(0);
        let src = rgba_frame.data(0);
        let row_bytes = width as usize * 4;
        let mut rgba = Vec::with_capacity(row_bytes * height as usize);
        for row in 0..height as usize {
            let start = row * stride;
            rgba.extend_from_slice(&src[start..start + row_bytes]);
        }

        frames.push(VideoFrame {
            rgba,
            width,
            height,
            pts,
            duration: frame_dt,
        });
    }
    Ok(())
}

/// Drain every currently-decodable audio frame, resampling each to interleaved
/// f32 and appending it to the accumulator.
fn drain_audio(audio: &mut AudioState) -> Result<(), VideoError> {
    let mut decoded = ff::frame::Audio::empty();
    while audio.decoder.receive_frame(&mut decoded).is_ok() {
        let mut out = ff::frame::Audio::empty();
        audio
            .resampler
            .run(&decoded, &mut out)
            .map_err(|e| VideoError::Decode(format!("audio resample: {e}")))?;
        // Packed output: plane 0 is the interleaved slice (samples * channels).
        audio.samples.extend_from_slice(out.plane::<f32>(0));
    }
    Ok(())
}

impl VideoDecoder for FfmpegDecoder {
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

    fn frame(&self, index: usize) -> Option<&VideoFrame> {
        self.frames.get(index)
    }

    fn audio(&self) -> Option<VideoAudioTrack> {
        self.audio.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEBM: &[u8] = include_bytes!("fixtures/tiny_av1_opus.webm");
    const MP4: &[u8] = include_bytes!("fixtures/tiny_av1_aac.mp4");

    #[test]
    fn decodes_av1_opus_webm() {
        let decoder = FfmpegDecoder::from_bytes(WEBM).expect("webm decodes");
        assert_eq!(decoder.dimensions(), (64, 64));
        assert_eq!(decoder.frame_count(), 6);
        assert_eq!(decoder.codec(), VideoCodec::Av1);

        let f0 = decoder.frame(0).expect("frame 0");
        assert_eq!(f0.rgba.len(), 64 * 64 * 4);
        assert_eq!(f0.rgba[3], 255, "opaque alpha");

        let audio = decoder.audio().expect("webm carries Opus audio");
        assert_eq!(audio.sample_rate, 48_000);
        assert!(audio.channels >= 1);
        assert!(!audio.samples.is_empty());
    }

    #[test]
    fn decodes_av1_aac_mp4() {
        let decoder = FfmpegDecoder::from_bytes(MP4).expect("mp4 decodes");
        assert_eq!(decoder.dimensions(), (64, 64));
        assert_eq!(decoder.frame_count(), 6);
        assert_eq!(decoder.codec(), VideoCodec::Av1);

        let f0 = decoder.frame(0).expect("frame 0");
        assert_eq!(f0.rgba.len(), 64 * 64 * 4);
        assert_eq!(f0.rgba[3], 255, "opaque alpha");

        let audio = decoder.audio().expect("mp4 carries AAC audio");
        assert_eq!(audio.sample_rate, 48_000);
        assert!(audio.channels >= 1);
        assert!(!audio.samples.is_empty());
    }

    #[test]
    fn rejects_garbage() {
        assert!(FfmpegDecoder::from_bytes(b"not a video at all").is_err());
    }
}
