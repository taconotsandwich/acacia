use std::path::Path;

use crate::codec_seek_workload::{ffmpeg, write_signal, write_signal_with_depth};
use acacia_audio_codec::stream::decoder::AudioDecoder;
use acacia_audio_codec::stream::opus::OpusDecoder;
use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_core::AudioCodec;

fn snr(actual: &[f32], expected: &[f32]) -> f64 {
    assert_eq!(actual.len(), expected.len());
    let signal: f64 = expected.iter().map(|v| f64::from(*v).powi(2)).sum();
    let error: f64 = actual
        .iter()
        .zip(expected)
        .map(|(a, b)| f64::from(a - b).powi(2))
        .sum();
    10.0 * (signal / error.max(f64::MIN_POSITIVE)).log10()
}

fn read_pcm(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(bytes.len() % 4, 0);
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&b| f32::from_le_bytes(b))
        .collect()
}

#[test]
#[ignore = "reference acceptance: requires ffmpeg/libopus; run explicitly on the build host"]
fn opus_matches_libopus_across_rates_channels_frames_and_seeks() {
    let directory = tempfile::tempdir().unwrap();
    for (rate, channels, bitrate, frame_ms, application) in [
        (8_000, 1, "12k", "20", "voip"),
        (16_000, 1, "24k", "20", "voip"),
        (24_000, 1, "32k", "40", "voip"),
        (48_000, 2, "128k", "2.5", "lowdelay"),
        (48_000, 2, "96k", "120", "audio"),
    ] {
        let input = directory.path().join("input.wav");
        let encoded = directory.path().join("encoded.opus");
        let reference = directory.path().join("reference.f32");
        write_signal(&input, rate, channels);
        ffmpeg(
            &[
                "-i",
                input.to_str().unwrap(),
                "-c:a",
                "libopus",
                "-b:a",
                bitrate,
                "-frame_duration",
                frame_ms,
                "-application",
                application,
            ],
            &encoded,
        );
        ffmpeg(
            &[
                "-c:a",
                "libopus",
                "-i",
                encoded.to_str().unwrap(),
                "-ar",
                "48000",
                "-f",
                "f32le",
            ],
            &reference,
        );
        let expected = read_pcm(&reference);
        let source = StreamSource::Path(encoded.into());
        let mut decoder = OpusDecoder::from_source(source.clone()).unwrap();
        let mut actual = Vec::new();
        let mut chunk = vec![0.0; 997 * usize::from(channels)];
        loop {
            let frames = decoder.decode(&mut chunk, 997).unwrap();
            if frames == 0 {
                break;
            }
            actual.extend_from_slice(&chunk[..frames * usize::from(channels)]);
        }
        let quality = snr(&actual, &expected);
        println!(
            "OPUS rate={rate} channels={channels} frame_ms={frame_ms} snr_db={quality:.2} frames={}",
            actual.len() / usize::from(channels)
        );
        assert!(
            quality >= 40.0,
            "Opus diverges from libopus: {quality:.2} dB"
        );
        let frames = expected.len() / usize::from(channels);
        for target in [0, 191, frames / 2 + 37, frames - 1_023] {
            let mut decoder = OpusDecoder::from_source(source.clone()).unwrap();
            assert_eq!(decoder.seek(target as u64).unwrap(), target as u64);
            let read = decoder.decode(&mut chunk, 997).unwrap();
            assert_eq!(read, 997);
            let begin = target * usize::from(channels);
            let quality = snr(&chunk, &expected[begin..begin + chunk.len()]);
            println!(
                "OPUS_SEEK rate={rate} frame_ms={frame_ms} target={target} snr_db={quality:.2}"
            );
            assert!(
                quality >= 35.0,
                "seek diverges from reference: {quality:.2} dB"
            );
        }
    }
}

#[test]
#[ignore = "FLAC seek correctness: prepares long clips with ffmpeg; run on the build host"]
fn flac_seeks_preserve_another_streams_pcm() {
    let directory = tempfile::tempdir().unwrap();
    crate::codec_seek_workload::prepare(directory.path());
    crate::codec_seek_workload::execute(directory.path(), false);
}

