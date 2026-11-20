use super::*;

#[test]
fn processor_snapshots_keep_compound_filter_and_modulated_delay_tails() {
    for kind in [
        DspEffectKind::Eq,
        DspEffectKind::MultibandDynamics,
        DspEffectKind::Chorus,
        DspEffectKind::Flanger,
        DspEffectKind::Phaser,
    ] {
        let config = DspEffectConfig::for_kind(kind).unwrap();
        let mut original = config
            .build(64, 2, 1000, &acacia_audio_core::AudioMemory::default())
            .unwrap();
        if kind == DspEffectKind::Eq {
            original.set_param(Eq::LOW_GAIN_DB, 9.0.into());
            original.set_param(Eq::HIGH_GAIN_DB, (-7.0).into());
        }
        original.process(&mut signal(171, 2), 171, 2, 1000, None);
        let bytes = save(original.as_ref());
        let mut restored = config
            .build(64, 2, 1000, &acacia_audio_core::AudioMemory::default())
            .unwrap();
        restored.restore_snapshot(&bytes).unwrap();
        let mut restarted = config
            .build(64, 2, 1000, &acacia_audio_core::AudioMemory::default())
            .unwrap();
        restarted.restore_snapshot(&bytes).unwrap();
        restarted.reset();
        let mut expected = [0.0; 82];
        let mut actual = expected;
        let mut reset = expected;
        original.process(&mut expected, 41, 2, 1000, None);
        restored.process(&mut actual, 41, 2, 1000, None);
        restarted.process(&mut reset, 41, 2, 1000, None);
        assert_eq!(actual, expected, "{kind:?}");
        assert_ne!(actual, reset, "{kind:?} did not exercise retained state");
    }
}

#[test]
fn processor_snapshots_reject_corrupt_final_filter_before_replacing_any_bands() {
    for (kind, following_floats) in [
        (DspEffectKind::Eq, 0),
        (DspEffectKind::MultibandDynamics, 9),
    ] {
        let mut effect = DspEffectConfig::for_kind(kind)
            .unwrap()
            .build(64, 2, 1000, &acacia_audio_core::AudioMemory::default())
            .unwrap();
        effect.set_param(0, 113.0.into());
        effect.process(&mut signal(131, 2), 131, 2, 1000, None);
        let before = save(effect.as_ref());
        let mut invalid = before.clone();
        // The final filter's last history sample precedes the multiband
        // envelopes and attack/release coefficients (three arrays of f32).
        let position = invalid.len() - (following_floats + 1) * size_of::<f32>();
        invalid[position..position + 4].copy_from_slice(&f32::INFINITY.to_le_bytes());
        assert_eq!(
            effect.restore_snapshot(&invalid),
            Err(DspSnapshotError::InvalidState)
        );
        assert_eq!(save(effect.as_ref()), before);
    }
}

#[test]
fn processor_snapshots_reject_invalid_modulated_delay_buffers_and_phase() {
    for kind in [DspEffectKind::Chorus, DspEffectKind::Flanger] {
        let config = DspEffectConfig::for_kind(kind).unwrap();
        let mut effect = config
            .build(64, 2, 1000, &acacia_audio_core::AudioMemory::default())
            .unwrap();
        let values: [f32; 5] =
            std::array::from_fn(|index| effect.param(index).unwrap().float().unwrap());
        for fault in 0..6 {
            let mut lines = vec![0.25f32; 244];
            let mut capacity = 122usize;
            let mut write = 3usize;
            let mut phase = 0.3f32;
            let mut sample_rate = 1000u32;
            match fault {
                0 => {
                    lines.pop();
                }
                1 => capacity = 0,
                2 => write = capacity,
                3 => phase = 1.0,
                4 => sample_rate = 0,
                5 => lines[0] = f32::NAN,
                _ => unreachable!(),
            }
            reject(
                effect.as_mut(),
                (values, lines, capacity, write, phase, sample_rate),
            );
        }
    }
    let mut phaser = Phaser::new(1000);
    for fault in 0..6 {
        let mut state = vec![[0.1f32; 6]; MAX_CHANNELS];
        let mut feedback = vec![0.0f32; MAX_CHANNELS];
        let mut phase = 0.3f32;
        let mut rate = 1000u32;
        match fault {
            0 => {
                state.pop();
            }
            1 => {
                feedback.pop();
            }
            2 => state[MAX_CHANNELS - 1][5] = f32::INFINITY,
            3 => feedback[MAX_CHANNELS - 1] = f32::NAN,
            4 => phase = -0.1,
            5 => rate = 0,
            _ => unreachable!(),
        }
        reject(
            &mut phaser,
            (
                [0.4f32, 100.0, 2500.0, 0.3, 0.5],
                state,
                feedback,
                phase,
                rate,
            ),
        );
    }
}
