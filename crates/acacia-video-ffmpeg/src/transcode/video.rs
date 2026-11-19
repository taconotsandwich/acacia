//! The picture half of a transcode: decode whatever arrived, encode AV1.

use ffmpeg_next as ff;

use acacia_video::VideoError;

use super::{SerializedVideoEncoder, TranscodeOptions, fit};

mod color;
use color::Color;

/// AV1 encoders in the order they are tried.
///
/// Ordered by how fast they encode at comparable quality, because an import
/// blocks an author. Which of them exist is a property of the FFmpeg build
/// this crate links, so the list is tried rather than chosen: a build with no
/// SVT-AV1 falls to libaom, and one with neither falls to rav1e.
const AV1_ENCODERS: [&str; 3] = ["libsvtav1", "libaom-av1", "librav1e"];

/// Frames between keyframes.
///
/// A seek costs decoding from the enclosing keyframe forward, so this is the
/// worst case for scrubbing; two seconds at 60 Hz is the trade the engine's
/// own seek contract is written against.
const GOP: u32 = 120;

/// The rate assumed for a container that states none.
const FALLBACK_FRAME_RATE: i32 = 30;

/// The one pixel format the engine's planar presentation path reads.
const PIXEL_FORMAT: ff::format::Pixel = ff::format::Pixel::YUV420P;

fn decode_error(input_index: usize, operation: &str, error: impl std::fmt::Display) -> VideoError {
    VideoError::Decode(format!("video stream {input_index}: {operation}: {error}"))
}

fn unsupported_error(
    input_index: usize,
    operation: &str,
    error: impl std::fmt::Display,
) -> VideoError {
    VideoError::Unsupported(format!("video stream {input_index}: {operation}: {error}"))
}

pub(super) struct VideoPlan {
    input_index: usize,
    output_index: usize,
    output_time_base: ff::Rational,
    encoder_time_base: ff::Rational,
    encoder: SerializedVideoEncoder,
    encoder_name: String,
    width: u32,
    height: u32,
    color: Color,
}

pub(super) struct VideoLeg {
    plan: VideoPlan,
    decoder: ff::decoder::Video,
    /// Rebuilt when the source changes shape mid-stream, which a container is
    /// allowed to do and which the engine's own decoders already survive.
    scaler: Option<Scaler>,
    frames: u64,
}

struct Scaler {
    source_format: ff::format::Pixel,
    source_width: u32,
    source_height: u32,
    context: ff::software::scaling::context::Context,
}

impl VideoPlan {
    pub(super) fn new(
        input: &ff::format::context::Input,
        muxer: &mut ff::format::context::Output,
        options: &TranscodeOptions<'_>,
        global_header: bool,
    ) -> Result<Self, VideoError> {
        let stream = input
            .streams()
            .best(ff::media::Type::Video)
            .ok_or_else(|| VideoError::Unsupported("the source has no video track".into()))?;
        let input_index = stream.index();
        let frame_rate = usable_rate(stream.avg_frame_rate());

        let parameters = stream.parameters();
        let codec = parameters.id();
        let decoder = ff::codec::context::Context::from_parameters(parameters)
            .and_then(|context| context.decoder().video())
            .map_err(|error| {
                crate::input_decoder_open_error("video", input_index, codec, "open decoder", error)
            })?;
        let color = Color::from_decoder(&decoder)?;
        let (width, height) = fit(decoder.width(), decoder.height(), options);
        // FFmpeg only exposes the coded size through an opened decoder. It
        // must die here so none survives into the audio pass; `decoder.rs`
        // records how two live decoders corrupt one another in this build.
        drop(decoder);
        if width == 0 || height == 0 {
            return Err(unsupported_error(
                input_index,
                "read format",
                "source states no picture size",
            ));
        }

        // The encoder counts in the source's own time base, so a variable rate
        // survives the transcode: only the muxer rescales, and it does that
        // per packet rather than by assuming a rate.
        let encoder_time_base = stream.time_base();
        let opened = open_encoder(
            Encoding {
                width,
                height,
                time_base: encoder_time_base,
                frame_rate,
                global_header,
                color,
            },
            input_index,
        )?;

        let mut output = muxer
            .add_stream(opened.codec)
            .map_err(|e| decode_error(input_index, "add output stream", e))?;
        output.set_time_base(encoder_time_base);
        output.set_parameters(&opened.encoder);
        let output_index = output.index();

        Ok(Self {
            input_index,
            output_index,
            output_time_base: encoder_time_base,
            encoder_time_base,
            encoder: opened.encoder,
            encoder_name: opened.name,
            width,
            height,
            color,
        })
    }

