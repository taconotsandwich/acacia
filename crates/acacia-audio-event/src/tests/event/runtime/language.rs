//! Events through language documents: what plays, and what a switch changes.

use super::*;
use acacia_audio_bank::AudioBank;
use acacia_audio_bank::AudioBankAssetKind;
use acacia_audio_bank::AudioBankLoadOptions;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioClipLoadType, AudioCodec};
use acacia_audio_device::AudioBankAsset;
use acacia_audio_device::AudioBanks;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::{schema::AudioLanguageVariant, schema::AudioLanguageVariantsDefinition};

const FRAMES: usize = 4_800;
const ENGLISH: f32 = 0.5;
const GERMAN: f32 = 0.25;
const FRENCH: f32 = 0.125;

fn clip(amplitude: f32) -> AudioBankAsset {
    AudioBankAsset::Clip(
        AssetId::new(),
        Arc::new(AudioClip::buffered(
            vec![amplitude; FRAMES].into(),
            48_000,
            1,
            FRAMES as u64,
            FRAMES as f64 / 48_000.0,
        )),
    )
}

/// A bank of one clip, and that clip's reference.
fn clip_bank(banks: &AudioBanks, name: &str, amplitude: f32) -> (AudioBank, String) {
    let bank = banks.create(name).unwrap();
    banks.insert(bank, "line", clip(amplitude)).unwrap();
    (bank, banks.asset_reference(bank, "line").unwrap())
}

fn document(reference: &str, variants: &[(&str, &str)]) -> (AssetId, AudioBankAsset) {
    let id = AssetId::new();
    let document = AudioLanguageVariantsDefinition {
        reference: reference.into(),
        variants: variants
            .iter()
            .map(|(language, reference)| AudioLanguageVariant {
                language: (*language).into(),
                reference: (*reference).into(),
            })
            .collect(),
    };
    (id, AudioBankAsset::LanguageVariants(id, Arc::new(document.into())))
}

/// One line in English, German, and French, each in its own bank, with the
/// document in a bank of its own.
struct Line {
    banks: AudioBanks,
    english: AudioBank,
    german: AudioBank,
    french: AudioBank,
    /// The document by bank name, as runtime-authored events name it.
    named: String,
    /// The document by asset ID, as imported events name it.
    id: String,
}

fn line(h: &Harness) -> Line {
    let banks = h.audio.banks().clone();
    let (english, en) = clip_bank(&banks, "en", ENGLISH);
    let (german, de) = clip_bank(&banks, "de", GERMAN);
    let (french, fr) = clip_bank(&banks, "fr", FRENCH);
    let documents = banks.create("documents").unwrap();
    let (id, asset) = document(&en, &[("de", &de), ("fr", &fr)]);
    banks.insert(documents, "line", asset).unwrap();
    Line {
        named: banks.asset_reference(documents, "line").unwrap(),
        id: id.to_string(),
        banks,
        english,
        german,
        french,
    }
}

fn start(h: &mut Harness, clip: &str) -> AudioEventId {
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Single { clip: clip.into() })))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    id
}

/// One channel of the stereo pan a centred voice of this amplitude renders.
fn assert_level(h: &mut Harness, amplitude: f32) {
    let expected = amplitude * std::f32::consts::FRAC_1_SQRT_2;
    let output = h.render(64);
    assert!(
        output.iter().all(|value| (value - expected).abs() < 1e-5),
        "{:?} != {expected}",
        &output[..8]
    );
}

fn finish(h: &mut Harness, event: AudioEventId) {
    h.events.stop(event, AudioFade::default()).unwrap();
    h.tick();
    h.render(240);
    h.tick();
    assert_eq!(h.events.state(event), EventState::Stopped);
}

fn leases(banks: &AudioBanks, bank: AudioBank) -> u32 {
    banks.info(bank).unwrap().residency_leases
}

#[test]
fn one_event_plays_the_pcm_of_the_current_language() {
    let mut h = Harness::new(64);
    let line = line(&h);
    assert_eq!(h.audio.language(), None);
    for (language, amplitude) in [(None, ENGLISH), (Some("de"), GERMAN), (Some("fr"), FRENCH)] {
        if let Some(language) = language {
            h.audio.set_language(language).unwrap();
        }
        assert_eq!(h.audio.language().as_deref(), language);
        for reference in [&line.named, &line.id] {
            let event = start(&mut h, reference);
            assert_level(&mut h, amplitude);
            finish(&mut h, event);
        }
    }
}

#[test]
fn a_language_with_no_variant_falls_back_to_the_reference() {
    let mut h = Harness::new(64);
    let line = line(&h);
    h.audio.set_language("de").unwrap();
    h.audio.set_language("ja").unwrap();
    assert_eq!(leases(&line.banks, line.english), 1);
    assert_eq!(leases(&line.banks, line.german), 0);
    let event = start(&mut h, &line.id);
    assert_level(&mut h, ENGLISH);
    finish(&mut h, event);
}

