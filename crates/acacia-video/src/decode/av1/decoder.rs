//! Decoding AV1 with rav1d, driven by the byte-source demuxer.
//!
//! The decoder feeds one coded unit at a time and asks for a picture after each,
//! which is the loop dav1d's own tools use: frame threading means a picture
//! usually becomes available a few packets after the one that produced it, and
//! draining after every packet would serialise the threads it exists to use.
//!
//! Scope is deliberately narrow, and narrower than FFmpeg's: 8-bit 4:2:0 only.
//! Anything else is rejected by name rather than mis-decoded, because the frame
//! payload the engine publishes is three 8-bit planes and converting into it
//! from 10-bit would be a silent quality claim the pipeline cannot honour.

use std::sync::Arc;

use crate::decode::budget::DecodeThreads;
use crate::decode::container::obu::next_obu;
use crate::decode::limits;
use crate::decode::{
    ColorMatrix, ColorPrimaries, ColorRange, DecodeInterrupt, Demuxer, DisplayGeometry, FrameColor,
    FramePayload, FrameTimeline, InterruptFlag, Packet, SeekLanding, TransferFunction,
    VideoAudioMetadata, VideoDecoder, VideoError, VideoFrame, Yuv420Planes,
};
use crate::format::{VideoCodec, VideoContainer};
use crate::source::VideoSource;
use rav1d::include::dav1d::headers;

use super::native::NativeDecoder;

/// Where the decoder is in the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Feeding {
    /// Packets remain.
    Packets,
    /// The source ended; pictures already inside the decoder still have to come
    /// out, which is what distinguishes this from `Finished`.
    Draining,
    Finished,
}

pub(crate) struct Av1Decoder {
    demuxer: Demuxer,
    decoder: NativeDecoder,
    feeding: Feeding,
    /// A coded unit rav1d accepted only partly, re-offered before any new one.
    has_pending: bool,
    packet: Option<Packet>,
    packet_offset: usize,
    width: u32,
    height: u32,
    geometry: DisplayGeometry,
    frame_rate: f32,
    duration: f64,
    /// The engine's timing contract, applied to whatever the container states.
    timeline: FrameTimeline,
    /// Shared landing semantics over rav1d's decode-forward output.
    seek_landing: Option<SeekLanding>,
    audio_metadata: Option<VideoAudioMetadata>,
    /// Shared with the demuxer's reader and with whoever holds the handle.
    interrupt: Arc<InterruptFlag>,
}

impl Av1Decoder {
    pub(crate) fn open(
        source: Arc<dyn VideoSource>,
        threads: DecodeThreads,
    ) -> Result<Self, VideoError> {
        let interrupt = Arc::new(InterruptFlag::default());
        let mut demuxer = Demuxer::open(Arc::clone(&source), Arc::clone(&interrupt))?;
        let track = demuxer.video().clone();

        // rav1d decodes AV1 and nothing else, so a container that names some
        // other codec is rejected here rather than fed in and mis-decoded. An
        // unnamed codec is not a rejection: Symphonia's MP4 reader does not
        // identify AV1, so "unknown" means the demuxer could not tell, and
        // decoding is what finds out.
        if !matches!(track.codec, VideoCodec::Av1 | VideoCodec::Other(_)) {
            return Err(VideoError::Unsupported(format!(
                "rav1d decodes AV1, not {}",
                track.codec
            )));
        }

        // Neither container states a frame count for video, and neither states
        // a video track duration in every case, so timing is assembled from
        // whatever is present: the track, then the container, then the first
        // packet. The first packet is peeked rather than decoded because
        // `frame_rate` and the track's origin both have to answer before
        // playback starts -- the origin especially, since a decoder that
        // seeks before it decodes anything would otherwise take its landing
        // point for the start of the clip.
        let first = demuxer.peek_video_packet()?;
        let frame_duration = first
            .and_then(|packet| packet.duration)
            .filter(|duration| duration.is_finite() && *duration > 0.0);
        let origin = first.and_then(|packet| packet.pts).unwrap_or(0.0);
        let frame_rate = frame_duration.map_or(FrameTimeline::FALLBACK_FRAME_RATE, |duration| {
            (1.0 / duration) as f32
        });
        let timeline = FrameTimeline::new(frame_rate, origin);
        let duration = timeline.track_duration(demuxer.duration().unwrap_or(0.0));
        limits::validate_timing(track.width, track.height, frame_rate, duration)?;

        // Left alone this is zero, which rav1d reads as one thread per logical
        // processor -- and it does that per decoder, so a document with four
        // video elements would run four times the machine's worth of decode
        // threads. Measured on a 27-processor host: one open decoder took the
        // process from 2 threads to 29.
        let decoder = NativeDecoder::open(
            threads.get(),
            limits::MAX_PIXELS_PER_FRAME,
            APPLY_FILM_GRAIN,
        )
        .map_err(|error| decode_error("open AV1 decoder", error))?;

        let audio_metadata = demuxer.audio().map(|track| track.metadata.clone());

        Ok(Self {
            demuxer,
            decoder,
            feeding: Feeding::Packets,
            has_pending: false,
            packet: None,
            packet_offset: 0,
            width: track.width,
            height: track.height,
            geometry: track.geometry,
            frame_rate,
            duration,
            timeline,
            seek_landing: None,
            audio_metadata,
            interrupt,
        })
    }

