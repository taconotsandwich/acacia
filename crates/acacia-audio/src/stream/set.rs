use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::mixer::diagnostics::AudioDiagnostics;
use crate::resample::{convert_source_format_into, ResampleSpec};
use crate::voice::stream::StreamingVoiceProducer;
use crate::{AudioCodec, AudioError};

use super::decoder::{open_decoder, AudioDecoder};
use super::source::StreamSource;

pub(crate) const DECODE_FRAMES: usize = 1024;

pub(crate) struct StreamPermit(Arc<AtomicUsize>);

impl StreamPermit {
    pub(crate) fn acquire(count: &Arc<AtomicUsize>, capacity: usize) -> Result<Self, AudioError> {
        count
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < capacity).then_some(count + 1)
            })
            .map_err(|_| AudioError::NoVoiceSlot)?;
        Ok(Self(Arc::clone(count)))
    }
}

impl Drop for StreamPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(crate) struct StreamRequest {
    pub(crate) source: StreamSource,
    pub(crate) codec: AudioCodec,
    pub(crate) source_rate: u32,
    pub(crate) start_frame: u64,
    pub(crate) looping: bool,
    pub(crate) producer: StreamingVoiceProducer,
    pub(crate) permit: StreamPermit,
}

struct OpenStream {
    producer: StreamingVoiceProducer,
    decoder: Option<Box<dyn AudioDecoder>>,
    _permit: StreamPermit,
    looping: bool,
    ended: bool,
    input: Vec<f32>,
    output: Vec<f32>,
    phase_numerator: u64,
}

impl OpenStream {
    fn open(request: StreamRequest, diagnostics: &AudioDiagnostics) -> Self {
        let StreamRequest {
            source,
            codec,
            source_rate,
            start_frame,
            looping,
            mut producer,
            permit,
        } = request;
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
            producer,
            decoder,
            _permit: permit,
            looping,
            ended: false,
            input: Vec::with_capacity((DECODE_FRAMES + 2) * channels),
            output: Vec::with_capacity(DECODE_FRAMES * channels),
            phase_numerator: 0,
        }
    }

    fn finish(&mut self) {
        self.producer.finish();
        self.decoder = None;
        self.input.clear();
    }

    fn pump(&mut self, budget: usize) -> Result<usize, AudioError> {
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
        let requested = DECODE_FRAMES.saturating_sub(old_frames).min(budget);
        let mut decoded = 0;
        let mut restarted = false;
        self.input.resize((old_frames + requested) * channels, 0.0);
        while decoded < requested && !self.ended {
            let start = (old_frames + decoded) * channels;
            let frames = decoder.decode(&mut self.input[start..], requested - decoded)?;
            if frames == 0 {
                if self.looping && !restarted && decoder.seek(0).is_ok() {
                    restarted = true;
                    continue;
                }
                self.ended = true;
                break;
            }
            restarted = false;
            decoded += frames;
        }
        self.input.truncate((old_frames + decoded) * channels);
        let available = self.input.len() / channels;
        let direct = source_rate == output_rate && self.phase_numerator == 0;
        let usable = if self.ended || direct {
            available
        } else {
            available.saturating_sub(1)
        };
        let remaining =
            (usable as u64 * u64::from(output_rate)).saturating_sub(self.phase_numerator);
        let output_frames = (remaining.div_ceil(u64::from(source_rate)) as usize)
            .min(DECODE_FRAMES)
            .min(self.producer.writable_frames());
        convert_source_format_into(
            &self.input,
            ResampleSpec {
                input_channels: channels,
                source_rate,
                output_rate,
                source_phase: self.phase_numerator as f64 / f64::from(output_rate),
                output_channels: channels,
                max_output_frames: output_frames,
            },
            &mut self.output,
        );
        for sample in &mut self.output {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
        let written = self.producer.write_interleaved(&self.output);
        self.phase_numerator += written as u64 * u64::from(source_rate);
        let consumed = ((self.phase_numerator / u64::from(output_rate)) as usize).min(available);
        self.input.copy_within(consumed * channels.., 0);
        self.input.truncate((available - consumed) * channels);
        self.phase_numerator -= consumed as u64 * u64::from(output_rate);
        if self.ended && self.input.is_empty() {
            self.finish();
        }
        Ok(decoded)
    }
}

pub(crate) struct StreamSet {
    slots: Box<[Option<OpenStream>]>,
    next: usize,
    diagnostics: AudioDiagnostics,
}

impl StreamSet {
    pub(crate) fn new(capacity: usize, diagnostics: AudioDiagnostics) -> Self {
        Self {
            slots: (0..capacity.max(1)).map(|_| None).collect(),
            next: 0,
            diagnostics,
        }
    }

    pub(crate) fn open(&mut self, request: StreamRequest) {
        if request.producer.consumer_released() {
            return;
        }
        let slot = self
            .slots
            .iter_mut()
            .find(|slot| slot.is_none())
            .expect("a stream permit reserves a slot before enqueueing");
        *slot = Some(OpenStream::open(request, &self.diagnostics));
    }

    pub(crate) fn pump(&mut self, mut budget_frames: usize) {
        for offset in 0..self.slots.len() {
            let index = (self.next + offset) % self.slots.len();
            let Some(stream) = &mut self.slots[index] else {
                continue;
            };
            if stream.producer.consumer_released() {
                self.slots[index] = None;
                continue;
            }
            if budget_frames > 0 {
                match stream.pump(budget_frames.min(DECODE_FRAMES)) {
                    Ok(decoded) => budget_frames -= decoded,
                    Err(_) => {
                        self.diagnostics.reject_voice();
                        stream.finish();
                    }
                }
            }
        }
        self.next = (self.next + 1) % self.slots.len();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn finish_all(&mut self) {
        for stream in self.slots.iter_mut().flatten() {
            stream.finish();
        }
    }

    #[cfg(any(not(target_arch = "wasm32"), test))]
    pub(crate) fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }
}

#[cfg(all(test, feature = "wav"))]
#[path = "../tests/stream/set.rs"]
mod tests;
