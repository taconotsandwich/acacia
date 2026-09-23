//! Rate and channel conversion between the device format and the delivered
//! format, driven from the ring the way streamed voices drive theirs.

use crate::AudioError;
use crate::resample::{
    self, ResampleHistory, ResampleScratch, ResampleSpec, convert_source_format_into,
};

use super::ring::CaptureReader;
use super::{AudioInputFormat, MAX_CHANNELS};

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
}

impl Converter {
    pub(crate) fn new(
        source_rate: u32,
        output_rate: u32,
        input_channels: usize,
        output_channels: usize,
    ) -> Self {
        resample::prepare_resampling();
        Self {
            source_rate,
            output_rate,
            input_channels: input_channels.max(1),
            output_channels: output_channels.max(1),
            history: ResampleHistory::default(),
            scratch: ResampleScratch::default(),
            phase: 0.0,
            staged: Vec::new(),
            converted: Vec::new(),
        }
    }

    /// The converter a capture needs, or `None` when the device already
    /// delivers the requested format and frames can pass straight through.
    pub(crate) fn between(format: &AudioInputFormat) -> Result<Option<Self>, AudioError> {
        if format.device_sample_rate == format.sample_rate
            && format.device_channels == format.channels
        {
            return Ok(None);
        }
        if format.device_channels > MAX_CHANNELS {
            return Err(AudioError::TooManyChannels {
                channels: format.device_channels,
                max_channels: MAX_CHANNELS,
            });
        }
        Ok(Some(Self::new(
            format.device_sample_rate,
            format.sample_rate,
            usize::from(format.device_channels),
            usize::from(format.channels),
        )))
    }

    /// Convert what the ring holds into `out` and return the frames written.
    /// Frames still inside the filter's lookahead wait for the next block.
    pub(crate) fn read(&mut self, reader: &mut CaptureReader, out: &mut [f32]) -> usize {
        let want = out.len() / self.output_channels;
        let mut written = 0;
        while written < want {
            let start = written * self.output_channels;
            let end = want * self.output_channels;
            let produced = self.step(reader, &mut out[start..end]);
            if produced == 0 {
                break;
            }
            written += produced;
        }
        written
    }

    fn step(&mut self, reader: &mut CaptureReader, out: &mut [f32]) -> usize {
        let (source_rate, output_rate) = (self.source_rate, self.output_rate);
        let (input_channels, output_channels) = (self.input_channels, self.output_channels);
        let want = out.len() / output_channels;
        let need = resample::streaming_input_frames(want, self.phase, source_rate, output_rate);
        if self.staged.len() / input_channels < need {
            let start = self.staged.len();
            self.staged.resize(need * input_channels, 0.0);
            let got = reader.pop_frames(&mut self.staged[start..]);
            self.staged.truncate(start + got * input_channels);
        }
        let staged = self.staged.len() / input_channels;
        let usable = staged.saturating_sub(resample::filter_lookahead(
            source_rate,
            output_rate,
            self.phase,
        ));
        let available =
            resample::available_output_frames(usable, self.phase, source_rate, output_rate);
        let max_output_frames = want.min(available);
        if max_output_frames == 0 {
            return 0;
        }
        convert_source_format_into(
            &self.staged,
            ResampleSpec {
                history: self.history.samples(),
                input_channels,
                source_rate,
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
            self.phase + rendered as f64 * f64::from(source_rate) / f64::from(output_rate),
        );
        let consumed = (next_source.floor() as usize).min(staged);
        self.history.advance(&self.staged, consumed, input_channels);
        self.phase = next_source - consumed as f64;
        self.staged.drain(..consumed * input_channels);
        rendered
    }
}
