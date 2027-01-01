//! Reaping bus PCM taps: only a subscription whose reader stopped or whose
//! tap finished is removed, once, and a full queue keeps the slot for the
//! next reap.

use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_source_graph::MixerHost;

fn controls(capacity: usize) -> (AudioMixer<MixerHost>, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        sample_rate: 1000,
        buffer_size: 4,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(capacity);
    let fixture = MixerFixture::new(sender, &config);
    (AudioMixer::new(fixture.parts(), &config).unwrap(), receiver)
}

fn removes(command: Result<AudioCommand, crossbeam_channel::TryRecvError>, slot: usize) -> bool {
    matches!(
        command,
        Ok(AudioCommand::SetBusAnalyzer { bus: AudioBusId::MASTER, slot: sent, analyzer: None })
            if sent == FIRST_SLOT + slot
    )
}

#[test]
fn reaping_removes_each_stopped_or_finished_subscription_once() {
    let (mut mixer, receiver) = controls(8);
    let stopped = mixer
        .subscribe_pcm(AudioBusId::MASTER, AudioPcmOptions::default())
        .unwrap();
    let stopped_tap = receiver.try_recv().unwrap();
    let finished = mixer
        .subscribe_pcm(AudioBusId::MASTER, AudioPcmOptions::default())
        .unwrap();
    let finished_tap = receiver.try_recv().unwrap();
    mixer.reap_pcm();
    assert!(receiver.is_empty());
    drop(stopped);
    mixer.reap_pcm();
    assert!(removes(receiver.try_recv(), 0));
    assert!(receiver.is_empty());
    mixer.reap_pcm();
    assert!(receiver.is_empty());
    drop(finished_tap);
    mixer.reap_pcm();
    assert!(removes(receiver.try_recv(), 1));
    assert!(receiver.is_empty());
    drop((stopped_tap, finished));
}

#[test]
fn reaping_into_a_full_queue_keeps_the_slot_for_the_next_reap() {
    let (mut mixer, receiver) = controls(1);
    let subscription = mixer
        .subscribe_pcm(AudioBusId::MASTER, AudioPcmOptions::default())
        .unwrap();
    subscription.stop();
    mixer.reap_pcm();
    assert_eq!(receiver.len(), 1);
    drop(receiver.try_recv().unwrap());
    mixer.reap_pcm();
    assert!(removes(receiver.try_recv(), 0));
    mixer.reap_pcm();
    assert!(receiver.is_empty());
}
