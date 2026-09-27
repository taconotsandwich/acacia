use std::ops::Range;

use super::decoder::{AudioDecoder, open_decoder};
use super::source::StreamSource;
use crate::mixer::diagnostics::AudioDiagnostics;
use crate::resample::{ResampleSpec, convert_source_format_into};
use crate::voice::stream::StreamingVoiceProducer;
use crate::{AudioCodec, AudioError};

pub(super) struct DecodedStream {
    restart: Option<(std::sync::Arc<super::restart::RestartSignal>, u64, u64)>,
    decode_frames: usize,
    producer: StreamingVoiceProducer,
    decoder: Option<Box<dyn AudioDecoder>>,
    looping: bool,
    loop_region: Option<Range<u64>>,
    source_position: u64,
    ended: bool,
    input: Vec<f32>,
    output: Vec<f32>,
    phase_numerator: u64,
    history: crate::resample::ResampleHistory,
    resample: crate::resample::ResampleScratch,
}

impl DecodedStream {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn open(
        source: StreamSource,
        codec: AudioCodec,
        source_rate: u32,
        start_frame: u64,
        looping: bool,
        loop_region: Option<Range<u64>>,
        mut producer: StreamingVoiceProducer,
        decode_frames: usize,
        diagnostics: &AudioDiagnostics,
    ) -> Self {
        crate::resample::prepare_resampling();
        let channels = usize::from(producer.channels());
        let result = open_decoder(codec, source).and_then(|mut decoder| {
            if decoder.sample_rate() != source_rate || decoder.channels() != producer.channels() {
                return Err(AudioError::InvalidClipMetadata);
            }
            decoder.seek(start_frame)?;
            Ok(decoder)
        });
        let decoder = match result {
            Ok(decoder) => Some(decoder),
            Err(_) => {
                diagnostics.reject_voice();
                producer.finish();
                None
            }
        };
        Self {
            restart: None,
            decode_frames,
            producer,
            decoder,
            looping,
            loop_region,
            source_position: start_frame,
            ended: false,
            input: Vec::with_capacity(
                (decode_frames + crate::resample::MAX_FILTER_LOOKAHEAD) * channels,
            ),
            output: Vec::with_capacity(decode_frames * channels),
            phase_numerator: 0,
            history: Default::default(),
            resample: Default::default(),
        }
    }

    pub(super) fn released(&self) -> bool {
        self.producer.consumer_released()
    }

    pub(super) fn ready(&self) -> bool {
        self.decoder.is_none()
            || self.producer.buffered_frames() >= self.producer.capacity_frames().div_ceil(4)
    }

    pub(super) fn finish(&mut self) {
        self.ended = true;
        self.producer.finish();
        if self.restart.is_none() {
            self.decoder = None;
        }
        self.input.clear();
    }

    pub(super) fn set_restart(
        &mut self,
        signal: Option<std::sync::Arc<super::restart::RestartSignal>>,
        frame: u64,
    ) {
        self.restart = signal.map(|signal| {
            let request = signal.requested();
            signal.publish(request, self.producer.generation());
            (signal, request, frame)
        });
    }

    fn service_restart(&mut self) -> Result<(), AudioError> {
        let Some((signal, handled, frame)) = &mut self.restart else {
            return Ok(());
        };
        let requested = signal.requested();
        if *handled == requested {
            return Ok(());
        }
        let generation = self.producer.flush();
        self.input.clear();
        self.output.clear();
        self.history.clear();
        self.phase_numerator = 0;
        self.source_position = *frame;
        self.ended = false;
        let result = self
            .decoder
            .as_mut()
            .ok_or(AudioError::InvalidClipMetadata)
            .and_then(|decoder| decoder.seek(*frame));
        *handled = requested;
        signal.publish(requested, generation);
        result.map(|_| ())
    }

    pub(super) fn pump(&mut self, budget: usize) -> Result<usize, AudioError> {
        self.service_restart()?;
        if self.ended && self.input.is_empty() {
            return Ok(0);
        }
        let Some(decoder) = self.decoder.as_mut() else {
            return Ok(0);
        };
        if self.producer.buffered_frames() >= self.producer.capacity_frames().div_ceil(2) {
            return Ok(0);
        }
        let channels = usize::from(self.producer.channels());
        let source_rate = decoder.sample_rate();
        let output_rate = self.producer.sample_rate();
        let old_frames = self.input.len() / channels;
        // The filter's retained lookahead is separate from the decode quantum.
        // A quantum shorter than that lookahead must still make forward progress.
        let requested = (self.decode_frames + crate::resample::MAX_FILTER_LOOKAHEAD)
            .saturating_sub(old_frames)
            .min(budget);
        let mut decoded = 0;
        let mut restarted = false;
        self.input.resize((old_frames + requested) * channels, 0.0);
        while decoded < requested && !self.ended {
            let count = self
                .loop_region
                .as_ref()
                .map_or(requested - decoded, |region| {
                    // The cap is a `usize`, so the capped count fits one.
                    region
                        .end
                        .saturating_sub(self.source_position)
                        .min((requested - decoded) as u64) as usize
                });
            let start = (old_frames + decoded) * channels;
            let frames = if count == 0 {
                0
            } else {
                decoder.decode(&mut self.input[start..], count)?
            };
            if frames == 0 {
                let loop_start = self.loop_region.as_ref().map_or(0, |region| region.start);
                if self.looping && !restarted && decoder.seek(loop_start).is_ok() {
                    self.source_position = loop_start;
                    restarted = true;
                    continue;
                }
                self.ended = true;
                break;
            }
            self.source_position = self.source_position.saturating_add(frames as u64);
            restarted = false;
            decoded += frames;
        }
        self.input.truncate((old_frames + decoded) * channels);
        let available = self.input.len() / channels;
        let direct = source_rate == output_rate && self.phase_numerator == 0;
        let usable = if self.ended || direct {
            available
        } else {
            available.saturating_sub(crate::resample::filter_lookahead(
                f64::from(source_rate),
                output_rate,
                self.phase_numerator as f64 / f64::from(output_rate),
            ))
        };
        let remaining =
            (usable as u64 * u64::from(output_rate)).saturating_sub(self.phase_numerator);
        let output_frames = (remaining.div_ceil(u64::from(source_rate)) as usize)
            .min(self.decode_frames)
            .min(self.producer.writable_frames());
        convert_source_format_into(
            &self.input,
            ResampleSpec {
                history: self.history.samples(),
                input_channels: channels,
                source_rate: f64::from(source_rate).into(),
                output_rate,
                source_phase: self.phase_numerator as f64 / f64::from(output_rate),
                output_channels: channels,
                max_output_frames: output_frames,
            },
            &mut self.output,
            &mut self.resample,
        );
        for sample in &mut self.output {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
        let written = self.producer.write_interleaved(&self.output);
        self.phase_numerator += written as u64 * u64::from(source_rate);
        let consumed = ((self.phase_numerator / u64::from(output_rate)) as usize).min(available);
        self.history.advance(&self.input, consumed, channels);
        self.input.copy_within(consumed * channels.., 0);
        self.input.truncate((available - consumed) * channels);
        self.phase_numerator -= consumed as u64 * u64::from(output_rate);
        if self.ended && self.input.is_empty() {
            self.finish();
        }
        Ok(decoded)
    }
}
