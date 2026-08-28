use ffmpeg_next as ff;

use crate::spec::AudioSpec;

const SAMPLE_RATE: u32 = 48_000;
const FALLBACK_FRAME_SAMPLES: usize = 960;
const BITRATE_PER_CHANNEL: usize = 64_000;

/// Effective libopus controls recorded as fixture provenance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AudioEncoderControls {
    /// FFmpeg encoder implementation selected by name.
    pub(super) encoder: &'static str,
    /// PCM sample rate supplied to libopus.
    pub(super) sample_rate_hz: u32,
    /// Requested encoded bitrate across every channel.
    pub(super) bitrate_bps: usize,
    /// Opus channel mapping family written to the identification header.
    pub(super) mapping_family: u8,
    /// PCM format supplied to the encoder.
    pub(super) sample_format: &'static str,
    /// Effective number of PCM samples sent in a full encoder frame.
    pub(super) frame_samples: usize,
}

/// An opened Opus encoder and the output stream it feeds.
pub(super) struct AudioEncoder {
    encoder: ff::encoder::Audio,
    stream_index: usize,
    encoder_time_base: ff::Rational,
    output_time_base: ff::Rational,
    layout: ff::ChannelLayout,
    frame_samples: usize,
    spec: AudioSpec,
    controls: AudioEncoderControls,
}

impl AudioEncoder {
    /// Add an Opus stream configured for the fixture's channel layout.
    pub(super) fn open(
        output: &mut ff::format::context::Output,
        spec: AudioSpec,
        global_header: bool,
    ) -> Result<Self, String> {
        let codec = ff::encoder::find_by_name("libopus")
            .ok_or_else(|| "the FFmpeg build has no libopus encoder".to_owned())?;
        let layout = channel_layout(spec.channels)?;
        let sample_format = ff::format::Sample::F32(ff::format::sample::Type::Packed);
        let encoder_time_base = ff::Rational::new(1, SAMPLE_RATE as i32);
        let mut context = ff::codec::context::Context::new_with_codec(codec)
            .encoder()
            .audio()
            .map_err(|error| format!("create Opus encoder: {error}"))?;
        context.set_rate(SAMPLE_RATE as i32);
        context.set_format(sample_format);
        context.set_channel_layout(layout);
        context.set_time_base(encoder_time_base);
        let bitrate_bps = usize::from(spec.channels) * BITRATE_PER_CHANNEL;
        context.set_bit_rate(bitrate_bps);
        if global_header {
            context.set_flags(ff::codec::flag::Flags::GLOBAL_HEADER);
        }

        let mut options = ff::Dictionary::new();
        // RFC 7845 family 0 covers mono/stereo. Family 1 names the Vorbis
        // channel order used for 5.1.
        let mapping_family = u8::from(spec.channels > 2);
        options.set("mapping_family", &mapping_family.to_string());
        let encoder = context
            .open_as_with(codec, options)
            .map_err(|error| format!("open libopus encoder: {error}"))?;
        let frame_samples = match encoder.frame_size() as usize {
            0 => FALLBACK_FRAME_SAMPLES,
            samples => samples,
        };
        let controls = AudioEncoderControls {
            encoder: "libopus",
            sample_rate_hz: SAMPLE_RATE,
            bitrate_bps,
            mapping_family,
            sample_format: "f32 packed",
            frame_samples,
        };
        let mut stream = output
            .add_stream(codec)
            .map_err(|error| format!("add Opus stream: {error}"))?;
        stream.set_time_base(encoder_time_base);
        stream.set_parameters(&encoder);
        let stream_index = stream.index();

        Ok(Self {
            encoder,
            stream_index,
            encoder_time_base,
            output_time_base: encoder_time_base,
            layout,
            frame_samples,
            spec,
            controls,
        })
    }

    /// Return the exact private encoder settings used for this stream.
    pub(super) fn controls(&self) -> AudioEncoderControls {
        self.controls.clone()
    }

    /// Read back the muxer's chosen time base after the header is written.
    pub(super) fn bind_output(&mut self, output: &ff::format::context::Output) {
        if let Some(stream) = output.stream(self.stream_index) {
            self.output_time_base = stream.time_base();
        }
    }

    /// Encode the complete synthetic soundtrack and drain delayed packets.
    pub(super) fn encode(
        &mut self,
        output: &mut ff::format::context::Output,
    ) -> Result<(), String> {
        let total_samples =
            usize::try_from(u64::from(self.spec.duration_ms) * u64::from(SAMPLE_RATE) / 1_000)
                .map_err(|_| "audio sample count does not fit usize".to_owned())?;
        let start_sample = self.spec.start_ms * i64::from(SAMPLE_RATE) / 1_000;
        let mut encoded_samples = 0usize;
        while encoded_samples < total_samples {
            let samples = self.frame_samples.min(total_samples - encoded_samples);
            let mut frame = ff::frame::Audio::new(
                ff::format::Sample::F32(ff::format::sample::Type::Packed),
                samples,
                self.layout,
            );
            frame.set_rate(SAMPLE_RATE);
            frame.set_pts(Some(start_sample + encoded_samples as i64));
            fill_samples(&mut frame, encoded_samples, self.spec.channels);
            self.encoder
                .send_frame(&frame)
                .map_err(|error| format!("send Opus frame: {error}"))?;
            encoded_samples += samples;
            self.write_packets(output)?;
        }
        self.encoder
            .send_eof()
            .map_err(|error| format!("finish Opus encoder: {error}"))?;
        self.write_packets(output)
    }

    fn write_packets(&mut self, output: &mut ff::format::context::Output) -> Result<(), String> {
        let mut packet = ff::Packet::empty();
        loop {
            match self.encoder.receive_packet(&mut packet) {
                Ok(()) => {}
                Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => break,
                Err(ff::Error::Eof) => break,
                Err(error) => return Err(format!("receive Opus packet: {error}")),
            }
            packet.set_stream(self.stream_index);
            packet.rescale_ts(self.encoder_time_base, self.output_time_base);
            packet
                .write_interleaved(output)
                .map_err(|error| format!("write Opus packet: {error}"))?;
        }
        Ok(())
    }
}

fn channel_layout(channels: u16) -> Result<ff::ChannelLayout, String> {
    match channels {
        1 => Ok(ff::ChannelLayout::MONO),
        2 => Ok(ff::ChannelLayout::STEREO),
        // Opus mapping family 1 uses the Vorbis order whose rear pair maps to
        // FFmpeg's 5.1(back), not its separate 5.1(side) layout.
        6 => Ok(ff::ChannelLayout::_5POINT1_BACK),
        other => Err(format!("unsupported fixture channel count {other}")),
    }
}

fn fill_samples(frame: &mut ff::frame::Audio, first_sample: usize, channels: u16) {
    let channels = usize::from(channels);
    let sample_count = frame.samples();
    let bytes = frame.data_mut(0);
    for sample in 0..sample_count {
        let time = (first_sample + sample) as f32 / SAMPLE_RATE as f32;
        for channel in 0..channels {
            let frequency = 220.0 + channel as f32 * 55.0;
            let value = (time * frequency * std::f32::consts::TAU).sin() * 0.2;
            let offset = (sample * channels + channel) * std::mem::size_of::<f32>();
            bytes[offset..offset + 4].copy_from_slice(&value.to_ne_bytes());
        }
    }
}
