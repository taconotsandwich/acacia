use super::*;

#[test]
fn integer_depths_channel_counts_and_partial_reads_match_the_reference_reader() {
    for bits in [8, 16, 24, 32] {
        for channels in [1, 2, 6, 8] {
            let mut bytes = std::io::Cursor::new(Vec::new());
            let spec = hound::WavSpec {
                channels,
                sample_rate: 48000,
                bits_per_sample: bits,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::new(&mut bytes, spec).unwrap();
            let scale = (1i64 << (bits - 1)) as f64;
            for sample in [-1.0, -0.5, 0.0, 0.5, 1.0 - scale.recip()] {
                for _ in 0..channels {
                    writer.write_sample((sample * scale) as i32).unwrap();
                }
            }
            writer.finalize().unwrap();
            let bytes = bytes.into_inner();
            let expected: Vec<f32> = hound::WavReader::new(std::io::Cursor::new(&bytes))
                .unwrap()
                .samples::<i32>()
                .map(|sample| (f64::from(sample.unwrap()) / scale) as f32)
                .collect();
            let mut decoder = WavDecoder::new(&bytes).unwrap();
            let mut output = vec![9.0; 5 * usize::from(channels) + 1];
            assert_eq!(decoder.decode(&mut output, 100).unwrap(), 5);
            assert_eq!(&output[..expected.len()], expected);
            assert_eq!(*output.last().unwrap(), 9.0);
            assert_eq!(decoder.decode(&mut output, 5).unwrap(), 0);
            assert_eq!(decoder.seek(2).unwrap(), 2);
            assert_eq!(decoder.decode(&mut output, 2).unwrap(), 2);
            assert_eq!(
                &output[..2 * usize::from(channels)],
                &expected[2 * usize::from(channels)..4 * usize::from(channels)]
            );
        }
    }
}

#[test]
fn floating_point_samples_are_decoded_and_nonfinite_values_become_silence() {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut bytes,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for value in [-1.25, 0.0, 0.5, f32::NAN, f32::INFINITY] {
        writer.write_sample(value).unwrap();
    }
    writer.finalize().unwrap();
    let mut decoder = WavDecoder::new(&bytes.into_inner()).unwrap();
    let mut output = [0.0; 5];
    assert_eq!(decoder.decode(&mut output, 5).unwrap(), 5);
    assert_eq!(output, [-1.25, 0.0, 0.5, 0.0, 0.0]);
}

#[test]
fn extensible_valid_bits_use_the_left_aligned_container_and_reject_invalid_headers() {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut bytes,
        hound::WavSpec {
            channels: 6,
            sample_rate: 48000,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..6 {
        writer.write_sample(0x400000_i32).unwrap();
    }
    writer.finalize().unwrap();
    let mut bytes = bytes.into_inner();
    assert_eq!(&bytes[20..22], &0xfffeu16.to_le_bytes());
    bytes[38..40].copy_from_slice(&20u16.to_le_bytes());
    let mut decoder = WavDecoder::new(&bytes).unwrap();
    let mut output = [0.0; 6];
    assert_eq!(decoder.decode(&mut output, 1).unwrap(), 1);
    assert_eq!(output, [0.5; 6]);
    for (offset, value) in [(22, 0), (22, 9), (38, 25), (44, 2)] {
        let mut bad = bytes.clone();
        bad[offset] = value;
        assert!(WavDecoder::new(&bad).is_err(), "offset {offset}");
    }
}
