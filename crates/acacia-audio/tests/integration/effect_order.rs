use super::*;

#[test]
fn effect_order_dispatches_both_owners_and_reports_stale_handles() {
    let config = AudioConfig::default();
    let (tx, rx) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(tx, &config);
    let clip = acacia_audio::AudioClip::buffered(
        std::sync::Arc::from([1.0; 4]),
        48_000,
        1,
        4,
        4.0 / 48_000.0,
    );
    let voice = audio
        .play(&clip, &acacia_audio::PlayOptions::default())
        .unwrap();
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    world.insert_resource(audio);
    enter_world(&mut world, |_| {
        for target_kind in [0, 1] {
            let blank = FfiAudioEffectHandle {
                generation: 0,
                target_id: 0,
                slot: 0,
                target_kind,
            };
            let add = || {
                let (status, effect) = kept(blank, |out| {
                    if target_kind == 0 {
                        acacia_audio_bus_add_effect(0, DspEffectKind::Gain as u8, out)
                    } else {
                        acacia_audio_voice_add_effect(voice.0, DspEffectKind::Gain as u8, out)
                    }
                });
                assert_eq!(status, StatusCode::Ok);
                effect
            };
            let first = add();
            let second = add();
            assert_eq!(acacia_audio_effect_get_position(first), 0);
            assert_eq!(acacia_audio_effect_move(first, 1), StatusCode::Ok);
            assert_eq!(acacia_audio_effect_get_position(first), 1);
            assert_eq!(acacia_audio_effect_get_position(second), 0);
            assert_eq!(
                acacia_audio_effect_move(second, u32::MAX),
                StatusCode::InvalidArgument
            );
            assert_eq!(acacia_audio_effect_get_position(second), 0);
            assert_eq!(acacia_audio_effect_remove(first), StatusCode::Ok);
            assert_eq!(acacia_audio_effect_get_position(first), -1);
            assert_eq!(
                acacia_audio_effect_move(first, 0),
                StatusCode::InvalidArgument
            );
            assert_eq!(acacia_audio_effect_get_position(second), 0);
            let malformed = FfiAudioEffectHandle {
                target_kind: 2,
                ..second
            };
            assert_eq!(acacia_audio_effect_get_position(malformed), -1);
            assert_eq!(
                acacia_audio_effect_move(malformed, 0),
                StatusCode::InvalidArgument
            );
        }
    })
    .expect("no world is bound");
    let moves: Vec<_> = rx
        .try_iter()
        .filter_map(|command| match command {
            AudioCommand::MoveEffect {
                target,
                slot,
                position,
            } => Some((target, slot, position)),
            _ => None,
        })
        .collect();
    assert_eq!(
        moves,
        vec![
            (acacia_audio::EffectTarget::Bus(BusId(0)), 0, 1),
            (acacia_audio::EffectTarget::Voice(voice), 0, 1),
        ]
    );
}
