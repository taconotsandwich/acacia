use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioClipLoadType, AudioCodec};
use acacia_audio_source_graph::MixerHost;
use std::path::Path;

type BankAsset = AudioBankAsset<MixerHost>;

fn buffered() -> AudioClip {
    AudioClip::buffered(vec![0.25; 4].into(), 48_000, 1, 4, 4.0 / 48_000.0)
}

fn same(left: &AudioClip, right: &AudioClip) -> bool {
    let id = AssetId::new();
    BankAsset::Clip(id, Arc::new(left.clone())).same_version(&BankAsset::Clip(id, Arc::new(right.clone())))
}

#[test]
fn a_buffered_clip_is_the_same_version_only_when_every_field_and_allocation_matches() {
    let clip = buffered();
    assert!(same(&clip, &clip.clone()));
    let differing = [
        {
            let mut changed = clip.clone();
            changed.sample_rate = 24_000;
            changed
        },
        {
            let mut changed = clip.clone();
            changed.channels = 2;
            changed
        },
        {
            let mut changed = clip.clone();
            changed.frames = 2;
            changed
        },
        {
            let mut changed = clip.clone();
            changed.duration = 1.0;
            changed
        },
        {
            let mut changed = clip.clone();
            changed.load_type = AudioClipLoadType::Streaming;
            changed
        },
        {
            let mut changed = clip.clone();
            *acacia_audio_core::engine::clip_metadata_mut(&mut changed) =
                acacia_audio_core::engine::clip_metadata(&buffered()).clone();
            changed
        },
        {
            let mut changed = clip.clone();
            *acacia_audio_core::engine::clip_data_mut(&mut changed) =
                acacia_audio_core::engine::clip_data(&buffered()).clone();
            changed
        },
    ];
    for other in &differing {
        assert!(!same(&clip, other), "{other:?}");
        assert!(!same(other, &clip), "{other:?}");
    }
}

#[test]
fn a_streamed_clip_is_the_same_version_only_with_its_path_codec_and_bytes() {
    let bytes: Arc<[u8]> = vec![0; 8].into();
    let clip = acacia_audio_core::engine::streaming_encoded_clip(
        "voice.wav".into(),
        AudioCodec::Wav,
        bytes.clone(),
        48_000,
        1,
        4,
        4.0 / 48_000.0,
    );
    let with = |path: &str, codec: AudioCodec, encoded: Option<Arc<[u8]>>| {
        let mut changed = clip.clone();
        *acacia_audio_core::engine::clip_data_mut(&mut changed) = AudioClipData::Streaming {
            path: Path::new(path).into(),
            codec,
            encoded,
        };
        changed
    };
    assert!(same(&clip, &clip.clone()));
    assert!(same(&clip, &with("voice.wav", AudioCodec::Wav, Some(bytes.clone()))));
    let on_disk = with("voice.wav", AudioCodec::Wav, None);
    assert!(same(&on_disk, &with("voice.wav", AudioCodec::Wav, None)));
    let differing = [
        with("other.wav", AudioCodec::Wav, Some(bytes.clone())),
        with("voice.wav", AudioCodec::Vorbis, Some(bytes.clone())),
        with("voice.wav", AudioCodec::Wav, Some(vec![0; 8].into())),
        on_disk,
        {
            let mut changed = clip.clone();
            *acacia_audio_core::engine::clip_data_mut(&mut changed) =
                acacia_audio_core::engine::clip_data(&buffered()).clone();
            changed
        },
    ];
    for other in &differing {
        assert!(!same(&clip, other), "{other:?}");
        assert!(!same(other, &clip), "{other:?}");
    }
}

#[test]
fn a_document_is_the_same_version_when_its_identity_and_value_are_equal() {
    let id = AssetId::new();
    let document = |id: AssetId, reference: &str| {
        BankAsset::LanguageVariants(
            id,
            Arc::new(
                acacia_audio_event_model::schema::AudioLanguageVariantsDefinition {
                    reference: reference.into(),
                    variants: Vec::new(),
                }
                .into(),
            ),
        )
    };
    assert!(document(id, "voice/en").same_version(&document(id, "voice/en")));
    assert!(!document(id, "voice/en").same_version(&document(id, "voice/de")));
    assert!(!document(id, "voice/en").same_version(&document(AssetId::new(), "voice/en")));
    assert!(!document(id, "voice/en").same_version(&BankAsset::Clip(id, Arc::new(buffered()))));
}