#[test]
#[ignore = "FLAC PCM reference acceptance: requires ffmpeg; run on the build host"]
fn flac_matches_reference_across_depths_rates_channels_and_seeks() {
    use acacia_audio_codec::stream::symphonia::SymphoniaDecoder;
    let directory = tempfile::tempdir().unwrap();
    for (rate, channels, bits) in [
        (44_100, 1, 16),
        (48_000, 2, 24),
        (96_000, 6, 16),
        (192_000, 8, 24),
    ] {
        let input = directory.path().join("input.wav");
        let encoded = directory.path().join("encoded.flac");
        let reference = directory.path().join("reference.f32");
        write_signal_with_depth(&input, rate, channels, bits);
        ffmpeg(&["-i", input.to_str().unwrap(), "-c:a", "flac"], &encoded);
        ffmpeg(
            &["-i", encoded.to_str().unwrap(), "-f", "f32le"],
            &reference,
        );
        let expected = read_pcm(&reference);
        let mut decoder =
            SymphoniaDecoder::from_source(AudioCodec::Flac, StreamSource::Path(encoded.into()))
                .unwrap();
        assert_eq!(decoder.sample_rate(), rate);
        assert_eq!(decoder.channels(), channels);
        let total = expected.len() / usize::from(channels);
        assert_eq!(decoder.total_frames(), Some(total as u64));
        let mut actual = vec![0.0; expected.len()];
        assert_eq!(decoder.decode(&mut actual, total).unwrap(), total);
        assert_eq!(
            actual, expected,
            "FLAC PCM differs at {rate} Hz, {channels} channels, {bits} bits"
        );
        for target in [0, 191, total / 2 + 37, total - 1023, 4096, 5, total] {
            assert_eq!(decoder.seek(target as u64).unwrap(), target as u64);
            let frames = decoder.decode(&mut actual, 997).unwrap();
            assert_eq!(frames, 997.min(total - target));
            let count = frames * usize::from(channels);
            let start = target * usize::from(channels);
            assert_eq!(
                &actual[..count],
                &expected[start..start + count],
                "FLAC seek differs at {target}"
            );
        }
        println!(
            "FLAC_REFERENCE rate={rate} channels={channels} bits={bits} frames={total} pcm=exact seeks=7"
        );
    }
}

#[cfg(feature = "mp3")]
#[test]
#[ignore = "requires ffmpeg with libmp3lame"]
fn mp3_matches_ffmpeg_across_rates_channels_gapless_modes_and_seeks() {
    use acacia_audio_codec::stream::{probe::probe, symphonia::SymphoniaDecoder};
    let dir = tempfile::tempdir().unwrap();
    for (rate, channels) in [
        (8_000, 1),
        (16_000, 2),
        (22_050, 1),
        (32_000, 2),
        (44_100, 2),
        (48_000, 1),
    ] {
        let source = dir.path().join("signal.wav");
        write_signal(&source, rate, channels);
        for (vbr, xing) in [(false, true), (true, true), (true, false)] {
            let encoded = dir.path().join("signal.mp3");
            let reference = dir.path().join("reference.f32");
            let (rate_flag, rate_value) = if vbr { ("-q:a", "3") } else { ("-b:a", "32k") };
            ffmpeg(
                &[
                    "-i",
                    source.to_str().unwrap(),
                    "-c:a",
                    "libmp3lame",
                    rate_flag,
                    rate_value,
                    "-write_xing",
                    if xing { "1" } else { "0" },
                    "-metadata",
                    "title=Acacia synthetic reference",
                ],
                &encoded,
            );
            ffmpeg(
                &[
                    "-i",
                    encoded.to_str().unwrap(),
                    "-f",
                    "f32le",
                    "-c:a",
                    "pcm_f32le",
                ],
                &reference,
            );
            let expected = read_pcm(&reference);
            let encoded_bytes = std::fs::read(&encoded).unwrap();
            let metadata = probe(&encoded_bytes).unwrap();
            let total = expected.len() / usize::from(channels);
            assert_eq!(
                metadata.total_frames,
                Some(total as u64),
                "{rate} Hz, {channels} channels, VBR {vbr}, Xing {xing}"
            );
            let mut decoder =
                SymphoniaDecoder::from_source(AudioCodec::Mp3, StreamSource::Path(encoded.into()))
                    .unwrap();
            let mut actual = vec![0.0; expected.len()];
            assert_eq!(decoder.decode(&mut actual, total).unwrap(), total);
            assert_eq!(decoder.decode(&mut [0.0; 2], 1).unwrap(), 0);
            assert!(
                snr(&actual, &expected) > 100.0,
                "{rate} Hz, {channels} channels, VBR {vbr}, Xing {xing}: {} dB",
                snr(&actual, &expected)
            );
            for target in [0, 47, total / 2, total - 1, 1153] {
                assert_eq!(decoder.seek(target as u64).unwrap(), target as u64);
                let frames = 97.min(total - target);
                let mut tail = vec![0.0; frames * usize::from(channels)];
                assert_eq!(decoder.decode(&mut tail, frames).unwrap(), frames);
                let offset = target * usize::from(channels);
                let reference = &expected[offset..offset + tail.len()];
                assert!(
                    tail.iter()
                        .zip(reference)
                        .all(|(a, b)| (a - b).abs() < 2e-6),
                    "{rate} Hz, {channels} channels, VBR {vbr}, Xing {xing}, seek {target}: {} dB",
                    snr(&tail, reference)
                );
            }
        }
    }
}
