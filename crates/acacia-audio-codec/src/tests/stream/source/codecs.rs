use super::*;
use crate::stream::decoder::AudioDecoder;
use crate::stream::decoder::storage::PreparedDecoder;
use acacia_audio_core::AudioCodec;

fn drain(decoder: &mut dyn AudioDecoder) -> Vec<f32> {
    let channels = usize::from(decoder.channels());
    let mut output = Vec::new();
    let mut chunk = vec![0.0; 257 * channels];
    loop {
        let frames = decoder.decode(&mut chunk, 257).unwrap();
        if frames == 0 {
            break;
        }
        output.extend_from_slice(&chunk[..frames * channels]);
    }
    output
}

fn compare_file(codec: AudioCodec, bytes: &[u8]) {
    let scope = IoMeasure::start();
    let mut memory = PreparedDecoder::new(codec, StreamSource::Bytes(Arc::from(bytes)), None, None)
        .and_then(|prepared| prepared.open(crate::stream::buffers::default_read_chunk_bytes()))
        .unwrap();
    let expected = drain(memory.as_mut());
    assert_eq!(scope.finish().calls, 0);
    let channels = usize::from(memory.channels());
    let frames = expected.len() / channels;
    assert!(frames > 15_001);

    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), bytes).unwrap();
    let scope = IoMeasure::start();
    let budget = acacia_audio_core::AudioMemory::default();
    let path: Arc<std::path::Path> = file.path().into();
    let prepared = PreparedDecoder::new(
        codec,
        StreamSource::Path(path.clone()),
        Some((memory.sample_rate(), memory.channels())),
        Some(&budget),
    )
    .unwrap();
    let limit = prepared.read_limit();
    let reserved = budget.usage(None).reserved_bytes;
    assert!(reserved > 0);
    budget.set_limit(None, reserved).unwrap();
    assert_eq!(
        scope.finish().calls,
        0,
        "preparation must not read the file"
    );
    let scope = IoMeasure::start();
    let mut decoder = prepared.open(512).unwrap();
    let opening = scope.finish();
    assert!(opening.bytes > 0);
    assert!(opening.max_read_bytes <= 512);
    let mut actual = Vec::new();
    let mut chunk = vec![0.0; 257 * channels];
    let mut round = 0;
    loop {
        let cap = [256, 2048, 512][round % 3];
        limit.set(cap);
        let scope = IoMeasure::start();
        let count = decoder.decode(&mut chunk, 257).unwrap();
        let cost = scope.finish();
        assert!(cost.max_read_bytes <= u64::from(cap), "{codec:?}: {cost:?}");
        if count == 0 {
            break;
        }
        actual.extend_from_slice(&chunk[..count * channels]);
        round += 1;
    }
    assert_eq!(actual, expected, "{codec:?}: live read policy changed PCM");

    for (index, position) in [15_001, 0, 2049, frames - 1].into_iter().enumerate() {
        let cap = [256, 1024][index % 2];
        limit.set(cap);
        let scope = IoMeasure::start();
        assert_eq!(decoder.seek(position as u64).unwrap(), position as u64);
        let count = decoder.decode(&mut chunk, 257).unwrap();
        let cost = scope.finish();
        assert!(cost.max_read_bytes <= u64::from(cap), "{codec:?}: {cost:?}");
        assert_eq!(count, 257.min(frames - position));
        for (actual, expected) in chunk[..count * channels]
            .iter()
            .zip(&expected[position * channels..])
        {
            assert!(
                (actual - expected).abs() < 1e-5,
                "{codec:?}: seek {position}"
            );
        }
        assert_eq!(budget.usage(None).reserved_bytes, reserved);
    }
    assert_eq!(budget.usage(None).rejected_allocations, 0);
    drop(decoder);
    drop(path);
    assert!(budget.usage(None).reserved_bytes > 0);
    drop(limit);
    assert_eq!(budget.usage(None).reserved_bytes, 0);

    budget.set_limit(None, u64::MAX).unwrap();
    let wrong_format = PreparedDecoder::new(
        codec,
        StreamSource::Bytes(Arc::from(bytes)),
        Some((memory.sample_rate() + 1, memory.channels())),
        Some(&budget),
    )
    .unwrap();
    budget
        .set_limit(None, budget.usage(None).reserved_bytes)
        .unwrap();
    assert!(matches!(
        wrong_format.open(512),
        Err(acacia_audio_core::AudioError::InvalidClipMetadata)
    ));
    assert_eq!(budget.usage(None).reserved_bytes, 0);
}

#[cfg(feature = "wav")]
#[test]
fn wav_read_limits_preserve_decode_and_seek() {
    let mut bytes = Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut bytes,
        hound::WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for frame in 0..22_050 {
        writer.write_sample(frame as f32 / 22_050.0).unwrap();
    }
    writer.finalize().unwrap();
    compare_file(AudioCodec::Wav, &bytes.into_inner());
}

#[cfg(feature = "vorbis")]
#[test]
fn vorbis_read_limits_follow_decoder_reopens() {
    compare_file(AudioCodec::Vorbis, include_bytes!("../fixtures/tone.ogg"));
}

#[cfg(feature = "opus")]
#[test]
fn opus_read_limits_follow_decoder_reopens() {
    compare_file(AudioCodec::Opus, include_bytes!("../fixtures/tone.opus"));
}

#[cfg(feature = "flac")]
#[test]
fn flac_read_limits_apply_below_the_parser_buffer() {
    compare_file(AudioCodec::Flac, include_bytes!("../fixtures/tone.flac"));
}

#[cfg(feature = "mp3")]
#[test]
fn mp3_read_limits_preserve_cbr_vbr_and_id3_streams() {
    for bytes in [
        include_bytes!("../fixtures/tone-cbr.mp3").as_slice(),
        include_bytes!("../fixtures/tone-vbr-id3.mp3").as_slice(),
        include_bytes!("../fixtures/tone-vbr-no-xing.mp3").as_slice(),
    ] {
        compare_file(AudioCodec::Mp3, bytes);
    }
}

#[cfg(feature = "qoa")]
#[test]
fn qoa_read_limits_preserve_frame_boundaries() {
    let mut bytes = b"qoaf".to_vec();
    bytes.extend_from_slice(&20_480u32.to_be_bytes());
    for _ in 0..4 {
        bytes.push(1);
        bytes.extend_from_slice(&44_100u32.to_be_bytes()[1..]);
        bytes.extend_from_slice(&5120u16.to_be_bytes());
        bytes.extend_from_slice(&2072u16.to_be_bytes());
        bytes.extend_from_slice(&[0; 2064]);
    }
    compare_file(AudioCodec::Qoa, &bytes);
}
