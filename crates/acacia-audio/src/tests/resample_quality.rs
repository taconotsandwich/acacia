use super::*;

fn tone(rate: u32, frequency: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| (std::f64::consts::TAU * frequency * i as f64 / f64::from(rate)).sin() as f32)
        .collect()
}

fn rms(samples: &[f32]) -> f64 {
    (samples.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
}

#[test]
fn measure_response_against_analytic_bandlimited_signals() {
    for (source_rate, output_rate, frequency) in [
        (8_000, 48_000, 1_000.0),
        (44_100, 48_000, 1_000.0),
        (44_100, 48_000, 15_000.0),
        (48_000, 44_100, 1_000.0),
        (48_000, 44_100, 23_000.0),
        (96_000, 48_000, 10_000.0),
        (96_000, 48_000, 30_000.0),
        (192_000, 48_000, 30_000.0),
    ] {
        let input = tone(source_rate, frequency, source_rate as usize / 5);
        let frames = output_rate as usize / 5;
        let mut actual = Vec::with_capacity(frames);
        convert_source_format_into(
            &input,
            ResampleSpec {
                input_channels: 1,
                source_rate,
                output_rate,
                source_phase: 0.0,
                output_channels: 1,
                max_output_frames: frames,
            },
            &mut actual,
        );
        assert_eq!(actual.len(), frames);
        assert!(actual.iter().all(|x| x.is_finite()));
        let rejected = frequency >= f64::from(source_rate.min(output_rate)) * 0.5;
        let expected = if rejected {
            vec![0.0; frames]
        } else {
            tone(output_rate, frequency, frames)
        };
        let measured = &actual[128..frames - 128];
        let reference = &expected[128..frames - 128];
        let error: Vec<_> = measured.iter().zip(reference).map(|(a, b)| a - b).collect();
        let gain_db = 20.0
            * (rms(measured) / std::f64::consts::FRAC_1_SQRT_2)
                .max(1e-12)
                .log10();
        let error_db = 20.0
            * (rms(&error) / std::f64::consts::FRAC_1_SQRT_2)
                .max(1e-12)
                .log10();
        println!("RESAMPLE source={source_rate} output={output_rate} tone_hz={frequency} stopband={rejected} gain_db={gain_db:.2} error_db={error_db:.2}");
        if source_rate == output_rate || frequency <= 1_000.0 {
            assert!(
                error_db < -20.0,
                "low-frequency conversion error: {error_db} dB"
            );
        }
    }
}
