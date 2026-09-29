//! Rate and channel conversion between the device format and the delivered
//! format, driven from the ring the way streamed voices drive theirs.

use crate::resample::{
    self, PreparedResampleHistory, ResampleHistory, ResampleScratch, ResampleSpec,
    convert_source_format_into,
};
use crate::{AudioError, AudioPcmFormat};

use super::ring::CaptureReader;
use super::timestamp::CaptureBlock;
use super::{AudioInputFormat, AudioPcmRead};
use std::collections::VecDeque;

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
}

impl Converter {
    pub(crate) fn new(
        source_rate: u32,
        output_rate: u32,
        input_channels: u16,
        output_channels: u16,
    ) -> Result<Self, AudioError> {
        Self::validate(source_rate, output_rate, input_channels, output_channels)?;
        resample::prepare_resampling();
        Ok(Self {
            source_rate,
            output_rate,
            input_channels: usize::from(input_channels),
            output_channels: usize::from(output_channels),
            history: ResampleHistory::new(PreparedResampleHistory::new(input_channels)?),
            scratch: ResampleScratch::default(),
            phase: 0.0,
            staged: Vec::new(),
            converted: Vec::new(),
            stamps: VecDeque::new(),
            stamp_offset: 0,
        })
    }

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
            crate::pcm::validate_format(AudioPcmFormat {
                sample_rate,
                channels,
            })?;
        }
        Ok(())
    }

    /// The converter a capture needs, or `None` when the device already
    /// delivers the requested format and frames can pass straight through.
    pub(crate) fn between(format: &AudioInputFormat) -> Result<Option<Self>, AudioError> {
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
        )
        .map(Some)
    }

    /// Convert one continuous span, preserving the timestamp of its first
    /// frame. A gap flushes the old filter tail before starting a new span.
    pub(crate) fn read(&mut self, reader: &mut CaptureReader, out: &mut [f32]) -> AudioPcmRead {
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
                self.history.clear();
                self.phase = 0.0;
            }
            let start = self.staged.len();
            self.staged.resize(need * input_channels, 0.0);
            let got = reader.pop_frames(&mut self.staged[start..]);
            self.staged.truncate(start + got.frames * input_channels);
            if got.frames == 0 {
                break;
            }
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
