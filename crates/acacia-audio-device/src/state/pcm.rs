use super::AudioState;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::pcm::AudioPcmFormat;
use acacia_audio_mixer::pcm::AudioPcmOptions;
use acacia_audio_mixer::pcm::AudioPcmSubscription;

impl AudioState {
    /// Observe the voice after its effects, gain and spatialization, before
    /// bus routing and latency compensation. Paused voices produce no frames.
    pub fn subscribe_pcm(
        &mut self,
        voice: VoiceId,
        options: AudioPcmOptions,
    ) -> Result<AudioPcmSubscription, AudioError> {
        let memory = self.memory();
        self.attach_pcm(voice, |format, clock| {
            acacia_audio_mixer::pcm::subscribe(format, clock, options, Some(&memory))
        })
    }

    /// Record this source into bounded memory at its PCM subscription format.
    pub fn start_voice_recording(
        &mut self,
        voice: VoiceId,
        options: acacia_audio_mixer::pcm::recording::AudioRecordingOptions,
    ) -> Result<acacia_audio_mixer::pcm::recording::AudioRecording, AudioError> {
        let layout = self
            .mix_layout()
            .unwrap_or_else(|| self.runtime_config.resolved_mix_layout(2));
        let memory = self.memory();
        self.attach_pcm(voice, |format, _clock| {
            acacia_audio_mixer::pcm::recording::start(format, options, Some(layout), Some(&memory))
        })
    }

    fn attach_pcm<T>(
        &mut self,
        voice: VoiceId,
        create: impl FnOnce(
            AudioPcmFormat,
            std::sync::Arc<acacia_audio_mixer::clock::DspClock>,
        ) -> Result<(acacia_audio_mixer::pcm::Tap, T), AudioError>,
    ) -> Result<T, AudioError> {
        let tracked = self
            .tracked_voices
            .get(&voice)
            .filter(|tracked| !tracked.monitor.read().state.is_terminal())
            .ok_or(AudioError::InvalidParameter {
                name: "voice",
                reason: "voice is not active",
            })?;
        let slot = tracked
            .pcm
            .iter()
            .position(|entry| {
                entry
                    .as_ref()
                    .is_none_or(|shared| shared.closed() || shared.finished())
            })
            .ok_or(AudioError::InvalidParameter {
                name: "subscription",
                reason: "the voice already has eight PCM subscribers",
            })?;
        let (limits, sample_rate) = self.effect_format();
        let channels =
            u16::try_from(limits.out_channels).map_err(|_| AudioError::InvalidParameter {
                name: "channels",
                reason: "too many output channels",
            })?;
        let (tap, reader) = create(
            AudioPcmFormat {
                sample_rate,
                channels,
            },
            self.clock.clone(),
        )?;
        let shared = tap.shared();
        self.command_sink().send(AudioCommand::SetVoiceAnalyzer {
            voice_id: voice,
            slot,
            analyzer: Some(Box::new(tap)),
        })?;
        self.tracked_voices
            .get_mut(&voice)
            .expect("validated voice")
            .pcm[slot] = Some(shared);
        Ok(reader)
    }
    test_access! {

        pub(crate) fn reap_pcm(&mut self) {
            let sender = self.command_sink();
            for (voice_id, voice) in self.tracked_voices.iter_mut() {
                for (slot, entry) in voice.pcm.iter_mut().enumerate() {
                    if entry
                        .as_ref()
                        .is_some_and(|shared| shared.closed() || shared.finished())
                    {
                        if sender
                            .send(AudioCommand::SetVoiceAnalyzer {
                                voice_id: *voice_id,
                                slot,
                                analyzer: None,
                            })
                            .is_err()
                        {
                            return;
                        }
                        *entry = None;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/voice_pcm.rs"]
pub(crate) mod tests;
