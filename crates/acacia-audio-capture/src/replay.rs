use acacia_audio_capture_api::AudioRecordedRenderBlock;
use acacia_audio_core::memory::AudioMemoryInternal;
use std::collections::VecDeque;

use super::RecordedAudioCommand;
use super::commands::EncodedCommand;
use super::{AudioCommandApplication, AudioCommandCaptureLog, AudioCommandDisposition};
use acacia_audio_core::AudioError;
use acacia_audio_mixer::mixer::MixerEngine;

#[cfg(feature = "test-support")]
pub mod analysis;
#[cfg(not(feature = "test-support"))]
mod analysis;
#[cfg(feature = "test-support")]
pub mod validation;
#[cfg(not(feature = "test-support"))]
mod validation;

/// Offline, control-thread replay through the existing mixer. The recorded
/// blocks are rendered intact; caller read sizes do not change DSP boundaries.
pub struct AudioCommandReplay {
    mixer: MixerEngine,
    context: super::graph_replay::ReplayContext,
    commands: VecDeque<(AudioCommandApplication, EncodedCommand, bool)>,
    blocks: VecDeque<AudioRecordedRenderBlock>,
    block_buffer: Vec<f32>,
    buffered_samples: usize,
    read_sample: usize,
    next_block: u64,
    frame: u64,
    delivered: u64,
    total_frames: u64,
    channels: usize,
    layout: acacia_audio_core::SpeakerLayout,
    rate: u32,
    failed: bool,
    _buffer_reservation: acacia_audio_core::memory::MemoryReservation,
    _commands_reservation: acacia_audio_core::memory::MemoryReservation,
    _blocks_reservation: acacia_audio_core::memory::MemoryReservation,
}

impl AudioCommandReplay {
    pub fn new(
        mut log: AudioCommandCaptureLog<super::MixerCaptureDocument>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError> {
        let (channels, total_frames, max_frames) = validation::log(&log)?;
        let samples = max_frames
            .checked_mul(channels)
            .filter(|samples| *samples <= isize::MAX as usize / size_of::<f32>())
            .ok_or_else(|| invalid("replay PCM buffer exceeds the addressable range"))?;
        let buffer_reservation = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Streams,
            (samples * size_of::<f32>()) as u64,
        )?;
        let commands_reservation = reserve_queue::<(AudioCommandApplication, EncodedCommand, bool)>(
            log.commands.len(),
            memory,
        )?;
        let blocks_reservation =
            reserve_queue::<AudioRecordedRenderBlock>(log.render_blocks.capacity(), memory)?;
        let graphs = super::graph_replay::GraphReplayRegistry::new(&log, memory)?;
        let initial = log.checkpoint.take().expect("validated checkpoint");
        let base = initial.position;
        let analyzers = super::analyzers::AnalyzerReplayRegistry::new(
            &log.commands,
            std::mem::take(&mut log.analyzer_observations),
            Some(&initial),
            memory,
        )?;
        let streams = super::stream::StreamReplayRegistry::new(
            &log.commands,
            std::mem::take(&mut log.stream_observations),
            Some(&initial),
            memory,
        )?;
        let mut config = log.config;
        config.buffer_size = initial.limits.max_frames as u32;
        config.mix_layout = Some(initial.layout.clone());
        let layout = initial.layout.clone();
        let mut commands = VecDeque::with_capacity(log.commands.len());
        for record in log.commands {
            if record.disposition == AudioCommandDisposition::Discarded {
                continue;
            }
            if matches!(record.command, RecordedAudioCommand::Unavailable { .. }) {
                return Err(invalid("recording contains an unavailable replay recipe"));
            }
            let rejected = record.disposition == AudioCommandDisposition::Rejected;
            if rejected && !matches!(record.command, RecordedAudioCommand::Transition { .. }) {
                continue;
            }
            let at = record.application.expect("validated dispatch receipt");
            if !rejected {
                validation::command(&record.command, config.sample_rate)?;
            } else if let RecordedAudioCommand::Transition { transition } = &record.command
                && transition.old.len() > acacia_audio_voice::voice::group::MAX_GROUP_VOICES + 1
            {
                return Err(invalid("invalid rejected transition source count"));
            }
            commands.push_back((at, record.command.encode(memory)?, rejected));
        }
        let rate = config.sample_rate;
        let mut mixer = MixerEngine::new_with_diagnostics(&config, Default::default(), memory)?;
        mixer.prepare_render(initial.limits, rate)?;
        let schedule = acacia_audio_clock::clock::deadline::ReplaySchedule::new(
            std::sync::Arc::clone(&mixer.clock),
            memory,
        );
        let mut context = super::graph_replay::ReplayContext {
            analyzers,
            streams,
            schedule,
            graphs,
            decision_failure: acacia_audio_capture_api::ReplayFailure::new(memory)?,
        };
        crate::mixer_state::restore_checkpoint(&mut mixer, initial, &mut context)?;
        Ok(Self {
            mixer,
            context,
            commands,
            blocks: log.render_blocks.into(),
            block_buffer: vec![0.0; samples],
            buffered_samples: 0,
            read_sample: 0,
            next_block: base.render_block,
            frame: base.render_frame,
            delivered: 0,
            total_frames,
            channels,
            layout,
            rate,
            failed: false,
            _buffer_reservation: buffer_reservation,
            _commands_reservation: commands_reservation,
            _blocks_reservation: blocks_reservation,
        })
    }

