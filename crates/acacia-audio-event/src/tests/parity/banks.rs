//! Banks the way a Wwise project ships its voice-over: a Dynamic Dialogue event
//! over localized lines, each language in a bank of its own.

use super::*;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_clock::Quantization;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::AudioBankAsset;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::{dialogue::DialogueEntry, dialogue::DialogueEvent};
use acacia_audio_event_model::{schema::AudioLanguageVariant, schema::AudioLanguageVariantsDefinition};
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;

const FRAMES: usize = 4_800;
/// Each line with its English and its French level, which tell them apart.
const LINES: [(&str, f32, f32); 2] = [("hero_calm", 0.5, 0.125), ("fallback", 0.25, 0.0625)];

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

/// An English and a French bank holding every line, and a bank of language
/// documents naming the French variant of each English line. Each line is an
/// event that plays its document.
fn voice_over(h: &mut Harness) {
    let banks = h.audio.banks().clone();
    let english = banks.create("en").unwrap();
    let french = banks.create("fr").unwrap();
    let documents = banks.create("documents").unwrap();
    for (line, en, fr) in LINES {
        banks.insert(english, line, clip(en)).unwrap();
        banks.insert(french, line, clip(fr)).unwrap();
        let document = AudioLanguageVariantsDefinition {
            reference: banks.asset_reference(english, line).unwrap(),
            variants: vec![AudioLanguageVariant {
                language: "fr".into(),
                reference: banks.asset_reference(french, line).unwrap(),
            }],
        };
        let asset_id = AssetId::new();
        let document = AudioBankAsset::LanguageVariants(asset_id, Arc::new(document.into()));
        banks.insert(documents, line, document).unwrap();
        let clip = banks.asset_reference(documents, line).unwrap();
        asset(h, line, named(line, Instrument::Single { clip }));
    }
}

fn labeled(name: &str, labels: &[&str]) -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: name.into(),
        kind: ParameterKind::Labeled {
            labels: labels.iter().map(|label| (*label).into()).collect(),
            default: 0,
        },
        flags: AudioEventParameterFlags::empty(),
    }
}

/// The hero's calm line, and the fallback for everything else.
fn dialogue() -> Arc<AudioEventDefinition> {
    let mut data = named(
        "dialogue",
        Instrument::Dialogue(DialogueEvent {
            arguments: vec!["speaker".into(), "mood".into()],
            entries: vec![DialogueEntry {
                path: vec!["hero".into(), "calm".into()],
                event: "hero_calm".into(),
                weight: 1.0,
            }],
            fallback: Some("fallback".into()),
            child: Default::default(),
        }),
    );
    data.parameters = vec![
        labeled("speaker", &["hero", "villain"]),
        labeled("mood", &["calm", "angry"]),
    ];
    Arc::new(data)
}

#[test]
fn a_dynamic_dialogue_line_plays_in_the_current_language_and_so_does_its_fallback() {
    let mut h = Harness::new(256);
    voice_over(&mut h);
    let cases = [
        ("en", "calm", "hero_calm", 0.5),
        ("en", "angry", "fallback", 0.25),
        ("fr", "calm", "hero_calm", 0.125),
        ("fr", "angry", "fallback", 0.0625),
    ];
    for (language, mood, line, amplitude) in cases {
        h.audio.set_language(language).unwrap();
        let said = h.events.create(dialogue()).unwrap();
        h.events.set_parameter_label(said, "speaker", "hero").unwrap();
        h.events.set_parameter_label(said, "mood", mood).unwrap();
        h.events.start(said, Quantization::Immediate).unwrap();
        h.tick();
        let child = h.events.child(said).unwrap().expect("a line playing");
        assert_eq!(h.events.instance(child).unwrap().asset_reference(), line);
        level(&h.render(64), gain(amplitude));

        h.events.stop(said, AudioFade::IMMEDIATE).unwrap();
        h.tick();
        h.render(240);
        h.tick();
        assert_eq!(h.events.state(said), EventState::Stopped, "{language} {mood}");
    }
}
