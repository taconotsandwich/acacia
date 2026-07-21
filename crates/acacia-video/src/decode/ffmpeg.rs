//! Unified native decode backend built on `ffmpeg-next` (feature `codec-ffmpeg`).
//!
//! One backend demuxes a compressed container (WebM/MP4) and *streams* its AV1
//! or H.264 video: the container stays open and each [`FfmpegDecoder::next_frame`]
//! pulls the next packet, decodes it, and scales it to packed RGBA8 via
//! libswscale on demand, so a clip need not materialize every frame at once.
//! The accompanying Opus/AAC audio is still decoded eagerly up front (it is tiny
//! and the mixer wants the whole PCM track), resampled to interleaved f32 by
//! libswresample. This links FFmpeg's C libraries, so it is off by default; a
//! plain build never sees it.
//!
//! Bytes are handed to FFmpeg through a temp file (in-memory AVIO streaming is
//! deferred to a later wave). The temp file is a decode buffer, not an authored
//! asset; a RAII guard held *inside* the decoder deletes it once the decoder
//! (and the container it keeps open) drops.

use std::collections::VecDeque;
use std::path::PathBuf;

use ffmpeg_next as ff;

use super::{VideoAudioTrack, VideoCodec, VideoDecoder, VideoError, VideoFrame};

/// Frame rate assumed when the container reports none (avoids a zero divide).
const DEFAULT_FRAME_RATE: f32 = 30.0;

/// `Send` wrapper around libswscale's scaling context.
///
/// `ffmpeg-next` marks its `Input`, codec `Context`, and resampling `Context` as
/// `Send` but omits the scaling `Context` (an oversight). The wrapped
/// `SwsContext` is a plain heap object touched only through `&mut self`, so
/// transferring ownership across threads is sound; the [`VideoDecoder: Send`]
/// bound requires it.
struct SendScaler(ff::software::scaling::context::Context);

// SAFETY: the scaler is accessed exclusively through `&mut` and never shared,
// mirroring the crate's own `Send` impls for the sibling FFmpeg contexts.
unsafe impl Send for SendScaler {}

/// Deletes its path on drop, removing the transient decode file once the decoder
/// (which keeps the container open on that path) is dropped.
struct TempFileGuard {
    path: PathBuf,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A lazily-streaming clip decoder: the container stays open and video frames are
/// pulled/scaled on demand, while the audio track is decoded in full up front.
pub struct FfmpegDecoder {
    /// Input B: the container, kept open and positioned for lazy video pulls.
    ictx: ff::format::context::Input,
    video_index: usize,
    video_decoder: ff::decoder::Video,
    scaler: SendScaler,
    /// Video stream time base (numerator / denominator) for pts conversion.
    tb_num: i32,
    tb_den: i32,
    frame_rate: f32,
    duration: f64,
    width: u32,
    height: u32,
    codec: VideoCodec,
    frame_count: usize,
    /// Frames decoded but not yet handed out, in presentation order.
    staging: VecDeque<VideoFrame>,
    /// Set once the demuxer is exhausted and the decoder has been flushed.
    eof: bool,
    /// Count of frames pushed to `staging`, used only for the pts fallback when
    /// a decoded frame carries no presentation timestamp.
    produced: usize,
    /// The full audio track, decoded eagerly up front.
    audio: Option<VideoAudioTrack>,
    /// Deletes the temp file when the decoder (and its open container) drops.
    _temp: TempFileGuard,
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
    /// unique temp file (cleaned up by [`TempFileGuard`]); the audio is decoded
    /// eagerly from one input context, then a second context is kept open for
    /// on-demand video pulls.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, VideoError> {
        ff::init().map_err(|e| VideoError::Decode(format!("ffmpeg init: {e}")))?;

        let path = std::env::temp_dir().join(format!("acacia-vid-{}.bin", uuid::Uuid::new_v4()));
        // Install the cleanup guard before writing so the file is removed even
        // if the write or decode fails; the guard then lives in the returned
        // decoder, keeping the file alive as long as the container is open.
        let temp = TempFileGuard { path: path.clone() };
        std::fs::write(&path, bytes)
            .map_err(|e| VideoError::Decode(format!("temp file write: {e}")))?;

        // Input A: decode the whole audio track eagerly, then drop the context.
        // Draining audio advances A to EOF, so video streams from a fresh B.
        let audio = {
            let ictx_audio = ff::format::input(&path)
                .map_err(|e| VideoError::Decode(format!("open input (audio): {e}")))?;
            decode_all_audio(ictx_audio)?
        };

        // Input B: kept open, positioned at the start, for on-demand video pulls.
        let ictx = ff::format::input(&path)
            .map_err(|e| VideoError::Decode(format!("open input (video): {e}")))?;
        let container_secs = ictx.duration() as f64 / 1_000_000.0;

