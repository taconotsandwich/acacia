use super::*;

fn amplitude_to_db(amplitude: f32) -> f32 {
    20.0 * amplitude.abs().max(1e-10).log10()
}

#[test]
fn compressor_step_reaches_the_ratio_curve_and_releases() {
    const SAMPLE_RATE: u32 = 1000;
    const ATTACK_FRAMES: usize = 10;
    const RELEASE_FRAMES: usize = 20;
    const QUIET_FRAMES: usize = 20;

    let mut compressor = Compressor::new(SAMPLE_RATE);
    assert!(compressor.set_param(Compressor::THRESHOLD_DB, (-20.0).into()));
    assert!(compressor.set_param(Compressor::RATIO, (4.0).into()));
    assert!(compressor.set_param(Compressor::ATTACK_MS, (ATTACK_FRAMES as f32).into()));
    assert!(compressor.set_param(Compressor::RELEASE_MS, (RELEASE_FRAMES as f32).into()));

    let mut buffer = [0.01; QUIET_FRAMES + ATTACK_FRAMES + RELEASE_FRAMES];
    buffer[QUIET_FRAMES..QUIET_FRAMES + ATTACK_FRAMES].fill(1.0);
    let frames = buffer.len();
    compressor.process(&mut buffer, frames, 1, SAMPLE_RATE, None);

    let attacked_db = amplitude_to_db(buffer[QUIET_FRAMES + ATTACK_FRAMES - 1]);
    assert!(
        (attacked_db + 15.0).abs() < 0.2,
        "measured {attacked_db} dBFS"
    );
    let released_db = amplitude_to_db(buffer[frames - 1]);
    assert!(
        (released_db + 40.0).abs() < 0.2,
        "measured {released_db} dBFS"
    );
}

#[test]
fn limiter_never_exceeds_its_ceiling_on_a_plus_six_db_square_wave() {
    const SAMPLE_RATE: u32 = 1000;
    let mut limiter =
        Limiter::new(2, SAMPLE_RATE, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(limiter.set_param(Limiter::CEILING_DB, (-1.0).into()));
    let mut buffer = [0.0; 200];
    for (index, sample) in buffer.iter_mut().enumerate() {
        *sample = if index.is_multiple_of(2) { 2.0 } else { -2.0 };
    }
    let frames = buffer.len() / 2;
    limiter.process(&mut buffer, frames, 2, SAMPLE_RATE, None);

    let ceiling = 10f32.powf(-1.0 / 20.0);
    assert!(buffer.iter().all(|sample| sample.abs() <= ceiling + 1e-6));
    assert!(buffer.iter().any(|sample| sample.abs() > 0.5));
}

#[test]
fn limiter_delays_by_lookahead_and_attenuates_before_a_transient() {
    const SAMPLE_RATE: u32 = 1000;
    const LOOKAHEAD: usize = 3;
    let mut limiter =
        Limiter::new(1, SAMPLE_RATE, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(limiter.set_param(Limiter::CEILING_DB, (-6.0).into()));
    assert!(limiter.set_param(Limiter::LOOKAHEAD_MS, (LOOKAHEAD as f32).into()));
    let mut buffer = [0.25; 12];
    buffer[5] = 2.0;
    limiter.process(&mut buffer, 12, 1, SAMPLE_RATE, None);

    let ceiling = 10f32.powf(-6.0 / 20.0);
    assert!(buffer[..LOOKAHEAD].iter().all(|sample| sample.abs() < 1e-6));
    assert!((buffer[LOOKAHEAD] - 0.25).abs() < 1e-6);
    assert!((buffer[LOOKAHEAD + 1] - 0.25).abs() < 1e-6);
    assert!(buffer[5] < 0.1);
    assert!((buffer[5 + LOOKAHEAD] - ceiling).abs() < 1e-6);
}

#[test]
fn limiter_passes_channels_beyond_its_preallocated_state() {
    let mut limiter = Limiter::new(2, 1000, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(limiter.set_param(Limiter::LOOKAHEAD_MS, (2.0).into()));
    let mut buffer = [2.0, -2.0, 0.75, 2.0, -2.0, -0.75];
    limiter.process(&mut buffer, 2, 3, 1000, None);
    assert_eq!(buffer[2], 0.75);
    assert_eq!(buffer[5], -0.75);
}

#[test]
fn gate_opens_holds_and_closes_on_schedule() {
    const SAMPLE_RATE: u32 = 1000;
    const ATTACK_FRAMES: usize = 10;
    const QUIET_FRAMES: usize = 10;
    const HOLD_FRAMES: usize = 5;
    const RELEASE_FRAMES: usize = 10;

    let mut gate = Gate::new(SAMPLE_RATE);
    assert!(gate.set_param(Gate::THRESHOLD_DB, (-20.0).into()));
    assert!(gate.set_param(Gate::ATTACK_MS, (ATTACK_FRAMES as f32).into()));
    assert!(gate.set_param(Gate::HOLD_MS, (HOLD_FRAMES as f32).into()));
    assert!(gate.set_param(Gate::RELEASE_MS, (RELEASE_FRAMES as f32).into()));
    let mut buffer = [0.01; QUIET_FRAMES + ATTACK_FRAMES + HOLD_FRAMES + RELEASE_FRAMES];
    buffer[QUIET_FRAMES..QUIET_FRAMES + ATTACK_FRAMES].fill(1.0);
    let frames = buffer.len();
    gate.process(&mut buffer, frames, 1, SAMPLE_RATE, None);

    assert!(
        buffer[..QUIET_FRAMES]
            .iter()
            .all(|sample| sample.abs() < 1e-4)
    );
    assert!(buffer[QUIET_FRAMES + ATTACK_FRAMES - 1] > 0.99);
    let closing = QUIET_FRAMES + ATTACK_FRAMES;
    assert!(
        buffer[closing..closing + HOLD_FRAMES]
            .iter()
            .all(|sample| *sample > 0.009)
    );
    assert!(buffer[closing + HOLD_FRAMES] < 0.009);
    assert!(buffer[frames - 1].abs() < 1e-4);
}