    /// Hand rav1d more input, reporting whether any remains after this.
    fn feed(&mut self) -> Result<(), VideoError> {
        if self.interrupt.is_set() {
            return Err(VideoError::Interrupted);
        }
        if self.has_pending {
            match self.decoder.retry() {
                Ok(()) => self.has_pending = false,
                // Still not all consumed. The next `get_picture` drains what is
                // blocking it, which is what makes the caller's loop progress.
                Err(error) if error == -libc::EAGAIN => {}
                Err(error) => return Err(decode_error("resend packet", error)),
            }
            return Ok(());
        }

        if self.packet.is_none() {
            self.packet = self.demuxer.next_video_packet()?;
            self.packet_offset = 0;
        }
        let Some(packet) = &self.packet else {
            self.feeding = Feeding::Draining;
            return Ok(());
        };
        // A container packet can contain several hidden frames. Handing all
        // of them to rav1d at once prevents interruption until its next visible
        // picture. Complete OBUs preserve decoder state across calls while
        // giving shutdown a boundary between those frames.
        let remaining = &packet.data[self.packet_offset..];
        let (_, rest) = next_obu(remaining)
            .ok_or_else(|| VideoError::Decode("invalid AV1 OBU boundary".into()))?;
        let end = self.packet_offset + remaining.len() - rest.len();
        // Both travel with the packet rather than being re-derived on the way
        // out: rav1d reorders, so by the time a picture emerges the packet it
        // came from is several packets back and a variable-frame-rate clip's
        // durations would be attached to the wrong frames.
        let timestamp = packet
            .pts
            .map(|pts| (pts * TIMESTAMP_TICKS_PER_SECOND).round() as i64);
        let duration = packet
            .duration
            .map(|duration| (duration * TIMESTAMP_TICKS_PER_SECOND).round() as i64);
        match self
            .decoder
            .send(&packet.data[self.packet_offset..end], timestamp, duration)
        {
            Ok(()) => {}
            Err(error) if error == -libc::EAGAIN => self.has_pending = true,
            Err(error) => return Err(decode_error("send packet", error)),
        }
        self.packet_offset = end;
        if end == packet.data.len() {
            self.packet = None;
        }
        Ok(())
    }

    fn take_picture(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        let picture = match self.decoder.picture() {
            Ok(picture) => picture,
            // rav1d uses `Again` for an empty drain as well as for an ordinary
            // request for more input. Every other error still describes the
            // bitstream; treating it as end-of-stream would make corruption in
            // the last buffered frame look like a clean file.
            Err(error) if error == -libc::EAGAIN => return Ok(None),
            Err(error) => return Err(decode_error("decode frame", error)),
        };

        if picture.0.p.layout != headers::DAV1D_PIXEL_LAYOUT_I420 {
            return Err(VideoError::Unsupported(format!(
                "AV1 chroma layout {:?} is not 4:2:0",
                picture.0.p.layout
            )));
        }
        if picture.0.p.bpc != 8 {
            return Err(VideoError::Unsupported(format!(
                "AV1 bit depth {} is not 8",
                picture.0.p.bpc
            )));
        }

        let width = picture.0.p.w as u32;
        let height = picture.0.p.h as u32;
        // rav1d states a zero duration for a packet that carried none, which
        // is not a claim that the frame is shown for no time.
        let placed = self.timeline.place(
            (picture.0.m.timestamp != i64::MIN)
                .then_some(picture.0.m.timestamp)
                .map(|ticks| ticks as f64 / TIMESTAMP_TICKS_PER_SECOND),
            Some(picture.0.m.duration as f64 / TIMESTAMP_TICKS_PER_SECOND),
        );

        // rav1d owns its plane memory and lends it out; `Yuv420Planes` owns
        // its rows. The copy is what bridges the two, and it does not go away
        // with the CPU colour conversion that used to follow it: presenting
        // decoder-owned memory needs `wgpu::ExternalTexture`, which panics on
        // Vulkan and GLES in the pinned wgpu, so the planes are uploaded from
        // owned rows on every backend.
        let (y, u, v) = (
            picture.plane(0, height as usize),
            picture.plane(1, height.div_ceil(2) as usize),
            picture.plane(2, height.div_ceil(2) as usize),
        );
        let planes = Yuv420Planes::copy_from(
            y,
            u,
            v,
            picture.0.stride[0] as usize,
            picture.0.stride[1] as usize,
        )?;
        let header = picture.header();

        Ok(Some(VideoFrame {
            payload: FramePayload::Yuv420Planar(planes),
            width,
            height,
            color: FrameColor {
                matrix: color_matrix(header.mtrx, width, height)?,
                range: color_range(header.color_range),
                primaries: color_primaries(header.pri),
                transfer: transfer_function(header.trc)?,
            },
            // Track-wide display dimensions and rotation come from the
            // bounded Matroska header reader. Codec-level render dimensions
            // remain separate from the geometry the container states.
            geometry: self.geometry,
            pts: placed.pts,
            duration: placed.duration,
        }))
    }

