//! The editor and importer's decoder, built on `ffmpeg-next`.
//!
//! No longer a playback backend: the runtime plays the canonical profile
//! through [`super::av1`] and never reaches this module. What is left is the
//! work that runs against whatever a person dropped into a project -- probe,
//! validate, and the editor's poster frame -- where the question being asked
//! is precisely "what is this, and can it be imported?". That is why it still
//! demuxes every container it can and decodes every codec its build carries.
//!
//! Frames are converted to planar YUV 4:2:0 by libswscale -- the layout every
//! AV1 decoder produces, and the one the presentation path samples; audio is
//! converted to interleaved f32 by libswresample.
//!
//! FFmpeg's safe Rust API opens paths and nothing else, so a [`VideoSource`]
//! that is not already a file is spooled to a temporary one that lives as long
//! as the [`FfmpegSource`] handle. A source that *is* a file is opened where it
//! lies. Both cases leave the engine entirely with the crate split.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use ffmpeg_next as ff;

use super::{
    ColorMatrix, ColorRange, DecodeInterrupt, FramePayload, VideoAudioMetadata, VideoAudioTrack,
    VideoDecoder, VideoError, VideoFrame, Yuv420Planes,
};
use crate::format::{VideoCodec, VideoContainer};
use crate::source::{MemorySource, VideoSource};
use audio::{decode_all_audio, probe_audio_metadata};

mod audio;

/// Frame rate assumed when the container reports none (avoids a zero divide).
const DEFAULT_FRAME_RATE: f32 = 30.0;

/// The one pixel format leaving this decoder. Three `R8Unorm`-shaped planes
/// with 2x2 chroma subsampling -- `wgpu::ExternalTextureFormat::Yu12`'s layout,
/// and what an AV1 decoder hands back natively.
const PLANAR_FORMAT: ff::format::Pixel = ff::format::Pixel::YUV420P;

static FFMPEG_INIT: OnceLock<Result<(), String>> = OnceLock::new();

/// `Send` wrapper around libswscale's scaling context.
///
/// `ffmpeg-next` marks its `Input`, codec `Context`, and resampling `Context` as
/// `Send` but omits the scaling `Context` (an oversight). The wrapped
/// `SwsContext` is a plain heap object touched only through `&mut self`, so
/// transferring ownership across threads is sound; [`FfmpegDecoder`] owns it.
struct SendScaler(ff::software::scaling::context::Context);

// SAFETY: the scaler is accessed exclusively through `&mut` and never shared,
// mirroring the crate's own `Send` impls for the sibling FFmpeg contexts. The
// claim is `Send` and deliberately not `Sync`: ownership may move between
// threads, and two threads may never touch one scaler at once. Handing out
// `&SendScaler` across threads, or reaching the inner context through anything
// but `&mut self`, would break it.
unsafe impl Send for SendScaler {}

/// A path FFmpeg can open, for a source that may not have one.
///
/// Shared by one loaded clip and all of its decoders: every surface opens the
/// same path, and the last owner removes the spooled file if there was one.
#[derive(Debug)]
pub(crate) struct FfmpegSource {
    /// Held so the bytes the spooled copy came from outlive this handle, and
    /// so a clip's source is not dropped while a decoder still reads it.
    _source: Arc<dyn VideoSource>,
    path: PathBuf,
    spooled: bool,
}

impl FfmpegSource {
    /// Give `source` a path, copying it to a temporary file only when it has
    /// none of its own.
    pub(crate) fn new(source: Arc<dyn VideoSource>) -> Result<Arc<Self>, VideoError> {
        init_ffmpeg()?;
        if source.size() == 0 {
            return Err(VideoError::Empty);
        }
        if let Some(path) = source.path() {
            let path = path.to_path_buf();
            return Ok(Arc::new(Self {
                _source: source,
                path,
                spooled: false,
            }));
        }
        let path =
            std::env::temp_dir().join(format!("acacia-video-{}.container", uuid::Uuid::new_v4()));
        std::fs::write(&path, read_to_end(source.as_ref())?)
            .map_err(|e| VideoError::Decode(format!("temporary video write: {e}")))?;
        Ok(Arc::new(Self {
            _source: source,
            path,
            spooled: true,
        }))
    }

