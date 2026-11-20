use super::*;

mod dynamics;
mod filters;
mod reverb;

fn kinds() -> impl Iterator<Item = DspEffectKind> {
    DspEffectKind::ALL
        .into_iter()
        .take(14)
        .chain([
            DspEffectKind::Eq,
            DspEffectKind::Chorus,
            DspEffectKind::Flanger,
            DspEffectKind::Phaser,
            DspEffectKind::Tremolo,
            DspEffectKind::Distortion,
            DspEffectKind::Bitcrusher,
            DspEffectKind::PitchShift,
            DspEffectKind::Normalize,
            DspEffectKind::MultibandDynamics,
            DspEffectKind::Harmonizer,
        ])
        .chain(
            std::iter::once(DspEffectKind::ConvolutionReverb)
                .filter(|_| cfg!(feature = "convolution")),
        )
}

fn save(effect: &dyn DspEffect) -> Vec<u8> {
    let mut bytes = vec![0; effect.snapshot_size().unwrap()];
    let mut result = Ok(0);
    let operations = measure_memory_operations(|| {
        assert_eq!(effect.snapshot_size().unwrap(), bytes.len());
        result = effect.write_snapshot(&mut bytes.as_mut_slice());
    });
    assert_eq!(result.unwrap(), bytes.len());
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    bytes
}

fn signal(frames: usize, channels: usize) -> Vec<f32> {
    (0..frames * channels)
        .map(|index| ((index * 31 % 97) as f32 - 48.0) / 64.0)
        .collect()
}

fn reject<T: serde::Serialize>(effect: &mut dyn DspEffect, state: T) {
    let before = save(effect);
    let invalid = postcard::to_stdvec(&(effect.kind() as u8, state)).unwrap();
    assert_eq!(
        effect.restore_snapshot(&invalid),
        Err(DspSnapshotError::InvalidState)
    );
    assert_eq!(save(effect), before);
}

