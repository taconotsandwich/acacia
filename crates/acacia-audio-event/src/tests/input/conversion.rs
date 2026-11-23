#[cfg(test)]
use acacia_audio_mixer::input::ring::construction::capture_ring;
use acacia_audio_mixer::input::timestamp::AudioPcmRead;

use super::*;

const LOOKAHEAD: usize = acacia_audio_core::resample::MAX_FILTER_LOOKAHEAD;

#[test]
fn chunked_reads_match_one_conversion_and_the_signal() {
    let clock = clock(48_000);
    let input = sine(4_410, 1_000.0, 44_100, 1);

    let one_shot = {
        let (mut writer, mut reader) = ring(8_192, 1, &clock);
        writer.write(&input);
        let mut converter = Converter::new(44_100, 48_000, 1, 1, None).unwrap();
        let mut out = vec![0.0; 8_192];
        let frames = converter.read(&mut reader, &mut out).frames;
        out.truncate(frames);
        out
    };

    let chunked = {
        let (mut writer, mut reader) = ring(8_192, 1, &clock);
        let mut converter = Converter::new(44_100, 48_000, 1, 1, None).unwrap();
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
    let expected_frames = acacia_audio_core::resample::available_output_frames(
        input.len() - LOOKAHEAD,
        0.0,
        44_100.0,
        48_000,
    );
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
    let mut fold = Converter::new(48_000, 48_000, 2, 1, None).unwrap();
    let mut out = [0.0; 4];
    assert_eq!(fold.read(&mut reader, &mut out).frames, 3);
    assert_eq!(out, [0.5, 0.0, 0.5, 0.0]);
    // Nothing waits behind a filter at the same rate.
    assert_eq!(reader.available_frames(), 0);
    assert_eq!(fold.read(&mut reader, &mut out).frames, 0);

    let (mut writer, mut reader) = ring(16, 1, &clock);
    writer.write(&[0.25, -0.5]);
    let mut spread = Converter::new(48_000, 48_000, 1, 2, None).unwrap();
    let mut out = [0.0; 6];
    assert_eq!(spread.read(&mut reader, &mut out).frames, 2);
    assert_eq!(out, [0.25, 0.25, -0.5, -0.5, 0.0, 0.0]);
}

#[test]
fn a_converter_is_needed_only_when_the_formats_differ() {
    assert!(
        Converter::between(&format(48_000, 1, 48_000, 1), None)
            .unwrap()
            .is_none()
    );
    assert!(
        Converter::between(&format(48_000, 9, 48_000, 9), None)
            .unwrap()
            .is_none()
    );
    assert!(
        Converter::between(&format(44_100, 1, 48_000, 1), None)
            .unwrap()
            .is_some()
    );
    assert!(
        Converter::between(&format(48_000, 2, 48_000, 1), None)
            .unwrap()
            .is_some()
    );
    assert!(
        Converter::between(&format(48_000, 64, 48_000, 1), None)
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
        assert!(Converter::between(&invalid, None).is_err());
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
            let (mut writer, mut reader) = capture_ring(
                4096,
                channels,
                rate,
                clock.clone(),
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap();
            let mut converter = Converter::between(
                &format(rate, channels as u16, 48_000, channels as u16),
                None,
            )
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
                let (mut writer, mut reader) = capture_ring(
                    4096,
                    1,
                    rate,
                    clock.clone(),
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap();
                writer.write(&source);
                let mut scalar = Converter::new(rate, 48_000, 1, 1, None).unwrap();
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

#[test]
fn conversion_prepares_storage_for_large_reads_and_single_frame_packets() {
    for (rate, channels) in [(44_100, 1_u16), (96_000, 12)] {
        let channels = usize::from(channels);
        let (mut writer, mut reader) = capture_ring(
            4096,
            channels,
            rate,
            clock(48_000),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let mut converter = Converter::new(rate, 48_000, channels as u16, 2, None).unwrap();
        let samples = vec![0.25; channels];
        for _ in 0..4096 {
            writer.write(&samples);
        }
        let mut output = [0.0; 16_384];
        let mut read = AudioPcmRead::default();
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                read = converter.read(&mut reader, &mut output);
            });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        let expected = acacia_audio_core::resample::available_output_frames(
            4096 - LOOKAHEAD,
            0.0,
            f64::from(rate),
            48_000,
        );
        assert_eq!(read.frames, expected);
        assert!(!read.discontinuous);
        assert_eq!(read.dropped_frames, 0);
        assert!(
            output[4 * LOOKAHEAD..read.frames * 2]
                .iter()
                .all(|value| (*value - 0.25).abs() < 1e-5)
        );
    }
}

#[test]
fn large_converted_reads_end_before_an_upstream_gap() {
    let (mut writer, mut reader) = ring(4096, 1, &clock(48_000));
    let mut converter = Converter::new(48_000, 48_000, 1, 2, None).unwrap();
    writer.write(&[0.25; 600]);
    writer.skip_frames(13);
    writer.write(&[0.75; 600]);
    let mut output = [0.0; 4096];
    let first = converter.read(&mut reader, &mut output);
    assert_eq!(first.frames, 600);
    assert!(!first.discontinuous);
    assert!(output[..1200].iter().all(|value| *value == 0.25));
    let resumed = converter.read(&mut reader, &mut output);
    assert_eq!(
        (resumed.frames, resumed.source_frame, resumed.dropped_frames),
        (600, 613, 13)
    );
    assert!(resumed.discontinuous);
    assert!(output[..1200].iter().all(|value| *value == 0.75));
}
