pub(super) const RATE: u32 = 48000;

pub(super) fn bursts(gain: f32) -> Vec<f32> {
    let mut pcm = vec![0.0; RATE as usize * 2];
    for start in [9600, 28800, 48000, 67200] {
        for (i, sample) in pcm[start..start + 1920].iter_mut().enumerate() {
            *sample = gain * (std::f32::consts::TAU * 1000.0 * i as f32 / RATE as f32).sin();
        }
    }
    pcm
}
