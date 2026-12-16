//! The parts a mixer control is built from, owned without a device.

use crate::control::MixerParts;
use acacia_audio_bank::{AudioBanks, AudioBanksInternal};
use acacia_audio_clock::DspClock;
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::processor::shared::AudioProcessors;
use acacia_audio_mixer::state::AudioCommandSender;
use acacia_audio_mixer::state::command_sink::CommandSink;
use acacia_audio_source_graph::MixerHost;
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
use std::sync::{Arc, OnceLock};

/// Sends every command straight to the queue.
struct Uncaptured;

impl acacia_audio_capture_api::CommandRecorder<AudioCommand> for Uncaptured {
    fn submit(
        &self,
        command: AudioCommand,
        _sample: u64,
        send: &mut dyn FnMut(AudioCommand) -> Result<(), AudioCommand>,
    ) -> Result<(), AudioCommand> {
        send(command)
    }
}

/// Unlimited memory, an empty bank registry, a clock at the configured rate
/// and a direct command queue.
pub struct MixerFixture {
    processors: OnceLock<AudioProcessors<MixerHost>>,
    banks: AudioBanks<MixerHost>,
    sender: CommandSink,
}

impl MixerFixture {
    pub fn new(sender: crossbeam_channel::Sender<AudioCommand>, config: &AudioMixerSettings) -> Self {
        let memory = AudioMemory::default();
        let clock = Arc::new(DspClock::new(config.sample_rate));
        Self {
            processors: OnceLock::new(),
            banks: AudioBanks::new(memory.clone()),
            sender: CommandSink {
                sender: AudioCommandSender::Direct(sender),
                diagnostics: AudioDiagnostics::default(),
                runtime: None,
                generation: 0,
                clock,
                memory,
                capture: Arc::new(Uncaptured),
            },
        }
    }

    pub fn memory(&self) -> AudioMemory {
        self.banks.memory()
    }

    pub fn banks(&self) -> &AudioBanks<MixerHost> {
        &self.banks
    }

    pub fn processors(&self) -> Result<&AudioProcessors<MixerHost>, AudioError> {
        AudioProcessors::get_or_prepare(&self.processors, &self.memory())
    }

    pub fn clock_handle(&self) -> Arc<DspClock> {
        Arc::clone(&self.sender.clock)
    }

    pub fn parts(&self) -> MixerParts<'_, MixerHost> {
        MixerParts {
            memory: self.memory(),
            resources: None,
            processors: &self.processors,
            banks: &self.banks,
            clock: self.clock_handle(),
            sender: self.sender.clone(),
        }
    }
}
