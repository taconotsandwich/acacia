use super::*;
use crate::{AudioBankAssetKind, AudioBanksInternal as _};
use acacia_audio_core::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_event_model::schema::AudioLanguageVariant;
use acacia_audio_source_graph::MixerHost;

type Banks = AudioBanks<MixerHost>;
type BankAsset = AudioBankAsset<MixerHost>;

fn clip() -> BankAsset {
    BankAsset::Clip(
        AssetId::new(),
        Arc::new(AudioClip::buffered(vec![0.25; 4].into(), 48_000, 1, 4, 4.0 / 48_000.0)),
    )
}

/// A document that means `reference` with no language selected and `german`
/// in "de".
fn document(reference: &str, german: &str) -> BankAsset {
    BankAsset::LanguageVariants(
        AssetId::new(),
        Arc::new(
            acacia_audio_event_model::schema::AudioLanguageVariantsDefinition {
                reference: reference.into(),
                variants: vec![AudioLanguageVariant {
                    language: "de".into(),
                    reference: german.into(),
                }],
            }
            .into(),
        ),
    )
}

#[test]
fn the_selected_language_is_reported_and_documents_are_inspected_apart() {
    let banks = Banks::default();
    let voices = banks.create("voices").unwrap();
    banks.insert(voices, "en", clip()).unwrap();
    banks.insert(voices, "de", clip()).unwrap();
    let line = document(
        &banks.asset_reference(voices, "en").unwrap(),
        &banks.asset_reference(voices, "de").unwrap(),
    );
    let line_id = line.id();
    banks.insert(voices, "line", line).unwrap();

    assert_eq!(banks.language(), None);
    let (language, documents) = banks.inspect_language();
    assert_eq!(language, None);
    assert_eq!(documents.len(), 1, "{documents:?}");
    assert_eq!(documents[0].bank, voices);
    assert_eq!(documents[0].id, line_id);
    assert_eq!(documents[0].name, "line");
    assert_eq!(documents[0].kind, AudioBankAssetKind::LanguageVariants);
    assert_eq!(documents[0].reference, format!("bank:{}/line", voices.0));
    let (infos, assets) = banks.inspect();
    assert_eq!(infos[0].asset_count, 3);
    let mut names: Vec<_> = assets.iter().map(|asset| asset.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["de", "en"]);

    let leases = banks.switch_language("de").unwrap();
    assert_eq!(leases.len(), 1);
    assert_eq!(leases[0].bank(), voices);
    assert_eq!(banks.language().as_deref(), Some("de"));
    assert_eq!(banks.inspect_language().0.as_deref(), Some("de"));
}

#[test]
fn a_document_whose_banks_are_all_leaving_has_no_say_in_the_next_language() {
    let banks = Banks::default();
    let voices = banks.create("voices").unwrap();
    let leaving = banks.create("leaving").unwrap();
    banks.insert(voices, "en", clip()).unwrap();
    let english = banks.asset_reference(voices, "en").unwrap();
    let missing = format!("bank:{}/missing", voices.0);
    banks.insert(leaving, "line", document(&english, &missing)).unwrap();

    assert!(banks.switch_language("de").is_err());
    assert_eq!(banks.language(), None);

    let hold = banks.retain(leaving).unwrap();
    banks.unload(leaving).unwrap();
    assert!(banks.info(leaving).unwrap().unloading);
    let leases = banks.switch_language("de").unwrap();
    assert!(leases.is_empty());
    assert_eq!(banks.language().as_deref(), Some("de"));
    drop(hold);
    assert!(banks.info(leaving).is_err());
}
