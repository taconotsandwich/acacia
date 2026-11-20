use acacia_audio_core::{AudioClipLoadType, AudioClipMetadata, AudioCodec};
use acacia_loader::{AssetLoader, LoadContext};
#[path = "../../../../acacia-audio-core/src/tests/wav_metadata_fixtures.rs"]
mod fixtures;
use fixtures::*;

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
        .and_then(|prepared| prepared.open(crate::stream::buffers::default_read_chunk_bytes()))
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
