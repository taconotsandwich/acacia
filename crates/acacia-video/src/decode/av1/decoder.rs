//! Decoding AV1 with rav1d, driven by the byte-source demuxer.
//!
//! The decoder pulls one packet at a time and asks for a picture after each,
//! which is the loop dav1d's own tools use: frame threading means a picture
//! usually becomes available a few packets after the one that produced it, and
//! draining after every packet would serialise the threads it exists to use.
//!
//! Scope is deliberately narrow, and narrower than FFmpeg's: 8-bit 4:2:0 only.
//! Anything else is rejected by name rather than mis-decoded, because the frame
//! payload the engine publishes is three 8-bit planes and converting into it
//! from 10-bit would be a silent quality claim the pipeline cannot honour.

use std::sync::Arc;

use super::audio;
use super::demux::Demuxer;
use crate::decode::budget::DecodeThreads;
use crate::decode::{
    ColorMatrix, ColorPrimaries, ColorRange, DecodeInterrupt, DisplayGeometry, FrameColor,
    FramePayload, FrameTimeline, InterruptFlag, TransferFunction, VideoAudioMetadata,
    VideoAudioTrack, VideoDecoder, VideoError, VideoFrame, Yuv420Planes,
};
use crate::format::{VideoCodec, VideoContainer};
use crate::source::VideoSource;
use re_rav1d::dav1d::{
    pixel, Decoder, Error as Rav1dError, PixelLayout, PlanarImageComponent, Settings,
};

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
    decoder: Decoder,
    feeding: Feeding,
    /// A packet rav1d accepted only partly, to be re-offered before any new one.
    has_pending: bool,
    width: u32,
    height: u32,
    frame_rate: f32,
    duration: f64,
    /// The engine's timing contract, applied to whatever the container states.
    timeline: FrameTimeline,
    /// Discard decoded frames before this time, in seconds. Set by a seek,
    /// cleared as soon as a frame lands at or after it.
    discard_before: Option<f64>,
    /// The whole decoded soundtrack, when this decoder was opened to produce
    /// one. Shared rather than streamed, which is what the trait can express.
    audio: Option<VideoAudioTrack>,
    audio_metadata: Option<VideoAudioMetadata>,
    /// Shared with the demuxer's reader and with whoever holds the handle.
    interrupt: Arc<InterruptFlag>,
}

impl Av1Decoder {
    pub(crate) fn open(
        source: Arc<dyn VideoSource>,
        decode_audio: bool,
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

        let mut settings = Settings::new();
        settings.set_apply_grain(APPLY_FILM_GRAIN);
        // Left alone this is zero, which rav1d reads as one thread per logical
        // processor -- and it does that per decoder, so a document with four
        // video elements would run four times the machine's worth of decode
        // threads. Measured on a 27-processor host: one open decoder took the
        // process from 2 threads to 29.
        settings.set_n_threads(threads.get());
        let decoder = Decoder::with_settings(&settings)
            .map_err(|error| VideoError::Decode(format!("open AV1 decoder: {error}")))?;

        // A second demuxer over the same shared source, because draining the
        // soundtrack walks the cursor past every video packet on the way. The
        // source is read by range and shared already, so this costs a header
        // parse rather than a second copy of the container.
        let audio_metadata = demuxer.audio().map(|track| track.metadata.clone());
        let audio = if decode_audio {
            audio::decode_track(Demuxer::open(source, Arc::clone(&interrupt))?, duration)?
        } else {
            None
        };

        Ok(Self {
            demuxer,
            decoder,
            feeding: Feeding::Packets,
            has_pending: false,
            width: track.width,
            height: track.height,
            frame_rate,
            duration,
            timeline,
            discard_before: None,
            audio,
            audio_metadata,
            interrupt,
        })
    }

    /// A failure raised after the interrupt was pulled is the interrupt.
    ///
    /// The demuxer's reader is where a decoder waiting on something outside
    /// itself actually waits, and refusing there reads as an ordinary I/O
    /// failure by the time it arrives here -- so the flag rather than the
    /// message is what tells an abandoned call from a broken one.
    fn attribute<T>(&self, result: Result<T, VideoError>) -> Result<T, VideoError> {
        match result {
            Err(_) if self.interrupt.is_set() => Err(VideoError::Interrupted),
            other => other,
        }
    }

