//! The soundtrack half of a transcode: decode whatever arrived, encode Opus.

use ffmpeg_next as ff;

use acacia_video::VideoError;

/// Opus encoders in the order they are tried.
///
/// libopus is the reference implementation; FFmpeg's own encoder is marked
/// experimental and is here only so a build without libopus still produces a
/// playable soundtrack rather than a silent clip.
const OPUS_ENCODERS: [&str; 2] = ["libopus", "opus"];

/// The rate Opus codes at. Every other rate it accepts is resampled to this
/// one inside the encoder, so doing it here is the same work said once.
const SAMPLE_RATE: u32 = 48_000;

/// Channels the engine's mixer takes from a video's soundtrack.
///
/// A source with more than two is downmixed rather than refused. Multi-track
/// and surround selection are named as deferred in the v1 contract, and a
/// stereo fold-down is what every player does with them in the meantime.
const MAX_CHANNELS: u16 = 2;

/// Samples per frame assumed when an encoder states none, which means it
/// accepts any size. 20 ms is Opus's own default frame duration.
const FALLBACK_FRAME_SAMPLES: usize = 960;

fn decode_error(input_index: usize, operation: &str, error: impl std::fmt::Display) -> VideoError {
    VideoError::Decode(format!("audio stream {input_index}: {operation}: {error}"))
}

fn unsupported_error(
    input_index: usize,
    operation: &str,
    error: impl std::fmt::Display,
) -> VideoError {
    VideoError::Unsupported(format!("audio stream {input_index}: {operation}: {error}"))
}

pub(super) struct AudioLeg {
    input_index: usize,
    output_index: usize,
    output_time_base: ff::Rational,
    encoder_time_base: ff::Rational,
    decoder: ff::decoder::Audio,
    encoder: ff::encoder::Audio,
    encoder_name: String,
    resampler: ff::software::resampling::context::Context,
    fifo: Fifo,
    format: ff::format::Sample,
    layout: ff::ChannelLayout,
    frame_samples: usize,
    samples: u64,
}

pub(super) struct AudioSummary {
    pub(super) encoder: String,
    pub(super) samples: u64,
}

impl AudioLeg {
    /// Build the leg for `input`'s best audio track, or report that it has
    /// none. A silent source is not a failed import.
    pub(super) fn new(
        input: &ff::format::context::Input,
        muxer: &mut ff::format::context::Output,
        global_header: bool,
    ) -> Result<Option<Self>, VideoError> {
        let Some(stream) = input.streams().best(ff::media::Type::Audio) else {
            return Ok(None);
        };
        let input_index = stream.index();
        let parameters = stream.parameters();
        let codec = parameters.id();
        let decoder = ff::codec::context::Context::from_parameters(parameters)
            .and_then(|context| context.decoder().audio())
            .map_err(|error| {
                crate::input_decoder_open_error("audio", input_index, codec, "open decoder", error)
            })?;
        if decoder.rate() == 0 || decoder.channels() == 0 {
            return Err(unsupported_error(
                input_index,
                "read format",
                "source states no rate or channels",
            ));
        }

        let channels = decoder.channels().min(MAX_CHANNELS);
        let layout = ff::ChannelLayout::default(i32::from(channels));
        let opened = open_encoder(layout, global_header, input_index)?;
        let format = opened.encoder.format();
        let frame_samples = match opened.encoder.frame_size() as usize {
            0 => FALLBACK_FRAME_SAMPLES,
            size => size,
        };

        let source_layout = if decoder.channel_layout().is_empty() {
            ff::ChannelLayout::default(i32::from(decoder.channels()))
        } else {
            decoder.channel_layout()
        };
        let resampler = ff::software::resampling::context::Context::get(
            decoder.format(),
            source_layout,
            decoder.rate(),
            format,
            layout,
            SAMPLE_RATE,
        )
        .map_err(|e| decode_error(input_index, "open resampler", e))?;

        let encoder_time_base = ff::Rational::new(1, SAMPLE_RATE as i32);
        let mut output = muxer
            .add_stream(opened.codec)
            .map_err(|e| decode_error(input_index, "add output stream", e))?;
        output.set_time_base(encoder_time_base);
        output.set_parameters(&opened.encoder);
        let output_index = output.index();

        Ok(Some(Self {
            input_index,
            output_index,
            output_time_base: encoder_time_base,
            encoder_time_base,
            decoder,
            encoder: opened.encoder,
            encoder_name: opened.name,
            resampler,
            fifo: Fifo::new(format, channels),
            format,
            layout,
            frame_samples,
            samples: 0,
        }))
    }

    pub(super) fn input_index(&self) -> usize {
        self.input_index
    }

