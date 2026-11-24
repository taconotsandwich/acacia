use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::resample::{MAX_FILTER_LOOKAHEAD, snap_source_frame};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_effects::time_pitch::TimePitchProcessor;

use super::TimeStretchOptions;
use super::mapping::{SourceFrame, SourceMap};

#[cfg(feature = "test-support")]
pub mod state;
#[cfg(not(feature = "test-support"))]
mod state;

// Playback-rate conversion is bounded by 4x source sample rate and a 4x
// playback multiplier. The bounded queue retains input and sinc history
// across both single-frame conversion and native-rate buffered spans.
pub(crate) const PCM_CAPACITY: usize = MAX_FILTER_LOOKAHEAD + 16 + 8;
test_access! {

pub(crate) enum InputFrame {
    Frame { position: SourceFrame },
    End,
    Pending,
}
}

/// Prepared off-thread. Native PCM enters before playback-rate and device
/// sample-rate conversion, keeping those controls on the output clock.
pub struct PreparedTimeStretch {
    #[cfg(feature = "test-support")]
    pub options: TimeStretchOptions,
    #[cfg(not(feature = "test-support"))]
    pub(crate) options: TimeStretchOptions,
    pub(crate) channels: usize,
    pub(crate) sample_rate: u32,
    pub(crate) read_frame: u64,
    pub(crate) emitted_position: f64,
    core: TimePitchProcessor,
    input_frames: u64,
    source_end: Option<u64>,
    ended: bool,
    last_input: SourceFrame,
    pub(crate) mapping: SourceMap,
    samples: Vec<f32>,
    positions: Vec<f64>,
    next_position: f64,
    _storage: MemoryReservation,
}

impl std::fmt::Debug for PreparedTimeStretch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedTimeStretch")
            .field("options", &self.options)
            .field("channels", &self.channels)
            .field("read_frame", &self.read_frame)
            .field("input_frames", &self.input_frames)
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

impl PreparedTimeStretch {
    test_access! {

        pub(crate) fn reset(&mut self, read_frame: u64) {
            self.core.reset();
            self.mapping.reset();
            self.read_frame = read_frame;
            self.emitted_position = read_frame as f64;
            self.input_frames = 0;
            self.source_end = None;
            self.ended = false;
            self.last_input = SourceFrame::default();
            self.samples.clear();
            self.positions.clear();
            self.next_position = 0.0;
        }
    }

    pub(crate) fn samples(&self) -> &[f32] {
        &self.samples
    }

    pub(crate) fn ended(&self) -> bool {
        self.ended
    }

    pub(crate) fn available_frames(&self) -> usize {
        self.positions.len()
    }

    pub(crate) fn input_position(&self, processed_frame: f64) -> f64 {
        let frame = snap_source_frame(processed_frame);
        let index = frame.floor() as usize;
        let Some(&start) = self.positions.get(index) else {
            return self.next_position;
        };
        let end = self
            .positions
            .get(index + 1)
            .copied()
            .unwrap_or(self.next_position);
        start + (end - start) * frame.fract()
    }

    pub(crate) fn discard(&mut self, frames: usize) {
        let frames = frames.min(self.positions.len());
        self.samples.copy_within(frames * self.channels.., 0);
        self.samples
            .truncate(self.samples.len() - frames * self.channels);
        self.positions.copy_within(frames.., 0);
        self.positions.truncate(self.positions.len() - frames);
    }
    test_access! {

        /// Fill the bounded processed queue. A temporarily empty streaming source
        /// retains its analysis and PCM state for the next callback.
        pub(crate) fn fill(
            &mut self,
            frames: usize,
            transposition: Option<f32>,
            mut read: impl FnMut(&mut u64, &mut [f32]) -> InputFrame,
        ) {
            assert!(frames <= PCM_CAPACITY);
            let mut frame = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
            let frame = &mut frame[..self.channels];
            let pitch = transposition.map_or_else(
                || self.options.pitch_ratio(),
                |value| 2.0_f64.powf(f64::from(value) / 12.0),
            );
            while self.positions.len() < frames && !self.ended {
                if let Some(position) = self.core.pop(frame) {
                    if self
                        .source_end
                        .is_some_and(|end| position.frame >= end as f64)
                    {
                        self.ended = true;
                        break;
                    }
                    self.samples.extend_from_slice(frame);
                    self.positions.push(position.frame);
                    self.next_position = self
                        .source_end
                        .map_or(position.frame + position.step, |end| {
                            (position.frame + position.step).min(end as f64)
                        });
                    continue;
                }

                let position = if self.source_end.is_some() {
                    frame.fill(0.0);
                    self.last_input.silent_end()
                } else {
                    match read(&mut self.read_frame, frame) {
                        InputFrame::Frame { position } => position,
                        InputFrame::Pending => return,
                        InputFrame::End => {
                            self.source_end = Some(self.input_frames);
                            if self.input_frames == 0 {
                                self.ended = true;
                                return;
                            }
                            frame.fill(0.0);
                            self.last_input.silent_end()
                        }
                    }
                };
                let accepted = self.core.push(frame, f64::from(self.options.tempo), pitch);
                assert!(accepted, "drained processor accepts native input");
                self.mapping.push(self.input_frames, position);
                self.last_input = position;
                self.input_frames += 1;
            }
        }
    }
}

pub trait PreparedTimeStretchInternal: Sized {
    fn new(
        options: TimeStretchOptions,
        channels: usize,
        sample_rate: u32,
        memory: &AudioMemory,
    ) -> Result<Box<Self>, AudioError>;
}

impl PreparedTimeStretchInternal for PreparedTimeStretch {
    fn new(
        options: TimeStretchOptions,
        channels: usize,
        sample_rate: u32,
        memory: &AudioMemory,
    ) -> Result<Box<Self>, AudioError> {
        options.validate()?;
        if !(1..=acacia_audio_core::MAX_AUDIO_CHANNELS).contains(&channels) || sample_rate == 0 {
            return Err(AudioError::InvalidClipMetadata);
        }
        let bytes =
            size_of::<Self>() + PCM_CAPACITY * (channels * size_of::<f32>() + size_of::<f64>());
        let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        let mapping = SourceMap::new(memory)?;
        let core = TimePitchProcessor::new(
            channels,
            sample_rate,
            options.quality.window_frames(),
            memory,
        )?;
        Ok(Box::new(Self {
            options,
            channels,
            sample_rate,
            read_frame: 0,
            emitted_position: 0.0,
            core,
            input_frames: 0,
            source_end: None,
            ended: false,
            last_input: SourceFrame::default(),
            mapping,
            samples: Vec::with_capacity(PCM_CAPACITY * channels),
            positions: Vec::with_capacity(PCM_CAPACITY),
            next_position: 0.0,
            _storage: storage,
        }))
    }
}