    /// The path itself, without the trait's "if there is one" wrapper.
    ///
    /// Distinct from `VideoSource::path` on the same type, which has to answer
    /// `Option`. This one always has an answer, which is the whole point of
    /// the type.
    fn file_path(&self) -> &std::path::Path {
        &self.path
    }
}

/// A source in its own right, so a clip can hold the path-bearing form and
/// hand it to the registry like any other source.
///
/// Without this the registry's backend-neutral `Arc<dyn VideoSource>` would
/// force a fresh spool per surface: the backend would see a source with no
/// path and copy the whole container again. Wrapping one of these is free --
/// `FfmpegSource::new` finds the path and opens it where it lies.
impl VideoSource for FfmpegSource {
    fn size(&self) -> u64 {
        self._source.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, VideoError> {
        self._source.read_at(offset, buf)
    }

    fn path(&self) -> Option<&std::path::Path> {
        Some(&self.path)
    }
}

impl Drop for FfmpegSource {
    fn drop(&mut self) {
        if self.spooled {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Read a whole source into memory, refusing to abort the process if it does
/// not fit. Only the spooling path needs this, and only until it goes away.
fn read_to_end(source: &dyn VideoSource) -> Result<Vec<u8>, VideoError> {
    let size = usize::try_from(source.size())
        .map_err(|_| VideoError::Unsupported("video source is larger than memory".into()))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| VideoError::Decode(format!("reserve {size} bytes for video source")))?;
    bytes.resize(size, 0);
    let mut filled = 0;
    while filled < size {
        let count = source.read_at(filled as u64, &mut bytes[filled..])?;
        if count == 0 {
            break;
        }
        filled += count;
    }
    bytes.truncate(filled);
    Ok(bytes)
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
        Self::from_source(FfmpegSource::new(MemorySource::new(bytes))?, true)
    }

    pub(crate) fn from_source(
        source: Arc<FfmpegSource>,
        decode_audio: bool,
    ) -> Result<Self, VideoError> {
        init_ffmpeg()?;

        let ictx = ff::format::input(source.file_path())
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

        // Video decoder + planar scaler (both own their state).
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
            PLANAR_FORMAT,
            width,
            height,
            ff::software::scaling::flag::Flags::BILINEAR,
        )
        .map_err(|e| VideoError::Decode(format!("planar scaler: {e}")))?;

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

        // Audio first, and the ordering is load-bearing rather than stylistic.
        // Opening a second demuxer over the lifetime of a video decode corrupts
        // that decode: measured on FFmpeg 7.1.5 with libdav1d, an AV1 decoder
        // two packets into an MP4 rejects the next inter frame with "Invalid
        // data found when processing input" once any other input context has
        // been opened and closed, whatever file that context named. The packets
        // themselves stay intact -- sizes and keyframe flags read back correct
        // -- so what the second `avformat_find_stream_info` and its teardown
        // disturb is the live decoder's reference state, not the container.
        // Opening a second *decoder* is harmless; only a second demuxer is not.
        // Decoding the whole audio track before the video decoder sees its
        // first packet leaves that decode uninterrupted from start to finish.
        if decode_audio {
            let ictx_audio = ff::format::input(decoder._source.file_path())
                .map_err(|e| VideoError::Decode(format!("open input (audio): {e}")))?;
            decoder.audio = decode_all_audio(ictx_audio, video_start_seconds, duration)?;
        }

        // Probing must prove that the selected video stream can produce a real
        // frame. Put it back so callers still observe the complete stream.
        let first = decoder.next_frame()?.ok_or(VideoError::Empty)?;
        decoder.staging.push_front(first);

        Ok(decoder)
    }

    /// Drain every currently-decodable video frame, scaling each to planar
    /// YUV 4:2:0 and pushing it onto the staging queue.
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

            let mut planar = ff::frame::Video::empty();
            self.scaler
                .0
                .run(&decoded, &mut planar)
                .map_err(|e| VideoError::Decode(format!("planar scale: {e}")))?;

