use crate::control::AudioMixer;
use crate::fixture::MixerFixture;
use acacia_audio_analysis::AudioOnsetOptions;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings};

#[test]
fn onset_replacement_preserves_the_live_tap_on_budget_or_queue_failure() {
    let config = AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let fixture = MixerFixture::new(sender.clone(), &config);
    let memory = fixture.memory();
    let mut mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let options = AudioOnsetOptions::default();
    mixer.start_onset(AudioBusId::MASTER, &options).unwrap();
    let old = receiver.try_recv().unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    assert!(matches!(
        mixer.start_onset(AudioBusId::MASTER, &options),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(receiver.is_empty());
    assert!(mixer.onset_running(AudioBusId::MASTER));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, u64::MAX).unwrap();
    sender
        .send(AudioCommand::SetBusAnalyzer {
            bus: AudioBusId::MASTER,
            slot: 0,
            analyzer: None,
        })
        .unwrap();
    assert!(matches!(
        mixer.start_onset(AudioBusId::MASTER, &options),
        Err(AudioError::CommandQueueFull)
    ));
    assert!(mixer.onset_running(AudioBusId::MASTER));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(receiver.try_recv().unwrap());
    mixer.start_onset(AudioBusId::MASTER, &options).unwrap();
    let replacement = receiver.try_recv().unwrap();
    assert!(memory.usage(None).reserved_bytes > retained);
    drop(old);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    mixer.stop_onset(AudioBusId::MASTER).unwrap();
    assert!(!mixer.onset_running(AudioBusId::MASTER));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(replacement);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    drop(mixer);
    drop(fixture);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