    /// Learn where packets are rescaled to, once the muxer has chosen.
    pub(super) fn bind_output(&mut self, muxer: &ff::format::context::Output) {
        if let Some(stream) = muxer.stream(self.output_index) {
            self.output_time_base = stream.time_base();
        }
    }

    pub(super) fn begin(self, input: &ff::format::context::Input) -> Result<VideoLeg, VideoError> {
        let stream = input
            .stream(self.input_index)
            .ok_or_else(|| decode_error(self.input_index, "reopen input", "stream vanished"))?;
        let parameters = stream.parameters();
        let codec = parameters.id();
        let decoder = ff::codec::context::Context::from_parameters(parameters)
            .and_then(|context| context.decoder().video())
            .map_err(|error| {
                crate::input_decoder_open_error(
                    "video",
                    self.input_index,
                    codec,
                    "open decoder",
                    error,
                )
            })?;

        Ok(VideoLeg {
            plan: self,
            decoder,
            scaler: None,
            frames: 0,
        })
    }
}

impl VideoLeg {
    pub(super) fn input_index(&self) -> usize {
        self.plan.input_index
    }

    pub(super) fn encoder_name(&self) -> &str {
        &self.plan.encoder_name
    }

    pub(super) fn width(&self) -> u32 {
        self.plan.width
    }

    pub(super) fn height(&self) -> u32 {
        self.plan.height
    }

    pub(super) fn frames(&self) -> u64 {
        self.frames
    }

    pub(super) fn push(
        &mut self,
        packet: &ff::Packet,
        muxer: &mut ff::format::context::Output,
    ) -> Result<(), VideoError> {
        self.decoder
            .send_packet(packet)
            .map_err(|e| decode_error(self.plan.input_index, "send_packet", e))?;
        self.drain(muxer)
    }

    pub(super) fn finish(
        &mut self,
        muxer: &mut ff::format::context::Output,
    ) -> Result<(), VideoError> {
        self.decoder
            .send_eof()
            .map_err(|e| decode_error(self.plan.input_index, "decoder eof", e))?;
        self.drain(muxer)?;
        self.plan
            .encoder
            .send_eof()
            .map_err(|e| decode_error(self.plan.input_index, "encoder eof", e))?;
        self.write_packets(muxer)
    }

    /// Take every frame the decoder will give up now, scale it, encode it.
    fn drain(&mut self, muxer: &mut ff::format::context::Output) -> Result<(), VideoError> {
        let mut decoded = ff::frame::Video::empty();
        loop {
            match self.decoder.receive_frame(&mut decoded) {
                Ok(()) => {}
                Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => break,
                Err(ff::Error::Eof) => break,
                Err(error) => {
                    return Err(decode_error(self.plan.input_index, "receive_frame", error));
                }
            }
            let color = Color::from_frame(&decoded)?;
            if color != self.plan.color {
                return Err(unsupported_error(
                    self.plan.input_index,
                    "color profile",
                    "picture color description changed after encoder initialization",
                ));
            }
            let mut converted =
                ff::frame::Video::new(PIXEL_FORMAT, self.plan.width, self.plan.height);
            self.scaler_for(&decoded)?
                .run(&decoded, &mut converted)
                .map_err(|e| decode_error(self.plan.input_index, "scale", e))?;
            // The scaler copies pixels and nothing else, so the timing and the
            // colour description have to be carried over by hand or the
            // encoder writes a stream that says nothing about its own space.
            converted.set_pts(decoded.pts());
            color.apply_to_frame(&mut converted);
            self.plan
                .encoder
                .send_frame(&converted)
                .map_err(|e| decode_error(self.plan.input_index, "send_frame", e))?;
            self.frames += 1;
            self.write_packets(muxer)?;
        }
        Ok(())
    }

    fn write_packets(&mut self, muxer: &mut ff::format::context::Output) -> Result<(), VideoError> {
        let mut encoded = ff::Packet::empty();
        loop {
            match self.plan.encoder.receive_packet(&mut encoded) {
                Ok(()) => {}
                Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => break,
                Err(ff::Error::Eof) => break,
                Err(error) => {
                    return Err(decode_error(self.plan.input_index, "receive_packet", error));
                }
            }
            encoded.set_stream(self.plan.output_index);
            encoded.rescale_ts(self.plan.encoder_time_base, self.plan.output_time_base);
            encoded
                .write_interleaved(muxer)
                .map_err(|e| decode_error(self.plan.input_index, "write packet", e))?;
        }
        Ok(())
    }

