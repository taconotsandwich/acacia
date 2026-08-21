use super::*;
use crate::stream::decoder::AudioDecoder;
use crate::stream::imported::write_imported_audio_header;

fn generate_wav_bytes(sample_rate: u32, channels: u16, frames: usize) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut writer = hound::WavWriter::new(&mut cursor, spec).unwrap();
        for i in 0..(frames * channels as usize) {
            let t = i as f32 / sample_rate as f32;
            let sample = (t * 440.0 * 2.0 * std::f32::consts::PI).sin();
            writer.write_sample((sample * 32767.0) as i16).unwrap();
        }
        writer.finalize().unwrap();
    }
    cursor.into_inner()
}

#[test]
fn decode_sine_wav() {
    let bytes = generate_wav_bytes(44100, 2, 1024);
    let decoder = WavDecoder::new(&bytes).expect("should decode valid WAV");
    assert_eq!(decoder.sample_rate(), 44100);
    assert_eq!(decoder.channels(), 2);
}

#[test]
fn decode_frames_count() {
    let frames = 512;
    let channels = 1u16;
    let bytes = generate_wav_bytes(44100, channels, frames);
    let decoder = WavDecoder::new(&bytes).expect("should decode valid WAV");
    assert_eq!(decoder.total_frames(), Some(frames as u64));
}

#[test]
fn wav_loader_from_bytes() {
    let bytes = generate_wav_bytes(22050, 1, 256);
    let loader = WavLoader;
    let mut ctx = LoadContext::new(acacia_core::AssetId::new());
    let clip = loader
        .load(&bytes, &mut ctx)
        .expect("should load AudioClip");
    assert_eq!(clip.sample_rate, 22050);
    assert_eq!(clip.channels, 1);
    assert_eq!(clip.frames, 256);
}

#[test]
fn wav_loader_reads_imported_streaming_metadata() {
    let source = generate_wav_bytes(48000, 2, 512);
    let mut bytes = Vec::new();
    write_imported_audio_header(
        AudioCodec::Wav,
        AudioClipLoadType::Streaming,
        48000,
        2,
        512,
        source.len(),
        &mut bytes,
    )
    .unwrap();
    bytes.extend_from_slice(&source);
    let loader = WavLoader;
    let mut ctx = LoadContext::new(acacia_core::AssetId::new());
    ctx.extension = Some("wav".to_string());

    let clip = loader
        .load(&bytes, &mut ctx)
        .expect("should load imported streaming AudioClip");

    assert_eq!(clip.load_type, AudioClipLoadType::Streaming);
    assert_eq!(clip.sample_rate, 48000);
    assert_eq!(clip.channels, 2);
    assert_eq!(clip.frames, 512);
    match clip.data {
        crate::AudioClipData::Streaming { encoded, .. } => {
            assert_eq!(encoded.unwrap().as_ref(), source.as_slice());
        }
        crate::AudioClipData::Buffer(_) => panic!("expected streaming data"),
    }
}

#[test]
fn invalid_bytes_error() {
    let garbage = b"this is not a wav file at all";
    let result = WavDecoder::new(garbage);
    assert!(result.is_err());
}

#[test]
fn wav_loader_extensions() {
    let loader = WavLoader;
    assert_eq!(loader.extensions(), &["wav"]);
}
