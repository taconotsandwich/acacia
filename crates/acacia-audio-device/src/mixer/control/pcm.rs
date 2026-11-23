use super::*;
use acacia_audio_mixer::pcm::AudioPcmFormat;
use acacia_audio_mixer::pcm::AudioPcmOptions;
use acacia_audio_mixer::pcm::AudioPcmSubscription;

const FIRST_SLOT: usize = 3;

impl AudioMixer {
    /// Subscribe to post-fader bus PCM at the output format. The master bus
    /// tap precedes the separate global master-volume control.
    pub fn subscribe_pcm(
        &mut self,
        bus: BusId,
        options: AudioPcmOptions,
    ) -> Result<AudioPcmSubscription, AudioError> {
        let memory = self.memory.clone();
        self.attach_pcm(bus, |format, clock| {
            acacia_audio_mixer::pcm::subscribe(format, clock, options, Some(&memory))
        })
    }

    /// Record this source into bounded memory at its PCM subscription format.
    pub fn start_recording(
        &mut self,
        bus: BusId,
        options: acacia_audio_mixer::pcm::recording::AudioRecordingOptions,
    ) -> Result<acacia_audio_mixer::pcm::recording::AudioRecording, AudioError> {
        let layout = self.resources.mix_layout.layout().clone();
        let memory = self.memory.clone();
        self.attach_pcm(bus, |format, _clock| {
            acacia_audio_mixer::pcm::recording::start(format, options, Some(layout), Some(&memory))
        })
    }

    fn attach_pcm<T>(
        &mut self,
        bus: BusId,
        create: impl FnOnce(
            AudioPcmFormat,
            std::sync::Arc<acacia_audio_mixer::clock::DspClock>,
        ) -> Result<(acacia_audio_mixer::pcm::Tap, T), AudioError>,
    ) -> Result<T, AudioError> {
        let index = self.bus_index(bus)?;
        let slot = self.buses[index]
            .pcm
            .iter()
            .position(|entry| {
                entry
                    .as_ref()
                    .is_none_or(|shared| shared.closed() || shared.finished())
            })
            .ok_or(AudioError::InvalidParameter {
                name: "subscription",
                reason: "the bus already has eight PCM subscribers",
            })?;
        let channels = u16::try_from(self.resources.limits.out_channels)
            .map_err(|_| invalid("channels", "too many output channels"))?;
        let (tap, subscription) = create(
            AudioPcmFormat {
                sample_rate: self.resources.sample_rate,
                channels,
            },
            Arc::clone(&self.clock),
        )?;
        let shared = tap.shared();
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: FIRST_SLOT + slot,
            analyzer: Some(Box::new(tap)),
        })?;
        self.buses[index].pcm[slot] = Some(shared);
        Ok(subscription)
    }
    test_access! {

        pub(crate) fn reap_pcm(&mut self) {
            for bus in &mut self.buses {
                for (slot, entry) in bus.pcm.iter_mut().enumerate() {
                    if entry
                        .as_ref()
                        .is_some_and(|shared| shared.closed() || shared.finished())
                    {
                        if self
                            .sender
                            .send(AudioCommand::SetBusAnalyzer {
                                bus: bus.id,
                                slot: FIRST_SLOT + slot,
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

pub fn audio_pcm_update(
    mixer: Option<acacia_ecs::ResMut<'_, AudioMixer>>,
    state: Option<acacia_ecs::ResMut<'_, crate::AudioState>>,
) {
    if let Some(mut mixer) = mixer {
        mixer.reap_pcm();
    }
    if let Some(mut state) = state {
        state.reap_pcm();
    }
}
