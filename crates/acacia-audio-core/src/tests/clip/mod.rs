use super::*;
use crate::engine::AudioClipInternal;
use std::sync::Arc;

#[test]
fn assigning_speaker_layout_shares_audio_but_keeps_metadata_independent() {
    let clip = AudioClip::buffered(vec![0.25; 96].into(), 48_000, 6, 16, 0.0);
    assert_eq!(
        clip.speaker_layout().unwrap(),
        crate::AudioSpeakerLayout::discrete(6).unwrap()
    );
    let mut assigned = AudioClip::from(
        clip.with_speaker_layout(crate::AudioSpeakerLayout::surround_5_1())
            .unwrap(),
    );
    assert_eq!(
        assigned.speaker_layout().unwrap(),
        crate::AudioSpeakerLayout::surround_5_1()
    );
    assert!(clip.metadata.speaker_layout.is_none());
    let (AudioClipData::Buffer(original), AudioClipData::Buffer(shared)) = (&clip.data, &assigned.data) else {
        panic!("buffered data")
    };
    assert!(Arc::ptr_eq(original, shared));
    assert!(!Arc::ptr_eq(&clip.metadata, &assigned.metadata));
    assert!(clip.with_speaker_layout(crate::AudioSpeakerLayout::stereo()).is_err());
    assigned.channels = 2;
    assert!(assigned.speaker_layout().is_err());
}

#[test]
fn audio_clip_is_asset() {
    let clip = AudioClip {
        metadata: Default::default(),
        load_type: AudioClipLoadType::Buffer,
        data: AudioClipData::Buffer(Arc::from(vec![0.0f32; 44100].as_slice())),
        sample_rate: 44100,
        channels: 1,
        frames: 44100,
        duration: 1.0,
    };
    // If this compiles, AudioClip implements Asset.
    fn assert_asset<T: Asset>(_: T) {}
    assert_asset(clip);
}

#[test]
fn buffered_clip_metadata_matches_data() {
    let clip = AudioClip::buffered(Arc::from([0.0f32, 0.0].as_slice()), 48_000, 1, 2, 2.0 / 48_000.0);

    assert_eq!(clip.load_type, AudioClipLoadType::Buffer);
    assert!(crate::engine::load_type_matches_data(&clip));
}

#[test]
fn streaming_wav_clip_metadata_matches_data() {
    let clip = crate::engine::streaming_clip(
        std::path::PathBuf::from("music.wav"),
        AudioCodec::Wav,
        48_000,
        2,
        96_000,
        2.0,
    );

    assert_eq!(clip.load_type, AudioClipLoadType::Streaming);
    assert!(crate::engine::load_type_matches_data(&clip));
    match clip.data {
        AudioClipData::Streaming { codec, encoded, .. } => {
            assert_eq!(codec, AudioCodec::Wav);
            assert!(encoded.is_none());
        }
        AudioClipData::Buffer(_) => panic!("expected streaming clip data"),
    }
}

#[test]
fn streaming_vorbis_clip_metadata_matches_data() {
    let clip = crate::engine::streaming_clip(
        std::path::PathBuf::from("music.ogg"),
        AudioCodec::Vorbis,
        48_000,
        2,
        96_000,
        2.0,
    );

    assert_eq!(clip.load_type, AudioClipLoadType::Streaming);
    assert!(crate::engine::load_type_matches_data(&clip));
    match clip.data {
        AudioClipData::Streaming { codec, encoded, .. } => {
            assert_eq!(codec, AudioCodec::Vorbis);
            assert!(encoded.is_none());
        }
        AudioClipData::Buffer(_) => panic!("expected streaming clip data"),
    }
}

#[test]
fn streaming_encoded_clip_keeps_compressed_bytes() {
    let clip = crate::engine::streaming_encoded_clip(
        std::path::PathBuf::from("music.wav"),
        AudioCodec::Wav,
        Arc::from([1u8, 2, 3].as_slice()),
        48_000,
        2,
        96_000,
        2.0,
    );

    assert!(crate::engine::load_type_matches_data(&clip));
    match clip.data {
        AudioClipData::Streaming { encoded, .. } => {
            assert_eq!(encoded.unwrap().as_ref(), &[1, 2, 3]);
        }
        AudioClipData::Buffer(_) => panic!("expected streaming clip data"),
    }
}