    /// Learn where packets are rescaled to, once the muxer has chosen.
    pub(super) fn bind_output(&mut self, muxer: &ff::format::context::Output) {
        if let Some(stream) = muxer.stream(self.output_index) {
            self.output_time_base = stream.time_base();
        }
    }

    pub(super) fn push(
        &mut self,
        packet: &ff::Packet,
        muxer: &mut ff::format::context::Output,
    ) -> Result<(), VideoError> {
        self.decoder
            .send_packet(packet)
            .map_err(|e| decode_error(self.input_index, "send_packet", e))?;
        self.drain(muxer)
    }

    pub(super) fn finish(
        mut self,
        muxer: &mut ff::format::context::Output,
    ) -> Result<AudioSummary, VideoError> {
        self.decoder
            .send_eof()
            .map_err(|e| decode_error(self.input_index, "decoder eof", e))?;
        self.drain(muxer)?;
        self.flush_resampler()?;
        self.encode_whole_frames(muxer)?;
        // Opus codes fixed-length frames, so the encoder pads a short last one
        // itself. Dropping the remainder instead would truncate the clip by up
        // to one frame, which is what a soundtrack running out early sounds
        // like.
        if let Some(planes) = self.fifo.take_remainder() {
            self.encode_frame(&planes, muxer)?;
        }
        self.encoder
            .send_eof()
            .map_err(|e| decode_error(self.input_index, "encoder eof", e))?;
        self.write_packets(muxer)?;
        Ok(AudioSummary {
            encoder: self.encoder_name,
            samples: self.samples,
        })
    }

    /// Take every frame the decoder will give up now and buffer it.
    fn drain(&mut self, muxer: &mut ff::format::context::Output) -> Result<(), VideoError> {
        let mut decoded = ff::frame::Audio::empty();
        loop {
            match self.decoder.receive_frame(&mut decoded) {
                Ok(()) => {}
                Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => break,
                Err(ff::Error::Eof) => break,
                Err(error) => return Err(decode_error(self.input_index, "receive_frame", error)),
            }
            let mut resampled = ff::frame::Audio::empty();
            self.resampler
                .run(&decoded, &mut resampled)
                .map_err(|e| decode_error(self.input_index, "resample", e))?;
            self.fifo.push(&resampled);
            self.encode_whole_frames(muxer)?;
        }
        Ok(())
    }

    /// Samples the resampler is still holding, which it only gives up when
    /// asked. Without this the soundtrack loses its own tail.
    fn flush_resampler(&mut self) -> Result<(), VideoError> {
        while let Some(delay) = self.resampler.delay() {
            let output = *self.resampler.output();
            let samples = usize::try_from(delay.output.max(1)).map_err(|_| {
                decode_error(self.input_index, "resampler delay", "value is too large")
            })?;
            let mut out = ff::frame::Audio::new(output.format, samples, output.channel_layout);
            let remaining = self
                .resampler
                .flush(&mut out)
                .map_err(|e| decode_error(self.input_index, "resampler flush", e))?;
            self.fifo.push(&out);
            if remaining.is_none() {
                break;
            }
        }
        Ok(())
    }

    fn encode_whole_frames(
        &mut self,
        muxer: &mut ff::format::context::Output,
    ) -> Result<(), VideoError> {
        while let Some(planes) = self.fifo.take(self.frame_samples) {
            self.encode_frame(&planes, muxer)?;
        }
        Ok(())
    }

    fn encode_frame(
        &mut self,
        planes: &Planes,
        muxer: &mut ff::format::context::Output,
    ) -> Result<(), VideoError> {
        let mut frame = ff::frame::Audio::new(self.format, planes.samples, self.layout);
        frame.set_rate(SAMPLE_RATE);
        for (index, bytes) in planes.data.iter().enumerate() {
            frame.data_mut(index)[..bytes.len()].copy_from_slice(bytes);
        }
        frame.set_pts(Some(i64::try_from(self.samples).unwrap_or(i64::MAX)));
        self.samples += planes.samples as u64;
        self.encoder
            .send_frame(&frame)
            .map_err(|e| decode_error(self.input_index, "send_frame", e))?;
        self.write_packets(muxer)
    }

    fn write_packets(&mut self, muxer: &mut ff::format::context::Output) -> Result<(), VideoError> {
        let mut encoded = ff::Packet::empty();
        loop {
            match self.encoder.receive_packet(&mut encoded) {
                Ok(()) => {}
                Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => break,
                Err(ff::Error::Eof) => break,
                Err(error) => return Err(decode_error(self.input_index, "receive_packet", error)),
            }
            encoded.set_stream(self.output_index);
            encoded.rescale_ts(self.encoder_time_base, self.output_time_base);
            encoded
                .write_interleaved(muxer)
                .map_err(|e| decode_error(self.input_index, "write packet", e))?;
        }
        Ok(())
    }
}