        // Video metadata + codec parameters. `parameters()` returns owned data,
        // so nothing here keeps borrowing `ictx` past the block.
        let (video_index, codec, tb_num, tb_den, frame_rate, stream_frames, vparams) = {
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
                stream.frames(),
                params,
            )
        };

        // Video decoder + RGBA scaler (both own their state).
        let video_decoder = ff::codec::context::Context::from_parameters(vparams)
            .map_err(|e| VideoError::Decode(format!("video codec context: {e}")))?
            .decoder()
            .video()
            .map_err(|e| VideoError::Decode(format!("video decoder: {e}")))?;
        let width = video_decoder.width();
        let height = video_decoder.height();
        let scaler = ff::software::scaling::context::Context::get(
            video_decoder.format(),
            width,
            height,
            ff::format::Pixel::RGBA,
            width,
            height,
            ff::software::scaling::flag::Flags::BILINEAR,
        )
        .map_err(|e| VideoError::Decode(format!("rgba scaler: {e}")))?;

        let duration = if container_secs > 0.0 {
            container_secs
        } else {
            stream_frames.max(0) as f64 / frame_rate as f64
        };
        let frame_count = if stream_frames > 0 {
            stream_frames as usize
        } else {
            (duration * frame_rate as f64).round() as usize
        };

        Ok(Self {
            ictx,
            video_index,
            video_decoder,
            scaler: SendScaler(scaler),
            tb_num,
            tb_den,
            frame_rate,
            duration,
            width,
            height,
            codec,
            frame_count,
            staging: VecDeque::new(),
            eof: false,
            produced: 0,
            audio,
            _temp: temp,
        })
    }

    /// The codec label the container's video stream decoded as.
    pub fn codec(&self) -> VideoCodec {
        self.codec
    }

    /// Drain every currently-decodable video frame, scaling each to packed RGBA
    /// and pushing it onto the staging queue. `receive_frame` returning `Err`
    /// means the decoder needs more input (EAGAIN) or hit EOF: stop draining.
    fn drain_into_staging(&mut self) -> Result<(), VideoError> {
        let mut decoded = ff::frame::Video::empty();
        while self.video_decoder.receive_frame(&mut decoded).is_ok() {
            // Presentation timestamp from the decoded frame; fall back to a
            // synthesized index-based stamp when the container omits one.
            let pts = match decoded.pts() {
                Some(ts) if self.tb_den != 0 => ts as f64 * self.tb_num as f64 / self.tb_den as f64,
                _ => self.produced as f64 / self.frame_rate as f64,
            };

            let mut rgba_frame = ff::frame::Video::empty();
            self.scaler
                .0
                .run(&decoded, &mut rgba_frame)
                .map_err(|e| VideoError::Decode(format!("rgba scale: {e}")))?;

            // libswscale rows carry padding: `stride(0)` may exceed `width * 4`.
            // Copy the meaningful `width * 4` bytes of each row to pack tightly.
            let stride = rgba_frame.stride(0);
            let src = rgba_frame.data(0);
            let row_bytes = self.width as usize * 4;
            let mut rgba = Vec::with_capacity(row_bytes * self.height as usize);
            for row in 0..self.height as usize {
                let start = row * stride;
                rgba.extend_from_slice(&src[start..start + row_bytes]);
            }

            self.staging.push_back(VideoFrame {
                rgba,
                width: self.width,
                height: self.height,
                pts,
                duration: 1.0 / self.frame_rate as f64,
            });
            self.produced += 1;
        }
        Ok(())
    }
}

