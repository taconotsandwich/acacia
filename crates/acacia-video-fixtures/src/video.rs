use std::path::Path;

use ffmpeg_next as ff;

use crate::spec::{
    BitDepth, ColorPrimaries, ColorRange, FixtureSpec, FrameTiming, Prediction, VideoSpec,
};

const TIME_BASE: ff::Rational = ff::Rational(1, 1_000);
const CRF: u8 = 35;

/// Effective libsvtav1 controls recorded as fixture provenance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct VideoEncoderControls {
    /// FFmpeg encoder implementation selected by name.
    pub(super) encoder: &'static str,
    /// SVT-AV1 speed and quality preset.
    pub(super) preset: u8,
    /// Constant-rate-factor quality target.
    pub(super) crf: u8,
    /// Complete colon-delimited private-option string passed to SVT-AV1.
    pub(super) svtav1_params: String,
}

/// An opened libsvtav1 encoder and the output stream it feeds.
pub(super) struct VideoEncoder {
    encoder: ff::encoder::Video,
    stream_index: usize,
    encoder_time_base: ff::Rational,
    output_time_base: ff::Rational,
    pixel_format: ff::format::Pixel,
    spec: VideoSpec,
    controls: VideoEncoderControls,
}

impl VideoEncoder {
    /// Add the AV1 stream and apply controls that distinguish the fixtures.
    pub(super) fn open(
        output: &mut ff::format::context::Output,
        fixture: &FixtureSpec,
        global_header: bool,
    ) -> Result<Self, String> {
        let codec = ff::encoder::find_by_name("libsvtav1").ok_or_else(|| {
            "the FFmpeg build has no libsvtav1 encoder, which the reorder and dynamic-size fixtures require"
                .to_owned()
        })?;
        let spec = &fixture.video;
        let pixel_format = pixel_format(spec.bit_depth);
        let frame_rate = nominal_frame_rate(&spec.frames)?;
        let mut context = ff::codec::context::Context::new_with_codec(codec)
            .encoder()
            .video()
            .map_err(|error| format!("create AV1 encoder: {error}"))?;
        context.set_width(spec.width);
        context.set_height(spec.height);
        context.set_format(pixel_format);
        context.set_time_base(TIME_BASE);
        context.set_frame_rate(Some(frame_rate));
        context.set_gop(spec.gop);
        context.set_aspect_ratio(ff::Rational::new(
            spec.pixel_aspect_ratio.0,
            spec.pixel_aspect_ratio.1,
        ));
        set_encoder_color(&mut context, spec);
        if global_header {
            context.set_flags(ff::codec::flag::Flags::GLOBAL_HEADER);
        }

        let controls = VideoEncoderControls {
            encoder: "libsvtav1",
            preset: if spec.width >= 1920 { 11 } else { 9 },
            crf: CRF,
            svtav1_params: svt_parameters(spec)?,
        };
        let mut options = ff::Dictionary::new();
        options.set("preset", &controls.preset.to_string());
        options.set("crf", &controls.crf.to_string());
        options.set("svtav1-params", &controls.svtav1_params);
        let encoder = context
            .open_as_with(codec, options)
            .map_err(|error| format!("open libsvtav1 encoder for {}: {error}", fixture.file))?;

        let mut stream = output
            .add_stream(codec)
            .map_err(|error| format!("add AV1 stream: {error}"))?;
        stream.set_time_base(TIME_BASE);
        stream.set_rate(frame_rate);
        stream.set_avg_frame_rate(frame_rate);
        stream.set_parameters(&encoder);
        let stream_index = stream.index();

        Ok(Self {
            encoder,
            stream_index,
            encoder_time_base: TIME_BASE,
            output_time_base: TIME_BASE,
            pixel_format,
            spec: spec.clone(),
            controls,
        })
    }

    /// Return the exact private encoder settings used for this stream.
    pub(super) fn controls(&self) -> VideoEncoderControls {
        self.controls.clone()
    }

    /// Read back the muxer's chosen time base after the header is written.
    pub(super) fn bind_output(&mut self, output: &ff::format::context::Output) {
        if let Some(stream) = output.stream(self.stream_index) {
            self.output_time_base = stream.time_base();
        }
    }

