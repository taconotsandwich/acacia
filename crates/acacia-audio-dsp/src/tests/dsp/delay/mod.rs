use super::*;

#[test]
fn impulse_echoes_at_the_exact_delay_with_feedback() {
    let mut delay = Delay::new(1, 1000, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(delay.set_param(Delay::TIME_MS, (10.0).into()));
    assert!(delay.set_param(Delay::FEEDBACK, (0.5).into()));
    assert!(delay.set_param(Delay::MIX, (0.25).into()));

    let mut buffer = [0.0; 31];
    buffer[0] = 1.0;
    delay.process(&mut buffer, 31, 1, 1000, None);

    assert!((buffer[0] - 0.75).abs() < 1e-6);
    assert!(buffer[1..10].iter().all(|sample| sample.abs() < 1e-6));
    assert!((buffer[10] - 0.25).abs() < 1e-6);
    assert!(buffer[11..20].iter().all(|sample| sample.abs() < 1e-6));
    assert!((buffer[20] - 0.125).abs() < 1e-6);
}

#[test]
fn zero_time_is_a_passthrough_and_has_no_tail() {
    let mut delay = Delay::new(2, 48_000, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(delay.set_param(Delay::TIME_MS, (0.0).into()));
    assert_eq!(delay.tail_samples(), 0);
    let mut buffer = [0.25, -0.5, 0.75, -1.0];
    let expected = buffer;
    delay.process(&mut buffer, 2, 2, 48_000, None);
    assert_eq!(buffer, expected);
}

#[test]
fn reset_clears_pending_echoes() {
    let mut delay = Delay::new(1, 1000, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(delay.set_param(Delay::TIME_MS, (5.0).into()));
    assert!(delay.set_param(Delay::MIX, (1.0).into()));
    let mut impulse = [0.0; 1];
    impulse[0] = 1.0;
    delay.process(&mut impulse, 1, 1, 1000, None);
    delay.reset();
    let mut silence = [0.0; 10];
    delay.process(&mut silence, 10, 1, 1000, None);
    assert_eq!(silence, [0.0; 10]);
}