/// Decode the entire audio track from `ictx` (Input A), consuming the context.
/// Returns `None` when the container carries no audio or produced no samples.
fn decode_all_audio(
    mut ictx: ff::format::context::Input,
) -> Result<Option<VideoAudioTrack>, VideoError> {
    let Some(mut audio) = build_audio_state(&ictx)? else {
        return Ok(None);
    };
    for (stream, packet) in ictx.packets() {
        if stream.index() == audio.index {
            audio
                .decoder
                .send_packet(&packet)
                .map_err(|e| VideoError::Decode(format!("audio send_packet: {e}")))?;
            drain_audio(&mut audio)?;
        }
    }
    audio
        .decoder
        .send_eof()
        .map_err(|e| VideoError::Decode(format!("audio send_eof: {e}")))?;
    drain_audio(&mut audio)?;

    if audio.samples.is_empty() {
        Ok(None)
    } else {
        Ok(Some(VideoAudioTrack {
            samples: audio.samples.into(),
            sample_rate: audio.sample_rate,
            channels: audio.channels,
        }))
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
        self.frame_count
    }

    fn audio(&self) -> Option<VideoAudioTrack> {
        self.audio.clone()
    }

    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        loop {
            if let Some(frame) = self.staging.pop_front() {
                return Ok(Some(frame));
            }
            if self.eof {
                return Ok(None);
            }

            // Read one packet. The demuxer's read cursor lives in the
            // AVFormatContext, so a fresh iterator each call still advances
            // through the stream; only the owned video packet (if any) escapes
            // the block, so the borrowing `Stream` is dropped before we touch
            // the decoder.
            let (video_packet, reached_eof) = {
                let vindex = self.video_index;
                let mut packets = self.ictx.packets();
                match packets.next() {
                    Some((stream, packet)) => {
                        if stream.index() == vindex {
                            (Some(packet), false)
                        } else {
                            (None, false)
                        }
                    }
                    None => (None, true),
                }
            };

            if let Some(packet) = video_packet {
                self.video_decoder
                    .send_packet(&packet)
                    .map_err(|e| VideoError::Decode(format!("video send_packet: {e}")))?;
                self.drain_into_staging()?;
            } else if reached_eof {
                self.video_decoder
                    .send_eof()
                    .map_err(|e| VideoError::Decode(format!("video send_eof: {e}")))?;
                self.eof = true;
                self.drain_into_staging()?;
            }
        }
    }

    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        let clamped = time.clamp(0.0, self.duration);
        let ts_micros = (clamped * 1_000_000.0) as i64;
        // `avformat_seek_file(-1, i64::MIN, ts, ts, 0)`: the nearest keyframe at
        // or before `ts` (in AV_TIME_BASE microseconds). `RangeToInclusive` is
        // not one of the crate's `Range` impls, so the exclusive `..ts` form is
        // used with `ts` supplied separately.
        self.ictx
            .seek(ts_micros, ..ts_micros)
            .map_err(|e| VideoError::Decode(format!("seek: {e}")))?;
        self.video_decoder.flush();
        self.staging.clear();
        self.eof = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEBM: &[u8] = include_bytes!("fixtures/tiny_av1_opus.webm");
    const MP4: &[u8] = include_bytes!("fixtures/tiny_av1_aac.mp4");

    #[test]
    fn decodes_av1_opus_webm() {
        let mut decoder = FfmpegDecoder::from_bytes(WEBM).expect("webm decodes");
        assert_eq!(decoder.dimensions(), (64, 64));
        assert_eq!(decoder.codec(), VideoCodec::Av1);

        let audio = decoder.audio().expect("webm carries Opus audio");
        assert_eq!(audio.sample_rate, 48_000);
        assert!(audio.channels >= 1);
        assert!(!audio.samples.is_empty());

        let frames = decoder.collect_frames().expect("frames drain");
        assert_eq!(frames.len(), 6);
        assert_eq!(frames[0].rgba.len(), 64 * 64 * 4);
        assert_eq!(frames[0].rgba[3], 255, "opaque alpha");
    }

    #[test]
    fn decodes_av1_aac_mp4() {
        let mut decoder = FfmpegDecoder::from_bytes(MP4).expect("mp4 decodes");
        assert_eq!(decoder.dimensions(), (64, 64));
        assert_eq!(decoder.codec(), VideoCodec::Av1);

        let audio = decoder.audio().expect("mp4 carries AAC audio");
        assert_eq!(audio.sample_rate, 48_000);
        assert!(audio.channels >= 1);
        assert!(!audio.samples.is_empty());

        let frames = decoder.collect_frames().expect("frames drain");
        assert_eq!(frames.len(), 6);
        assert_eq!(frames[0].rgba.len(), 64 * 64 * 4);
        assert_eq!(frames[0].rgba[3], 255, "opaque alpha");
    }

    #[test]
    fn streams_all_frames() {
        let mut decoder = FfmpegDecoder::from_bytes(WEBM).expect("webm decodes");
        let mut count = 0usize;
        let mut first_len = 0usize;
        while let Some(frame) = decoder.next_frame().expect("pull frame") {
            if count == 0 {
                first_len = frame.rgba.len();
            }
            count += 1;
        }
        assert_eq!(count, 6);
        assert_eq!(first_len, 64 * 64 * 4);
    }

    #[test]
    fn seek_repositions() {
        let mut decoder = FfmpegDecoder::from_bytes(WEBM).expect("webm decodes");
        decoder.seek(0.0).expect("seek to start");
        let first = decoder.next_frame().expect("pull").expect("frame at start");
        assert!(first.pts < 0.05, "first frame near t=0, got {}", first.pts);

        // `collect_frames` rewinds to the start, so it still drains all frames.
        let frames = decoder.collect_frames().expect("drain from start");
        assert_eq!(frames.len(), 6);
    }

    #[test]
    fn collect_frames_drains() {
        let mut decoder = FfmpegDecoder::from_bytes(MP4).expect("mp4 decodes");
        assert_eq!(decoder.collect_frames().expect("drain").len(), 6);
    }

    #[test]
    fn rejects_garbage() {
        assert!(FfmpegDecoder::from_bytes(b"not a video at all").is_err());
    }
}