/// Whole samples cut out of the buffer, one entry per plane.
struct Planes {
    data: Vec<Vec<u8>>,
    samples: usize,
}

/// The resampler answers in whatever lengths its input arrived in; the encoder
/// takes one fixed length. This is what stands between them.
///
/// It buffers bytes rather than typed samples because the encoder's sample
/// format is discovered rather than chosen -- Opus builds accept float or
/// 16-bit integers -- and a byte is the one unit both are measured in.
struct Fifo {
    planes: Vec<Vec<u8>>,
    /// Bytes one sample occupies in one plane.
    stride: usize,
}

impl Fifo {
    fn new(format: ff::format::Sample, channels: u16) -> Self {
        let (planes, packing) = if format.is_planar() {
            (usize::from(channels), 1)
        } else {
            (1, usize::from(channels))
        };
        Self {
            planes: vec![Vec::new(); planes],
            stride: format.bytes() * packing,
        }
    }

    fn push(&mut self, frame: &ff::frame::Audio) {
        if frame.planes() == 0 || frame.samples() == 0 {
            return;
        }
        let used = frame.samples() * self.stride;
        for (index, plane) in self.planes.iter_mut().enumerate() {
            plane.extend_from_slice(&frame.data(index)[..used]);
        }
    }

    fn take(&mut self, samples: usize) -> Option<Planes> {
        let wanted = samples * self.stride;
        if self.planes.first().is_none_or(|plane| plane.len() < wanted) {
            return None;
        }
        Some(self.cut(samples))
    }

    fn take_remainder(&mut self) -> Option<Planes> {
        let held = self.planes.first()?.len() / self.stride;
        if held == 0 {
            return None;
        }
        Some(self.cut(held))
    }

    fn cut(&mut self, samples: usize) -> Planes {
        let wanted = samples * self.stride;
        let data = self
            .planes
            .iter_mut()
            .map(|plane| plane.drain(..wanted).collect())
            .collect();
        Planes { data, samples }
    }
}

/// An encoder that opened, and which one it was.
struct OpenedEncoder {
    encoder: ff::encoder::Audio,
    codec: ff::Codec,
    name: String,
}

/// The first Opus encoder in [`OPUS_ENCODERS`] this build carries and opens.
fn open_encoder(
    layout: ff::ChannelLayout,
    global_header: bool,
    input_index: usize,
) -> Result<OpenedEncoder, VideoError> {
    let mut refusal = None;
    for name in OPUS_ENCODERS {
        let Some(codec) = ff::encoder::find_by_name(name) else {
            continue;
        };
        let format = preferred_format(codec);
        let encoder = match build_encoder(codec, format, layout, global_header) {
            Ok(encoder) => encoder,
            Err(error) => {
                refusal = Some(error);
                continue;
            }
        };
        match encoder.open_as(codec) {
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
    Err(unsupported_error(
        input_index,
        "open encoder",
        format!(
            "no Opus encoder in this FFmpeg build opened ({})",
            refusal.unwrap_or_else(|| "none is compiled in".into())
        ),
    ))
}

fn build_encoder(
    codec: ff::Codec,
    format: ff::format::Sample,
    layout: ff::ChannelLayout,
    global_header: bool,
) -> Result<ff::codec::encoder::audio::Audio, String> {
    let mut encoder = ff::codec::context::Context::new_with_codec(codec)
        .encoder()
        .audio()
        .map_err(|e| format!("encoder context: {e}"))?;
    encoder.set_rate(SAMPLE_RATE as i32);
    encoder.set_format(format);
    encoder.set_channel_layout(layout);
    encoder.set_time_base(ff::Rational::new(1, SAMPLE_RATE as i32));
    if global_header {
        encoder.set_flags(ff::codec::flag::Flags::GLOBAL_HEADER);
    }
    // FFmpeg's own Opus encoder is marked experimental, and refuses to open
    // without being told that is acceptable. libopus ignores this.
    encoder.compliance(ff::codec::Compliance::Experimental);
    Ok(encoder)
}

/// The sample format the encoder states first, which is the one it codes in
/// natively; anything else it accepts it converts internally.
fn preferred_format(codec: ff::Codec) -> ff::format::Sample {
    codec
        .audio()
        .ok()
        .and_then(|audio| audio.formats().and_then(|mut formats| formats.next()))
        .unwrap_or(ff::format::Sample::F32(ff::format::sample::Type::Packed))
}