    /// Encode every synthetic frame and drain delayed packets.
    pub(super) fn encode(
        &mut self,
        output: &mut ff::format::context::Output,
    ) -> Result<(), String> {
        for (index, timing) in self.spec.frames.clone().into_iter().enumerate() {
            let mut frame =
                ff::frame::Video::new(self.pixel_format, self.spec.width, self.spec.height);
            frame.set_pts(Some(timing.pts_ms));
            set_frame_color(&mut frame, &self.spec);
            fill_frame(&mut frame, index, self.spec.bit_depth);
            self.encoder
                .send_frame(&frame)
                .map_err(|error| format!("send AV1 frame {index}: {error}"))?;
            self.write_packets(output)?;
        }
        self.encoder
            .send_eof()
            .map_err(|error| format!("finish AV1 encoder: {error}"))?;
        self.write_packets(output)
    }

    fn write_packets(&mut self, output: &mut ff::format::context::Output) -> Result<(), String> {
        let mut packet = ff::Packet::empty();
        loop {
            match self.encoder.receive_packet(&mut packet) {
                Ok(()) => {}
                Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => break,
                Err(ff::Error::Eof) => break,
                Err(error) => return Err(format!("receive AV1 packet: {error}")),
            }
            if let Some(pts) = packet.pts() {
                if let Some(duration) = duration_at(&self.spec.frames, pts) {
                    packet.set_duration(duration);
                }
            }
            packet.set_stream(self.stream_index);
            packet.rescale_ts(self.encoder_time_base, self.output_time_base);
            packet
                .write_interleaved(output)
                .map_err(|error| format!("write AV1 packet: {error}"))?;
        }
        Ok(())
    }
}

fn pixel_format(bit_depth: BitDepth) -> ff::format::Pixel {
    match bit_depth {
        BitDepth::Eight => ff::format::Pixel::YUV420P,
        BitDepth::Ten => ff::format::Pixel::YUV420P10LE,
    }
}

fn nominal_frame_rate(frames: &[FrameTiming]) -> Result<ff::Rational, String> {
    let total: i64 = frames.iter().map(|frame| frame.duration_ms).sum();
    let count = i32::try_from(frames.len()).map_err(|_| "too many fixture frames".to_owned())?;
    let total = i32::try_from(total).map_err(|_| "fixture duration is too large".to_owned())?;
    if count == 0 || total <= 0 {
        return Err("a video fixture needs at least one positive-duration frame".to_owned());
    }
    Ok(ff::Rational::new(count * 1_000, total))
}

fn svt_parameters(spec: &VideoSpec) -> Result<String, String> {
    if let Some(resize) = spec.dynamic_resize {
        if resize.event_frame != 1 {
            return Err(
                "SVT-AV1 fixture resizing currently supports an event at frame 1".to_owned(),
            );
        }
        return Ok(format!(
            "keyint={}:irefresh-type=2:pred-struct=2:resize-mode=4:frame-resz-events={}:frame-resz-denoms={}",
            spec.gop, resize.event_frame, resize.denominator
        ));
    }
    Ok(match spec.prediction {
        Prediction::LowDelay => format!(
            "keyint={}:irefresh-type=2:pred-struct=1",
            spec.gop
        ),
        Prediction::ShowExistingFrames => format!(
            "keyint={}:irefresh-type=2:pred-struct=2:hierarchical-levels=2:enable-tf=1:enable-overlays=1",
            spec.gop
        ),
    })
}

fn duration_at(frames: &[FrameTiming], pts: i64) -> Option<i64> {
    frames
        .iter()
        .find(|frame| frame.pts_ms == pts)
        .map(|frame| frame.duration_ms)
}

fn set_encoder_color(encoder: &mut ff::codec::encoder::video::Video, spec: &VideoSpec) {
    encoder.set_colorspace(color_space(spec.primaries));
    encoder.set_color_range(color_range(spec.range));
    encoder.set_color_primaries(color_primaries(spec.primaries));
    encoder.set_color_transfer_characteristic(color_transfer(spec.primaries));
}

fn set_frame_color(frame: &mut ff::frame::Video, spec: &VideoSpec) {
    frame.set_color_space(color_space(spec.primaries));
    frame.set_color_range(color_range(spec.range));
    frame.set_color_primaries(color_primaries(spec.primaries));
    frame.set_color_transfer_characteristic(color_transfer(spec.primaries));
}

fn color_space(primaries: ColorPrimaries) -> ff::color::Space {
    match primaries {
        ColorPrimaries::Bt601 => ff::color::Space::SMPTE170M,
        ColorPrimaries::Bt709 => ff::color::Space::BT709,
    }
}

