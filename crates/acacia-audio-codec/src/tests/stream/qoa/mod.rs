use super::*;
use crate::stream::decoder::AudioDecoder;

const CHANNELS: usize = 2;
const FRAMES: usize = 22_050;
const SAMPLE_RATE: u32 = 44_100;

fn source_samples() -> Vec<i16> {
    let duration = FRAMES as f64 / f64::from(SAMPLE_RATE);
    let mut samples = Vec::with_capacity(FRAMES * CHANNELS);
    for frame in 0..FRAMES {
        let time = frame as f64 / f64::from(SAMPLE_RATE);
        let sine = (std::f64::consts::TAU * 440.0 * time).sin() * 0.7;
        let sweep_phase = std::f64::consts::TAU * (220.0 * time + 0.5 * (1_760.0 - 220.0) * time * time / duration);
        let sweep = sweep_phase.sin() * 0.65;
        samples.push((sine * f64::from(i16::MAX)).round() as i16);
        samples.push((sweep * f64::from(i16::MAX)).round() as i16);
    }
    samples
}

fn initial_lms() -> Lms {
    Lms {
        history: [0; LMS_LEN],
        weights: [0, 0, -8_192, 16_384],
    }
}

fn encode_qoa(samples: &[i16]) -> Vec<u8> {
    assert_eq!(samples.len(), FRAMES * CHANNELS);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(QOA_MAGIC);
    bytes.extend_from_slice(&(FRAMES as u32).to_be_bytes());
    let mut lms = vec![initial_lms(); CHANNELS];
    for frame_start in (0..FRAMES).step_by(FRAME_LEN) {
        let frame_samples = (FRAMES - frame_start).min(FRAME_LEN);
        write_frame_header(&mut bytes, frame_samples);
        for state in &lms {
            write_lms(&mut bytes, state);
        }
        for slice_start in (0..frame_samples).step_by(SLICE_LEN) {
            for (channel, state) in lms.iter_mut().enumerate() {
                let (slice, next_lms) = encode_slice(samples, frame_start, frame_samples, slice_start, channel, *state);
                bytes.extend_from_slice(&slice.to_be_bytes());
                *state = next_lms;
            }
        }
    }
    bytes
}

fn write_frame_header(bytes: &mut Vec<u8>, samples: usize) {
    bytes.push(CHANNELS as u8);
    let rate = SAMPLE_RATE.to_be_bytes();
    bytes.extend_from_slice(&rate[1..]);
    bytes.extend_from_slice(&(samples as u16).to_be_bytes());
    let size = u16::try_from(frame_size(CHANNELS, samples)).unwrap();
    bytes.extend_from_slice(&size.to_be_bytes());
}

fn write_lms(bytes: &mut Vec<u8>, lms: &Lms) {
    for sample in lms.history {
        bytes.extend_from_slice(&(sample as i16).to_be_bytes());
    }
    for weight in lms.weights {
        bytes.extend_from_slice(&(weight as i16).to_be_bytes());
    }
}

fn encode_slice(
    samples: &[i16],
    frame_start: usize,
    frame_samples: usize,
    slice_start: usize,
    channel: usize,
    initial: Lms,
) -> (u64, Lms) {
    let slice_samples = (frame_samples - slice_start).min(SLICE_LEN);
    let mut best_rank = u64::MAX;
    let mut best_slice = 0;
    let mut best_lms = initial;
    for scalefactor in 0..DEQUANT_TAB.len() {
        let mut candidate = initial;
        let mut encoded = (scalefactor as u64) << 60;
        let mut rank = 0u64;
        for index in 0..slice_samples {
            let frame = frame_start + slice_start + index;
            let sample = i32::from(samples[frame * CHANNELS + channel]);
            let (quantized, reconstructed, dequantized, error) = quantize(sample, candidate.predict(), scalefactor);
            encoded |= (quantized as u64) << (57 - index * 3);
            candidate.update(reconstructed, dequantized);
            rank = rank.saturating_add(error);
        }
        if rank < best_rank {
            best_rank = rank;
            best_slice = encoded;
            best_lms = candidate;
        }
    }
    (best_slice, best_lms)
}

