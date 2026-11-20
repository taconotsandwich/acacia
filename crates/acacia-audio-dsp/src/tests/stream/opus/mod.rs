use super::*;
use crate::stream::decoder::AudioDecoder;

const TONE_OPUS: &[u8] = include_bytes!("../fixtures/tone.opus");

fn decode_all(mut decoder: OpusDecoder) -> Vec<f32> {
    let expected = decoder.total_frames().unwrap() as usize;
    let channels = usize::from(decoder.channels());
    let capacity = expected + MAX_FRAME_SAMPLES;
    let mut samples = vec![0.0; capacity * channels];
    let frames = decoder.decode(&mut samples, capacity).unwrap();
    samples.truncate(frames * channels);
    assert_eq!(decoder.decode(&mut [0.0; 2], 1).unwrap(), 0);
    samples
}

#[test]
fn decodes_fixture_metadata_length_and_tone() {
    let decoder = OpusDecoder::new(TONE_OPUS).unwrap();
    assert_eq!(decoder.sample_rate(), 48_000);
    assert_eq!(decoder.channels(), 1);
    let expected_frames = decoder.total_frames().unwrap() as usize;

    let samples = decode_all(decoder);
    assert!(samples.len().abs_diff(expected_frames) <= 1);
    let rising_crossings = samples
        .windows(2)
        .filter(|window| window[0] <= 0.0 && window[1] > 0.0)
        .count();
    let seconds = samples.len() as f64 / f64::from(OUTPUT_SAMPLE_RATE);
    let frequency = rising_crossings as f64 / seconds;
    assert!((frequency - 440.0).abs() / 440.0 < 0.02, "{frequency}");
}

#[test]
fn rejects_three_channel_opus_head_with_video_decoder_text() {
    let mut packet = [0u8; 19];
    packet[..8].copy_from_slice(b"OpusHead");
    packet[8] = 1;
    packet[9] = 3;
    let head = parse_opus_head(&packet).unwrap();
    let error = match opus_channels(&head) {
        Ok(_) => panic!("three-channel Opus was accepted"),
        Err(error) => error,
    };
    match error {
        AudioError::UnsupportedFormat(message) => assert_eq!(
            message,
            "Opus with 3 channels needs the multistream decoder"
        ),
        other => panic!("unexpected error: {other}"),
    }
}

#[test]
fn seek_then_decode_matches_full_tail() {
    const TARGET: usize = 47_900;
    const TAIL_FRAMES: usize = 100;
    let expected = decode_all(OpusDecoder::new(TONE_OPUS).unwrap());
    let mut decoder = OpusDecoder::new(TONE_OPUS).unwrap();
    assert_eq!(decoder.seek(TARGET as u64).unwrap(), TARGET as u64);

    let mut actual = vec![0.0; TAIL_FRAMES];
    let frames = decoder.decode(&mut actual, TAIL_FRAMES).unwrap();
    assert_eq!(frames, TAIL_FRAMES);
    actual.truncate(frames);
    assert_eq!(actual, expected[TARGET..TARGET + frames]);
}