            // Every YUV420P buffer libswscale allocates gives both chroma
            // planes one linesize. Check rather than assume: the alternative is
            // reading the Cr plane at the Cb plane's stride.
            let uv_stride = planar.stride(1);
            if planar.stride(2) != uv_stride {
                return Err(VideoError::Decode(
                    "scaled video frame has mismatched chroma strides".into(),
                ));
            }
            let payload = FramePayload::Yuv420Planar(Yuv420Planes {
                y: copy_plane(&planar, 0)?,
                u: copy_plane(&planar, 1)?,
                v: copy_plane(&planar, 2)?,
                y_stride: planar.stride(0),
                uv_stride,
            });

            let frame = VideoFrame {
                payload,
                width: self.width,
                height: self.height,
                matrix: frame_matrix(&decoded, self.width, self.height),
                range: frame_range(&decoded),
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
                PLANAR_FORMAT,
                width,
                height,
                ff::software::scaling::flag::Flags::BILINEAR,
            )
            .map_err(|e| VideoError::Decode(format!("planar scaler reconfigure: {e}")))?,
        );
        self.source_format = format;
        self.width = width;
        self.height = height;
        Ok(())
    }
}

impl VideoDecoder for FfmpegDecoder {
    /// The codec label the container's video stream decoded as.
    fn codec(&self) -> VideoCodec {
        VideoCodec::from_backend_name(&self.codec)
    }

    /// FFmpeg demuxer name selected for the source container.
    fn container(&self) -> VideoContainer {
        VideoContainer::from_backend_name(&self.container)
    }

    /// Pixel dimensions of the decoded video stream.
    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Nominal frame rate reported by the container.
    fn frame_rate(&self) -> f32 {
        self.frame_rate
    }

    /// Clip duration in seconds.
    fn duration(&self) -> f64 {
        self.duration
    }

    /// Exact frame count when the container provides one.
    fn frame_count(&self) -> Option<usize> {
        self.frame_count
    }

    /// Shared decoded audio track, when present.
    fn audio(&self) -> Option<VideoAudioTrack> {
        self.audio.clone()
    }

    /// Audio stream metadata without requiring the PCM payload to be decoded.
    fn audio_metadata(&self) -> Option<VideoAudioMetadata> {
        self.audio_metadata.clone()
    }

    /// Decode and return the next frame in presentation order.
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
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
    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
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

    /// FFmpeg is not interruptible as this crate wraps it.
    ///
    /// `ffmpeg_next::format::input_with_interrupt` registers the callback with
    /// `Box::into_raw` and never reclaims it, so wiring one up would leak a
    /// closure per decoder open -- trading a bounded teardown for unbounded
    /// growth under exactly the surface churn that motivates the bound. The
    /// callback also only covers demuxer I/O, not decode. This backend is
    /// editor-bound, where teardown is not on a frame budget.
    fn interrupt_handle(&self) -> Option<Arc<dyn DecodeInterrupt>> {
        None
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

/// libswscale allocates each plane with its own aligned stride, so copy the
/// plane verbatim and carry the stride rather than repacking every row.
fn copy_plane(frame: &ff::frame::Video, index: usize) -> Result<Vec<u8>, VideoError> {
    let source = frame.data(index);
    let mut plane = Vec::new();
    plane
        .try_reserve_exact(source.len())
        .map_err(|_| VideoError::Decode("video frame allocation is too large".into()))?;
    plane.extend_from_slice(source);
    Ok(plane)
}

/// An unspecified matrix is the common case in the wild. FFmpeg's own default
/// for that is the resolution split at SD: BT.601 below it, BT.709 at and above.
fn frame_matrix(frame: &ff::frame::Video, width: u32, height: u32) -> ColorMatrix {
    use ff::util::color::Space;

    match frame.color_space() {
        Space::BT470BG | Space::SMPTE170M | Space::SMPTE240M => ColorMatrix::Bt601,
        Space::Unspecified if width < 1280 && height <= 576 => ColorMatrix::Bt601,
        _ => ColorMatrix::Bt709,
    }
}

/// Unspecified means limited: full-range video is the exception and signals
/// itself.
fn frame_range(frame: &ff::frame::Video) -> ColorRange {
    match frame.color_range() {
        ff::util::color::Range::JPEG => ColorRange::Full,
        _ => ColorRange::Limited,
    }
}

#[cfg(test)]
#[path = "../tests/decode/ffmpeg/mod.rs"]
mod tests;
