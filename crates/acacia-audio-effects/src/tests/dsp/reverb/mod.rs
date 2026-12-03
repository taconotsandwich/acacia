use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

const SAMPLE_RATE: u32 = 48_000;

fn set(effect: &mut Reverb, index: usize, value: f32) {
    assert!(effect.set_param(index, value.into()));
}

#[test]
fn one_second_rt60_reaches_minus_sixty_db_in_the_target_window() {
    let mut effect = Reverb::new(1, SAMPLE_RATE, &acacia_audio_core::AudioMemory::default()).unwrap();
    set(&mut effect, Reverb::ROOM_SIZE, 1.0);
    set(&mut effect, Reverb::DAMPING, 0.0);
    set(&mut effect, Reverb::PRE_DELAY_MS, 0.0);
    set(&mut effect, Reverb::MIX, 1.0);
    set(&mut effect, Reverb::DECAY_SECONDS, 1.0);

    let mut output = vec![0.0; (SAMPLE_RATE as f32 * 1.5) as usize];
    output[0] = 1.0;
    for block in output.chunks_mut(257) {
        let frames = block.len();
        effect.process(block, frames, 1, SAMPLE_RATE, None);
    }

    let peak = output.iter().copied().map(f32::abs).fold(0.0, f32::max);
    let threshold = peak * 0.001;
    let last_above = output.iter().rposition(|sample| sample.abs() >= threshold).unwrap();
    let decay_seconds = last_above as f32 / SAMPLE_RATE as f32;
    assert!(
        decay_seconds >= 0.5,
        "reverb crossed -60 dB too soon at {decay_seconds:.3} s"
    );
    assert!(
        decay_seconds <= 1.2,
        "reverb remained above -60 dB at {decay_seconds:.3} s"
    );
}

#[test]
fn ten_seconds_of_white_noise_remain_finite() {
    let mut effect = Reverb::new(2, SAMPLE_RATE, &acacia_audio_core::AudioMemory::default()).unwrap();
    set(&mut effect, Reverb::DECAY_SECONDS, 20.0);
    set(&mut effect, Reverb::DAMPING, 0.0);
    set(&mut effect, Reverb::MIX, 1.0);
    let mut state = 0x6d2b_79f5_u32;
    let mut remaining = SAMPLE_RATE as usize * 10;
    let mut buffer = [0.0; 512];

    while remaining != 0 {
        let frames = remaining.min(buffer.len() / 2);
        for sample in &mut buffer[..frames * 2] {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *sample = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
        }
        effect.process(&mut buffer, frames, 2, SAMPLE_RATE, None);
        assert!(buffer[..frames * 2].iter().all(|sample| sample.is_finite()));
        remaining -= frames;
    }
}

#[test]
fn process_does_not_allocate() {
    let mut effect = Reverb::new(2, SAMPLE_RATE, &acacia_audio_core::AudioMemory::default()).unwrap();
    let mut buffer = [0.25; 512];
    let operations = measure_memory_operations(|| {
        effect.process(&mut buffer, 256, 2, SAMPLE_RATE, None);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
}

#[test]
fn reset_clears_the_feedback_network() {
    let mut effect = Reverb::new(2, SAMPLE_RATE, &acacia_audio_core::AudioMemory::default()).unwrap();
    set(&mut effect, Reverb::PRE_DELAY_MS, 0.0);
    set(&mut effect, Reverb::MIX, 1.0);
    let mut input = vec![0.0; 10_000];
    input[0] = 1.0;
    effect.process(&mut input, 5_000, 2, SAMPLE_RATE, None);
    effect.reset();

    let mut silence = [0.0; 512];
    effect.process(&mut silence, 256, 2, SAMPLE_RATE, None);
    assert_eq!(silence, [0.0; 512]);
}

#[test]
fn reset_clears_queued_predelay_input() {
    let mut effect = Reverb::new(1, SAMPLE_RATE, &acacia_audio_core::AudioMemory::default()).unwrap();
    set(&mut effect, Reverb::MIX, 1.0);
    let mut impulse = [1.0];
    effect.process(&mut impulse, 1, 1, SAMPLE_RATE, None);
    effect.reset();

    let mut silence = vec![0.0; 6_000];
    effect.process(&mut silence, 6_000, 1, SAMPLE_RATE, None);
    assert!(silence.iter().all(|sample| *sample == 0.0));
}

fn impulse_response(pre_delay_ms: f32, frames: usize) -> Vec<f32> {
    let mut effect = Reverb::new(1, SAMPLE_RATE, &acacia_audio_core::AudioMemory::default()).unwrap();
    set(&mut effect, Reverb::PRE_DELAY_MS, pre_delay_ms);
    set(&mut effect, Reverb::MIX, 1.0);
    let mut output = vec![0.0; frames];
    output[0] = 1.0;
    for block in output.chunks_mut(256) {
        let frames = block.len();
        effect.process(block, frames, 1, SAMPLE_RATE, None);
    }
    output
}

#[test]
fn pre_delay_shifts_the_whole_wet_response_by_its_frames() {
    let delay = frames_for_ms(10.0, SAMPLE_RATE);
    assert!(delay > 0);
    let plain = impulse_response(0.0, 4_000);
    let onset = plain.iter().position(|sample| *sample != 0.0).unwrap();
    assert!(onset > 0);
    let delayed = impulse_response(10.0, 4_000 + delay);
    assert!(delayed[..delay + onset].iter().all(|sample| *sample == 0.0));
    assert_eq!(&delayed[delay..], &plain[..]);
}
