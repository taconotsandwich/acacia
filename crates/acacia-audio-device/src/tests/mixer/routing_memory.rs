use crate::{AudioMixer, AudioState};
#[cfg(test)]
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::AudioMemory;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_mixer::config::BusSend;
use acacia_audio_mixer::mixer::topology::BusRoute;
use acacia_audio_mixer::mixer::topology::GraphLayout;
use acacia_audio_mixer::mixer::topology::GraphRoutingInternal;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_mixer::{config::AudioBusConfig, config::AudioMixerSettings};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        buffer_size: 8,
        physical_voices: 1,
        virtual_voices: 2,
        buses: ["A", "B"]
            .into_iter()
            .map(|name| AudioBusConfig {
                name: name.into(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn routing_validation_and_refused_storage_admission_allocate_nothing() {
    let config = config();
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        GraphLayout::with_config(&config, |layout| {
            assert_eq!(layout.routes.len(), 3);
            assert_eq!(layout.index(AudioBusId::from_raw(2)), Some(2));
            Ok(())
        })
        .unwrap();
        assert!(matches!(
            GraphLayout::from_config(&config, &memory),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn routing_copy_refusal_releases_partial_storage_and_accounts_overlap() {
    let memory = AudioMemory::default();
    let mut layout = GraphLayout::from_config(&config(), &memory).unwrap();
    assert!(layout.set_send(
        AudioBusId::from_raw(1),
        AudioBusId::from_raw(2),
        0.5,
        AudioSendTap::PreFader
    ));
    let retained = memory.usage(None).reserved_bytes;
    let routes = layout.routes.len() * size_of::<BusRoute>();
    memory.set_limit(None, retained + routes as u64).unwrap();
    assert!(matches!(
        layout.copy(&memory),
        Err(AudioError::MemoryBudget { available: 0, .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(layout.sends[0].unwrap().level, 0.5);
    memory.set_limit(None, retained * 2).unwrap();
    let copy = layout.copy(&memory).unwrap();
    assert_eq!(copy, layout);
    assert_eq!(memory.usage(None).reserved_bytes, retained * 2);
    assert_eq!(memory.usage(None).peak_bytes, retained * 2);
    drop(layout);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(copy.sends[0].unwrap().level, 0.5);
    drop(copy);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_routing_restore_uses_bounded_scratch_and_keeps_routing_on_cycle() {
    let memory = AudioMemory::default();
    let mut layout = GraphLayout::from_config(&config(), &memory).unwrap();
    let mut sends = layout.sends.to_vec();
    let sidechains = vec![None; layout.routes.len()];
    sends[0] = Some(BusSend {
        source: 1,
        target: 2,
        level: 0.5,
        tap: AudioSendTap::PostFader,
    });
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| {
        layout.restore_recorded(&sends, &sidechains).unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let order = layout.order;
    sends[1] = Some(BusSend {
        source: 2,
        target: 1,
        level: 0.5,
        tap: AudioSendTap::PostFader,
    });
    assert!(matches!(
        layout.restore_recorded(&sends, &sidechains),
        Err(AudioError::InvalidBus(_))
    ));
    assert_eq!(layout.sends[0], sends[0]);
    assert!(layout.sends[1].is_none());
    assert_eq!(layout.order, order);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
}

#[test]
fn refused_routing_candidates_do_not_publish_or_change_the_control_mirror() {
    let config = config();
    let (tx, rx) = crossbeam_channel::bounded(1);
    let state = AudioState::new(tx, &config);
    let memory = state.memory();
    let mut mixer = AudioMixer::new(state.mixer_parts(), &config).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    assert!(matches!(
        mixer.set_send(
            AudioBusId::from_raw(1),
            AudioBusId::from_raw(2),
            0.5,
            AudioSendTap::PostFader
        ),
        Err(AudioError::MemoryBudget { available: 0, .. })
    ));
    assert!(matches!(
        mixer.set_sidechain(AudioBusId::from_raw(2), AudioBusId::from_raw(1), Default::default()),
        Err(AudioError::MemoryBudget { available: 0, .. })
    ));
    assert!(rx.is_empty());
    assert_eq!(
        mixer.send_level(
            AudioBusId::from_raw(1),
            AudioBusId::from_raw(2),
            AudioSendTap::PostFader
        ),
        None
    );
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, u64::MAX).unwrap();
    mixer
        .set_send(
            AudioBusId::from_raw(1),
            AudioBusId::from_raw(2),
            0.5,
            AudioSendTap::PostFader,
        )
        .unwrap();
    assert!(
        mixer
            .set_send(
                AudioBusId::from_raw(1),
                AudioBusId::from_raw(2),
                0.25,
                AudioSendTap::PostFader
            )
            .is_err()
    );
    assert_eq!(
        mixer.send_level(
            AudioBusId::from_raw(1),
            AudioBusId::from_raw(2),
            AudioSendTap::PostFader
        ),
        Some(0.5)
    );
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    rx.try_recv().unwrap();
    assert!(rx.is_empty());
    drop(mixer);
    drop(state);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