    pub fn channels(&self) -> u16 {
        self.channels as u16
    }
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }
    pub fn position_frames(&self) -> u64 {
        self.delivered
    }
    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }
    pub fn is_finished(&self) -> bool {
        !self.failed
            && self.blocks.is_empty()
            && self.commands.is_empty()
            && self.read_sample == self.buffered_samples
    }

    /// Fill complete interleaved frames and return their count. The unused
    /// output suffix is zeroed. A render failure permanently stops this replay.
    pub fn render(&mut self, output: &mut [f32]) -> Result<usize, AudioError> {
        if self.failed {
            return Err(invalid("replay previously failed"));
        }
        if !output.len().is_multiple_of(self.channels) {
            return Err(invalid("output must contain whole interleaved frames"));
        }
        output.fill(0.0);
        let result = self.render_inner(output);
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    fn render_inner(&mut self, output: &mut [f32]) -> Result<usize, AudioError> {
        let mut written = 0;
        while written < output.len() {
            if self.read_sample == self.buffered_samples {
                self.dispatch()?;
                let Some(block) = self.blocks.pop_front() else {
                    break;
                };
                self.mixer.clock.set_replay_sample(block.dsp_sample);
                self.mixer.clock.set_paused(block.paused);
                self.buffered_samples = block.frames * self.channels;
                self.read_sample = 0;
                self.mixer.render(
                    &mut self.block_buffer[..self.buffered_samples],
                    block.frames,
                    self.channels,
                    self.rate,
                );
                self.mixer.drain_reclaims();
                if self.context.failed() {
                    return Err(invalid(
                        "runtime input does not match its recorded observation",
                    ));
                }
                self.frame += block.frames as u64;
                self.next_block += 1;
            }
            let count = (output.len() - written).min(self.buffered_samples - self.read_sample);
            output[written..written + count]
                .copy_from_slice(&self.block_buffer[self.read_sample..self.read_sample + count]);
            self.read_sample += count;
            written += count;
        }
        self.delivered += (written / self.channels) as u64;
        if self.blocks.is_empty() && self.read_sample == self.buffered_samples {
            self.dispatch()?;
            if self.commands.is_empty()
                && (!self.context.streams.complete() || !self.context.analyzers.complete())
            {
                return Err(invalid(
                    "recorded input observations remain after replay finished",
                ));
            }
        }
        Ok(written / self.channels)
    }

    fn dispatch(&mut self) -> Result<(), AudioError> {
        while self
            .commands
            .front()
            .is_some_and(|(at, _, _)| at.render_block == self.next_block)
        {
            let (at, encoded, rejected) = self.commands.pop_front().expect("front was checked");
            if at.render_frame != self.frame {
                return Err(invalid("command does not match its render boundary"));
            }
            self.mixer.clock.set_replay_sample(at.dsp_sample);
            self.mixer.drain_reclaims();
            let command = match encoded.decode() {
                RecordedAudioCommand::Transition { transition } if rejected => {
                    transition.prepare_rejected(self.rate, &self.context.graphs.memory)?
                }
                command => command.prepare(&self.layout, self.rate, &mut self.context)?,
            };
            self.mixer
                .apply_command(command)
                .map_err(|_| invalid("replay reclamation capacity exhausted"))?;
            // Retain the recipe reservation while preparing its replacement
            // resources, so dispatch cannot spend storage still being read.
            drop(encoded);
            if self.context.failed() {
                return Err(invalid(
                    "runtime input does not match its recorded observation",
                ));
            }
        }
        Ok(())
    }
}
test_access! {

pub(super) fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "command replay",
        reason,
    }
}
}

fn reserve_queue<T>(
    capacity: usize,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<acacia_audio_core::memory::MemoryReservation, AudioError> {
    let bytes = capacity
        .checked_mul(size_of::<T>())
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or_else(|| invalid("replay queue exceeds the addressable range"))?;
    memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes as u64)
}
