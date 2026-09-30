use super::*;

fn round_trip(effect: &dyn DspEffect) -> Box<dyn DspEffect> {
    let mut restored = DspEffectConfig::for_kind(effect.kind())
        .unwrap()
        .build(64, 2, 1000);
    restored.restore_snapshot(&save(effect)).unwrap();
    restored
}

#[test]
fn processor_snapshots_preserve_dynamics_and_phase_instead_of_restarting_them() {
    for kind in [
        DspEffectKind::Compressor,
        DspEffectKind::Gate,
        DspEffectKind::Limiter,
        DspEffectKind::Normalize,
        DspEffectKind::Tremolo,
    ] {
        let mut original = DspEffectConfig::for_kind(kind).unwrap().build(64, 2, 1000);
        original.process(&mut vec![0.7; 374], 187, 2, 1000);
        original.process(&mut [0.0; 6], 3, 2, 1000);
        let mut restored = round_trip(original.as_ref());
        let mut restarted = round_trip(original.as_ref());
        restarted.reset();
        let mut expected = [0.005; 82];
        let mut actual = expected;
        let mut reset = expected;
        original.process(&mut expected, 41, 2, 1000);
        restored.process(&mut actual, 41, 2, 1000);
        restarted.process(&mut reset, 41, 2, 1000);
        assert_eq!(actual, expected, "{kind:?}");
        assert_ne!(actual, reset, "{kind:?} did not exercise retained state");
    }
}

#[test]
fn processor_snapshots_keep_a_bitcrusher_hold_after_a_downsample_parameter_change() {
    let mut original = Bitcrusher::new();
    original.set_param(Bitcrusher::DOWNSAMPLE, 64.0.into());
    original.process(&mut [0.5, -0.5], 1, 2, 1000);
    original.set_param(Bitcrusher::DOWNSAMPLE, 1.0.into());
    original.set_param(Bitcrusher::BITS, 2.0.into());
    let mut restored = round_trip(&original);
    let mut actual = [0.25; 140];
    let mut expected = actual;
    original.process(&mut expected, 70, 2, 1000);
    restored.process(&mut actual, 70, 2, 1000);
    assert_eq!(actual, expected);
    assert!(
        actual[..126]
            .as_chunks::<2>()
            .0
            .iter()
            .all(|frame| *frame == [0.5, -0.5])
    );
    assert_ne!(actual[126], actual[125]);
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
fn processor_snapshots_reject_invalid_dynamics_phase_and_held_samples() {
    let mut compressor = Compressor::new(1000);
    for dynamics in [[-1.0f32, 0.2, 0.7], [0.5, 2.0, 0.7], [0.5, 0.2, f32::NAN]] {
        reject(
            &mut compressor,
            ([-18.0f32, 4.0, 10.0, 100.0, 0.0], 1000u32, dynamics),
        );
    }
    let mut gate = Gate::new(1000);
    reject(
        &mut gate,
        (
            [-40.0f32, 1.0, 100.0, 20.0],
            1000u32,
            [0.5f32, 0.2, 0.7],
            20usize,
            21usize,
        ),
    );
    reject(
        &mut gate,
        (
            [-40.0f32, 1.0, 100.0, 20.0],
            1000u32,
            [0.5f32, 0.2, 0.7],
            19usize,
            1usize,
        ),
    );
    reject(
        &mut gate,
        (
            [-40.0f32, 1.0, 100.0, 20.0],
            1000u32,
            [1.1f32, 0.2, 0.7],
            20usize,
            1usize,
        ),
    );
    let mut normalize = Normalize::new(1000);
    for state in [[0.5f32, 0.7, -1.0], [0.5, f32::NAN, 1.0], [2.0, 0.7, 1.0]] {
        reject(&mut normalize, ([5000.0f32, 0.1, 20.0], 1000u32, state));
    }
    let mut tremolo = Tremolo::new();
    for phase in [1.0f32, -0.1, f32::NAN] {
        reject(&mut tremolo, ([4.0f32, 0.5], phase));
    }
    let mut bitcrusher = Bitcrusher::new();
    for (count, sample, countdown) in [
        (MAX_CHANNELS - 1, 0.0f32, 0usize),
        (MAX_CHANNELS, f32::NAN, 0),
        (MAX_CHANNELS, 1.1, 0),
        (MAX_CHANNELS, 0.0, 64),
    ] {
        reject(
            &mut bitcrusher,
            ([8.0f32, 1.0, 1.0], vec![sample; count], countdown),
        );
    }
    reject(&mut Distortion::new(), [12.0f32, f32::NAN, -6.0]);
}

#[test]
fn processor_snapshots_reject_invalid_limiter_lookahead_and_buffer_shapes() {
    let mut limiter = Limiter::new(2, 1000);
    for fault in 0..9 {
        let mut channels = 2usize;
        let mut capacity = 6usize;
        let mut lines = vec![0.25f32; 12];
        let mut peaks = vec![0.25f32; 6];
        let mut write = 2usize;
        let mut lookahead = 5usize;
        let mut release = 0.9f32;
        let mut gain = 0.5f32;
        match fault {
            0 => channels = 1,
            1 => capacity = 0,
            2 => {
                lines.pop();
            }
            3 => {
                peaks.pop();
            }
            4 => write = capacity,
            5 => lookahead = 4,
            6 => release = -0.1,
            7 => gain = f32::NAN,
            8 => peaks[0] = -0.1,
            _ => unreachable!(),
        }
        reject(
            &mut limiter,
            (
                [-0.1f32, 5.0, 50.0],
                1000u32,
                channels,
                capacity,
                lines,
                peaks,
                write,
                lookahead,
                release,
                gain,
            ),
        );
    }
}
