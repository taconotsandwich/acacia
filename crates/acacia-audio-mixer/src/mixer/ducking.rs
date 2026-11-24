use super::topology::SidechainDuck;

/// Combine channel power without overflowing on finite f32 input.
pub(super) fn frame_rms(frame: &[f32]) -> f32 {
    let power: f64 = frame.iter().map(|&sample| f64::from(sample).powi(2)).sum();
    (power / frame.len().max(1) as f64).sqrt() as f32
}
test_access! {

pub(super) fn gains(
    key: &[f32],
    channels: usize,
    rate: u32,
    duck: SidechainDuck,
    previous: &mut f32,
    output: &mut [f32],
) {
    let attack = acacia_audio_effects::dsp::smoothing_coefficient(duck.attack_ms, rate);
    let release = acacia_audio_effects::dsp::smoothing_coefficient(duck.release_ms, rate);
    for (frame, gain) in key.chunks_exact(channels).zip(output) {
        let level = 20.0 * frame_rms(frame).max(1e-10).log10();
        let over = (level - duck.threshold_db).max(0.0);
        let target = 10.0_f32.powf(-over * (1.0 - 1.0 / duck.ratio) / 20.0);
        let coefficient = if target < *previous { attack } else { release };
        *previous = target + coefficient * (*previous - target);
        *gain = *previous;
    }
}
}
