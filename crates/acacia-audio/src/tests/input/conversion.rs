use super::*;

const LOOKAHEAD: usize = crate::resample::MAX_FILTER_LOOKAHEAD;

#[test]
fn chunked_reads_match_one_conversion_and_the_signal() {
    let clock = clock(48_000);
    let input = sine(4_410, 1_000.0, 44_100, 1);

    let one_shot = {
        let (mut writer, mut reader) = ring(8_192, 1, &clock);
        writer.write(&input);
        let mut converter = Converter::new(44_100, 48_000, 1, 1).unwrap();
        let mut out = vec![0.0; 8_192];
        let frames = converter.read(&mut reader, &mut out).frames;
        out.truncate(frames);
        out
    };

    let chunked = {
        let (mut writer, mut reader) = ring(8_192, 1, &clock);
        let mut converter = Converter::new(44_100, 48_000, 1, 1).unwrap();
        let mut out = Vec::new();
        let mut block = [0.0; 37];
        for device_block in input.chunks(441) {
            writer.write(device_block);
            loop {
                let frames = converter.read(&mut reader, &mut block).frames;
                if frames == 0 {
                    break;
                }
                out.extend_from_slice(&block[..frames]);
            }
        }
        out
    };

    // The last lookahead frames stay inside the filter until more arrive.
    let expected_frames =
        crate::resample::available_output_frames(input.len() - LOOKAHEAD, 0.0, 44_100.0, 48_000);
    assert_eq!(one_shot.len(), expected_frames);
    assert_eq!(chunked.len(), one_shot.len());
    for (frame, (a, b)) in one_shot.iter().zip(&chunked).enumerate() {
        assert!((a - b).abs() < 1e-5, "frame {frame}: {a} vs {b}");
    }
    // Past the filter's start-up, the output is the same sine at 48 kHz.
    for (frame, value) in one_shot.iter().enumerate().skip(2 * LOOKAHEAD) {
        let expected = (std::f64::consts::TAU * 1_000.0 * frame as f64 / 48_000.0).sin() as f32;
        assert!(
            (value - expected).abs() < 0.01,
            "frame {frame}: {value} vs {expected}"
        );
    }
}

#[test]
fn channels_fold_and_spread_without_resampling() {
    let clock = clock(48_000);

    let (mut writer, mut reader) = ring(16, 2, &clock);
    writer.write(&[0.25, 0.75, -1.0, 1.0, 0.5, 0.5]);
    let mut fold = Converter::new(48_000, 48_000, 2, 1).unwrap();
    let mut out = [0.0; 4];
    assert_eq!(fold.read(&mut reader, &mut out).frames, 3);
    assert_eq!(out, [0.5, 0.0, 0.5, 0.0]);
    // Nothing waits behind a filter at the same rate.
    assert_eq!(reader.available_frames(), 0);
    assert_eq!(fold.read(&mut reader, &mut out).frames, 0);

    let (mut writer, mut reader) = ring(16, 1, &clock);
    writer.write(&[0.25, -0.5]);
    let mut spread = Converter::new(48_000, 48_000, 1, 2).unwrap();
    let mut out = [0.0; 6];
    assert_eq!(spread.read(&mut reader, &mut out).frames, 2);
    assert_eq!(out, [0.25, 0.25, -0.5, -0.5, 0.0, 0.0]);
}

#[test]
fn a_converter_is_needed_only_when_the_formats_differ() {
    assert!(
        Converter::between(&format(48_000, 1, 48_000, 1))
            .unwrap()
            .is_none()
    );
    assert!(
        Converter::between(&format(48_000, 9, 48_000, 9))
            .unwrap()
            .is_none()
    );
    assert!(
        Converter::between(&format(44_100, 1, 48_000, 1))
            .unwrap()
            .is_some()
    );
    assert!(
        Converter::between(&format(48_000, 2, 48_000, 1))
            .unwrap()
            .is_some()
    );
    assert!(
        Converter::between(&format(48_000, 64, 48_000, 1))
            .unwrap()
            .is_some()
    );
    for invalid in [
        format(48_000, 65, 48_000, 1),
        format(48_000, 1, 48_000, 65),
        format(48_000, 65, 48_000, 65),
        format(48_000, 0, 48_000, 0),
        format(0, 1, 0, 1),
    ] {
        assert!(Converter::between(&invalid).is_err());
    }
}

#[test]
fn wide_capture_reads_match_independent_channel_resampling() {
    for channels in [12, 64] {
        for rate in [44_100, 96_000] {
            let input: Vec<f32> = (0..2048)
                .flat_map(|frame| {
                    (0..channels).map(move |channel| {
                        (frame as f32 * (channel + 1) as f32 * 0.001).sin() * 0.25
                    })
                })
                .collect();
            let clock = clock(48_000);
            let (mut writer, mut reader) = capture_ring(4096, channels, rate, clock.clone());
            let mut converter =
                Converter::between(&format(rate, channels as u16, 48_000, channels as u16))
                    .unwrap()
                    .unwrap();
            let mut actual = Vec::new();
            let mut block = vec![0.0; 37 * channels];
            for chunk in input.chunks(131 * channels) {
                writer.write(chunk);
                loop {
                    let read = converter.read(&mut reader, &mut block);
                    if read.frames == 0 {
                        break;
                    }
                    assert!(!read.discontinuous);
                    assert_eq!(read.dropped_frames, 0);
                    actual.extend_from_slice(&block[..read.frames * channels]);
                }
            }
            assert!(actual.len() / channels > 900);
            for channel in 0..channels {
                let source: Vec<_> = input
                    .chunks_exact(channels)
                    .map(|frame| frame[channel])
                    .collect();
                let (mut writer, mut reader) = capture_ring(4096, 1, rate, clock.clone());
                writer.write(&source);
                let mut scalar = Converter::new(rate, 48_000, 1, 1).unwrap();
                let mut expected = vec![0.0; 4096];
                let count = scalar.read(&mut reader, &mut expected).frames;
                assert_eq!(actual.len() / channels, count);
                for (frame, expected) in expected[..count].iter().enumerate() {
                    assert!(
                        (actual[frame * channels + channel] - expected).abs() < 1e-5,
                        "rate={rate} channel={channel} frame={frame}"
                    );
                }
            }
        }
    }
}
