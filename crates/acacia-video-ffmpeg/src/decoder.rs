//! The editor and importer's decoder, built on `ffmpeg-next`.
//!
//! Not a playback backend: the runtime plays the canonical profile through
//! `acacia-video`'s own AV1 backend and never reaches this crate. What is left
//! is the work that runs against whatever a person dropped into a project --
//! probe, validate, and the editor's poster frame -- where the question being
//! asked is precisely "what is this, and can it be imported?". That is why it
//! still demuxes every container it can and decodes every codec its build
//! carries.
//!
//! Frames are converted to planar YUV 4:2:0 by libswscale -- the layout every
//! AV1 decoder produces, and the one the presentation path samples; audio is
//! converted to interleaved f32 by libswresample.
//!
//! FFmpeg's safe Rust API opens paths and nothing else, which is what the
//! `source` submodule exists to answer. Neither spooling nor the file it
//! sometimes writes is on the engine's own decode path any more.

use std::collections::VecDeque;
use std::sync::Arc;

use ffmpeg_next as ff;

use acacia_video::{
    ColorMatrix, ColorPrimaries, ColorRange, DecodeInterrupt, DisplayGeometry, FrameColor,
    FramePayload, FrameTimeline, MemorySource, TransferFunction, VideoAudioMetadata,
    VideoAudioTrack, VideoCodec, VideoContainer, VideoDecoder, VideoError, VideoFrame,
    Yuv420Planes,
};
use audio::{decode_all_audio, probe_audio_metadata};

mod audio;
mod geometry;
mod source;

use source::init_ffmpeg;
pub(crate) use source::FfmpegSource;

/// Frame rate assumed when the container reports none (avoids a zero divide).
/// The engine's own fallback, so the two backends do not time an untimed clip
/// differently.
const DEFAULT_FRAME_RATE: f32 = FrameTimeline::FALLBACK_FRAME_RATE;

/// The one pixel format leaving this decoder. Three `R8Unorm`-shaped planes
/// with 2x2 chroma subsampling -- `wgpu::ExternalTextureFormat::Yu12`'s layout,
/// and what an AV1 decoder hands back natively.
const PLANAR_FORMAT: ff::format::Pixel = ff::format::Pixel::YUV420P;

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

