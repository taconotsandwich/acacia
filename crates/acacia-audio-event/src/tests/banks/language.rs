use acacia_app::App;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;

use acacia_audio_device::{AudioBankAsset, AudioBanks};
use acacia_audio_event_model::schema::AudioLanguageVariants;
use acacia_audio_event_model::schema::AudioLanguageVariantsDefinition;
use acacia_binary::{binary_value, to_value};
use acacia_core::Asset;
use acacia_core::AssetState;
use acacia_loader::{AssetLoader, AssetLoaderPlugin, AssetServer, Handle, LoadContext};

use crate::AudioPlugin;
use acacia_audio_bank::AudioBankAssetKind;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_core::AudioClip;
use acacia_audio_event_model::{schema::AudioLanguageVariant, schema::AudioLanguageVariantsLoader};

fn variants() -> AudioLanguageVariantsDefinition {
    AudioLanguageVariantsDefinition {
        reference: "en".into(),
        variants: vec![
            AudioLanguageVariant {
                language: "de".into(),
                reference: "german".into(),
            },
            AudioLanguageVariant {
                language: "fr".into(),
                reference: "french".into(),
            },
        ],
    }
}

fn clip() -> AudioBankAsset {
    AudioBankAsset::Clip(
        AssetId::new(),
        Arc::new(AudioClip::buffered(
            vec![0.5; 16].into(),
            48_000,
            1,
            16,
            16.0 / 48_000.0,
        )),
    )
}

fn document_of(reference: &str) -> (AssetId, AudioBankAsset) {
    let id = AssetId::new();
    let document = AudioLanguageVariantsDefinition {
        reference: reference.into(),
        variants: Vec::new(),
    };
    (id, AudioBankAsset::LanguageVariants(id, Arc::new(document.into())))
}

fn bytes(value: &AudioLanguageVariantsDefinition) -> Vec<u8> {
    binary_value::encode(&to_value(value).unwrap()).unwrap()
}

#[test]
fn a_document_picks_the_variant_of_a_language_or_its_reference() {
    let document = variants();
    assert_eq!(document.reference_for(None), "en");
    assert_eq!(document.reference_for(Some("de")), "german");
    assert_eq!(document.reference_for(Some("fr")), "french");
    assert_eq!(document.reference_for(Some("ja")), "en");
}

#[test]
fn the_audio_plugin_loads_documents_and_the_loader_validates_them() {
    assert_eq!(AudioLanguageVariants::TYPE_NAME, "acacia.audio.audiolanguagevariants");
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    let server = app.world.resource::<AssetServer>();
    let handle = server.load_from_bytes::<AudioLanguageVariants>(AssetId::new(), &bytes(&variants()));
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(*handle.get().unwrap(), variants().into());

    assert_eq!(AudioLanguageVariantsLoader.extensions(), &["acaciadata"]);
    let mut invalid = variants();
    invalid.variants[1].language = "de".into();
    assert!(
        AudioLanguageVariantsLoader
            .load(&bytes(&invalid), &mut LoadContext::new(AssetId::new()))
            .is_err()
    );
}

#[test]
fn a_loaded_document_goes_into_a_bank_through_its_handle() {
    let banks = AudioBanks::default();
    let bank = banks.create("documents").unwrap();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, AudioLanguageVariants::from(variants()));
    let asset = AudioBankAsset::try_from(&handle).unwrap();
    assert_eq!(asset.kind(), AudioBankAssetKind::LanguageVariants);
    banks.insert(bank, "line", asset).unwrap();
    assert_eq!(
        banks.asset_kind(bank, "line").unwrap(),
        AudioBankAssetKind::LanguageVariants
    );
    let untyped = acacia_loader::UntypedHandle::from_typed(&handle);
    assert!(
        AudioBankAsset::try_from(&untyped)
            .unwrap()
            .same_version(&AudioBankAsset::try_from(&handle).unwrap())
    );

    let invalid = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&invalid);
    acacia_loader::engine::handle_set_loaded(
        &invalid,
        AudioLanguageVariants::from(AudioLanguageVariantsDefinition {
            reference: String::new(),
            variants: Vec::new(),
        }),
    );
    assert!(AudioBankAsset::try_from(&invalid).is_err());
}

#[test]
fn a_document_resolves_as_itself_only_when_asked_for_as_a_document() {
    let banks = AudioBanks::default();
    let bank = banks.create("bank").unwrap();
    banks.insert(bank, "clip", clip()).unwrap();
    let target = banks.asset_reference(bank, "clip").unwrap();
    let (id, asset) = document_of(&target);
    banks.insert(bank, "line", asset).unwrap();

    let document = banks
        .resolve::<AudioLanguageVariants>(&id.to_string())
        .unwrap()
        .unwrap();
    let document = document.get().unwrap();
    assert_eq!(
        acacia_audio_event_model::engine::language_variants_definition(&document).reference,
        target
    );
    assert!(banks.resolve::<AudioClip>(&id.to_string()).unwrap().is_ok());
    assert!(
        banks
            .resolve::<acacia_audio_event_model::AudioEvent>(&id.to_string())
            .unwrap()
            .is_err()
    );
}

#[test]
fn a_document_naming_nothing_resident_fails_rather_than_falling_through_to_the_server() {
    let banks = AudioBanks::default();
    let bank = banks.create("bank").unwrap();
    let (absent, asset) = document_of(&AssetId::new().to_string());
    banks.insert(bank, "absent", asset).unwrap();
    let (unknown, asset) = document_of(&format!("bank:{}/missing", bank.raw()));
    banks.insert(bank, "unknown", asset).unwrap();

    let error = banks.resolve::<AudioClip>(&absent.to_string()).unwrap().unwrap_err();
    assert!(error.to_string().contains("language asset is not resident"));
    let error = banks.resolve::<AudioClip>(&unknown.to_string()).unwrap().unwrap_err();
    assert!(error.to_string().contains("unknown bank asset"));
    assert!(banks.switch_language("en").is_err());
    assert_eq!(banks.language(), None);
}

#[test]
fn a_language_needs_a_valid_name() {
    let banks = AudioBanks::default();
    assert!(banks.switch_language("").is_err());
    assert!(banks.switch_language("a\nb").is_err());
    assert!(banks.switch_language(&"a".repeat(257)).is_err());
    assert_eq!(banks.language(), None);
    drop(banks.switch_language("de").unwrap());
    assert_eq!(banks.language().as_deref(), Some("de"));
}

#[test]
fn a_used_language_target_is_the_last_trimmed() {
    let banks = AudioBanks::default();
    let documents = banks.create("documents").unwrap();
    let target = banks.create("target").unwrap();
    let other = banks.create("other").unwrap();
    for bank in [documents, target, other] {
        banks.set_pinned(bank, false).unwrap();
    }
    banks.insert(documents, "clip", clip()).unwrap();
    banks.insert(target, "clip", clip()).unwrap();
    let (id, asset) = document_of(&banks.asset_reference(target, "clip").unwrap());
    banks.insert(documents, "line", asset).unwrap();
    banks.insert(other, "clip", clip()).unwrap();
    banks.resolve::<AudioClip>(&id.to_string()).unwrap().unwrap();

    // Only the first candidate goes. Before the resolve that was `target`.
    let one_clip = banks.memory().samples().resident_bytes() / 3;
    banks.trim(one_clip * 2);
    assert!(banks.info(other).is_err());
    assert!(banks.info(target).is_ok());
    assert!(banks.info(documents).is_ok());
}

use acacia_core::AssetId;
use std::sync::Arc;