    fn pull_next(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        loop {
            // Cooperative interruption, checked once per coded unit. Every other
            // step here is bounded decode work, and the one step that is not --
            // reading the source -- refuses on the same flag, so a decoder in
            // either place answers within a coded unit.
            if self.interrupt.is_set() {
                return Err(VideoError::Interrupted);
            }
            if let Some(frame) = self.take_picture()? {
                if let Some(landing) = &mut self.seek_landing {
                    if let Some(frame) = landing.accept(frame) {
                        self.seek_landing = None;
                        return Ok(Some(frame));
                    }
                    continue;
                }
                return Ok(Some(frame));
            }
            match self.feeding {
                Feeding::Packets => self.feed()?,
                // No picture came out while draining: everything the decoder
                // held has been handed over.
                Feeding::Draining | Feeding::Finished => {
                    self.feeding = Feeding::Finished;
                    return Ok(self.seek_landing.take().and_then(SeekLanding::finish));
                }
            }
        }
    }

    fn reposition(&mut self, time: f64) -> Result<(), VideoError> {
        let landing = SeekLanding::new(time, self.duration)?;
        let time = landing.target();
        // The container is asked in its own origin; everything else in this
        // decoder is stated in track time.
        self.demuxer.seek(self.timeline.container_time(time))?;
        // Everything queued belongs to the old position.
        self.decoder.flush();
        self.has_pending = false;
        self.packet = None;
        self.packet_offset = 0;
        self.feeding = Feeding::Packets;
        self.timeline.reset_to(time);
        self.seek_landing = Some(landing);
        Ok(())
    }
}

impl VideoDecoder for Av1Decoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        let frame = self.pull_next();
        self.interrupt.attribute(frame)
    }

    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        let moved = self.reposition(time);
        self.interrupt.attribute(moved)
    }

    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn frame_rate(&self) -> f32 {
        self.frame_rate
    }

    fn duration(&self) -> f64 {
        self.duration
    }

    fn frame_count(&self) -> Option<usize> {
        // Neither Matroska nor MP4 states one for a video track, and counting
        // would mean decoding the whole clip.
        None
    }

    /// Described whether or not it was decoded, which is what the importer
    /// reads to report a clip's soundtrack without paying for its samples.
    fn audio_metadata(&self) -> Option<VideoAudioMetadata> {
        self.audio_metadata.clone()
    }

    fn codec(&self) -> VideoCodec {
        VideoCodec::Av1
    }

    fn container(&self) -> VideoContainer {
        self.demuxer.container().clone()
    }

    /// This backend is interruptible, and it is the one the player runs.
    ///
    /// What the handle buys is a bounded teardown: a worker part-way through a
    /// decode-forward over a long GOP would otherwise be joined for the whole
    /// of it, on the frame that dropped the surface.
    fn interrupt_handle(&self) -> Option<Arc<dyn DecodeInterrupt + Send + Sync>> {
        Some(Arc::clone(&self.interrupt) as Arc<dyn DecodeInterrupt + Send + Sync>)
    }
}

/// Film grain synthesis is signalled by AV1 and changes pixel output, so the
/// decision has to be one value every backend shares -- a stored reference
/// frame is not comparable across backends that disagree about it. On until a
/// hardware backend proves it cannot match, which is a Lane 8b finding rather
/// than a guess made here.
const APPLY_FILM_GRAIN: bool = true;

