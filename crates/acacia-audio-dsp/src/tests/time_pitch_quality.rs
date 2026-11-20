use super::*;

const RATE: usize = 48_000;

fn process(input: &[f32], tempo: f64, pitch: f64, window: usize) -> Vec<f32> {
    let mut processor =
        TimePitchProcessor::new(1, RATE as u32, window, &AudioMemory::default()).unwrap();
    let mut result = Vec::new();
    let drain = window * 2 + (MAX_FILTER_LOOKAHEAD + 1) * MAX_STRETCH as usize;
    for i in 0..input.len() + drain {
        assert!(processor.push(&[input.get(i).copied().unwrap_or(0.0)], tempo, pitch));
        let mut output = [0.0];
        while let Some(position) = processor.pop(&mut output) {
            if position.frame < input.len() as f64 {
                result.push(output[0]);
            }
        }
    }
    assert_eq!(result.len(), (input.len() as f64 / tempo).ceil() as usize);
    result
}

fn tone(frame: usize, frequency: f64) -> f32 {
    (std::f64::consts::TAU * frequency * frame as f64 / RATE as f64).sin() as f32
}

fn amplitude(input: &[f32], frequency: f64) -> f64 {
    let (mut real, mut imaginary) = (0.0, 0.0);
    for (i, sample) in input.iter().enumerate() {
        let phase = std::f64::consts::TAU * frequency * i as f64 / RATE as f64;
        real += f64::from(*sample) * phase.cos();
        imaginary += f64::from(*sample) * phase.sin();
    }
    2.0 * real.hypot(imaginary) / input.len() as f64
}

#[test]
fn unity_core_reconstructs_tones_dc_nyquist_and_attacks_without_a_dry_bypass() {
    let source: Vec<_> = (0..RATE / 2)
        .map(|i| {
            0.1 + 0.2 * tone(i, 123.0)
                + 0.15 * tone(i, 2345.0)
                + if i % 2 == 0 { 0.05 } else { -0.05 }
                + if i % 4093 == 0 { 0.25 } else { 0.0 }
        })
        .collect();
    for window in [512, 2048, 4096] {
        // Exercise the spectral core directly: the outer sinc resampler has
        // its own stopband at Nyquist and is not an identity filter there.
        let mut core = vocoder::Vocoder::new(window, window / 32);
        let mut chunk = Vec::with_capacity(window);
        let mut output = Vec::new();
        for start in (0..source.len()).step_by(window / 32) {
            let mut input = vec![0.0; window];
            let frames = window.min(source.len() - start);
            input[..frames].copy_from_slice(&source[start..start + frames]);
            core.analyze(&input);
            core.render(1.0, &mut chunk);
            output.extend_from_slice(&chunk);
        }
        let error = source
            .iter()
            .zip(&output)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(error < 0.002, "window {window}, peak error {error}");
    }
}

#[test]
fn the_first_frame_survives_stretching_even_when_the_clip_is_shorter_than_a_window() {
    for window in [512, 2048, 4096] {
        for length in [1, 17, window / 2] {
            let mut input = vec![0.0; length];
            input[0] = 0.5;
            for tempo in [0.25, 0.75, 1.0, 1.25, 4.0] {
                let output = process(&input, tempo, 1.0, window);
                assert!(
                    output[0] > 0.4,
                    "window {window}, length {length}, tempo {tempo}: lost attack {}",
                    output[0]
                );
            }
        }
    }
}

#[test]
fn fractional_tempo_and_pitch_preserve_a_harmonic_voice_spectrum() {
    let source: Vec<_> = (0..RATE)
        .map(|i| {
            (1..=8)
                .map(|h| tone(i, 220.0 * h as f64) * 0.25 / h as f32)
                .sum()
        })
        .collect();
    for (tempo, pitch) in [
        (0.75, 1.0),
        (1.25, 1.0),
        (0.8, 1.189207115),
        (1.3, 0.840896415),
    ] {
        let output = process(&source, tempo, pitch, WINDOW);
        let clean = &output[WINDOW * 2..output.len() - WINDOW * 2];
        for harmonic in 1..=4 {
            let expected = 0.25 / harmonic as f64;
            let observed = amplitude(clean, 220.0 * harmonic as f64 * pitch);
            assert!(
                (observed - expected).abs() < expected * 0.25,
                "tempo {tempo}, pitch {pitch}, harmonic {harmonic}: {observed}/{expected}"
            );
        }
        assert!(
            clean
                .iter()
                .all(|value| value.is_finite() && value.abs() < 1.0)
        );
    }
}

#[test]
fn stretching_preserves_dc_gain_after_the_initial_window() {
    let source = vec![0.5; RATE / 2];
    for tempo in [0.75, 1.25, 4.0] {
        let output = process(&source, tempo, 1.0, WINDOW);
        let error = output[WINDOW..output.len() - WINDOW]
            .iter()
            .map(|sample| (sample - 0.5).abs())
            .fold(0.0_f32, f32::max);
        assert!(error < 1e-5, "tempo {tempo}, DC gain error {error}");
    }
}

#[test]
fn stretched_percussion_keeps_separate_attacks_and_silent_gaps() {
    let mut source = vec![0.0; RATE];
    for start in [12_000, 24_000, 36_000] {
        for i in 0..480 {
            source[start + i] = tone(i, 1450.0) * (-8.0 * i as f32 / 480.0).exp() * 0.5;
        }
    }
    for tempo in [0.75, 1.25] {
        let output = process(&source, tempo, 1.0, WINDOW);
        for start in [12_000, 24_000, 36_000] {
            let center = (start as f64 / tempo) as usize;
            let radius = (WINDOW as f64 / tempo).ceil() as usize;
            let attack = &output[center - radius..center + radius];
            let peak = attack.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
            assert!(
                peak > 0.05 && peak < 1.0,
                "tempo {tempo}, attack peak {peak}"
            );
            let gap = &output[center + radius * 2..center + radius * 2 + 512];
            assert!(
                gap.iter().all(|x| x.abs() < 1e-5),
                "tempo {tempo}, gap smeared"
            );
        }
    }
}

#[test]
fn a_panned_harmonic_source_keeps_its_channel_balance_through_rate_changes() {
    for window in [512, 2048, 4096] {
        for gain in [-0.4, 0.0, 0.25] {
            let mut processor =
                TimePitchProcessor::new(2, RATE as u32, window, &AudioMemory::default()).unwrap();
            let mut maximum_error = 0.0_f32;
            let mut energy = 0.0_f64;
            let mut frames = 0;
            for i in 0..RATE {
                let envelope = if i % 12_000 < 8_000 { 1.0 } else { 0.0 };
                let sample = (0.2 * tone(i, 196.0) + 0.08 * tone(i, 588.0)) * envelope;
                let tempo = [0.75, 1.25, 0.8][i / 16_000];
                let pitch = [1.0, 1.189207115, 0.840896415][i / 16_000];
                assert!(processor.push(&[sample, sample * gain], tempo, pitch));
                let mut output = [0.0; 2];
                while processor.pop(&mut output).is_some() {
                    maximum_error = maximum_error.max((output[1] - output[0] * gain).abs());
                    energy += f64::from(output[0]).powi(2);
                    frames += 1;
                }
            }
            assert!((energy / frames as f64).sqrt() > 0.05);
            assert!(
                maximum_error < 0.001,
                "window {window}, channel gain {gain}: error {maximum_error}"
            );
        }
    }
}
