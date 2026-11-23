use crate::{AudioMixer, AudioState};
use acacia_audio_core::{AudioError, BusId};
use acacia_audio_mixer::analysis::OnsetOptions;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig};

#[test]
fn onset_replacement_preserves_the_live_tap_on_budget_or_queue_failure() {
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let state = AudioState::new(sender.clone(), &config);
    let memory = state.memory();
    let mut mixer = AudioMixer::new(&state, &config).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let options = OnsetOptions::default();
    mixer.start_onset(BusId(0), &options).unwrap();
    let old = receiver.try_recv().unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    assert!(matches!(
        mixer.start_onset(BusId(0), &options),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(receiver.is_empty());
    assert!(mixer.onset_running(BusId(0)));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, u64::MAX).unwrap();
    sender
        .send(AudioCommand::SetBusAnalyzer {
            bus: BusId(0),
            slot: 0,
            analyzer: None,
        })
        .unwrap();
    assert!(matches!(
        mixer.start_onset(BusId(0), &options),
        Err(AudioError::CommandQueueFull)
    ));
    assert!(mixer.onset_running(BusId(0)));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(receiver.try_recv().unwrap());
    mixer.start_onset(BusId(0), &options).unwrap();
    let replacement = receiver.try_recv().unwrap();
    assert!(memory.usage(None).reserved_bytes > retained);
    drop(old);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    mixer.stop_onset(BusId(0)).unwrap();
    assert!(!mixer.onset_running(BusId(0)));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(replacement);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    drop(mixer);
    drop(state);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