    /// Hand rav1d more input, reporting whether any remains after this.
    fn feed(&mut self) -> Result<(), VideoError> {
        if self.has_pending {
            match self.decoder.send_pending_data() {
                Ok(()) => self.has_pending = false,
                // Still not all consumed. The next `get_picture` drains what is
                // blocking it, which is what makes the caller's loop progress.
                Err(error) if error.is_again() => {}
                Err(error) => return Err(decode_error("resend packet", error)),
            }
            return Ok(());
        }

        let Some(packet) = self.demuxer.next_video_packet()? else {
            self.feeding = Feeding::Draining;
            return Ok(());
        };
        // Both travel with the packet rather than being re-derived on the way
        // out: rav1d reorders, so by the time a picture emerges the packet it
        // came from is several packets back and a variable-frame-rate clip's
        // durations would be attached to the wrong frames.
        let timestamp = packet.pts.map(|pts| (pts / TIMESTAMP_TICK).round() as i64);
        let duration = packet
            .duration
            .map(|duration| (duration / TIMESTAMP_TICK).round() as i64);
        match self
            .decoder
            .send_data(packet.data, None, timestamp, duration)
        {
            Ok(()) => {}
            Err(error) if error.is_again() => self.has_pending = true,
            Err(error) => return Err(decode_error("send packet", error)),
        }
        Ok(())
    }

    fn take_picture(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        let picture = match self.decoder.get_picture() {
            Ok(picture) => picture,
            Err(error) if error.is_again() => return Ok(None),
            Err(error) => {
                // Draining reports the end of the stream as an ordinary error,
                // so it is only an error while packets remain.
                if self.feeding == Feeding::Draining {
                    self.feeding = Feeding::Finished;
                    return Ok(None);
                }
                return Err(decode_error("decode frame", error));
            }
        };

        if picture.pixel_layout() != PixelLayout::I420 {
            return Err(VideoError::Unsupported(format!(
                "AV1 chroma layout {:?} is not 4:2:0",
                picture.pixel_layout()
            )));
        }
        if picture.bit_depth() != 8 {
            return Err(VideoError::Unsupported(format!(
                "AV1 bit depth {} is not 8",
                picture.bit_depth()
            )));
        }

        let width = picture.width();
        let height = picture.height();
        // rav1d states a zero duration for a packet that carried none, which
        // is not a claim that the frame is shown for no time.
        let placed = self.timeline.place(
            picture
                .timestamp()
                .map(|ticks| ticks as f64 * TIMESTAMP_TICK),
            Some(picture.duration() as f64 * TIMESTAMP_TICK),
        );

        // rav1d owns its plane memory and lends it out; `Yuv420Planes` owns
        // its rows. The copy is what bridges the two, and it does not go away
        // with the CPU colour conversion that used to follow it: presenting
        // decoder-owned memory needs `wgpu::ExternalTexture`, which panics on
        // Vulkan and GLES in the pinned wgpu, so the planes are uploaded from
        // owned rows on every backend.
        let (y, u, v) = (
            picture.plane(PlanarImageComponent::Y),
            picture.plane(PlanarImageComponent::U),
            picture.plane(PlanarImageComponent::V),
        );
        let planes = Yuv420Planes::copy_from(
            y.as_ref(),
            u.as_ref(),
            v.as_ref(),
            picture.stride(PlanarImageComponent::Y) as usize,
            picture.stride(PlanarImageComponent::U) as usize,
        )?;

        Ok(Some(VideoFrame {
            payload: FramePayload::Yuv420Planar(planes),
            width,
            height,
            color: FrameColor {
                matrix: color_matrix(picture.matrix_coefficients(), width, height),
                range: color_range(picture.color_range()),
                primaries: color_primaries(picture.color_primaries()),
                transfer: transfer_function(picture.transfer_characteristic())?,
            },
            // Identity, and unavoidably so on both sides of this backend.
            //
            // Symphonia surfaces no geometry at all: `VideoCodecParameters` is
            // codec, profile, level, width, height, and extra data, so a
            // Matroska `PixelCrop` or display size, or an MP4 `clap`, `pasp`,
            // or display matrix, reaches this crate as nothing. And AV1's own
            // `render_width` / `render_height` are parsed by `re_rav1d` --
            // `src/obu.rs` reads them -- but `Picture.inner` is private and no
            // accessor publishes them, so the bitstream's own answer is out of
            // reach as well.
            //
            // The engine plays the canonical profile, which is upright and
            // square-pixelled, so the identity is the right answer for every
            // clip the importer produces. It is a real gap only for media that
            // reached the player another way, and closing either half is
            // upstream work rather than a change here.
            geometry: DisplayGeometry::default(),
            pts: placed.pts,
            duration: placed.duration,
        }))
    }

