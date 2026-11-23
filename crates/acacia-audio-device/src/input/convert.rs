//! Rate and channel conversion between the device format and the delivered
//! format, driven from the ring the way streamed voices drive theirs.

use acacia_audio_core::PreparedResampleHistoryInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::resample::{
    self, PreparedResampleHistory, ResampleHistory, ResampleScratch, ResampleSpec,
    convert_source_format_into,
};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_mixer::input::timestamp::AudioPcmReadInternal;
use acacia_audio_mixer::pcm::AudioPcmFormat;

use acacia_audio_mixer::input::ring::CaptureReader;
use acacia_audio_mixer::input::timestamp::CaptureBlock;
use acacia_audio_mixer::{input::timestamp::AudioPcmRead, input::types::AudioInputFormat};
use std::collections::VecDeque;

const CHUNK_FRAMES: usize = 256;
test_access! {

pub(crate) struct Converter {
    source_rate: u32,
    output_rate: u32,
    input_channels: usize,
    output_channels: usize,
    history: ResampleHistory,
    scratch: ResampleScratch,
    phase: f64,
    /// Device frames pulled from the ring and not yet consumed by the filter.
    staged: Vec<f32>,
    converted: Vec<f32>,
    stamps: VecDeque<CaptureBlock>,
    stamp_offset: usize,
    _reservation: Option<MemoryReservation>,
}
}

impl Converter {
    test_access! {
        pub(crate) fn new(
            source_rate: u32,
            output_rate: u32,
            input_channels: u16,
            output_channels: u16,
            memory: Option<&AudioMemory>,
        ) -> Result<Self, AudioError> {
            Self::validate(source_rate, output_rate, input_channels, output_channels)?;
            let capacity_frames = resample::streaming_input_frames(
                CHUNK_FRAMES,
                1.0,
                f64::from(source_rate),
                output_rate,
            )
            .saturating_add(CHUNK_FRAMES);
            if capacity_frames > 65_536 {
                return Err(AudioError::InvalidParameter {
                    name: "input conversion",
                    reason: "sample-rate ratio exceeds conversion capacity",
                });
            }
            let bytes = capacity_frames
                * (usize::from(input_channels) * size_of::<f32>() + size_of::<CaptureBlock>())
                + CHUNK_FRAMES * usize::from(output_channels) * size_of::<f32>()
                + ResampleScratch::storage_bytes()
                + PreparedResampleHistory::storage_bytes(input_channels);
            let mut reservation = memory
                .map(|memory| memory.reserve(AudioMemoryCategory::Streams, bytes as u64))
                .transpose()?;
            let mut scratch = ResampleScratch::new(&memory.cloned().unwrap_or_default())?;
            scratch.prepare_rate(f64::from(source_rate) / f64::from(output_rate));
            Ok(Self {
                source_rate,
                output_rate,
                input_channels: usize::from(input_channels),
                output_channels: usize::from(output_channels),
                history: ResampleHistory::new(PreparedResampleHistory::from_admitted(
                    input_channels,
                    reservation.as_mut().map(|storage| {
                        storage.split(PreparedResampleHistory::storage_bytes(input_channels) as u64)
                    }),
                )?),
                scratch,
                phase: 0.0,
                staged: Vec::with_capacity(capacity_frames * usize::from(input_channels)),
                converted: Vec::with_capacity(CHUNK_FRAMES * usize::from(output_channels)),
                stamps: VecDeque::with_capacity(capacity_frames),
                stamp_offset: 0,
                _reservation: reservation,
            })
        }
    }

    test_access! {

        fn validate(
            source_rate: u32,
            output_rate: u32,
            input_channels: u16,
            output_channels: u16,
        ) -> Result<(), AudioError> {
            for (sample_rate, channels) in [
                (source_rate, input_channels),
                (output_rate, output_channels),
            ] {
                acacia_audio_mixer::pcm::validate_format(AudioPcmFormat {
                    sample_rate,
                    channels,
                })?;
            }
            Ok(())
        }
    }
    test_access! {


        /// The converter a capture needs, or `None` when the device already
        /// delivers the requested format and frames can pass straight through.
        pub(crate) fn between(
            format: &AudioInputFormat,
            memory: Option<&AudioMemory>,
        ) -> Result<Option<Self>, AudioError> {
            Self::validate(
                format.capture_sample_rate,
                format.sample_rate,
                format.capture_channels,
                format.channels,
            )?;
            if format.capture_sample_rate == format.sample_rate
                && format.capture_channels == format.channels
            {
                return Ok(None);
            }
            Self::new(
                format.capture_sample_rate,
                format.sample_rate,
                format.capture_channels,
                format.channels,
                memory,
            )
            .map(Some)
        }
    }

