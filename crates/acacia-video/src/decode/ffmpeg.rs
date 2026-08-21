//! Sole video decode backend, built on `ffmpeg-next`.
//!
//! FFmpeg demuxes every supported container, decodes audio once per clip, and
//! streams video per presented surface. Frames are converted to packed RGBA8 by
//! libswscale; audio is converted to interleaved f32 by libswresample.
//!
//! Asset loaders provide bytes, while FFmpeg's safe Rust API opens paths. One
//! shared temporary file therefore backs each loaded clip. Every surface opens
//! that same file, and the final clip/decoder owner removes it automatically.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use ffmpeg_next as ff;

use super::{VideoAudioMetadata, VideoAudioTrack, VideoError, VideoFrame};
use audio::{decode_all_audio, probe_audio_metadata};

mod audio;

/// Frame rate assumed when the container reports none (avoids a zero divide).
const DEFAULT_FRAME_RATE: f32 = 30.0;

static FFMPEG_INIT: OnceLock<Result<(), String>> = OnceLock::new();

/// `Send` wrapper around libswscale's scaling context.
///
/// `ffmpeg-next` marks its `Input`, codec `Context`, and resampling `Context` as
/// `Send` but omits the scaling `Context` (an oversight). The wrapped
/// `SwsContext` is a plain heap object touched only through `&mut self`, so
/// transferring ownership across threads is sound; [`FfmpegDecoder`] owns it.
struct SendScaler(ff::software::scaling::context::Context);

// SAFETY: the scaler is accessed exclusively through `&mut` and never shared,
// mirroring the crate's own `Send` impls for the sibling FFmpeg contexts.
unsafe impl Send for SendScaler {}

/// Shared compressed source backing one loaded clip and all of its decoders.
#[derive(Debug)]
pub(crate) struct FfmpegSource {
    path: PathBuf,
    temporary: bool,
}

impl FfmpegSource {
    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Arc<Self>, VideoError> {
        init_ffmpeg()?;
        let source = Arc::new(Self {
            path: std::env::temp_dir()
                .join(format!("acacia-video-{}.container", uuid::Uuid::new_v4())),
            temporary: true,
        });
        std::fs::write(&source.path, bytes)
            .map_err(|e| VideoError::Decode(format!("temporary video write: {e}")))?;
        Ok(source)
    }

    pub(crate) fn from_path(path: &std::path::Path) -> Result<Arc<Self>, VideoError> {
        init_ffmpeg()?;
        let metadata = std::fs::metadata(path)
            .map_err(|e| VideoError::Decode(format!("video source metadata: {e}")))?;
        if !metadata.is_file() {
            return Err(VideoError::Unsupported(
                "video source is not a regular file".into(),
            ));
        }
        if metadata.len() == 0 {
            return Err(VideoError::Empty);
        }
        Ok(Arc::new(Self {
            path: path.to_path_buf(),
            temporary: false,
        }))
    }

    fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for FfmpegSource {
    fn drop(&mut self) {
        if self.temporary {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Lazily streaming FFmpeg decoder. Audio is optional because [`crate::VideoClip`]
/// decodes and shares it once, while per-surface decoders only need video.
pub struct FfmpegDecoder {
    ictx: ff::format::context::Input,
    video_index: usize,
    video_decoder: ff::decoder::Video,
    scaler: SendScaler,
    source_format: ff::format::Pixel,
    /// Video stream time base (numerator / denominator) for pts conversion.
    tb_num: i32,
    tb_den: i32,
    start_pts: i64,
    frame_rate: f32,
    duration: f64,
    width: u32,
    height: u32,
    codec: String,
    container: String,
    frame_count: Option<usize>,
    /// Frames decoded but not yet handed out, in presentation order.
    staging: VecDeque<VideoFrame>,
    /// Most recently decoded frame. It is held until the following PTS is known,
    /// allowing variable-frame-rate clips to expose accurate frame durations.
    pending: Option<VideoFrame>,
    /// Set once the demuxer is exhausted and the decoder has been flushed.
    eof: bool,
    /// Count of frames pushed to `staging`, used only for the pts fallback when
    /// a decoded frame carries no presentation timestamp.
    produced: usize,
    /// The full audio track, decoded eagerly up front.
    audio: Option<VideoAudioTrack>,
    audio_metadata: Option<VideoAudioMetadata>,
    /// Keeps the shared temporary source alive while the demuxer has it open.
    _source: Arc<FfmpegSource>,
}

impl FfmpegDecoder {
    /// Open a clip from bytes, including its complete decoded audio track.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, VideoError> {
        let source = FfmpegSource::from_bytes(bytes)?;
        Self::from_source(source, true)
    }

    pub(crate) fn from_source(
        source: Arc<FfmpegSource>,
        decode_audio: bool,
    ) -> Result<Self, VideoError> {
        init_ffmpeg()?;

        let ictx = ff::format::input(source.path())
            .map_err(|e| VideoError::Decode(format!("open input (video): {e}")))?;
        let container_secs = ictx.duration() as f64 / 1_000_000.0;
        let container = ictx.format().name().to_string();
        let audio_metadata = probe_audio_metadata(&ictx)?;

        let (
            video_index,
            codec,
            tb_num,
            tb_den,
            start_pts,
            frame_rate,
            stream_frames,
            stream_duration,
            vparams,
        ) = {
            let stream = ictx
                .streams()
                .best(ff::media::Type::Video)
                .ok_or_else(|| VideoError::Unsupported("no video stream".into()))?;
            let params = stream.parameters();
            let codec = params.id().name().to_string();
            let tb = stream.time_base();
            let start_pts = if stream.start_time() == ff::ffi::AV_NOPTS_VALUE {
                0
            } else {
                stream.start_time()
            };
            let afr = stream.avg_frame_rate();
            let frame_rate = if afr.denominator() == 0 {
                DEFAULT_FRAME_RATE
            } else {
                let r = afr.numerator() as f32 / afr.denominator() as f32;
                if !r.is_finite() || r <= 0.0 {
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
                start_pts,
                frame_rate,
                stream.frames(),
                stream.duration(),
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
        if width == 0 || height == 0 {
            return Err(VideoError::Unsupported(
                "video stream has zero dimensions".into(),
            ));
        }
        let source_format = video_decoder.format();
        let scaler = ff::software::scaling::context::Context::get(
            source_format,
            width,
            height,
            ff::format::Pixel::RGBA,
            width,
            height,
            ff::software::scaling::flag::Flags::BILINEAR,
        )
        .map_err(|e| VideoError::Decode(format!("rgba scaler: {e}")))?;

        let stream_secs = if stream_duration > 0 && tb_den != 0 {
            stream_duration as f64 * tb_num as f64 / tb_den as f64
        } else {
            0.0
        };
        let frame_count = (stream_frames > 0)
            .then(|| usize::try_from(stream_frames).ok())
            .flatten();
        let duration = if container_secs.is_finite() && container_secs > 0.0 {
            container_secs
        } else if stream_secs.is_finite() && stream_secs > 0.0 {
            stream_secs
        } else {
            frame_count.map_or(0.0, |count| count as f64 / f64::from(frame_rate))
        };
        let video_start_seconds = if tb_den == 0 {
            0.0
        } else {
            start_pts as f64 * tb_num as f64 / tb_den as f64
        };

        let mut decoder = Self {
            ictx,
            video_index,
            video_decoder,
            scaler: SendScaler(scaler),
            source_format,
            tb_num,
            tb_den,
            start_pts,
            frame_rate,
            duration,
            width,
            height,
            codec,
            container,
            frame_count,
            staging: VecDeque::new(),
            pending: None,
            eof: false,
            produced: 0,
            audio: None,
            audio_metadata,
            _source: source,
        };

        // Probing must prove that the selected video stream can produce a real
        // frame. Put it back so callers still observe the complete stream.
        let first = decoder.next_frame()?.ok_or(VideoError::Empty)?;
        decoder.staging.push_front(first);

        if decode_audio {
            let ictx_audio = ff::format::input(decoder._source.path())
                .map_err(|e| VideoError::Decode(format!("open input (audio): {e}")))?;
            decoder.audio = decode_all_audio(ictx_audio, video_start_seconds, duration)?;
        }

        Ok(decoder)
    }

    /// The codec label the container's video stream decoded as.
    pub fn codec(&self) -> &str {
        &self.codec
    }

    /// FFmpeg demuxer name selected for the source container.
    pub fn container(&self) -> &str {
        &self.container
    }

    /// Drain every currently-decodable video frame, scaling each to packed RGBA
    /// and pushing it onto the staging queue.
    fn drain_into_staging(&mut self) -> Result<(), VideoError> {
        let mut decoded = ff::frame::Video::empty();
        loop {
            match self.video_decoder.receive_frame(&mut decoded) {
                Ok(()) => {}
                Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => break,
                Err(ff::Error::Eof) => break,
                Err(error) => {
                    return Err(VideoError::Decode(format!("video receive_frame: {error}")))
                }
            }
            self.update_scaler_for(&decoded)?;

            // Presentation timestamp from the decoded frame; fall back to a
            // synthesized index-based stamp when the container omits one.
            let pts = match decoded.pts() {
                Some(ts) if self.tb_den != 0 => {
                    (ts - self.start_pts) as f64 * self.tb_num as f64 / self.tb_den as f64
                }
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
            let row_bytes = usize::try_from(self.width)
                .ok()
                .and_then(|width| width.checked_mul(4))
                .ok_or_else(|| VideoError::Decode("video frame row is too large".into()))?;
            let rgba_len = row_bytes
                .checked_mul(self.height as usize)
                .ok_or_else(|| VideoError::Decode("video frame is too large".into()))?;
            let mut rgba = Vec::new();
            rgba.try_reserve_exact(rgba_len)
                .map_err(|_| VideoError::Decode("video frame allocation is too large".into()))?;
            for row in 0..self.height as usize {
                let start = row
                    .checked_mul(stride)
                    .ok_or_else(|| VideoError::Decode("video frame stride overflow".into()))?;
                let end = start
                    .checked_add(row_bytes)
                    .ok_or_else(|| VideoError::Decode("video frame row overflow".into()))?;
                let row = src.get(start..end).ok_or_else(|| {
                    VideoError::Decode("scaled video frame has truncated row data".into())
                })?;
                rgba.extend_from_slice(row);
            }

            let frame = VideoFrame {
                rgba,
                width: self.width,
                height: self.height,
                pts,
                duration: 0.0,
            };
            if let Some(mut previous) = self.pending.replace(frame) {
                let next_pts = self.pending.as_ref().expect("frame was inserted").pts;
                previous.duration =
                    positive_frame_duration(next_pts - previous.pts, self.frame_rate);
                self.staging.push_back(previous);
            }
            self.produced += 1;
        }
        Ok(())
    }

    fn finish_pending(&mut self) {
        if let Some(mut frame) = self.pending.take() {
            frame.duration = positive_frame_duration(frame.duration, self.frame_rate);
            self.staging.push_back(frame);
        }
    }

    /// Pixel dimensions of the decoded video stream.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Nominal frame rate reported by the container.
    pub fn frame_rate(&self) -> f32 {
        self.frame_rate
    }

    /// Clip duration in seconds.
    pub fn duration(&self) -> f64 {
        self.duration
    }

    /// Exact frame count when the container provides one.
    pub fn frame_count(&self) -> Option<usize> {
        self.frame_count
    }

    /// Shared decoded audio track, when present.
    pub fn audio(&self) -> Option<VideoAudioTrack> {
        self.audio.clone()
    }

    /// Audio stream metadata without requiring the PCM payload to be decoded.
    pub fn audio_metadata(&self) -> Option<VideoAudioMetadata> {
        self.audio_metadata.clone()
    }

    fn update_scaler_for(&mut self, decoded: &ff::frame::Video) -> Result<(), VideoError> {
        let width = decoded.width();
        let height = decoded.height();
        let format = decoded.format();
        if width == 0 || height == 0 {
            return Err(VideoError::Decode(
                "decoded video frame has zero dimensions".into(),
            ));
        }
        if width == self.width && height == self.height && format == self.source_format {
            return Ok(());
        }

        self.scaler = SendScaler(
            ff::software::scaling::context::Context::get(
                format,
                width,
                height,
                ff::format::Pixel::RGBA,
                width,
                height,
                ff::software::scaling::flag::Flags::BILINEAR,
            )
            .map_err(|e| VideoError::Decode(format!("rgba scaler reconfigure: {e}")))?,
        );
        self.source_format = format;
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// Decode and return the next frame in presentation order.
    pub fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        loop {
            if let Some(frame) = self.staging.pop_front() {
                return Ok(Some(frame));
            }
            if self.eof {
                return Ok(None);
            }

            let mut packet = ff::Packet::empty();
            match packet.read(&mut self.ictx) {
                Ok(()) if packet.stream() == self.video_index => {
                    self.video_decoder
                        .send_packet(&packet)
                        .map_err(|e| VideoError::Decode(format!("video send_packet: {e}")))?;
                    self.drain_into_staging()?;
                }
                Ok(()) => {}
                Err(ff::Error::Eof) => {
                    self.video_decoder
                        .send_eof()
                        .map_err(|e| VideoError::Decode(format!("video send_eof: {e}")))?;
                    self.drain_into_staging()?;
                    self.finish_pending();
                    self.eof = true;
                }
                Err(error) => return Err(VideoError::Decode(format!("video demux read: {error}"))),
            }
        }
    }

    /// Reposition to the nearest keyframe at or before `time` seconds.
    pub fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        if !time.is_finite() {
            return Err(VideoError::Decode("seek time must be finite".into()));
        }
        let clamped = time.clamp(0.0, self.duration);
        let start_seconds = if self.tb_den == 0 {
            0.0
        } else {
            self.start_pts as f64 * self.tb_num as f64 / self.tb_den as f64
        };
        let timestamp = (start_seconds + clamped) * 1_000_000.0;
        if !timestamp.is_finite() || timestamp < i64::MIN as f64 || timestamp > i64::MAX as f64 {
            return Err(VideoError::Decode("seek timestamp is out of range".into()));
        }
        let ts_micros = timestamp.round() as i64;
        self.ictx
            .seek(ts_micros, ..ts_micros)
            .map_err(|e| VideoError::Decode(format!("seek: {e}")))?;
        self.video_decoder.flush();
        self.staging.clear();
        self.pending = None;
        self.eof = false;
        self.produced = (clamped * f64::from(self.frame_rate)).floor() as usize;
        Ok(())
    }
}

fn init_ffmpeg() -> Result<(), VideoError> {
    FFMPEG_INIT
        .get_or_init(|| {
            ff::init().map_err(|error| format!("ffmpeg init: {error}"))?;
            ff::util::log::set_level(ff::util::log::Level::Error);
            Ok(())
        })
        .clone()
        .map_err(VideoError::Decode)
}

fn positive_frame_duration(duration: f64, frame_rate: f32) -> f64 {
    if duration.is_finite() && duration > 0.0 {
        duration
    } else {
        1.0 / f64::from(frame_rate.max(f32::EPSILON))
    }
}

#[cfg(test)]
#[path = "../tests/decode/ffmpeg/mod.rs"]
mod tests;