fn quantize(sample: i32, predicted: i32, scalefactor: usize) -> (usize, i32, i32, u64) {
    let mut best = (0, 0, 0, u64::MAX);
    for (quantized, &dequantized) in DEQUANT_TAB[scalefactor].iter().enumerate() {
        let reconstructed = predicted.saturating_add(dequantized).clamp(-32_768, 32_767);
        let difference = i64::from(sample) - i64::from(reconstructed);
        let error = difference.unsigned_abs().saturating_pow(2);
        if error < best.3 {
            best = (quantized, reconstructed, dequantized, error);
        }
    }
    best
}

fn decode_all(bytes: &[u8]) -> Vec<f32> {
    let mut decoder = QoaDecoder::new(bytes).unwrap();
    let mut samples = vec![0.0; FRAMES * CHANNELS];
    assert_eq!(decoder.decode(&mut samples, FRAMES).unwrap(), FRAMES);
    assert_eq!(decoder.decode(&mut [0.0; CHANNELS], 1).unwrap(), 0);
    samples
}

fn golden_constant_qoa() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"qoaf");
    bytes.extend_from_slice(&20u32.to_be_bytes());
    bytes.push(1);
    bytes.extend_from_slice(&44_100u32.to_be_bytes()[1..]);
    bytes.extend_from_slice(&20u16.to_be_bytes());
    bytes.extend_from_slice(&32u16.to_be_bytes());
    bytes.extend_from_slice(&[0; 16]);
    bytes.extend_from_slice(&0u64.to_be_bytes());
    bytes
}

#[test]
fn decodes_independent_constant_golden_vector() {
    let bytes = golden_constant_qoa();
    let mut decoder = QoaDecoder::new(&bytes).unwrap();
    let mut samples = [0.0; 20];
    assert_eq!(decoder.decode(&mut samples, 20).unwrap(), 20);
    assert_eq!(samples, [1.0 / 32_768.0; 20]);
}

/// One sample in each of eight channels, every LMS state zero, so each
/// channel decodes to the dequantized residual its slice names alone.
fn residual_probe_qoa(scalefactor: usize) -> Vec<u8> {
    const PROBE_CHANNELS: usize = 8;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"qoaf");
    bytes.extend_from_slice(&1u32.to_be_bytes());
    bytes.push(PROBE_CHANNELS as u8);
    bytes.extend_from_slice(&44_100u32.to_be_bytes()[1..]);
    bytes.extend_from_slice(&1u16.to_be_bytes());
    // Frame header, then per channel 16 bytes of LMS state and one slice.
    let size = 8 + PROBE_CHANNELS * (16 + 8);
    bytes.extend_from_slice(&(size as u16).to_be_bytes());
    bytes.extend_from_slice(&[0; PROBE_CHANNELS * 16]);
    for quantized in 0..PROBE_CHANNELS {
        let slice = ((scalefactor as u64) << 60) | ((quantized as u64) << 57);
        bytes.extend_from_slice(&slice.to_be_bytes());
    }
    bytes
}

/// The specification's dequantization: `round(scalefactor * dqt[q])` with
/// `scalefactor = round((s + 1)^2.75)`, both rounding half away from zero.
fn specified_dequantized(scalefactor: usize, quantized: usize) -> f32 {
    const DQT: [f64; 8] = [0.75, -0.75, 2.5, -2.5, 4.5, -4.5, 7.0, -7.0];
    let scale = ((scalefactor + 1) as f64).powf(2.75).round();
    (scale * DQT[quantized]).round() as f32
}

#[test]
fn every_scale_factor_and_residual_decodes_to_the_specified_step() {
    for scalefactor in 0..16 {
        let mut decoder = QoaDecoder::new(&residual_probe_qoa(scalefactor)).unwrap();
        let mut samples = [0.0; 8];
        assert_eq!(decoder.decode(&mut samples, 1).unwrap(), 1);
        for (quantized, sample) in samples.iter().enumerate() {
            let expected = specified_dequantized(scalefactor, quantized) / 32_768.0;
            assert_eq!(*sample, expected, "scale factor {scalefactor}, residual {quantized}");
        }
    }
}

/// A mono stream of `frames` whole frames of silence at `sample_rate`.
fn silent_qoa(frames: usize, sample_rate: u32) -> Vec<u8> {
    // Frame header, 16 bytes of LMS state, then 8 bytes per 20-sample slice.
    let size = 8 + 16 + 8 * FRAME_LEN / 20;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"qoaf");
    bytes.extend_from_slice(&((frames * FRAME_LEN) as u32).to_be_bytes());
    for _ in 0..frames {
        bytes.push(1);
        bytes.extend_from_slice(&sample_rate.to_be_bytes()[1..]);
        bytes.extend_from_slice(&(FRAME_LEN as u16).to_be_bytes());
        bytes.extend_from_slice(&(size as u16).to_be_bytes());
        bytes.resize(bytes.len() + size - 8, 0);
    }
    bytes
}