    /// A scaler matching the frame in hand, built on first use and rebuilt
    /// when the source changes shape.
    fn scaler_for(
        &mut self,
        frame: &ff::frame::Video,
    ) -> Result<&mut ff::software::scaling::context::Context, VideoError> {
        let matches = self.scaler.as_ref().is_some_and(|scaler| {
            scaler.source_format == frame.format()
                && scaler.source_width == frame.width()
                && scaler.source_height == frame.height()
        });
        if !matches {
            let mut context = ff::software::scaling::context::Context::get(
                frame.format(),
                frame.width(),
                frame.height(),
                PIXEL_FORMAT,
                self.plan.width,
                self.plan.height,
                ff::software::scaling::flag::Flags::BILINEAR,
            )
            .map_err(|e| decode_error(self.plan.input_index, "open scaler", e))?;
            self.plan.color.configure_scaler(&mut context, frame)?;
            self.scaler = Some(Scaler {
                source_format: frame.format(),
                source_width: frame.width(),
                source_height: frame.height(),
                context,
            });
        }
        let scaler = self
            .scaler
            .as_mut()
            .expect("the scaler was just built if it was missing");
        Ok(&mut scaler.context)
    }
}

/// What an AV1 encoder has to be told before it will open.
#[derive(Clone, Copy)]
struct Encoding {
    width: u32,
    height: u32,
    time_base: ff::Rational,
    frame_rate: ff::Rational,
    global_header: bool,
    color: Color,
}

/// An encoder that opened, and which one it was.
struct OpenedEncoder {
    encoder: SerializedVideoEncoder,
    codec: ff::Codec,
    name: String,
}

/// The first AV1 encoder in [`AV1_ENCODERS`] that this build both carries and
/// can open at the requested size.
///
/// Opening is the test rather than presence, because an encoder can exist and
/// still refuse: SVT-AV1 has a minimum picture size, and a build may carry an
/// encoder its runtime library will not initialise.
fn open_encoder(encoding: Encoding, input_index: usize) -> Result<OpenedEncoder, VideoError> {
    let mut refusal = None;
    for name in AV1_ENCODERS {
        let Some(codec) = ff::encoder::find_by_name(name) else {
            continue;
        };
        // Tried with tuning first and then without, because the option names
        // belong to the encoder rather than to AV1: a build whose SVT-AV1 does
        // not take `preset` should still encode, more slowly.
        for tuned in [true, false] {
            let encoder = match build_encoder(codec, encoding) {
                Ok(encoder) => encoder,
                Err(error) => {
                    refusal = Some(error);
                    continue;
                }
            };
            let opened = if tuned {
                SerializedVideoEncoder::open(encoder, codec, Some(tuning(name)))
            } else {
                SerializedVideoEncoder::open(encoder, codec, None)
            };
            match opened {
                Ok(encoder) => {
                    return Ok(OpenedEncoder {
                        encoder,
                        codec,
                        name: name.to_string(),
                    });
                }
                Err(error) => refusal = Some(format!("{name}: {error}")),
            }
        }
    }
    let Encoding { width, height, .. } = encoding;
    Err(unsupported_error(
        input_index,
        "open encoder",
        format!(
            "no AV1 encoder in this FFmpeg build accepted {width}x{height} ({})",
            refusal.unwrap_or_else(|| "none is compiled in".into())
        ),
    ))
}

fn build_encoder(
    codec: ff::Codec,
    encoding: Encoding,
) -> Result<ff::codec::encoder::video::Video, String> {
    let mut encoder = ff::codec::context::Context::new_with_codec(codec)
        .encoder()
        .video()
        .map_err(|e| format!("encoder context: {e}"))?;
    encoder.set_width(encoding.width);
    encoder.set_height(encoding.height);
    encoder.set_format(PIXEL_FORMAT);
    encoder.set_time_base(encoding.time_base);
    encoder.set_frame_rate(Some(encoding.frame_rate));
    encoder.set_gop(GOP);
    encoding.color.apply_to_encoder(&mut encoder);
    if encoding.global_header {
        encoder.set_flags(ff::codec::flag::Flags::GLOBAL_HEADER);
    }
    Ok(encoder)
}

/// Speed and quality settings, keyed by encoder because the option names are.
fn tuning(name: &str) -> ff::Dictionary<'static> {
    let mut options = ff::Dictionary::new();
    match name {
        "libsvtav1" => {
            options.set("preset", "8");
            options.set("crf", "35");
        }
        "libaom-av1" => {
            options.set("cpu-used", "8");
            options.set("crf", "35");
            // libaom reads a nonzero bitrate as a bitrate target and ignores
            // the quality setting, so constant quality has to say so.
            options.set("b", "0");
        }
        _ => {
            options.set("speed", "10");
        }
    }
    options
}

/// A container may state no rate at all, or a nonsense one.
fn usable_rate(rate: ff::Rational) -> ff::Rational {
    if rate.numerator() > 0 && rate.denominator() > 0 {
        rate
    } else {
        ff::Rational::new(FALLBACK_FRAME_RATE, 1)
    }
}
