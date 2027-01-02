use crate::{AudioMixer, AudioState};
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId, RenderLimits};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{AudioCommand, AudioMixerSettings, VoiceStart};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_pcm::AudioPcmOptions;
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::Arc;

fn controls(capacity: usize) -> (AudioMixer, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings::default().with_sample_rate(1000).with_buffer_size(4);
    let (sender, receiver) = crossbeam_channel::bounded(capacity);
    let audio = AudioState::new(sender, &config);
    (AudioMixer::new(audio.mixer_parts(), &config).unwrap(), receiver)
}

#[test]
fn bus_subscribers_observe_post_fader_pcm_independently_without_callback_allocations() {
    let (mut mixer, receiver) = controls(16);
    let mut first = mixer
        .subscribe_pcm(AudioBusId::MASTER, AudioPcmOptions::default().with_capacity_frames(4))
        .unwrap();
    let mut second = mixer
        .subscribe_pcm(AudioBusId::MASTER, AudioPcmOptions::default().with_capacity_frames(16))
        .unwrap();
    let config = AudioMixerSettings::default().with_sample_rate(1000).with_buffer_size(4);
    let mut engine = MixerEngine::new_from_config(&config);
    engine.prepare_render(RenderLimits::new(4, 2), 1000).unwrap();
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([1.0; 32]),
            clip_sample_rate: 1000,
            clip_channels: 2,
            start: VoiceStart::default(),
        })
        .unwrap();
    engine
        .apply_command(AudioCommand::SetBusVolume {
            bus: AudioBusId::MASTER,
            volume: 0.25,
            fade: AudioFade::IMMEDIATE,
        })
        .unwrap();
    let install_first = receiver.try_recv().unwrap();
    let install_second = receiver.try_recv().unwrap();
    let mut out = [0.0; 8];
    let operations = measure_memory_operations(|| {
        engine.apply_command(install_first).unwrap();
        engine.apply_command(install_second).unwrap();
        engine.render(&mut out, 4, 2, 1000);
        engine.advance_clock(4);
        engine.render(&mut out, 4, 2, 1000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(first.status().dropped_frames, 4);
    assert_eq!(second.status().dropped_frames, 0);
    assert_eq!(first.read(&mut out).unwrap().dsp_sample, 0);
    assert_eq!(out, [0.25 * std::f32::consts::FRAC_1_SQRT_2; 8]);
    assert_eq!(second.status().available_frames, 8);
    assert_eq!(second.read(&mut out).unwrap().dsp_sample, 0);
    assert_eq!(out, [0.25 * std::f32::consts::FRAC_1_SQRT_2; 8]);
    assert_eq!(second.read(&mut out).unwrap().dsp_sample, 4);
    drop(first);
    mixer.reap_pcm();
    let remove = receiver.try_recv().unwrap();
    let operations = measure_memory_operations(|| engine.apply_command(remove).unwrap());
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(engine.drain_reclaims(), 1);
    engine.advance_clock(4);
    engine.render(&mut out, 4, 2, 1000);
    assert_eq!(second.read(&mut out).unwrap().dsp_sample, 8);
    assert_eq!(out, [0.25 * std::f32::consts::FRAC_1_SQRT_2; 8]);
}

#[test]
fn invalid_subscriptions_and_full_queues_preserve_slots_and_reaping_retries() {
    let (mut mixer, receiver) = controls(1);
    for capacity_frames in [0, 1_048_577] {
        assert!(
            mixer
                .subscribe_pcm(
                    AudioBusId::MASTER,
                    AudioPcmOptions::default().with_capacity_frames(capacity_frames)
                )
                .is_err()
        );
    }
    assert!(
        mixer
            .subscribe_pcm(AudioBusId::from_raw(99), AudioPcmOptions::default())
            .is_err()
    );
    assert!(receiver.is_empty());
    let first = mixer
        .subscribe_pcm(AudioBusId::MASTER, AudioPcmOptions::default())
        .unwrap();
    assert!(matches!(
        mixer.subscribe_pcm(AudioBusId::MASTER, AudioPcmOptions::default()),
        Err(AudioError::CommandQueueFull)
    ));
    first.stop();
    mixer.reap_pcm();
    assert_eq!(receiver.len(), 1);
    drop(receiver.try_recv().unwrap());
    mixer.reap_pcm();
    assert!(matches!(
        receiver.try_recv().unwrap(),
        AudioCommand::SetBusAnalyzer {
            slot: 3,
            analyzer: None,
            ..
        }
    ));
    let mut subscriptions = Vec::new();
    let mut producers = Vec::new();
    for slot in 3..11 {
        subscriptions.push(
            mixer
                .subscribe_pcm(AudioBusId::MASTER, AudioPcmOptions::default())
                .unwrap(),
        );
        let command = receiver.try_recv().unwrap();
        assert!(matches!(&command, AudioCommand::SetBusAnalyzer { slot: sent, .. } if *sent == slot));
        // Retain the producer so these remain live rather than finished slots.
        producers.push(command);
    }
    assert!(
        mixer
            .subscribe_pcm(AudioBusId::MASTER, AudioPcmOptions::default())
            .is_err()
    );
    subscriptions[3].stop();
    let _replacement = mixer
        .subscribe_pcm(AudioBusId::MASTER, AudioPcmOptions::default())
        .unwrap();
    assert!(matches!(
        receiver.try_recv().unwrap(),
        AudioCommand::SetBusAnalyzer { slot: 6, .. }
    ));
}