#[test]
fn a_switch_leaves_running_voices_alone_and_new_starts_use_the_new_language() {
    let mut h = Harness::new(64);
    let line = line(&h);
    h.audio.set_language("en").unwrap();
    let running = start(&mut h, &line.id);
    assert_level(&mut h, ENGLISH);

    h.audio.set_language("de").unwrap();
    h.tick();
    assert_level(&mut h, ENGLISH);
    assert_eq!(h.events.state(running), EventState::Playing);

    let started = start(&mut h, &line.id);
    assert_level(&mut h, ENGLISH + GERMAN);
    finish(&mut h, running);
    assert_level(&mut h, GERMAN);
    finish(&mut h, started);
}

#[test]
fn a_failed_bank_load_keeps_the_old_language() {
    let mut h = Harness::new(64);
    let banks = h.audio.banks().clone();
    let (english, en) = clip_bank(&banks, "en", ENGLISH);
    let german = banks.create("de").unwrap();
    let de = format!("bank:{}/line", german.raw());
    let documents = banks.create("documents").unwrap();
    let (id, asset) = document(&en, &[("de", &de)]);
    banks.insert(documents, "line", asset).unwrap();
    h.audio.set_language("en").unwrap();

    let options = AudioBankLoadOptions {
        codec: AudioCodec::Wav,
        load_type: AudioClipLoadType::Buffer,
        max_frames: FRAMES as u64,
    };
    assert!(acacia_audio_bank::engine::load_clip_bytes(&banks, german, "line", b"not audio", options).is_err());
    assert!(h.audio.set_language("de").is_err());

    assert_eq!(h.audio.language().as_deref(), Some("en"));
    assert_eq!(leases(&banks, english), 1);
    assert_eq!(leases(&banks, german), 0);
    let event = start(&mut h, &id.to_string());
    assert_level(&mut h, ENGLISH);
    finish(&mut h, event);

    banks.insert(german, "line", clip(GERMAN)).unwrap();
    h.audio.set_language("de").unwrap();
    assert_eq!(leases(&banks, english), 0);
    assert_eq!(leases(&banks, german), 1);
    let event = start(&mut h, &id.to_string());
    assert_level(&mut h, GERMAN);
    finish(&mut h, event);
}

#[test]
fn a_switch_retains_the_new_language_before_releasing_the_old() {
    let mut h = Harness::new(64);
    let banks = h.audio.banks().clone();
    let both = banks.create("both").unwrap();
    banks.insert(both, "en", clip(ENGLISH)).unwrap();
    banks.insert(both, "de", clip(GERMAN)).unwrap();
    let en = banks.asset_reference(both, "en").unwrap();
    let de = banks.asset_reference(both, "de").unwrap();
    let documents = banks.create("documents").unwrap();
    let (_, asset) = document(&en, &[("de", &de)]);
    banks.insert(documents, "line", asset).unwrap();
    h.audio.set_language("en").unwrap();
    assert_eq!(leases(&banks, both), 1);

    // The language's lease is all that keeps this bank. A switch that released
    // first would remove the bank and then fail, losing the language it kept.
    banks.unload(both).unwrap();
    let error = h.audio.set_language("de").unwrap_err();
    assert!(error.to_string().contains("unload is pending"), "{error}");
    assert_eq!(h.audio.language().as_deref(), Some("en"));
    assert_eq!(leases(&banks, both), 1);
    assert!(banks.info(both).unwrap().unloading);
}

#[test]
fn an_unload_of_the_old_language_completes_at_the_switch() {
    let mut h = Harness::new(64);
    let line = line(&h);
    h.audio.set_language("en").unwrap();
    assert_eq!(leases(&line.banks, line.english), 1);
    assert_eq!(leases(&line.banks, line.german), 0);
    line.banks.unload(line.english).unwrap();
    assert!(line.banks.info(line.english).unwrap().unloading);

    h.audio.set_language("de").unwrap();
    assert!(line.banks.info(line.english).is_err());
    assert_eq!(leases(&line.banks, line.german), 1);
    let event = start(&mut h, &line.id);
    assert_level(&mut h, GERMAN);
    finish(&mut h, event);
}

#[test]
fn a_document_in_a_leaving_bank_does_not_refuse_the_switch_that_lets_it_go() {
    let mut h = Harness::new(64);
    let banks = h.audio.banks().clone();
    let (english, en) = clip_bank(&banks, "en", ENGLISH);
    let (_, asset) = document(&en, &[]);
    banks.insert(english, "document", asset).unwrap();
    h.audio.set_language("en").unwrap();
    banks.unload(english).unwrap();
    assert!(banks.info(english).unwrap().unloading);

    h.audio.set_language("de").unwrap();
    assert!(banks.info(english).is_err());
}

#[test]
fn an_instance_retains_what_it_started_in_and_no_other_language() {
    let mut h = Harness::new(64);
    let line = line(&h);
    h.audio.set_language("en").unwrap();
    let event = start(&mut h, &line.id);
    assert_eq!(leases(&line.banks, line.english), 2);
    assert_eq!(leases(&line.banks, line.german), 0);
    assert_eq!(leases(&line.banks, line.french), 0);

    h.audio.set_language("de").unwrap();
    assert_eq!(leases(&line.banks, line.english), 1);
    line.banks.unload(line.english).unwrap();
    assert_level(&mut h, ENGLISH);

    finish(&mut h, event);
    assert!(line.banks.info(line.english).is_err());
    assert_eq!(leases(&line.banks, line.german), 1);
}

