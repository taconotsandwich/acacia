use super::*;

const TONE_FLAC: &[u8] = include_bytes!("../fixtures/tone.flac");
const TONE_OPUS: &[u8] = include_bytes!("../fixtures/tone.opus");
const QOA_FRAME_LEN: u32 = 5_120;

fn wav_bytes(sample_rate: u32, channels: u16, frames: u32) -> Vec<u8> {
    let block_align = channels * 2;
    let data_len = frames * u32::from(block_align);
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.resize(44 + data_len as usize, 0);
    bytes
}

fn qoa_header(sample_rate: u32, channels: u8, frames: u32) -> Vec<u8> {
    let frame_samples = frames.min(QOA_FRAME_LEN) as usize;
    let frame_size = 8 + usize::from(channels) * (16 + frame_samples.div_ceil(20) * 8);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"qoaf");
    bytes.extend_from_slice(&frames.to_be_bytes());
    bytes.push(channels);
    bytes.extend_from_slice(&sample_rate.to_be_bytes()[1..]);
    bytes.extend_from_slice(&(frame_samples as u16).to_be_bytes());
    bytes.extend_from_slice(&(frame_size as u16).to_be_bytes());
    bytes.resize(8 + frame_size, 0);
    bytes
}

fn ogg_page(packet: &[u8], granule: u64, flags: u8) -> Vec<u8> {
    assert!(packet.len() < 255);
    let mut page = Vec::new();
    page.extend_from_slice(b"OggS");
    page.push(0);
    page.push(flags);
    page.extend_from_slice(&granule.to_le_bytes());
    page.extend_from_slice(&7u32.to_le_bytes());
    page.extend_from_slice(&0u32.to_le_bytes());
    page.extend_from_slice(&0u32.to_le_bytes());
    page.push(1);
    page.push(packet.len() as u8);
    page.extend_from_slice(packet);
    page
}

fn vorbis_ogg(sample_rate: u32, channels: u8, frames: u64) -> Vec<u8> {
    let mut identification = [0u8; 30];
    identification[..7].copy_from_slice(b"\x01vorbis");
    identification[11] = channels;
    identification[12..16].copy_from_slice(&sample_rate.to_le_bytes());
    ogg_page(&identification, frames, 0x06)
}

#[test]
fn identifies_wav_metadata() {
    let metadata = probe(&wav_bytes(22_050, 2, 123)).unwrap();
    assert_eq!(
        metadata,
        AudioProbe {
            codec: AudioCodec::Wav,
            sample_rate: 22_050,
            channels: 2,
            total_frames: Some(123),
        }
    );
}

#[test]
fn wav_probe_uses_declared_data_length_without_reading_pcm() {
    let mut bytes = wav_bytes(22_050, 2, 123);
    bytes.truncate(44);
    assert_eq!(probe(&bytes).unwrap().total_frames, Some(123));
}

#[test]
fn identifies_flac_fixture() {
    let metadata = probe(TONE_FLAC).unwrap();
    assert_eq!(metadata.codec, AudioCodec::Flac);
    assert_eq!(metadata.sample_rate, 44_100);
    assert_eq!(metadata.channels, 2);
    assert_eq!(metadata.total_frames, Some(22_050));
}

#[test]
fn identifies_qoa_header() {
    let metadata = probe(&qoa_header(44_100, 2, 22_050)).unwrap();
    assert_eq!(metadata.codec, AudioCodec::Qoa);
    assert_eq!(metadata.sample_rate, 44_100);
    assert_eq!(metadata.channels, 2);
    assert_eq!(metadata.total_frames, Some(22_050));
}

#[test]
fn identifies_opus_fixture_and_trims_pre_skip() {
    let metadata = probe(TONE_OPUS).unwrap();
    assert_eq!(metadata.codec, AudioCodec::Opus);
    assert_eq!(metadata.sample_rate, 48_000);
    assert_eq!(metadata.channels, 1);
    assert_eq!(metadata.total_frames, Some(48_000));
}

#[test]
fn identifies_hand_built_vorbis_page() {
    let metadata = probe(&vorbis_ogg(32_000, 2, 12_345)).unwrap();
    assert_eq!(
        metadata,
        AudioProbe {
            codec: AudioCodec::Vorbis,
            sample_rate: 32_000,
            channels: 2,
            total_frames: Some(12_345),
        }
    );
}

