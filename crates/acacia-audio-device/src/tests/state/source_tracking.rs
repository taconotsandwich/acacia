#[cfg(feature = "dimension-3d")]
use crate::state::AudioState;
use crate::state::source_tracking::AudioSourceTrackingBoundary2Internal as _;
use crate::state::{AudioSourceDomain, AudioSourceKey};
#[cfg(feature = "dimension-3d")]
use acacia_audio_bank::AudioBanksInternal as _;
#[cfg(feature = "dimension-3d")]
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory, AudioVoiceId};
#[cfg(feature = "dimension-3d")]
use acacia_audio_voice::voice::pool::VoicePoolInternal;
use acacia_core::engine::EntityBits;

fn key(index: u32) -> AudioSourceKey {
    AudioSourceKey {
        entity: acacia_core::Entity::new(index, 0),
        domain: AudioSourceDomain::Source3D,
    }
}

#[test]
fn source_lists_admit_growth_atomically_and_release_empty_storage() {
    let memory = AudioMemory::default();
    let mut sources = super::AudioSourceTracking::default();
    memory.set_limit(None, 0).unwrap();
    assert!(matches!(
        sources.prepare([key(1)].into_iter(), &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(sources.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let prepared = sources.prepare([key(1), key(1)].into_iter(), &memory).unwrap();
    sources.commit(prepared);
    sources.push(&key(1), AudioVoiceId::from_raw(1));
    sources.push(&key(1), AudioVoiceId::from_raw(2));
    let used = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    assert!(used > 0);
    memory.set_limit(None, used).unwrap();
    for keys in [vec![key(1)], vec![key(2)], vec![key(1), key(2)]] {
        assert!(matches!(
            sources.prepare(keys.into_iter(), &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(
            sources.get(&key(1)),
            Some(&[AudioVoiceId::from_raw(1), AudioVoiceId::from_raw(2)][..])
        );
        assert_eq!(sources.len(), 1);
        assert_eq!(memory.usage(None).reserved_bytes, used);
    }
    memory.set_limit(None, u64::MAX).unwrap();
    let prepared = sources.prepare([key(1), key(2), key(2)].into_iter(), &memory).unwrap();
    assert!(memory.usage(None).reserved_bytes > used);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, used);
    let prepared = sources.prepare([key(1), key(2), key(2)].into_iter(), &memory).unwrap();
    sources.commit(prepared);
    sources.push(&key(1), AudioVoiceId::from_raw(3));
    sources.push(&key(2), AudioVoiceId::from_raw(4));
    sources.push(&key(2), AudioVoiceId::from_raw(5));
    assert_eq!(
        sources.get(&key(1)),
        Some(
            &[
                AudioVoiceId::from_raw(1),
                AudioVoiceId::from_raw(2),
                AudioVoiceId::from_raw(3)
            ][..]
        )
    );
    sources.remove(&key(1));
    assert_eq!(
        sources.get(&key(2)),
        Some(&[AudioVoiceId::from_raw(4), AudioVoiceId::from_raw(5)][..])
    );
    sources.remove(&key(2));
    assert!(sources.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn placement_refusal_preserves_attachment_and_submits_no_command() {
    let (tx, rx) = crossbeam_channel::bounded(16);
    let mut state = AudioState::new(tx, &acacia_audio_mixer::config::AudioMixerSettings::default());
    let clip = acacia_audio_core::AudioClip::buffered(std::sync::Arc::from([0.25; 480]), 48_000, 1, 480, 0.01);
    let voice = state
        .play(&clip, &acacia_audio_mixer::state::options::AudioPlayOptions::default())
        .unwrap();
    rx.recv().unwrap();
    let memory = state.memory();
    let before = memory.usage(None).reserved_bytes;
    memory.set_limit(None, before).unwrap();
    let placement = acacia_audio_mixer::state::options::AudioPlacement::Attached3D(key(1).entity);
    assert!(matches!(
        state.set_placement(voice, placement),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(rx.is_empty());
    assert!(state.tracked_audio_sources.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, before);
    memory.set_limit(None, u64::MAX).unwrap();
    state.set_placement(voice, placement).unwrap();
    rx.recv().unwrap();
    memory.set_limit(None, memory.usage(None).reserved_bytes).unwrap();
    state.set_placement(voice, placement).unwrap();
    rx.recv().unwrap();
    assert_eq!(state.tracked_audio_sources.get(&key(1)), Some(&[voice][..]));
    assert!(matches!(
        state.set_placement(
            voice,
            acacia_audio_mixer::state::options::AudioPlacement::Attached3D(key(2).entity)
        ),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(rx.is_empty());
    assert_eq!(state.tracked_audio_sources.get(&key(1)), Some(&[voice][..]));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn stopping_a_source_reports_whether_every_attached_voice_stopped() {
    let (tx, rx) = crossbeam_channel::bounded(2);
    let mut state = AudioState::new(tx, &acacia_audio_mixer::config::AudioMixerSettings::default());
    let clip = acacia_audio_core::AudioClip::buffered(std::sync::Arc::from([0.25; 480]), 48_000, 1, 480, 0.01);
    let options = acacia_audio_mixer::state::options::AudioPlayOptions {
        placement: Some(acacia_audio_mixer::state::options::AudioPlacement::Attached3D(
            key(1).entity,
        )),
        ..Default::default()
    };
    let voices = [
        state.play(&clip, &options).unwrap(),
        state.play(&clip, &options).unwrap(),
    ];
    assert!(rx.is_full());

    assert!(!state.stop_source_voices(key(1)));
    assert_eq!(state.tracked_audio_sources.get(&key(1)), Some(&voices[..]));

    rx.recv().unwrap();
    rx.recv().unwrap();
    assert!(state.stop_source_voices(key(1)));
    assert_eq!(state.tracked_audio_sources.get(&key(1)), None);
    assert_eq!(rx.len(), 2);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn source_admission_covers_single_grouped_and_transition_starts() {
    for kind in 0..3 {
        let count = match kind {
            0 => 1,
            1 => 16,
            _ => 17,
        };
        let (tx, rx) = crossbeam_channel::bounded(1);
        let mut state = AudioState::new(tx, &acacia_audio_mixer::config::AudioMixerSettings::default());
        let clip = acacia_audio_core::AudioClip::buffered(std::sync::Arc::from([0.25; 480]), 48_000, 1, 480, 0.01);
        state.banks().admit([&clip]).unwrap();
        let layers: Vec<_> = (0..count)
            .map(|index| {
                (
                    &clip,
                    acacia_audio_mixer::state::options::AudioPlayOptions {
                        placement: Some(acacia_audio_mixer::state::options::AudioPlacement::Attached3D(
                            key(1 + (index % 2) as u32).entity,
                        )),
                        ..Default::default()
                    },
                )
            })
            .collect();
        let start = |state: &mut AudioState| -> Result<Vec<AudioVoiceId>, AudioError> {
            match kind {
                0 => state.play(&clip, &layers[0].1).map(|voice| vec![voice]),
                1 => state
                    .play_event_group(&layers, false, Default::default())
                    .map(|(voices, _)| voices.into_iter().collect()),
                _ => state
                    .transition_event_group(
                        &[],
                        &layers,
                        false,
                        false,
                        acacia_audio_clock::AudioFade::IMMEDIATE,
                        Default::default(),
                        acacia_audio_mixer::event::AudioTransitionLatePolicy::WaitForReady,
                        false,
                        Some(64),
                    )
                    .map(|(voices, _)| voices.into_iter().collect()),
            }
        };
        let memory = state.memory();
        let before = memory.usage(None).reserved_bytes;
        let growth = state.tracked_voices.prepare_growth(count, &memory).unwrap();
        let checkpoint = state.voice_pool.checkpoint().unwrap();
        let admitted = memory.usage(None).reserved_bytes;
        drop((growth, checkpoint));
        memory.set_limit(None, admitted).unwrap();
        assert!(
            matches!(start(&mut state), Err(AudioError::MemoryBudget { requested, available: 0, .. })
            if requested == (2 * size_of::<super::Entry>()) as u64),
            "start kind {kind}"
        );
        assert!(rx.is_empty());
        assert!(state.tracked_audio_sources.is_empty());
        assert_eq!(state.voice_pool.virtual_count(), 0);
        assert_eq!(memory.usage(None).reserved_bytes, before);
        memory.set_limit(None, u64::MAX).unwrap();
        state.set_master_volume(0.0).unwrap();
        assert!(matches!(start(&mut state), Err(AudioError::CommandQueueFull)));
        assert_eq!(rx.len(), 1);
        assert!(state.tracked_audio_sources.is_empty());
        assert_eq!(state.voice_pool.virtual_count(), 0);
        rx.recv().unwrap();
        let voices = start(&mut state).unwrap();
        assert_eq!(voices.len(), count);
        let command = rx.recv().unwrap();
        for source in [key(1), key(2)] {
            let expected: Vec<_> = voices
                .iter()
                .copied()
                .enumerate()
                .filter_map(|(index, voice)| (key(1 + (index % 2) as u32) == source).then_some(voice))
                .collect();
            assert_eq!(state.tracked_audio_sources.get(&source).unwrap_or_default(), expected);
        }
        drop((command, state, rx, layers));
        drop(clip);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}