/// rav1d carries timestamps as opaque `i64`s, so the engine picks the unit.
/// Microseconds hold a 30 fps frame boundary exactly and do not overflow
/// before roughly 290,000 years.
///
/// Stated as a tick rate rather than a tick length so both conversions are one
/// correctly rounded operation. A tick length of 1e-6 is not exactly a double,
/// so multiplying by it rounds a second time and lands a whole microsecond
/// count one unit in the last place below the value the container states --
/// 99,000 ticks reads as 0.09899999999999999 rather than 0.099. Every other
/// backend divides by its own integer timescale, so the multiplying form is
/// the one that makes two backends disagree about when a frame is shown.
const TIMESTAMP_TICKS_PER_SECOND: f64 = 1e6;

fn decode_error(what: &str, error: i32) -> VideoError {
    VideoError::Decode(format!(
        "{what}: {}",
        std::io::Error::from_raw_os_error(-error)
    ))
}

/// Guess from dimensions only when metadata is unspecified. An explicit
/// unsupported matrix must not be interpreted with different coefficients.
pub(super) fn color_matrix(
    matrix: headers::Dav1dMatrixCoefficients,
    width: u32,
    height: u32,
) -> Result<ColorMatrix, VideoError> {
    match matrix {
        headers::DAV1D_MC_BT470BG | headers::DAV1D_MC_BT601 => Ok(ColorMatrix::Bt601),
        headers::DAV1D_MC_BT709 => Ok(ColorMatrix::Bt709),
        headers::DAV1D_MC_UNKNOWN if width < 1280 && height <= 576 => Ok(ColorMatrix::Bt601),
        headers::DAV1D_MC_UNKNOWN => Ok(ColorMatrix::Bt709),
        explicit => Err(VideoError::Unsupported(format!(
            "AV1 matrix coefficients {explicit:?} are not supported; expected BT.601 or BT.709"
        ))),
    }
}

fn color_range(range: u8) -> ColorRange {
    match range {
        1 => ColorRange::Full,
        _ => ColorRange::Limited,
    }
}

/// Pick the primaries, falling back to the output space rather than to a guess.
///
/// The opposite default to [`color_matrix`], and for a reason worth stating:
/// the matrix answers what the *encoder* did, where SD dimensions really are
/// evidence, and getting it wrong shifts every hue. The primaries answer which
/// display the content was graded on, where an unsignalled source is far more
/// likely to have been graded on an sRGB monitor than on a CRT -- so guessing
/// there would rotate a gamut that was never rotated.
///
/// Both standard-definition primary sets map to the engine's `Bt601` variant.
/// See [`crate::decode::FrameColor::gamut_conversion_matrix`] for its policy.
pub(super) fn color_primaries(primaries: headers::Dav1dColorPrimaries) -> ColorPrimaries {
    match primaries {
        headers::DAV1D_COLOR_PRI_BT470M
        | headers::DAV1D_COLOR_PRI_BT470BG
        | headers::DAV1D_COLOR_PRI_BT601
        | headers::DAV1D_COLOR_PRI_SMPTE240
        | headers::DAV1D_COLOR_PRI_EBU3213 => ColorPrimaries::Bt601,
        headers::DAV1D_COLOR_PRI_BT2020 => ColorPrimaries::Bt2020,
        _ => ColorPrimaries::Bt709,
    }
}

/// Pick the transfer curve, or refuse the source.
///
/// Perceptual quantization and hybrid log-gamma are refused rather than
/// approximated. They are not curves with a different exponent: they carry
/// absolute luminance up to ten thousand nits, and presenting one through an
/// SDR curve is not a slightly wrong picture but a flat grey one. Tone mapping
/// them needs a target luminance the engine is not told, so v1 says no by name
/// -- which a game can act on -- instead of showing something broken.
///
/// Everything else falls back to the output curve, including the log and
/// xvYCC oddities: they are SDR, they are vanishingly rare, and a clip that
/// plays slightly wrong beats a clip that does not play.
pub(super) fn transfer_function(
    transfer: headers::Dav1dTransferCharacteristics,
) -> Result<TransferFunction, VideoError> {
    match transfer {
        headers::DAV1D_TRC_SMPTE2084 | headers::DAV1D_TRC_HLG => {
            Err(VideoError::Unsupported(format!(
                "high dynamic range video is not supported: this source signals the {} transfer \
             function, which carries absolute luminance an SDR surface cannot show",
                match transfer {
                    headers::DAV1D_TRC_SMPTE2084 => "SMPTE ST 2084 (PQ)",
                    _ => "ARIB STD-B67 (HLG)",
                }
            )))
        }
        headers::DAV1D_TRC_BT470M => Ok(TransferFunction::Gamma22),
        headers::DAV1D_TRC_BT470BG => Ok(TransferFunction::Gamma28),
        headers::DAV1D_TRC_LINEAR => Ok(TransferFunction::Linear),
        _ => Ok(TransferFunction::Srgb),
    }
}

#[cfg(test)]
#[path = "../../tests/decode/av1/interruption.rs"]
mod interruption_tests;
