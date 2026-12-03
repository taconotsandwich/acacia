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
        AudioError::UnsupportedFormat(message) => {
            assert_eq!(message, "Opus with 3 channels needs the multistream decoder")
        }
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

const PACKET_FRAMES: usize = 960;

/// A stereo Ogg Opus stream of `packets` 20 ms packets: a 440 Hz tone at
/// half scale on the left and a 660 Hz tone at quarter scale on the right.
fn stereo_opus(packets: usize) -> Vec<u8> {
    const SERIAL: u32 = 0x0a0d;
    let mut encoder = ropus::Encoder::builder(48_000, ropus::Channels::Stereo, ropus::Application::Audio)
        .build()
        .unwrap();
    let mut head = b"OpusHead".to_vec();
    head.extend_from_slice(&[1, 2]);
    head.extend_from_slice(&(encoder.lookahead() as u16).to_le_bytes());
    head.extend_from_slice(&48_000u32.to_le_bytes());
    head.extend_from_slice(&[0, 0, 0]);
    let mut tags = b"OpusTags".to_vec();
    tags.extend_from_slice(&[0; 8]);
    let mut writer = ogg::PacketWriter::new(Vec::new());
    writer
        .write_packet(head, SERIAL, ogg::PacketWriteEndInfo::EndPage, 0)
        .unwrap();
    writer
        .write_packet(tags, SERIAL, ogg::PacketWriteEndInfo::EndPage, 0)
        .unwrap();
    let mut pcm = [0.0f32; PACKET_FRAMES * 2];
    let mut packet = [0u8; 4_000];
    for index in 0..packets {
        for (offset, stereo) in pcm.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let time = (index * PACKET_FRAMES + offset) as f32 / 48_000.0;
            stereo[0] = 0.5 * (std::f32::consts::TAU * 440.0 * time).sin();
            stereo[1] = 0.25 * (std::f32::consts::TAU * 660.0 * time).sin();
        }
        let len = encoder.encode_float(&pcm, &mut packet).unwrap();
        let end = if index + 1 == packets {
            ogg::PacketWriteEndInfo::EndStream
        } else {
            ogg::PacketWriteEndInfo::EndPage
        };
        let granule = ((index + 1) * PACKET_FRAMES) as u64;
        writer
            .write_packet(packet[..len].to_vec(), SERIAL, end, granule)
            .unwrap();
    }
    writer.into_inner()
}

fn root_mean_square(samples: impl Iterator<Item = f32>) -> f32 {
    let (sum, count) = samples.fold((0.0, 0), |(sum, count), sample| (sum + sample * sample, count + 1));
    (sum / count as f32).sqrt()
}

#[test]
fn stereo_streams_decode_both_channels_interleaved() {
    const PACKETS: usize = 25;
    let decoder = OpusDecoder::new(&stereo_opus(PACKETS)).unwrap();
    assert_eq!(decoder.channels(), 2);
    let frames = decoder.total_frames().unwrap() as usize;
    assert_eq!(frames, PACKETS * PACKET_FRAMES - decoder.pre_skip as usize);

    let samples = decode_all(decoder);
    assert_eq!(samples.len(), frames * 2);
    // Past the encoder's start-up, every 20 ms keeps each channel's level:
    // sine RMS is its amplitude over the square root of two.
    for block in samples.as_chunks::<{ PACKET_FRAMES * 2 }>().0.iter().skip(1) {
        let left = root_mean_square(block.iter().step_by(2).copied());
        let right = root_mean_square(block.iter().skip(1).step_by(2).copied());
        assert!((left - 0.354).abs() < 0.05, "left RMS {left}");
        assert!((right - 0.177).abs() < 0.05, "right RMS {right}");
    }
}