    fn pull_next(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        loop {
            // Cooperative interruption, checked once per packet. Every other
            // step here is bounded decode work, and the one step that is not --
            // reading the source -- refuses on the same flag, so a decoder in
            // either place answers within a packet.
            if self.interrupt.is_set() {
                return Err(VideoError::Interrupted);
            }
            if let Some(frame) = self.take_picture()? {
                // A seek decodes forward from a keyframe, so the frames between
                // it and the requested time are decoded and thrown away.
                if let Some(target) = self.discard_before {
                    if frame.pts + frame.duration <= target {
                        continue;
                    }
                    self.discard_before = None;
                }
                return Ok(Some(frame));
            }
            match self.feeding {
                Feeding::Packets => self.feed()?,
                // No picture came out while draining: everything the decoder
                // held has been handed over.
                Feeding::Draining => {
                    self.feeding = Feeding::Finished;
                    return Ok(None);
                }
                Feeding::Finished => return Ok(None),
            }
        }
    }

    fn reposition(&mut self, time: f64) -> Result<(), VideoError> {
        let time = time.max(0.0);
        // The container is asked in its own origin; everything else in this
        // decoder is stated in track time.
        self.demuxer.seek(self.timeline.container_time(time))?;
        // Everything queued belongs to the old position.
        self.decoder.flush();
        self.has_pending = false;
        self.feeding = Feeding::Packets;
        self.timeline.reset_to(time);
        self.discard_before = Some(time);
        Ok(())
    }
}

impl VideoDecoder for Av1Decoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        let frame = self.pull_next();
        self.attribute(frame)
    }

    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        let moved = self.reposition(time);
        self.attribute(moved)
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

    fn audio(&self) -> Option<VideoAudioTrack> {
        self.audio.clone()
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
    fn interrupt_handle(&self) -> Option<Arc<dyn DecodeInterrupt>> {
        Some(Arc::clone(&self.interrupt) as Arc<dyn DecodeInterrupt>)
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
const TIMESTAMP_TICK: f64 = 1e-6;

fn decode_error(what: &str, error: Rav1dError) -> VideoError {
    VideoError::Decode(format!("{what}: {error}"))
}

/// Pick the conversion matrix, falling back the way the FFmpeg backend does.
///
/// AV1 signals `Unspecified` for most encoder output, including everything the
/// canonical import path produces, so the fallback is the common case rather
/// than an edge. It has to match the FFmpeg backend's exactly: the two decode
/// the same fixtures during conformance and a disagreement here would read as
/// a decoder bug.
fn color_matrix(matrix: pixel::MatrixCoefficients, width: u32, height: u32) -> ColorMatrix {
    match matrix {
        pixel::MatrixCoefficients::BT470M
        | pixel::MatrixCoefficients::BT470BG
        | pixel::MatrixCoefficients::ST240M => ColorMatrix::Bt601,
        pixel::MatrixCoefficients::Unspecified if width < 1280 && height <= 576 => {
            ColorMatrix::Bt601
        }
        _ => ColorMatrix::Bt709,
    }
}

fn color_range(range: pixel::YUVRange) -> ColorRange {
    match range {
        pixel::YUVRange::Full => ColorRange::Full,
        pixel::YUVRange::Limited => ColorRange::Limited,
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
/// `re_rav1d` reports H.273 values 5 (the 625-line PAL set) and 6 (SMPTE
/// 170M, the 525-line NTSC set) as one `BT470BG`, so the two standard-
/// definition primary sets arrive here already merged; see
/// [`crate::decode::FrameColor::gamut_conversion_matrix`] for what the engine
/// does with that and why.
pub(super) fn color_primaries(primaries: pixel::ColorPrimaries) -> ColorPrimaries {
    match primaries {
        pixel::ColorPrimaries::BT470M
        | pixel::ColorPrimaries::BT470BG
        | pixel::ColorPrimaries::ST240M
        | pixel::ColorPrimaries::Tech3213 => ColorPrimaries::Bt601,
        pixel::ColorPrimaries::BT2020 => ColorPrimaries::Bt2020,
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
    transfer: pixel::TransferCharacteristic,
) -> Result<TransferFunction, VideoError> {
    match transfer {
        pixel::TransferCharacteristic::PerceptualQuantizer
        | pixel::TransferCharacteristic::HybridLogGamma => Err(VideoError::Unsupported(format!(
            "high dynamic range video is not supported: this source signals the {} transfer \
             function, which carries absolute luminance an SDR surface cannot show",
            match transfer {
                pixel::TransferCharacteristic::PerceptualQuantizer => "SMPTE ST 2084 (PQ)",
                _ => "ARIB STD-B67 (HLG)",
            }
        ))),
        pixel::TransferCharacteristic::BT470M => Ok(TransferFunction::Gamma22),
        pixel::TransferCharacteristic::BT470BG => Ok(TransferFunction::Gamma28),
        pixel::TransferCharacteristic::Linear => Ok(TransferFunction::Linear),
        _ => Ok(TransferFunction::Srgb),
    }
}
