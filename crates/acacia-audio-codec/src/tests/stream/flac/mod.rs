use super::*;
use crate::stream::decoder::AudioDecoder;

const CHANNELS: usize = 2;
const FRAMES: usize = 22_050;
const SAMPLE_RATE: u32 = 44_100;
const TONE_HZ: f64 = 440.0;
const TONE_FLAC: &[u8] = include_bytes!("../fixtures/tone.flac");

fn decode_all(mut decoder: SymphoniaDecoder) -> Vec<f32> {
    let frames = decoder.total_frames().unwrap() as usize;
    let channels = usize::from(decoder.channels());
    let mut samples = vec![0.0; frames * channels];
    assert_eq!(decoder.decode(&mut samples, frames).unwrap(), frames);
    assert_eq!(decoder.decode(&mut [0.0; CHANNELS], 1).unwrap(), 0);
    samples
}

#[test]
fn decodes_fixture_metadata_and_pcm() {
    let decoder = SymphoniaDecoder::new(AudioCodec::Flac, TONE_FLAC).unwrap();
    assert_eq!(decoder.sample_rate(), SAMPLE_RATE);
    assert_eq!(decoder.channels(), CHANNELS as u16);
    assert_eq!(decoder.total_frames(), Some(FRAMES as u64));

    let samples = decode_all(decoder);
    let tolerance = 2.0 / 32_768.0;
    for (frame, stereo) in samples.as_chunks::<CHANNELS>().0.iter().enumerate() {
        let phase = std::f64::consts::TAU * TONE_HZ * frame as f64 / f64::from(SAMPLE_RATE);
        let expected = (phase.sin() * f64::from(i16::MAX)).round() as f32 / 32_768.0;
        assert!((stereo[0] - expected).abs() <= tolerance, "frame {frame}");
        assert_eq!(stereo[0], stereo[1]);
    }
}

#[test]
fn chunked_decode_matches_one_shot() {
    let expected = decode_all(SymphoniaDecoder::new(AudioCodec::Flac, TONE_FLAC).unwrap());
    let mut decoder = SymphoniaDecoder::new(AudioCodec::Flac, TONE_FLAC).unwrap();
    let mut chunk = [0.0; 97 * CHANNELS];
    let mut actual = Vec::new();
    loop {
        let frames = decoder.decode(&mut chunk, 97).unwrap();
        if frames == 0 {
            break;
        }
        actual.extend_from_slice(&chunk[..frames * CHANNELS]);
    }
    assert_eq!(actual, expected);
}

#[test]
fn seek_matches_full_decode_tail() {
    const TARGET: usize = 12_345;
    let expected = decode_all(SymphoniaDecoder::new(AudioCodec::Flac, TONE_FLAC).unwrap());
    let mut decoder = SymphoniaDecoder::new(AudioCodec::Flac, TONE_FLAC).unwrap();
    let mut prefix = vec![0.0; 15_000 * CHANNELS];
    assert_eq!(decoder.decode(&mut prefix, 15_000).unwrap(), 15_000);
    assert_eq!(decoder.seek(TARGET as u64).unwrap(), TARGET as u64);

    let mut actual = vec![0.0; (FRAMES - TARGET) * CHANNELS];
    assert_eq!(decoder.decode(&mut actual, FRAMES).unwrap(), FRAMES - TARGET);
    assert_eq!(actual, expected[TARGET * CHANNELS..]);
}

#[test]
fn random_seeks_include_packet_edges_eof_and_unknown_duration() {
    let expected = decode_all(SymphoniaDecoder::new(AudioCodec::Flac, TONE_FLAC).unwrap());
    for unknown_duration in [false, true] {
        let mut bytes = TONE_FLAC.to_vec();
        if unknown_duration {
            // STREAMINFO stores the total sample count in these low 36 bits.
            bytes[21] &= 0xf0;
            bytes[22..26].fill(0);
        }
        let mut decoder = SymphoniaDecoder::new(AudioCodec::Flac, &bytes).unwrap();
        assert_eq!(decoder.total_frames(), (!unknown_duration).then_some(FRAMES as u64));
        let mut chunk = [0.0; 97 * CHANNELS];
        for target in [FRAMES - 1, 0, 4095, 4096, 4097, 8192, 5, FRAMES - 97] {
            assert_eq!(decoder.seek(target as u64).unwrap(), target as u64);
            let frames = decoder.decode(&mut chunk, 97).unwrap();
            assert_eq!(frames, 97.min(FRAMES - target));
            assert_eq!(
                &chunk[..frames * CHANNELS],
                &expected[target * CHANNELS..(target + frames) * CHANNELS]
            );
        }
        if !unknown_duration {
            assert_eq!(decoder.seek(u64::MAX).unwrap(), FRAMES as u64);
            assert_eq!(decoder.decode(&mut chunk, 97).unwrap(), 0);
            assert_eq!(decoder.seek(0).unwrap(), 0);
            assert_eq!(decoder.decode(&mut chunk, 97).unwrap(), 97);
            assert_eq!(&chunk, &expected[..chunk.len()]);
        }
    }
}

#[test]
fn flac_loader_claims_the_flac_extension() {
    assert_eq!(SymphoniaLoader::new(AudioCodec::Flac).extensions(), &["flac"]);
}