fn color_range(range: ColorRange) -> ff::color::Range {
    match range {
        ColorRange::Limited => ff::color::Range::MPEG,
        ColorRange::Full => ff::color::Range::JPEG,
    }
}

fn color_primaries(primaries: ColorPrimaries) -> ff::color::Primaries {
    match primaries {
        ColorPrimaries::Bt601 => ff::color::Primaries::SMPTE170M,
        ColorPrimaries::Bt709 => ff::color::Primaries::BT709,
    }
}

fn color_transfer(primaries: ColorPrimaries) -> ff::color::TransferCharacteristic {
    match primaries {
        ColorPrimaries::Bt601 => ff::color::TransferCharacteristic::SMPTE170M,
        ColorPrimaries::Bt709 => ff::color::TransferCharacteristic::BT709,
    }
}

fn fill_frame(frame: &mut ff::frame::Video, frame_index: usize, bit_depth: BitDepth) {
    for plane in 0..frame.planes() {
        let width = frame.plane_width(plane) as usize;
        let height = frame.plane_height(plane) as usize;
        let stride = frame.stride(plane);
        let data = frame.data_mut(plane);
        match bit_depth {
            BitDepth::Eight => {
                fill_eight_bit_plane(data, stride, width, height, plane, frame_index)
            }
            BitDepth::Ten => fill_ten_bit_plane(data, stride, width, height, plane, frame_index),
        }
    }
}

fn fill_eight_bit_plane(
    data: &mut [u8],
    stride: usize,
    width: usize,
    height: usize,
    plane: usize,
    frame_index: usize,
) {
    for row in 0..height {
        for column in 0..width {
            let value = if plane == 0 {
                32 + ((column + row + frame_index * 29) % 192) as u8
            } else {
                96 + ((column * 3 + row * 5 + frame_index * 17 + plane * 23) % 64) as u8
            };
            data[row * stride + column] = value;
        }
    }
}

fn fill_ten_bit_plane(
    data: &mut [u8],
    stride: usize,
    width: usize,
    height: usize,
    plane: usize,
    frame_index: usize,
) {
    for row in 0..height {
        for column in 0..width {
            let value: u16 = if plane == 0 {
                128 + ((column + row + frame_index * 37) % 768) as u16
            } else {
                384 + ((column * 3 + row * 5 + frame_index * 19 + plane * 31) % 256) as u16
            };
            let offset = row * stride + column * 2;
            data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
    }
}

/// Decode a generated stream and return each displayed frame's coded dimensions.
pub(super) fn decoded_dimensions(path: &Path) -> Result<Vec<(u32, u32)>, String> {
    let mut input = ff::format::input(path)
        .map_err(|error| format!("open {} to verify dynamic resize: {error}", path.display()))?;
    let stream = input
        .streams()
        .best(ff::media::Type::Video)
        .ok_or_else(|| format!("{} has no video stream", path.display()))?;
    let stream_index = stream.index();
    let mut decoder = ff::codec::context::Context::from_parameters(stream.parameters())
        .and_then(|context| context.decoder().video())
        .map_err(|error| format!("open {} AV1 decoder: {error}", path.display()))?;
    let mut dimensions = Vec::new();
    for (stream, packet) in input.packets() {
        if stream.index() != stream_index {
            continue;
        }
        decoder
            .send_packet(&packet)
            .map_err(|error| format!("send {} AV1 packet: {error}", path.display()))?;
        receive_dimensions(&mut decoder, &mut dimensions, path)?;
    }
    decoder
        .send_eof()
        .map_err(|error| format!("finish {} AV1 decoder: {error}", path.display()))?;
    receive_dimensions(&mut decoder, &mut dimensions, path)?;
    Ok(dimensions)
}

fn receive_dimensions(
    decoder: &mut ff::decoder::Video,
    dimensions: &mut Vec<(u32, u32)>,
    path: &Path,
) -> Result<(), String> {
    let mut frame = ff::frame::Video::empty();
    loop {
        match decoder.receive_frame(&mut frame) {
            Ok(()) => dimensions.push((frame.width(), frame.height())),
            Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => return Ok(()),
            Err(ff::Error::Eof) => return Ok(()),
            Err(error) => {
                return Err(format!(
                    "receive decoded frame from {}: {error}",
                    path.display()
                ))
            }
        }
    }
}