    test_access! {

        /// Convert one continuous span, preserving the timestamp of its first
        /// frame. A gap flushes the old filter tail before starting a new span.
        pub(crate) fn read(&mut self, reader: &mut CaptureReader, out: &mut [f32]) -> AudioPcmRead {
            let want = out.len() / self.output_channels;
            let mut result = AudioPcmRead::default();
            while result.frames < want {
                let frames = (want - result.frames).min(CHUNK_FRAMES);
                let start = result.frames * self.output_channels;
                let end = start + frames * self.output_channels;
                let read = self.read_chunk(reader, &mut out[start..end], result.frames != 0);
                if read.frames == 0 {
                    break;
                }
                if result.frames == 0 {
                    result = read;
                } else {
                    result.frames += read.frames;
                }
            }
            result
        }
    }

    fn read_chunk(
        &mut self,
        reader: &mut CaptureReader,
        out: &mut [f32],
        continuing: bool,
    ) -> AudioPcmRead {
        let (source_rate, output_rate) = (f64::from(self.source_rate), self.output_rate);
        let (input_channels, output_channels) = (self.input_channels, self.output_channels);
        let want = out.len() / output_channels;
        let need = resample::streaming_input_frames(want, self.phase, source_rate, output_rate);
        if want == 0 {
            return AudioPcmRead::default();
        }
        let mut boundary = false;
        while self.staged.len() / input_channels < need {
            let Some(next) = reader.peek() else {
                break;
            };
            if next.discontinuous {
                if !self.staged.is_empty() {
                    boundary = true;
                    break;
                }
                if continuing {
                    return AudioPcmRead::default();
                }
                self.history.clear();
                self.phase = 0.0;
            }
            let start = self.staged.len();
            debug_assert!(need * input_channels <= self.staged.capacity());
            self.staged.resize(need * input_channels, 0.0);
            let got = reader.pop_frames(&mut self.staged[start..]);
            self.staged.truncate(start + got.frames * input_channels);
            if got.frames == 0 {
                break;
            }
            debug_assert!(self.stamps.len() < self.stamps.capacity());
            self.stamps.push_back(CaptureBlock {
                timestamp: got,
                frames: got.frames,
            });
        }
        let staged = self.staged.len() / input_channels;
        let lookahead = if boundary {
            0
        } else {
            resample::filter_lookahead(source_rate, output_rate, self.phase)
        };
        let usable = staged.saturating_sub(lookahead);
        let available =
            resample::available_output_frames(usable, self.phase, source_rate, output_rate);
        let max_output_frames = want.min(available);
        if max_output_frames == 0 {
            return AudioPcmRead::default();
        }
        let stamp = self
            .stamps
            .front_mut()
            .expect("staged frames carry timestamps");
        let mut result = stamp
            .timestamp
            .advance(self.stamp_offset as f64 + self.phase, self.source_rate);
        if self.stamp_offset == 0 {
            result.dropped_frames = stamp.timestamp.dropped_frames;
            result.discontinuous = stamp.timestamp.discontinuous;
            stamp.timestamp.dropped_frames = 0;
            stamp.timestamp.discontinuous = false;
        }
        convert_source_format_into(
            &self.staged,
            ResampleSpec {
                mix_matrix: None,
                render_samples: true,
                history: self.history.samples(),
                input_channels,
                source_rate: source_rate.into(),
                output_rate,
                source_phase: self.phase,
                output_channels,
                max_output_frames,
            },
            &mut self.converted,
            &mut self.scratch,
        );
        let rendered = self.converted.len() / output_channels;
        out[..rendered * output_channels].copy_from_slice(&self.converted);
        let next_source = resample::snap_source_frame(
            self.phase + rendered as f64 * source_rate / f64::from(output_rate),
        );
        let consumed = (next_source.floor() as usize).min(staged);
        self.history.advance(&self.staged, consumed, input_channels);
        self.phase = next_source - consumed as f64;
        self.staged.drain(..consumed * input_channels);
        let mut advance = consumed;
        while advance > 0 {
            let front = self
                .stamps
                .front()
                .expect("consumed frames carry timestamps");
            let remaining = front.frames - self.stamp_offset;
            if advance < remaining {
                self.stamp_offset += advance;
                break;
            }
            advance -= remaining;
            self.stamps.pop_front();
            self.stamp_offset = 0;
        }
        result.frames = rendered;
        result
    }
}