/// Lazily streaming FFmpeg decoder. Audio is optional because validation wants
/// the whole track and a poster frame wants none of it.
pub struct FfmpegDecoder {
    ictx: ff::format::context::Input,
    video_index: usize,
    video_decoder: ff::decoder::Video,
    scaler: SendScaler,
    source_format: ff::format::Pixel,
    /// Video stream time base (numerator / denominator) for pts conversion.
    tb_num: i32,
    tb_den: i32,
    frame_rate: f32,
    duration: f64,
    width: u32,
    height: u32,
    codec: String,
    container: String,
    /// The track's rotation and mirror, read once at open because they belong
    /// to the track. Each frame's own aspect ratio is folded in as it decodes.
    stream_geometry: DisplayGeometry,
    frame_count: Option<usize>,
    /// Frames decoded but not yet handed out, in presentation order.
    staging: VecDeque<VideoFrame>,
    /// Most recently decoded frame. It is held until the following PTS is known,
    /// allowing variable-frame-rate clips to expose accurate frame durations.
    pending: Option<VideoFrame>,
    /// Set once the demuxer is exhausted and the decoder has been flushed.
    eof: bool,
    /// The time a seek asked for, until the frame covering it has been reached.
    ///
    /// A container can only be positioned on a keyframe, so a seek lands before
    /// its target as often as on it. The frames in between are decoded and
    /// dropped rather than handed out, which is what makes the trait's "the
    /// next frame covers `time`" true here as well as in the engine's own
    /// backend.
    seek_target: Option<f64>,
    /// The engine's timing contract: track-relative presentation times, the
    /// nominal rate where the container states none, and a sequence that only
    /// ever moves forward.
    timeline: FrameTimeline,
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
            stream_geometry,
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
                geometry::stream_geometry(&stream),
                params,
            )
        };

        let stream_secs = if stream_duration > 0 && tb_den != 0 {
            stream_duration as f64 * tb_num as f64 / tb_den as f64
        } else {
            0.0
        };
        let frame_count = (stream_frames > 0)
            .then(|| usize::try_from(stream_frames).ok())
            .flatten();
        let stated = if container_secs.is_finite() && container_secs > 0.0 {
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
        let timeline = FrameTimeline::new(frame_rate, video_start_seconds);
        let duration = timeline.track_duration(stated);

        // The audio pass runs before the video decoder exists, and that
        // ordering is load-bearing rather than stylistic. Opening a second
        // demuxer while a video decode is live corrupts it: measured on FFmpeg
        // 7.1.5 with libdav1d, an AV1 decoder two packets into an MP4 rejects
        // the next inter frame with "Invalid data found when processing input"
        // once any other input context has been opened and closed, whatever
        // file that context named. The packets themselves stay intact -- sizes
        // and keyframe flags read back correct -- so what the second
        // `avformat_find_stream_info` and its teardown disturb is a live
        // decoder's reference state, not the container.
        //
        // Decoding the audio before the video decoder is *created* is what
        // makes that unreachable rather than merely unlikely. Doing it after,
        // and only before the first packet, leaves the decoder allocated across
        // the second demuxer's lifetime, and whether it survives then depends
        // on codegen: a byte-identical copy of this function's one caller,
        // compiled into another module, decoded the same file correctly while
        // the original failed every time. No second demuxer is opened once this
        // returns, so nothing later in the decode can reach that state.
        //
        // What this does not buy is safety against a *second* decoder: one
        // opening here while another is mid-playback is the same collision from
        // the outside, and the editor can ask for that -- a thumbnail worker and
        // an inspector probe at once. Nothing in the workspace does today, and
        // the fix is a lock or the streaming demuxer that retires this path, not
        // an ordering.
        let decoded_audio = if decode_audio {
            let ictx_audio = ff::format::input(source.file_path())
                .map_err(|e| VideoError::Decode(format!("open input (audio): {e}")))?;
            decode_all_audio(ictx_audio, video_start_seconds, duration)?
        } else {
            None
        };

        // Video decoder + planar scaler (both own their state).
        //
        // Threading is left at libavcodec's own default -- one thread per
        // logical processor -- and that is deliberate rather than overlooked.
        // The engine's decode budget (`acacia_video::decode::budget`) bounds
        // decoders that play on a surface, and this one never does: it probes,
        // validates, and renders posters for the editor. Nothing opens two of
        // these at once, and by the note above nothing may -- a second demuxer
        // opened while one of these decodes corrupts it. So the multiplication
        // the budget exists to stop is unreachable here, and capping a
        // whole-file validation at one thread would cost the editor real time
        // for no bound.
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

        let mut decoder = Self {
            ictx,
            video_index,
            video_decoder,
            scaler: SendScaler(scaler),
            source_format,
            tb_num,
            tb_den,
            frame_rate,
            duration,
            width,
            height,
            codec,
            container,
            stream_geometry,
            frame_count,
            staging: VecDeque::new(),
            pending: None,
            eof: false,
            seek_target: None,
            timeline,
            audio: decoded_audio,
            audio_metadata,
            _source: source,
        };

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

            // Handed over in the container's own origin and units; the
            // timeline is what makes it track-relative, forward-moving, and
            // present at all when the container omits it.
            //
            // The duration is not offered here because libavcodec's is
            // unreliable for the containers this backend exists to read. It is
            // derived below from the following frame's presentation time
            // instead, which is what makes a variable-frame-rate clip expose
            // the durations it was authored with.
            let placed = self.timeline.place(
                decoded
                    .pts()
                    .filter(|_| self.tb_den != 0)
                    .map(|ts| ts as f64 * self.tb_num as f64 / self.tb_den as f64),
                None,
            );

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

            let mut frame = VideoFrame::new(payload, self.width, self.height);
            frame.color = FrameColor {
                matrix: frame_matrix(&decoded, self.width, self.height),
                range: frame_range(&decoded),
                primaries: frame_primaries(decoded.color_primaries()),
                transfer: frame_transfer(decoded.color_transfer_characteristic())?,
            };
            frame.geometry = geometry::frame_geometry(self.stream_geometry, &decoded)?;
            frame.pts = placed.pts;
            frame.duration = placed.duration;
            if let Some(mut previous) = self.pending.replace(frame) {
                let next_pts = self.pending.as_ref().expect("frame was inserted").pts;
                let gap = next_pts - previous.pts;
                if gap.is_finite() && gap > 0.0 {
                    previous.duration = gap;
                }
                self.staging.push_back(previous);
            }
        }
        Ok(())
    }

    /// Hand over the frame held back to time the one before it.
    ///
    /// Its own duration is the nominal one the timeline already gave it: there
    /// is no following frame to measure against, and the last frame of a clip
    /// is exactly where guessing long or short is least visible.
    fn finish_pending(&mut self) {
        if let Some(frame) = self.pending.take() {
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
                if self
                    .seek_target
                    .is_some_and(|target| frame.pts + frame.duration <= target)
                {
                    continue;
                }
                self.seek_target = None;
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

    /// Reposition so the next frame is the one covering `time` seconds.
    ///
    /// The container can only be positioned on a keyframe, so this is half of
    /// the seek: it lands at or before the target and [`Self::next_frame`]
    /// discards forward from there. Doing the decode-forward here instead
    /// would block the caller for the length of a GOP inside a call that
    /// reports no frame.
    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        if !time.is_finite() {
            return Err(VideoError::Decode("seek time must be finite".into()));
        }
        let clamped = time.clamp(0.0, self.duration);
        // The container is asked in its own origin; every time this decoder
        // publishes is stated from the start of the video track.
        let timestamp = self.timeline.container_time(clamped) * 1_000_000.0;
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
        self.seek_target = Some(clamped);
        self.timeline.reset_to(clamped);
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

/// The primaries, merged exactly as far as the engine's own backend merges
/// them and no further.
///
/// FFmpeg can separate BT.470BG from SMPTE 170M and `re_rav1d` cannot, so this
/// deliberately throws that distinction away. Keeping it would put two
/// backends on different answers for one file, and the conformance suite
/// compares them frame by frame -- a disagreement there reads as a decoder bug
/// and would be neither backend's. The engine's colour model is bounded by the
/// decoder that has to be correct on every device.
fn frame_primaries(primaries: ff::util::color::Primaries) -> ColorPrimaries {
    use ff::util::color::Primaries;

    match primaries {
        Primaries::BT470M
        | Primaries::BT470BG
        | Primaries::SMPTE170M
        | Primaries::SMPTE240M
        // Named through the alias rather than the variant: ffmpeg-next spells
        // H.273 value 22 `EBU3213` on a modern FFmpeg and `JEDEC_P22` on an
        // old one, and the alias is what both builds answer to.
        | Primaries::JEDEC_P22 => ColorPrimaries::Bt601,
        Primaries::BT2020 => ColorPrimaries::Bt2020,
        _ => ColorPrimaries::Bt709,
    }
}

/// The transfer curve, refusing high dynamic range for the reason the engine's
/// own backend refuses it: an SDR surface cannot show absolute luminance, and
/// approximating it produces a flat grey picture rather than a slightly wrong
/// one. The editor refuses it at the same boundary, so an HDR source is named
/// at import rather than discovered on a player.
fn frame_transfer(
    curve: ff::util::color::TransferCharacteristic,
) -> Result<TransferFunction, VideoError> {
    use ff::util::color::TransferCharacteristic as Curve;

    match curve {
        Curve::SMPTE2084 | Curve::ARIB_STD_B67 => Err(VideoError::Unsupported(format!(
            "high dynamic range video is not supported: this source signals the {} transfer \
             function, which carries absolute luminance an SDR surface cannot show",
            match curve {
                Curve::SMPTE2084 => "SMPTE ST 2084 (PQ)",
                _ => "ARIB STD-B67 (HLG)",
            }
        ))),
        Curve::GAMMA22 => Ok(TransferFunction::Gamma22),
        Curve::GAMMA28 => Ok(TransferFunction::Gamma28),
        Curve::Linear => Ok(TransferFunction::Linear),
        _ => Ok(TransferFunction::Srgb),
    }
}

#[cfg(test)]
#[path = "tests/decoder/mod.rs"]
mod tests;