#[test]
fn processor_snapshots_preserve_history_and_cached_coefficients() {
    for kind in kinds() {
        let config = DspEffectConfig::for_kind(kind).unwrap();
        for channels in [1, 2, 8, MAX_CHANNELS] {
            let mut original = config
                .build(
                    64,
                    channels,
                    1000,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap();
            for (index, param) in kind.params().iter().enumerate() {
                let (min, max, _) = param.float_bounds().unwrap();
                original.set_param(index, (min * 0.6 + max * 0.4).into());
            }
            for frames in [41, 2089, 17] {
                original.process(&mut signal(frames, channels), frames, channels, 2200, None);
            }
            let bytes = save(original.as_ref());
            let mut restored = config
                .build(
                    64,
                    channels,
                    1000,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap();
            restored.restore_snapshot(&bytes).unwrap();
            assert_eq!(save(restored.as_ref()), bytes, "{kind:?}, {channels}");
            for (frames, rate) in [(79, 2200), (37, 1100), (1999, 1100)] {
                let mut expected = signal(frames, channels);
                let mut actual = expected.clone();
                original.process(&mut expected, frames, channels, rate, None);
                restored.process(&mut actual, frames, channels, rate, None);
                assert_eq!(actual, expected, "{kind:?}, {channels}, {rate}");
                assert_eq!(restored.tail_samples(), original.tail_samples());
                assert_eq!(restored.latency_frames(), original.latency_frames());
            }
            for effect in [&mut original, &mut restored] {
                let (min, _, _) = kind.params()[0].float_bounds().unwrap();
                effect.set_param(0, min.into());
                effect.reset();
            }
            assert_eq!(save(restored.as_ref()), save(original.as_ref()));
        }
    }
}

#[test]
fn processor_snapshots_handle_pan_endpoints_and_delay_zero_without_recomputing() {
    for value in [-1.0, 1.0] {
        let mut pan = Pan::new();
        pan.set_param(Pan::PAN, value.into());
        let mut restored = Pan::new();
        restored.restore_snapshot(&save(&pan)).unwrap();
        let mut expected = [0.75; 2];
        let mut actual = expected;
        pan.process(&mut expected, 1, 2, 48000, None);
        restored.process(&mut actual, 1, 2, 48000, None);
        assert_eq!(actual, expected);
    }
    let mut delay = Delay::new(2, 0, &acacia_audio_core::AudioMemory::default()).unwrap();
    delay.set_param(Delay::TIME_MS, 0.0.into());
    let mut restored = Delay::new(2, 0, &acacia_audio_core::AudioMemory::default()).unwrap();
    restored.restore_snapshot(&save(&delay)).unwrap();
    assert_eq!(save(&restored), save(&delay));
}

#[test]
fn processor_snapshot_failures_preserve_the_destination_and_do_not_allocate_when_writing() {
    for kind in kinds() {
        let mut effect = DspEffectConfig::for_kind(kind)
            .unwrap()
            .build(64, 2, 1000, &acacia_audio_core::AudioMemory::default())
            .unwrap();
        effect.process(&mut signal(317, 2), 317, 2, 1000, None);
        let bytes = save(effect.as_ref());
        let mut short = vec![0; bytes.len() - 1];
        let operations = measure_memory_operations(|| {
            assert_eq!(
                effect.write_snapshot(&mut short.as_mut_slice()),
                Err(DspSnapshotError::WriteFailed)
            );
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        let mut trailing = bytes.clone();
        trailing.push(0);
        let mut wrong_kind = bytes.clone();
        wrong_kind[0] = DspEffectKind::Custom as u8;
        for invalid in [&[][..], &bytes[..bytes.len() - 1], &trailing, &wrong_kind] {
            assert_eq!(
                effect.restore_snapshot(invalid),
                Err(DspSnapshotError::InvalidState)
            );
            assert_eq!(save(effect.as_ref()), bytes);
        }
    }
}

#[test]
fn processor_snapshot_restore_rejects_invalid_buffers_cursors_and_non_finite_state() {
    let mut delay = Delay::new(2, 1000, &acacia_audio_core::AudioMemory::default()).unwrap();
    delay.process(&mut signal(301, 2), 301, 2, 1000, None);
    let original = save(&delay);
    for fault in 0..7 {
        let mut values = [250.0f32, 0.4, 0.5];
        let mut capacity = 2001usize;
        let mut lines = vec![0.25f32; 4002];
        let mut write = 37usize;
        let mut delay_frames = 250usize;
        match fault {
            0 => values[1] = f32::NAN,
            1 => values[2] = 2.0,
            2 => capacity = 0,
            3 => {
                lines.pop();
            }
            4 => write = capacity,
            5 => delay_frames = 251,
            6 => lines[17] = f32::INFINITY,
            _ => unreachable!(),
        }
        let invalid = postcard::to_stdvec(&(
            DspEffectKind::Delay as u8,
            (values, 1000u32, capacity, lines, write, delay_frames),
        ))
        .unwrap();
        assert_eq!(
            delay.restore_snapshot(&invalid),
            Err(DspSnapshotError::InvalidState)
        );
        assert_eq!(save(&delay), original);
    }
    for mut other in [
        Delay::new(1, 1000, &acacia_audio_core::AudioMemory::default()).unwrap(),
        Delay::new(2, 2000, &acacia_audio_core::AudioMemory::default()).unwrap(),
    ] {
        let before = save(&other);
        assert_eq!(
            other.restore_snapshot(&original),
            Err(DspSnapshotError::InvalidState)
        );
        assert_eq!(save(&other), before);
    }
    let mut filter = LowPass::new(1000);
    let before = save(&filter);
    for count in [MAX_CHANNELS - 1, MAX_CHANNELS] {
        let state = vec![[f32::NAN, 0.0]; count];
        let invalid = postcard::to_stdvec(&(
            DspEffectKind::LowPass as u8,
            (
                [1000.0f32, 0.7, 0.0],
                1000u32,
                biquad::Coefficients::default(),
                state,
            ),
        ))
        .unwrap();
        assert_eq!(
            filter.restore_snapshot(&invalid),
            Err(DspSnapshotError::InvalidState)
        );
        assert_eq!(save(&filter), before);
    }
}
