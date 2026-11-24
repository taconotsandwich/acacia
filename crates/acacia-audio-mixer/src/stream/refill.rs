use crate::stream::diagnostics::AudioDiagnosticsInternal;

use crate::voice::stream::StreamingVoiceProducerInternal;
use std::ops::Range;

use acacia_audio_codec::stream::decoder::AudioDecoder;

use acacia_audio_codec::stream::decoder::storage::PreparedDecoder;

use acacia_audio_codec::stream::source::ReadLimit;

use super::storage::DecodeInput;

use crate::stream::diagnostics::AudioDiagnostics;

use crate::voice::stream::StreamingVoiceProducer;
use acacia_audio_core::AudioError;

#[cfg(feature = "test-support")]
pub mod configure;
#[cfg(not(feature = "test-support"))]
mod configure;
pub(super) use configure::PreparedStreamPolicy;
test_access! {

pub(super) struct DecodedStream {
    read_limit: ReadLimit,
    decoded_frames: u64,
    refill_count: u64,
    requested_capacity: usize,
    replacement: Option<crate::voice::stream::resize::PreparedStreamBuffer>,
    restart: Option<(std::sync::Arc<super::restart::RestartSignal>, u64, u64)>,
    buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions,
    producer: StreamingVoiceProducer,
    decoder: Option<Box<dyn AudioDecoder>>,
    looping: bool,
    loop_region: Option<Range<u64>>,
    source_position: u64,
    ended: bool,
    input: DecodeInput,
}
}

impl DecodedStream {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn open(
        prepared: PreparedDecoder,
        source_rate: u32,
        start_frame: u64,
        looping: bool,
        loop_region: Option<Range<u64>>,
        mut producer: StreamingVoiceProducer,
        buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions,
        input: DecodeInput,
        diagnostics: &AudioDiagnostics,
    ) -> Self {
        producer.set_prebuffer_percent(buffers.prebuffer_percent);
        let read_limit = prepared.read_limit();
        let result = prepared
            .open(buffers.read_chunk_bytes)
            .and_then(|mut decoder| {
                if decoder.sample_rate() != source_rate
                    || producer.sample_rate() != source_rate
                    || decoder.channels() != producer.channels()
                {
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
            read_limit,
            decoded_frames: 0,
            refill_count: 0,
            requested_capacity: producer.capacity_frames(),
            replacement: None,
            restart: None,
            buffers,
            producer,
            decoder,
            looping,
            loop_region,
            source_position: start_frame,
            ended: false,
            input,
        }
    }

    pub(super) fn released(&self) -> bool {
        self.producer.consumer_released()
    }

    pub(super) fn ready(&self) -> bool {
        self.decoder.is_none()
            || self.ended
            || self.producer.buffered_frames() >= self.prebuffer_frames()
    }

    pub(super) fn finish(&mut self) {
        self.ended = true;
        self.producer.finish();
        if self.restart.is_none() {
            self.decoder = None;
        }
        self.input.samples.clear();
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
        self.input.samples.clear();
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

    pub(super) fn pump(&mut self, budget: usize, manual: bool) -> Result<usize, AudioError> {
        self.service_buffers();
        self.service_restart()?;
        if self.ended && self.input.samples.is_empty() {
            return Ok(0);
        }
        let target = if manual {
            self.effective_target_capacity()
        } else {
            acacia_audio_codec::stream::buffers::threshold_frames(
                self.effective_target_capacity(),
                self.buffers.refill_percent,
            )
        };
        let needed = target.saturating_sub(self.producer.buffered_frames());
        if needed == 0 {
            return Ok(0);
        }
        let Some(decoder) = self.decoder.as_mut() else {
            return Ok(0);
        };
        let channels = usize::from(self.producer.channels());
        let old_frames = self.input.samples.len() / channels;
        let requested = (self.buffers.decode_frames as usize)
            .saturating_sub(old_frames)
            .min(needed.saturating_sub(old_frames))
            .min(budget);
        let mut decoded = 0;
        let mut restarted = false;
        self.input
            .samples
            .resize((old_frames + requested) * channels, 0.0);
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
                decoder.decode(&mut self.input.samples[start..], count)?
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
            // Exact refill targets may end precisely at EOF. Publish completion
            // with the final PCM instead of waiting for space for another read.
            let end = self
                .loop_region
                .as_ref()
                .map(|region| region.end)
                .or_else(|| decoder.total_frames());
            if !self.looping && end.is_some_and(|end| self.source_position >= end) {
                self.ended = true;
            }
            restarted = false;
            decoded += frames;
        }
        self.input
            .samples
            .truncate((old_frames + decoded) * channels);
        let available = self.input.samples.len() / channels;
        for sample in &mut self.input.samples {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
        let written = self
            .producer
            .write_interleaved(&self.input.samples[..available.min(needed) * channels]);
        self.decoded_frames = self.decoded_frames.saturating_add(decoded as u64);
        self.refill_count = self.refill_count.saturating_add(u64::from(written > 0));
        self.input.samples.copy_within(written * channels.., 0);
        self.input
            .samples
            .truncate((available - written) * channels);
        if self.ended && self.input.samples.is_empty() {
            self.finish();
        }
        Ok(if manual {
            decoded.max(written.min(budget))
        } else {
            decoded
        })
    }
}