#[test]
fn opening_rejects_a_later_frame_that_breaks_the_stream() {
    let valid = silent_qoa(3, 44_100);
    assert!(QoaDecoder::new(&valid).is_ok());
    let frame_bytes = (valid.len() - 8) / 3;
    let third = 8 + 2 * frame_bytes;

    let mut rate_change = valid.clone();
    rate_change[third + 1..third + 4].copy_from_slice(&48_000u32.to_be_bytes()[1..]);
    assert!(QoaDecoder::new(&rate_change).is_err());

    let mut short_total = valid.clone();
    short_total[4..8].copy_from_slice(&((2 * FRAME_LEN + 100) as u32).to_be_bytes());
    assert!(QoaDecoder::new(&short_total).is_err());

    assert!(QoaDecoder::new(&valid[..valid.len() - 1]).is_err());
}

#[test]
fn decode_stops_at_the_whole_frames_the_output_holds() {
    let encoded = encode_qoa(&source_samples());
    let expected = decode_all(&encoded);
    let mut decoder = QoaDecoder::new(&encoded).unwrap();
    let mut output = [0.0; 10 * CHANNELS + 1];
    assert_eq!(decoder.decode(&mut output, 1_000).unwrap(), 10);
    assert_eq!(output[..10 * CHANNELS], expected[..10 * CHANNELS]);
    assert_eq!(output[10 * CHANNELS], 0.0);
}

#[test]
fn qoa_loader_claims_the_qoa_extension() {
    assert_eq!(QoaLoader.extensions(), &["qoa"]);
}

#[test]
fn lms_prediction_uses_format_defined_i32_wrapping() {
    let lms = Lms {
        history: [32_767; LMS_LEN],
        weights: [32_767; LMS_LEN],
    };
    assert_eq!(lms.predict(), -32);
}

#[test]
fn round_trip_has_more_than_forty_db_snr() {
    let source = source_samples();
    let encoded = encode_qoa(&source);
    let decoder = QoaDecoder::new(&encoded).unwrap();
    assert_eq!(decoder.sample_rate(), SAMPLE_RATE);
    assert_eq!(decoder.channels(), CHANNELS as u16);
    assert_eq!(decoder.total_frames(), Some(FRAMES as u64));

    let decoded = decode_all(&encoded);
    let (signal, noise) =
        source
            .iter()
            .zip(&decoded)
            .fold((0.0f64, 0.0f64), |(signal, noise), (&expected, &actual)| {
                let expected = f64::from(expected) / 32_768.0;
                (
                    signal + expected * expected,
                    noise + (expected - f64::from(actual)).powi(2),
                )
            });
    let snr = 10.0 * (signal / noise).log10();
    assert!(snr > 40.0, "SNR was {snr:.2} dB");
}

#[test]
fn chunked_decode_matches_one_shot() {
    let encoded = encode_qoa(&source_samples());
    let expected = decode_all(&encoded);
    let mut decoder = QoaDecoder::new(&encoded).unwrap();
    let mut chunk = [0.0; 100 * CHANNELS];
    let mut actual = Vec::new();
    loop {
        let frames = decoder.decode(&mut chunk, 100).unwrap();
        if frames == 0 {
            break;
        }
        actual.extend_from_slice(&chunk[..frames * CHANNELS]);
    }
    assert_eq!(actual, expected);
}

#[test]
fn seek_matches_full_decode_tail() {
    const TARGET: usize = 6_789;
    let encoded = encode_qoa(&source_samples());
    let expected = decode_all(&encoded);
    let mut decoder = QoaDecoder::new(&encoded).unwrap();
    assert_eq!(decoder.seek(TARGET as u64).unwrap(), TARGET as u64);
    let mut actual = vec![0.0; (FRAMES - TARGET) * CHANNELS];
    assert_eq!(decoder.decode(&mut actual, FRAMES).unwrap(), FRAMES - TARGET);
    assert_eq!(actual, expected[TARGET * CHANNELS..]);
}