#[test]
fn a_language_selected_event_retains_its_own_documents_in_the_new_language() {
    let mut h = Harness::new(64);
    let banks = h.audio.banks().clone();
    let (english, en) = clip_bank(&banks, "en", ENGLISH);
    let (german, de) = clip_bank(&banks, "de", GERMAN);
    let shared = banks.create("shared").unwrap();
    let (spoken, asset) = document(&en, &[("de", &de)]);
    banks.insert(shared, "spoken", asset).unwrap();
    let event_in_german = AssetId::new();
    banks
        .insert(
            shared,
            "german event",
            AudioBankAsset::Event(
                event_in_german,
                Arc::new(
                    definition(Instrument::Single {
                        clip: spoken.to_string(),
                    })
                    .into(),
                ),
            ),
        )
        .unwrap();
    let event_in_english = AssetId::new();
    banks
        .insert(
            shared,
            "english event",
            AudioBankAsset::Event(
                event_in_english,
                Arc::new(definition(Instrument::Single { clip: en.clone() }).into()),
            ),
        )
        .unwrap();
    let (scene, asset) = document(&event_in_english.to_string(), &[("de", &event_in_german.to_string())]);
    banks.insert(shared, "scene", asset).unwrap();

    h.audio.set_language("de").unwrap();
    assert_eq!(leases(&banks, german), 1);
    assert_eq!(leases(&banks, english), 0);

    let parent = h
        .events
        .create(Arc::new(definition(Instrument::Nested {
            event: scene.to_string(),
            parameters: Default::default(),
            inherit_parameters: false,
            inherit_bus: false,
        })))
        .unwrap();
    h.events.start(parent, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&mut h, GERMAN);
    finish(&mut h, parent);
}

#[test]
fn a_document_loaded_after_the_switch_fails_its_own_instance_until_its_asset_is_resident() {
    let mut h = Harness::new(64);
    let line = line(&h);
    h.audio.set_language("de").unwrap();
    let healthy = start(&mut h, &line.id);

    let documents = line.banks.create("late").unwrap();
    let (late, asset) = document(&AssetId::new().to_string(), &[]);
    line.banks.insert(documents, "late", asset).unwrap();
    let broken = start(&mut h, &late.to_string());
    h.tick();
    let inspection = h.events.inspect_events();
    let error = inspection
        .instances
        .iter()
        .find(|instance| instance.id == broken)
        .and_then(|instance| instance.error.clone())
        .expect("the failure is reported on its instance");
    assert!(error.contains("language asset is not resident"), "{error}");
    assert_eq!(h.events.state(broken), EventState::Stopped);
    assert_eq!(h.events.state(healthy), EventState::Playing);
    assert_level(&mut h, GERMAN);
    assert!(h.audio.set_language("fr").is_err());
    assert_eq!(h.audio.language().as_deref(), Some("de"));
    finish(&mut h, healthy);
}

#[test]
fn inspection_names_the_language_and_lists_documents_apart_from_bank_assets() {
    let mut h = Harness::new(64);
    let snapshot = AudioInspection::capture(&h.audio, &h.mixer, None, None);
    assert!(snapshot.delivery.is_none());

    let line = line(&h);
    h.audio.set_language("de").unwrap();
    let snapshot = AudioInspection::capture(&h.audio, &h.mixer, None, None);
    let delivery = snapshot.delivery.as_ref().unwrap();
    assert_eq!(delivery.language.as_deref(), Some("de"));
    assert_eq!(delivery.language_documents.len(), 1);
    assert_eq!(delivery.language_documents[0].reference, line.named);
    assert_eq!(delivery.language_documents[0].id.to_string(), line.id);
    assert_eq!(snapshot.bank_assets.len(), 3);
    assert!(
        snapshot
            .bank_assets
            .iter()
            .all(|asset| asset.kind == AudioBankAssetKind::Clip)
    );
    h.events.stop_all(AudioFade::default()).unwrap();
    h.tick();
}

#[test]
fn a_live_edit_switches_the_language_and_reports_a_refusal() {
    let mut h = Harness::new(64);
    let line = line(&h);
    let edit: AudioLiveEdit =
        serde_json::from_str(r#"{"operation":"delivery","edit":{"operation":"set_language","language":"de"}}"#)
            .unwrap();
    let mut context = AudioLiveContext {
        audio: &mut h.audio,
        mixer: &mut h.mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    assert!(matches!(
        edit.apply(&mut context).unwrap(),
        AudioLiveEditResult::Accepted
    ));
    assert_eq!(context.audio.language().as_deref(), Some("de"));
    assert_eq!(leases(&line.banks, line.german), 1);

    let refused: AudioLiveEdit =
        serde_json::from_str(r#"{"operation":"delivery","edit":{"operation":"set_language","language":""}}"#).unwrap();
    assert!(refused.apply(&mut context).is_err());
    assert_eq!(context.audio.language().as_deref(), Some("de"));
}
