use super::*;

/// Each ASIO sample type with one value as the driver stores it and as a
/// stream callback reads it.
fn layouts() -> [(i32, SampleFormat, Vec<u8>, Vec<u8>); 10] {
    let i16_value = 0x1234_i16;
    let i24_value = -0x12_3456_i32;
    let i32_value = -0x1234_5678_i32;
    [
        (
            0,
            SampleFormat::I16,
            i16_value.to_be_bytes().into(),
            i16_value.to_ne_bytes().into(),
        ),
        (
            1,
            SampleFormat::I24,
            i24_value.to_be_bytes()[1..].into(),
            i24_value.to_ne_bytes().into(),
        ),
        (
            2,
            SampleFormat::I32,
            i32_value.to_be_bytes().into(),
            i32_value.to_ne_bytes().into(),
        ),
        (
            3,
            SampleFormat::F32,
            0.25_f32.to_be_bytes().into(),
            0.25_f32.to_ne_bytes().into(),
        ),
        (
            4,
            SampleFormat::F64,
            0.25_f64.to_be_bytes().into(),
            0.25_f64.to_ne_bytes().into(),
        ),
        (
            16,
            SampleFormat::I16,
            i16_value.to_le_bytes().into(),
            i16_value.to_ne_bytes().into(),
        ),
        (
            17,
            SampleFormat::I24,
            i24_value.to_le_bytes()[..3].into(),
            i24_value.to_ne_bytes().into(),
        ),
        (
            18,
            SampleFormat::I32,
            i32_value.to_le_bytes().into(),
            i32_value.to_ne_bytes().into(),
        ),
        (
            19,
            SampleFormat::F32,
            0.25_f32.to_le_bytes().into(),
            0.25_f32.to_ne_bytes().into(),
        ),
        (
            20,
            SampleFormat::F64,
            0.25_f64.to_le_bytes().into(),
            0.25_f64.to_ne_bytes().into(),
        ),
    ]
}

#[test]
fn every_native_layout_reads_and_mixes_its_own_channel() {
    const FRAMES: usize = 3;
    const CHANNELS: usize = 2;
    for (code, format, native, host) in layouts() {
        let sample = NativeSample::from_code(code).unwrap();
        assert_eq!((sample.format(), sample.bytes()), (format, native.len()), "{code}");
        assert_eq!(host.len(), format.sample_size(), "{code}");
        let buffer = native.repeat(FRAMES);
        for channel in 0..CHANNELS {
            let mut expected = vec![0; host.len() * CHANNELS * FRAMES];
            for frame in expected.chunks_exact_mut(host.len() * CHANNELS) {
                frame[channel * host.len()..][..host.len()].copy_from_slice(&host);
            }
            let mut samples = vec![0; expected.len()];
            sample.read_channel(&buffer, &mut samples, channel, CHANNELS);
            assert_eq!(samples, expected, "read {code}, channel {channel}");

            let mut mixed = vec![0; buffer.len()];
            sample.mix_channel(&samples, &mut mixed, channel, CHANNELS);
            assert_eq!(mixed, buffer, "mix {code}, channel {channel}");
            sample.mix_channel(&samples, &mut mixed, 1 - channel, CHANNELS);
            assert_eq!(mixed, buffer, "mix {code}, silent channel");
        }
    }
}

#[test]
fn sample_types_a_stream_cannot_carry_are_refused() {
    for code in [-1, 5, 8, 15, 21, 24, 27, 32, 40, i32::MIN, i32::MAX] {
        assert_eq!(NativeSample::from_code(code), None, "{code}");
    }
}

#[test]
fn integer_mixes_saturate_at_both_ends() {
    for (code, max) in [
        (0, i32::from(i16::MAX)),
        (1, 0x7f_ffff),
        (2, i32::MAX),
        (16, i32::from(i16::MAX)),
        (17, 0x7f_ffff),
        (18, i32::MAX),
    ] {
        let sample = NativeSample::from_code(code).unwrap();
        for (first, second, expected) in [(max, 1, max), (-max, -2, -max - 1), (max, -1, max - 1)] {
            let bytes = |value: i32| match sample.format() {
                SampleFormat::I16 => (value as i16).to_ne_bytes().to_vec(),
                _ => value.to_ne_bytes().to_vec(),
            };
            let mut native = vec![0; sample.bytes()];
            sample.mix_channel(&bytes(first), &mut native, 0, 1);
            sample.mix_channel(&bytes(second), &mut native, 0, 1);
            let mut mixed = bytes(0);
            sample.read_channel(&native, &mut mixed, 0, 1);
            assert_eq!(mixed, bytes(expected), "{code}: {first} + {second}");
        }
    }
}

#[test]
fn float_mixes_add_beyond_full_scale() {
    for code in [3, 4, 19, 20] {
        let sample = NativeSample::from_code(code).unwrap();
        let bytes = |value: f32| match sample.format() {
            SampleFormat::F64 => f64::from(value).to_ne_bytes().to_vec(),
            _ => value.to_ne_bytes().to_vec(),
        };
        let mut native = vec![0; sample.bytes()];
        sample.mix_channel(&bytes(0.75), &mut native, 0, 1);
        sample.mix_channel(&bytes(0.5), &mut native, 0, 1);
        let mut mixed = bytes(0.0);
        sample.read_channel(&native, &mut mixed, 0, 1);
        assert_eq!(mixed, bytes(1.25), "{code}");
    }
}