#[test]
fn garbage_and_truncated_headers_return_errors() {
    assert!(probe(b"not audio").is_err());
    for truncated in [&b"RIFF"[..], &b"fLaC"[..], &b"qoaf"[..], &b"OggS"[..]] {
        assert!(probe(truncated).is_err());
    }

    let mut short_fmt = wav_bytes(44_100, 1, 1);
    short_fmt[16..20].copy_from_slice(&15u32.to_le_bytes());
    assert!(probe(&short_fmt).is_err());

    let mut oversized_chunk = b"RIFF\0\0\0\0WAVEJUNK".to_vec();
    oversized_chunk.extend_from_slice(&u32::MAX.to_le_bytes());
    assert!(probe(&oversized_chunk).is_err());
}

#[test]
fn rejects_inconsistent_qoa_frame_header() {
    let mut bytes = qoa_header(44_100, 2, 22_050);
    bytes[12..14].copy_from_slice(&0u16.to_be_bytes());
    assert!(probe(&bytes).is_err());

    let mut bytes = qoa_header(44_100, 2, 22_050);
    bytes[14..16].copy_from_slice(&8u16.to_be_bytes());
    assert!(probe(&bytes).is_err());
}

#[test]
fn mp3_probe_counts_complete_frames_without_pcm_decoder_features() {
    for (bytes, frames) in [
        (&include_bytes!("../fixtures/tone-cbr.mp3")[..], 22_050),
        (&include_bytes!("../fixtures/tone-vbr-id3.mp3")[..], 22_050),
        (
            &include_bytes!("../fixtures/tone-vbr-no-xing.mp3")[..],
            24_192,
        ),
    ] {
        assert_eq!(
            probe(bytes).unwrap(),
            AudioProbe {
                codec: AudioCodec::Mp3,
                sample_rate: 44_100,
                channels: 2,
                total_frames: Some(frames),
            }
        );
        for missing in [1, 40, 1200] {
            assert!(probe(&bytes[..bytes.len() - missing]).is_err());
        }
    }
}

#[test]
fn mp3_probe_rejects_corrupt_frames_and_accepts_id3v1_footer() {
    let source = include_bytes!("../fixtures/tone-cbr.mp3");
    let mut bytes = source.to_vec();
    bytes[2000..2100].fill(0);
    // Corruption within an encoded frame is the decoder's responsibility.
    // Damage to a following frame header must never silently shorten a clip.
    bytes[2088..2092].fill(0);
    assert!(probe(&bytes).is_err());
    let mut tagged = source.to_vec();
    let mut footer = [0u8; 128];
    footer[..3].copy_from_slice(b"TAG");
    tagged.extend_from_slice(&footer);
    assert_eq!(probe(&tagged).unwrap(), probe(source).unwrap());
    assert!(probe(b"ID3broken").is_err());
    assert!(probe(&[0xff, 0xfb, 0, 0]).is_err());
}

#[cfg(not(feature = "mp3"))]
#[test]
fn mp3_decode_opt_out_keeps_metadata_probe_available() {
    use crate::stream::{
        decoder::{codec_enabled, storage::PreparedDecoder},
        source::StreamSource,
    };
    use std::sync::Arc;
    let source = include_bytes!("../fixtures/tone-cbr.mp3");
    assert_eq!(probe(source).unwrap().codec, AudioCodec::Mp3);
    assert!(!codec_enabled(AudioCodec::Mp3));
    let error = PreparedDecoder::new(
        AudioCodec::Mp3,
        StreamSource::Bytes(Arc::from(&source[..])),
        None,
        None,
    )
    .and_then(|prepared| prepared.open(crate::stream::buffers::default_read_chunk_bytes()))
    .err()
    .unwrap();
    assert!(error.to_string().contains("disabled"));
}

#[test]
fn mpeg_layer_two_is_rejected_as_an_mp3_payload() {
    let bytes = include_bytes!("../fixtures/tone-layer2.mp2");
    assert!(probe(bytes).unwrap_err().to_string().contains("not MP3"));
}
