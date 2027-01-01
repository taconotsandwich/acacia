use crate::{AudioMixer, AudioState};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioBusId, AudioError, AudioMemoryCategory};
use acacia_audio_mixer::{AudioCommand, AudioMixerSettings};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_pcm::{AudioPcmOptions, AudioPcmSubscription};
use std::sync::Arc;

fn start(
    audio: &mut AudioState,
    mixer: &mut AudioMixer,
    voice: Option<acacia_audio_core::AudioVoiceId>,
) -> Result<AudioPcmSubscription, AudioError> {
    match voice {
        Some(voice) => audio.subscribe_pcm(voice, AudioPcmOptions { capacity_frames: 16 }),
        None => mixer.subscribe_pcm(AudioBusId::MASTER, AudioPcmOptions { capacity_frames: 16 }),
    }
}

#[test]
fn live_pcm_admission_and_full_command_queue_leave_existing_subscription_intact() {
    for voice_tap in [false, true] {
        for category in [None, Some(AudioMemoryCategory::Analysis)] {
            let config = AudioMixerSettings {
                buffer_size: 8,
                ..Default::default()
            };
            let (sender, receiver) = crossbeam_channel::bounded(1);
            let mut audio = AudioState::new(sender.clone(), &config);
            let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
            let clip = acacia_audio_core::AudioClip::buffered(Arc::from([0.25; 8]), 48_000, 1, 8, 8.0 / 48_000.0);
            let voice = voice_tap.then(|| {
                audio
                    .play(&clip, &acacia_audio_mixer::state::options::AudioPlayOptions::default())
                    .unwrap()
            });
            let _voice_command = receiver.try_recv().ok();
            let memory = audio.memory();
            let before = memory.usage(None).reserved_bytes;
            memory
                .set_limit(category, memory.usage(category).reserved_bytes)
                .unwrap();
            assert!(matches!(
                start(&mut audio, &mut mixer, voice),
                Err(AudioError::MemoryBudget { .. })
            ));
            assert!(receiver.is_empty());
            assert_eq!(memory.usage(None).reserved_bytes, before);
            memory.set_limit(category, u64::MAX).unwrap();
            let subscription = start(&mut audio, &mut mixer, voice).unwrap();
            let command = receiver.try_recv().unwrap();
            let live = memory.usage(None).reserved_bytes;
            assert!(live > before);
            sender
                .send(AudioCommand::SetBusAnalyzer {
                    bus: AudioBusId::MASTER,
                    slot: 0,
                    analyzer: None,
                })
                .unwrap();
            assert!(matches!(
                start(&mut audio, &mut mixer, voice),
                Err(AudioError::CommandQueueFull)
            ));
            assert_eq!(memory.usage(None).reserved_bytes, live);
            assert!(!subscription.status().finished);
            drop(receiver.try_recv().unwrap());
            drop(command);
            assert!(subscription.status().finished);
            assert!(memory.usage(None).reserved_bytes > before);
            drop(subscription);
            if voice_tap {
                audio.reap_pcm();
            } else {
                mixer.reap_pcm();
            }
            drop(receiver.try_recv().unwrap());
            assert_eq!(memory.usage(None).reserved_bytes, before);
        }
    }
}
