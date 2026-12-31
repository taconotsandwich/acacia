//! What the language panel saved, played: the language a game sets plays the line
//! the document names for it, and one the document does not name plays the reference.

use acacia_audio::engine::AudioBanksInternal as _;
use acacia_audio::engine::Validate;
use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::Arc;
use std::time::Duration;

use acacia_audio::{
    Audio, AudioBankAsset, AudioFade, AudioLanguageVariantsDefinition, EventState, Instrument, Quantization,
    engine::AudioState,
};
use acacia_audio_authoring_editor::event::event_template;
use acacia_audio_session_editor::document::parse_valid;
use acacia_script_host::editor::AssetId;

use super::*;
use crate::audio_authoring::audio_event::stage::{parse, wave};
use crate::audio_authoring::audio_music::stage::Stage;

const ENGLISH: &str = "project://assets/en.wav";
const GERMAN: &str = "project://assets/de.wav";
const FRENCH: &str = "project://assets/fr.wav";
const ASSETS: [&str; 3] = ["assets/en.wav", "assets/de.wav", "assets/fr.wav"];
/// Each language's line, at a level that tells it apart in rendered samples.
const LINES: [(&str, &str, i16); 3] = [(ENGLISH, "en", 16_384), (GERMAN, "de", 8_192), (FRENCH, "fr", 4_096)];
const FRAMES: usize = 9_600;
const HEARD: usize = 256;
const STOP_ROUNDS: usize = 8;

/// One channel of a line at this sample, centred.
fn level(sample: i16) -> f32 {
    f32::from(sample) / 32_768.0 * FRAC_1_SQRT_2
}

/// Start an event that names the document, and what it renders.
fn heard(stage: &mut Stage, line: &str) -> Vec<f32> {
    let mut event = parse(&event_template("say"));
    event.instrument = Instrument::Single { clip: line.to_owned() };
    let id = stage.events().create(Arc::new(event)).unwrap();
    stage.events().start(id, Quantization::Immediate).unwrap();
    for _ in 0..1000 {
        stage.update();
        if stage.voices() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(stage.voices(), 1, "the line started no voice");
    let output = stage.output(HEARD);
    stage.events().stop(id, AudioFade::IMMEDIATE).unwrap();
    for _ in 0..STOP_ROUNDS {
        stage.output(HEARD);
    }
    assert_eq!(stage.events().state(id), EventState::Stopped);
    assert_eq!(stage.voices(), 0);
    output
}

#[test]
fn a_language_the_game_sets_plays_the_line_the_panel_names_for_it() {
    let _turn = managed_session_turn();
    let mut editor = Documents::window_on(WINDOW, |root| {
        for asset in ASSETS {
            std::fs::write(root.join(asset), wave(&[0; 64])).unwrap();
        }
    });

    create(&mut editor, "line", ENGLISH);
    settle_on(&mut editor, REFERENCE, ENGLISH);
    editor.type_into(VARIANTS, &format!("de={GERMAN}, fr={FRENCH}"));
    settle_on(&mut editor, REPORT, "Languages: de, fr\nEvery document names them all.");
    save(&mut editor);
    let saved = editor.disk(LINE);
    editor.stop();

    let stage = &mut Stage::new();
    let mut text = saved;
    for (reference, name, sample) in LINES {
        let clip = stage.clip_of(name, &wave(&[sample; FRAMES]));
        text = text.replace(reference, &clip);
    }
    let document = parse_valid(&text, AudioLanguageVariantsDefinition::validate).unwrap();
    let line = {
        let audio_audio = stage.engine.app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        let asset = AudioBankAsset::LanguageVariants(AssetId::new(), Arc::new(document.into()));
        audio.banks().insert(stage.engine.bank, "line", asset).unwrap();
        audio.banks().asset_reference(stage.engine.bank, "line").unwrap()
    };

    for (language, sample) in [
        (None, 16_384),
        (Some("de"), 8_192),
        (Some("fr"), 4_096),
        // A language the document does not name plays what it refers to.
        (Some("ja"), 16_384),
    ] {
        if let Some(language) = language {
            let mut audio = stage.engine.app.world.resource_mut::<Audio>();
            let audio = AudioState::of_mut(&mut audio);
            audio.set_language(language).unwrap();
        }
        assert_eq!(
            stage.engine.app.world.resource::<Audio>().language().as_deref(),
            language
        );
        let output = heard(stage, &line);
        for (at, value) in output.iter().enumerate() {
            let expected = level(sample);
            assert!(
                (value - expected).abs() < 1e-3,
                "{language:?} sample {at}: {value} != {expected}"
            );
        }
    }
}
