//! QOA encoding into the fixed frames `stream::qoa` decodes. Every slice tries
//! all sixteen scale factors and keeps the one with the least squared error.

use acacia_audio_codec::stream::qoa::{
    DEQUANT_TAB, FRAME_LEN, Lms, QOA_MAGIC, SLICE_LEN, frame_size,
};

const SCALE_FACTORS: [i64; 16] = [
    1, 7, 21, 45, 84, 138, 211, 304, 421, 562, 731, 928, 1157, 1419, 1715, 2048,
];
/// Index of each clamped scaled residual, -8 to 8, into a `DEQUANT_TAB` row.
const QUANT_TAB: [u8; 17] = [7, 7, 7, 5, 5, 3, 3, 1, 0, 0, 2, 2, 4, 4, 6, 6, 6];
const INITIAL_WEIGHTS: [i32; 4] = [0, 0, -(1 << 13), 1 << 14];
/// Above this total weight energy a slice is penalized, which keeps the
/// predictor from growing into audible pops.
const WEIGHT_ENERGY_LIMIT: i64 = 0x8ff;

/// Interleaved PCM as a whole QOA file. Lossy at a fixed rate, so it has no
/// quality setting. `frames` is below 2^32 and `sample_rate` below 2^24.
pub(super) fn encode_qoa(pcm: &[f32], channels: usize, sample_rate: u32) -> Vec<u8> {
    let samples: Vec<i32> = pcm
        .iter()
        .map(|sample| (sample * 32768.0).round().clamp(-32768.0, 32767.0) as i32)
        .collect();
    let frames = samples.len() / channels;
    let mut lms = vec![
        Lms {
            history: [0; 4],
            weights: INITIAL_WEIGHTS,
        };
        channels
    ];
    let mut scales = vec![0; channels];
    let mut out =
        Vec::with_capacity(8 + frames.div_ceil(FRAME_LEN) * frame_size(channels, FRAME_LEN));
    out.extend_from_slice(QOA_MAGIC);
    out.extend_from_slice(&(frames as u32).to_be_bytes());
    for frame_start in (0..frames).step_by(FRAME_LEN) {
        let frame_len = FRAME_LEN.min(frames - frame_start);
        out.push(channels as u8);
        out.extend_from_slice(&sample_rate.to_be_bytes()[1..]);
        out.extend_from_slice(&(frame_len as u16).to_be_bytes());
        out.extend_from_slice(&(frame_size(channels, frame_len) as u16).to_be_bytes());
        for state in &lms {
            for value in state.history.iter().chain(&state.weights) {
                out.extend_from_slice(&(*value as i16).to_be_bytes());
            }
        }
        for slice_start in (frame_start..frame_start + frame_len).step_by(SLICE_LEN) {
            let slice_len = SLICE_LEN.min(frame_start + frame_len - slice_start);
            for channel in 0..channels {
                let word = encode_slice(
                    &samples[slice_start * channels..(slice_start + slice_len) * channels],
                    channels,
                    channel,
                    &mut lms[channel],
                    &mut scales[channel],
                );
                out.extend_from_slice(&word.to_be_bytes());
            }
        }
    }
    out
}

/// One channel's slice as its 64-bit word, a short slice's unused low bits zero.
/// Neighboring slices tend to share a scale, so the search starts at `scale`,
/// which lets its rank abandon the others early.
fn encode_slice(
    samples: &[i32],
    channels: usize,
    channel: usize,
    lms: &mut Lms,
    scale: &mut usize,
) -> u64 {
    let slice_len = samples.len() / channels;
    let mut best: Option<(u64, u64, Lms, usize)> = None;
    'scales: for offset in 0..SCALE_FACTORS.len() {
        let candidate = (*scale + offset) % SCALE_FACTORS.len();
        let mut state = *lms;
        let mut word = candidate as u64;
        let mut rank = 0u64;
        for frame in samples.chunks_exact(channels) {
            let sample = frame[channel];
            let predicted = state.predict();
            let scaled = scaled_residual(i64::from(sample) - i64::from(predicted), candidate);
            let quantized = QUANT_TAB[(scaled.clamp(-8, 8) + 8) as usize];
            let dequantized = DEQUANT_TAB[candidate][usize::from(quantized)];
            let reconstructed = predicted.saturating_add(dequantized).clamp(-32768, 32767);
            let error = i64::from(sample) - i64::from(reconstructed);
            let penalty = weight_penalty(&state);
            rank = rank.saturating_add((error * error + penalty * penalty) as u64);
            if best.as_ref().is_some_and(|best| rank > best.0) {
                continue 'scales;
            }
            state.update(reconstructed, dequantized);
            word = word << 3 | u64::from(quantized);
        }
        if best.as_ref().is_none_or(|best| rank < best.0) {
            best = Some((rank, word, state, candidate));
        }
    }
    let (_, word, state, candidate) = best.expect("the first scale factor is never abandoned");
    *lms = state;
    *scale = candidate;
    word << ((SLICE_LEN - slice_len) * 3)
}

/// `residual / scale` rounded away from zero, so a nonzero residual never
/// quantizes to nothing, by a fixed-point reciprocal of the scale factor.
fn scaled_residual(residual: i64, scale: usize) -> i64 {
    let factor = SCALE_FACTORS[scale];
    let reciprocal = ((1 << 16) + factor - 1) / factor;
    let scaled = (residual * reciprocal + (1 << 15)) >> 16;
    scaled + residual.signum() - scaled.signum()
}

fn weight_penalty(lms: &Lms) -> i64 {
    let energy: i64 = lms
        .weights
        .iter()
        .map(|weight| i64::from(*weight) * i64::from(*weight))
        .sum();
    ((energy >> 18) - WEIGHT_ENERGY_LIMIT).max(0)
}
