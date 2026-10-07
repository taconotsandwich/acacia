use crate::{AudioClipLoadType, AudioClipMetadata, AudioCodec};
use acacia_loader::{AssetLoader, LoadContext};

fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut bytes = id.to_vec();
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    if !data.len().is_multiple_of(2) {
        bytes.push(0);
    }
    bytes
}

fn words(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn wav(extra: &[u8]) -> Vec<u8> {
    let mut payload = b"WAVE".to_vec();
    payload.extend(chunk(b"JUNK", &[1, 2, 3]));
    let mut format = Vec::new();
    format.extend(1u16.to_le_bytes());
    format.extend(2u16.to_le_bytes());
    format.extend(1000u32.to_le_bytes());
    format.extend(4000u32.to_le_bytes());
    format.extend(4u16.to_le_bytes());
    format.extend(16u16.to_le_bytes());
    payload.extend(chunk(b"fmt ", &format));
    payload.extend(chunk(b"data", &[0; 400]));
    payload.extend(extra);
    chunk(b"RIFF", &payload)
}

fn metadata() -> Vec<u8> {
    let mut list = b"adtl".to_vec();
    let mut label = words(&[7]);
    label.extend(b"Chorus\0");
    list.extend(chunk(b"labl", &label));
    let mut note = words(&[7]);
    note.extend(b"Sing\0");
    list.extend(chunk(b"note", &note));
    let mut result = chunk(b"LIST", &list);
    let data = u32::from_le_bytes(*b"data");
    result.extend(chunk(
        b"cue ",
        &words(&[2, 7, 999, data, 0, 0, 40, 3, 0, data, 0, 0, 10]),
    ));
    result.extend(chunk(
        b"smpl",
        &words(&[
            0, 0, 0, 60, 0, 0, 0, 2, 0, 7, 0, 40, 79, 0, 0, 8, 1, 20, 29, 0x80000000, 3,
        ]),
    ));
    result
}

fn extensible_wav(mask: u32, channels: u16) -> Vec<u8> {
    let mut format = Vec::new();
    format.extend(0xfffeu16.to_le_bytes());
    format.extend(channels.to_le_bytes());
    format.extend(48_000u32.to_le_bytes());
    format.extend((48_000u32 * u32::from(channels) * 4).to_le_bytes());
    format.extend((channels * 4).to_le_bytes());
    format.extend(32u16.to_le_bytes());
    format.extend(22u16.to_le_bytes());
    format.extend(32u16.to_le_bytes());
    format.extend(mask.to_le_bytes());
    format.extend(3u16.to_le_bytes());
    format.extend([0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
    let mut payload = b"WAVE".to_vec();
    payload.extend(chunk(b"fmt ", &format));
    let data: Vec<_> = (0..16 * usize::from(channels))
        .flat_map(|index| (index as f32 / 128.0).to_le_bytes())
        .collect();
    payload.extend(chunk(b"data", &data));
    chunk(b"RIFF", &payload)
}

#[test]
fn extensible_speaker_masks_survive_buffered_and_streaming_imports() {
    use crate::{Speaker, SpeakerLayout};
    for (channels, mask) in [
        (6, 0),
        (6, 0x3f),
        (6, 0x60f),
        (12, 0x2d63f),
        (18, 0x3ffff),
        (64, 0),
    ] {
        let source = extensible_wav(mask, channels);
        let expected = SpeakerLayout::from_wave_mask(mask, channels).unwrap();
        let metadata = AudioClipMetadata::from_wav(&source, 16).unwrap();
        assert_eq!(metadata.speaker_layout.is_some(), mask != 0);
        let mut ctx = LoadContext::new(acacia_core::AssetId::new());
        let raw = crate::stream::wav::WavLoader
            .load(&source, &mut ctx)
            .unwrap();
        assert_eq!(raw.speaker_layout().unwrap(), expected);
        let mut decoder = crate::stream::decoder::storage::PreparedDecoder::new(
            AudioCodec::Wav,
            crate::stream::source::StreamSource::Bytes(source.clone().into()),
            None,
            None,
        )
        .and_then(|prepared| prepared.open(Default::default()))
        .unwrap();
        assert_eq!(decoder.channels(), channels);
        let mut decoded = vec![0.0; 3 * usize::from(channels)];
        assert_eq!(decoder.decode(&mut decoded, 3).unwrap(), 3);
        for (index, sample) in decoded.iter().enumerate() {
            assert_eq!(*sample, index as f32 / 128.0);
        }
        assert_eq!(decoder.seek(15).unwrap(), 15);
        assert_eq!(decoder.decode(&mut decoded, 3).unwrap(), 1);
        for (channel, sample) in decoded[..usize::from(channels)].iter().enumerate() {
            assert_eq!(
                *sample,
                (15 * usize::from(channels) + channel) as f32 / 128.0
            );
        }
        if mask != 0 && channels == 6 {
            assert_eq!(
                expected.speakers().unwrap()[4],
                if mask == 0x3f {
                    Speaker::BackLeft
                } else {
                    Speaker::SideLeft
                }
            );
        }
        for load_type in [AudioClipLoadType::Buffer, AudioClipLoadType::Streaming] {
            let mut imported = Vec::new();
            crate::stream::imported::write_imported_audio_header(
                AudioCodec::Wav,
                load_type,
                48_000,
                channels,
                16,
                source.len(),
                None,
                &mut imported,
            )
            .unwrap();
            imported.extend(&source);
            let clip = crate::stream::wav::WavLoader
                .load(&imported, &mut ctx)
                .unwrap();
            assert_eq!(clip.speaker_layout().unwrap(), expected);
            assert_eq!(clip.load_type, load_type);
            if let crate::AudioClipData::Buffer(samples) = &clip.data {
                let last = 16 * usize::from(channels) - 1;
                assert_eq!(samples[last], last as f32 / 128.0);
            }
        }
    }
    for invalid in [1, 0x8000001f] {
        let source = extensible_wav(invalid, 6);
        assert!(AudioClipMetadata::from_wav(&source, 16).is_err());
        assert!(crate::stream::probe::probe(&source).is_err());
    }
}

#[test]
fn cues_labels_and_sample_loops_survive_raw_buffered_and_streamed_imports() {
    let source = wav(&metadata());
    let parsed = AudioClipMetadata::from_wav(&source, 100).unwrap();
    assert_eq!(
        parsed
            .cues
            .iter()
            .map(|cue| (cue.id, cue.frame))
            .collect::<Vec<_>>(),
        [(3, 10), (7, 40)]
    );
    assert_eq!(parsed.cues[1].label, "Chorus");
    assert_eq!(parsed.cues[1].note, "Sing");
    assert_eq!((parsed.loops[0].start, parsed.loops[0].end), (40, 80));
    assert_eq!(
        (
            parsed.loops[1].kind,
            parsed.loops[1].fraction,
            parsed.loops[1].play_count
        ),
        (1, 0x80000000, 3)
    );
    let mut ctx = LoadContext::new(acacia_core::AssetId::new());
    let raw = crate::stream::wav::WavLoader
        .load(&source, &mut ctx)
        .unwrap();
    assert_eq!(*raw.metadata, parsed);
    for load_type in [AudioClipLoadType::Buffer, AudioClipLoadType::Streaming] {
        let mut imported = Vec::new();
        crate::stream::imported::write_imported_audio_header(
            AudioCodec::Wav,
            load_type,
            1000,
            2,
            100,
            source.len(),
            None,
            &mut imported,
        )
        .unwrap();
        imported.extend(&source);
        let clip = crate::stream::wav::WavLoader
            .load(&imported, &mut ctx)
            .unwrap();
        assert_eq!(*clip.metadata, parsed);
        assert_eq!(clip.load_type, load_type);
    }
}

#[test]
fn malformed_lengths_counts_positions_and_duplicate_ids_are_rejected() {
    let source = wav(&metadata());
    for end in 0..source.len() {
        assert!(
            AudioClipMetadata::from_wav(&source[..end], 100).is_err(),
            "truncation {end}"
        );
    }
    let data = u32::from_le_bytes(*b"data");
    for extra in [
        chunk(b"cue ", &words(&[u32::MAX])),
        chunk(b"cue ", &words(&[1, 1, 0, data, 0, 0, 100])),
        chunk(b"cue ", &words(&[1, 1, 0, data, 1, 0, 0])),
        chunk(
            b"cue ",
            &words(&[2, 1, 0, data, 0, 0, 10, 1, 0, data, 0, 0, 20]),
        ),
        chunk(
            b"smpl",
            &words(&[0, 0, 0, 60, 0, 0, 0, 1, 0, 1, 0, 40, 100, 0, 0]),
        ),
        chunk(b"smpl", &words(&[0, 0, 0, 60, 0, 0, 0, 0, 1])),
    ] {
        assert!(AudioClipMetadata::from_wav(&wav(&extra), 100).is_err());
    }
}

#[test]
fn unrelated_chunks_and_bytes_outside_riff_do_not_create_metadata() {
    let mut bytes = wav(&chunk(b"LIST", b"INFO"));
    bytes.extend(metadata());
    assert_eq!(
        AudioClipMetadata::from_wav(&bytes, 100).unwrap(),
        AudioClipMetadata::default()
    );
    let mut no_pad = chunk(b"JUNK", &[1]);
    no_pad.pop();
    assert!(AudioClipMetadata::from_wav(&wav(&no_pad), 100).is_err());
}
