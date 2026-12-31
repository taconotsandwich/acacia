use super::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioCodec;
use acacia_audio_core::engine::AssetReferences;

fn settings(codec: AudioCodec, sample_rate: Option<u32>) -> AudioConversionSettings {
    AudioConversionSettings {
        codec,
        sample_rate,
        ..AudioConversionSettings::default()
    }
}

#[test]
fn conversion_refuses_codecs_without_a_reproducible_encoder() {
    for codec in [AudioCodec::Opus, AudioCodec::Flac, AudioCodec::Qoa, AudioCodec::Wav] {
        settings(codec, None)
            .validate()
            .unwrap_or_else(|error| panic!("{codec:?}: {error}"));
    }
    for (codec, reason) in [
        (AudioCodec::Vorbis, "vorbis has no encoder"),
        (AudioCodec::Mp3, "mp3 has no reproducible encoder"),
    ] {
        let error = settings(codec, None).validate().unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
}

#[test]
fn opus_encodes_only_its_own_sample_rates() {
    for rate in AudioConversionSettings::OPUS_SAMPLE_RATES {
        settings(AudioCodec::Opus, Some(rate))
            .validate()
            .unwrap_or_else(|error| panic!("{rate} Hz: {error}"));
    }
    for rate in [11_025, 44_100, 96_000] {
        let error = settings(AudioCodec::Opus, Some(rate)).validate().unwrap_err();
        assert!(
            error.to_string().contains(&format!("opus cannot encode {rate} Hz")),
            "{error}"
        );
        settings(AudioCodec::Flac, Some(rate))
            .validate()
            .unwrap_or_else(|error| panic!("flac at {rate} Hz: {error}"));
    }
}

#[test]
fn a_language_document_references_its_fallback_then_each_variant() {
    let mut document = AudioLanguageVariantsDefinition {
        reference: "voice/en".into(),
        variants: vec![
            AudioLanguageVariant {
                language: "de".into(),
                reference: "voice/de".into(),
            },
            AudioLanguageVariant {
                language: "fr".into(),
                reference: "voice/fr".into(),
            },
        ],
    };
    let expected = ["voice/en", "voice/de", "voice/fr"];
    assert_eq!(document.asset_references().collect::<Vec<_>>(), expected);
    assert_eq!(
        document
            .asset_references_mut()
            .iter()
            .map(|reference| reference.as_str())
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(document.reference_for(Some("fr")), "voice/fr");
    assert_eq!(document.reference_for(Some("ja")), "voice/en");
    assert_eq!(document.reference_for(None), "voice/en");
}

#[test]
fn a_state_group_references_the_snapshots_its_states_hold() {
    let state = |name: &str, snapshot: Option<&str>| AudioStateEntry {
        name: name.into(),
        snapshot: snapshot.map(str::to_owned),
    };
    let mut group = AudioStateGroup {
        name: "Combat".into(),
        states: vec![
            state("calm", None),
            state("alert", Some("mix/alert")),
            state("fight", Some("mix/fight")),
        ],
        default_state: "calm".into(),
        default_transition: AudioFade::IMMEDIATE,
        transitions: Vec::new(),
    };
    group.validate().expect("a valid group");
    let expected = ["mix/alert", "mix/fight"];
    assert_eq!(group.asset_references().collect::<Vec<_>>(), expected);
    assert_eq!(
        group
            .asset_references_mut()
            .iter()
            .map(|reference| reference.as_str())
            .collect::<Vec<_>>(),
        expected
    );
}
