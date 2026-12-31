use super::*;
use crate::stream::probe::probe;

// Synthetic 440 Hz tone.flac encoded with libmp3lame (128k CBR / quality 3 VBR).
const CBR: &[u8] = include_bytes!("../fixtures/tone-cbr.mp3");
const VBR_ID3: &[u8] = include_bytes!("../fixtures/tone-vbr-id3.mp3");
const VBR_NO_XING: &[u8] = include_bytes!("../fixtures/tone-vbr-no-xing.mp3");

fn decode_all(decoder: &mut SymphoniaDecoder, chunk_frames: usize) -> Vec<f32> {
    let channels = usize::from(decoder.channels());
    let mut chunk = vec![0.0; chunk_frames * channels];
    let mut samples = Vec::new();
    loop {
        let frames = decoder.decode(&mut chunk, chunk_frames).unwrap();
        if frames == 0 {
            break;
        }
        samples.extend_from_slice(&chunk[..frames * channels]);
    }
    samples
}

#[test]
fn gapless_cbr_vbr_and_id3_metadata_match_decoded_pcm() {
    for (bytes, frames) in [(CBR, 22_050), (VBR_ID3, 22_050), (VBR_NO_XING, 24_192)] {
        let mut decoder = SymphoniaDecoder::new(AudioCodec::Mp3, bytes).unwrap();
        assert_eq!(decoder.sample_rate(), 44_100);
        assert_eq!(decoder.channels(), 2);
        let metadata = probe(bytes).unwrap();
        assert_eq!(metadata.total_frames, Some(frames));
        assert_eq!(decoder.total_frames(), Some(frames));
        let pcm = decode_all(&mut decoder, 97);
        assert_eq!(pcm.len(), frames as usize * 2);
        assert!(pcm.iter().all(|sample| sample.is_finite()));
        assert!(pcm.iter().any(|sample| sample.abs() > 0.5));
        let mut one_shot = SymphoniaDecoder::new(AudioCodec::Mp3, bytes).unwrap();
        assert_eq!(decode_all(&mut one_shot, 32_768), pcm);
    }
}

#[test]
fn random_seeks_match_uninterrupted_pcm_including_gapless_boundaries() {
    for bytes in [CBR, VBR_ID3, VBR_NO_XING] {
        let mut decoder = SymphoniaDecoder::new(AudioCodec::Mp3, bytes).unwrap();
        let pcm = decode_all(&mut decoder, 4096);
        let total = pcm.len() / 2;
        for target in [12_345, 0, 46, 47, 48, 1151, 1152, 1153, total - 1, 5, total - 97] {
            assert_eq!(decoder.seek(target as u64).unwrap(), target as u64);
            let mut chunk = [0.0; 194];
            let read = decoder.decode(&mut chunk, 97).unwrap();
            assert_eq!(read, 97.min(total - target));
            for (actual, expected) in chunk[..read * 2].iter().zip(&pcm[target * 2..]) {
                assert!(
                    (actual - expected).abs() < 1e-5,
                    "target {target}: {actual} != {expected}"
                );
            }
        }
        if decoder.total_frames().is_some() {
            assert_eq!(decoder.seek(u64::MAX).unwrap(), total as u64);
            assert_eq!(decoder.decode(&mut [0.0; 2], 1).unwrap(), 0);
        }
    }
}

#[test]
fn path_streams_match_embedded_bytes() {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VBR_ID3).unwrap();
    let mut file_decoder =
        SymphoniaDecoder::from_source(AudioCodec::Mp3, StreamSource::Path(file.path().into())).unwrap();
    let mut byte_decoder = SymphoniaDecoder::new(AudioCodec::Mp3, VBR_ID3).unwrap();
    assert_eq!(decode_all(&mut file_decoder, 257), decode_all(&mut byte_decoder, 4096));
}

#[test]
fn truncated_mp3_is_rejected_by_buffer_and_path_decoders() {
    for bytes in [CBR, VBR_ID3, VBR_NO_XING] {
        assert!(SymphoniaDecoder::new(AudioCodec::Mp3, &bytes[..bytes.len() - 1]).is_err());
    }
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), &CBR[..CBR.len() - 1]).unwrap();
    let mut decoder = SymphoniaDecoder::from_source(AudioCodec::Mp3, StreamSource::Path(file.path().into())).unwrap();
    assert!(decoder.decode(&mut [0.0; 65_536], 32_768).is_err());
}

#[test]
fn imported_mp3_loaders_preserve_streaming_and_decode_buffers() {
    use crate::stream::imported::write_imported_audio_header;
    use acacia_audio_core::{AudioClipData, AudioClipLoadType};
    let mut decoder = SymphoniaDecoder::new(AudioCodec::Mp3, VBR_ID3).unwrap();
    let pcm = decode_all(&mut decoder, 4096);
    for load_type in [AudioClipLoadType::Buffer, AudioClipLoadType::Streaming] {
        let mut bytes = Vec::new();
        write_imported_audio_header(
            AudioCodec::Mp3,
            load_type,
            44_100,
            2,
            22_050,
            VBR_ID3.len(),
            None,
            &mut bytes,
        )
        .unwrap();
        bytes.extend_from_slice(VBR_ID3);
        let mut context = LoadContext::new(acacia_core::AssetId::new());
        let clip = SymphoniaLoader::new(AudioCodec::Mp3)
            .load(&bytes, &mut context)
            .unwrap();
        assert_eq!(clip.frames, 22_050);
        assert_eq!(clip.load_type, load_type);
        match acacia_audio_core::engine::clip_data(&clip) {
            AudioClipData::Buffer(samples) => assert_eq!(samples.as_ref(), pcm),
            AudioClipData::Streaming { codec, encoded, .. } => {
                assert_eq!(*codec, AudioCodec::Mp3);
                assert_eq!(encoded.as_ref().unwrap().as_ref(), VBR_ID3);
            }
        }
    }
}

#[test]
fn mp3_loader_claims_the_mp3_extension_and_other_codecs_claim_none() {
    assert_eq!(SymphoniaLoader::new(AudioCodec::Mp3).extensions(), &["mp3"]);
    assert!(SymphoniaLoader::new(AudioCodec::Wav).extensions().is_empty());
}

/// The decoder boxes an MPEG reader, which boxes its source, beside an MP3
/// decoder, and its control reservation holds all three.
#[test]
fn mp3_control_storage_covers_the_reader_its_source_and_the_decoder() {
    let reader = size_of::<symphonia_bundle_mp3::MpaReader<'static>>();
    let source = size_of::<Box<dyn MediaSource>>();
    let decoder = size_of::<codecs::MpaDecoder>();
    assert!(control_storage_bytes(AudioCodec::Mp3) >= reader + source + decoder);
}
