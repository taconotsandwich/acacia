//! What the dialogue panel saved, played: the labels a game sets pick the line the
//! tree shows, at the weights the panel's test counts, and the samples say so.

use std::collections::HashMap;
use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::Arc;

use acacia_audio_editor::audio::{
    AudioEventId, AudioEvents, AudioState, EventInstance, EventState, Fade, Quantization,
};

use super::*;
use crate::audio_authoring::audio_event::stage::{parse, wave};
use crate::audio_authoring::audio_music::stage::Stage;

const CALM: &str = "project://assets/audio/calm.acaciadata";
const STERN: &str = "project://assets/audio/stern.acaciadata";
const ANY: &str = "project://assets/audio/any.acaciadata";
const ASSETS: [(&str, &str); 3] = [
    ("calm", "assets/audio/calm.acaciadata"),
    ("stern", "assets/audio/stern.acaciadata"),
    ("any", "assets/audio/any.acaciadata"),
];
/// Each line, at a level that tells it apart in rendered samples.
const LINES: [(&str, &str, i16); 4] = [
    (CALM, "calm", 16_384),
    (STERN, "stern", 8_192),
    (ANY, "any", 4_096),
    (EVENT, "fallback", 2_048),
];
const STARTS: usize = 400;
const FRAMES: usize = 9_600;
const HEARD: usize = 64;
const STOP_ROUNDS: usize = 4;
const CLIP: &str = "project://assets/step.wav";

fn level(sample: i16) -> f32 {
    f32::from(sample) / 32_768.0 * FRAC_1_SQRT_2
}

/// Which line the samples hold, by its level.
fn line_at(output: &[f32]) -> &'static str {
    let (_, name, sample) = LINES
        .iter()
        .find(|(_, _, sample)| (output[0] - level(*sample)).abs() < 1e-3)
        .unwrap_or_else(|| panic!("no line sounds at {}", output[0]));
    for (at, value) in output.iter().enumerate() {
        assert!(
            (value - level(*sample)).abs() < 1e-3,
            "{name} sample {at}: {value}"
        );
    }
    name
}

/// Start the event with these labels, and hear what it plays. A start the engine
/// refused says why.
fn say(
    stage: &mut Stage,
    root: AudioEventId,
    speaker: &str,
    mood: &str,
) -> Result<(String, Vec<f32>), String> {
    let events = stage.events();
    events
        .set_parameter_label(root, "speaker", speaker)
        .map_err(|error| error.to_string())?;
    events
        .set_parameter_label(root, "mood", mood)
        .map_err(|error| error.to_string())?;
    events.start(root, Quantization::Immediate).unwrap();
    stage.update();
    let events = stage.events();
    let Some(child) = events.child(root).unwrap() else {
        let why = events.instance(root).and_then(EventInstance::error);
        return Err(why.unwrap_or("the event played no line").to_owned());
    };
    let reference = events.instance(child).unwrap().asset_reference().to_owned();
    let output = stage.output(HEARD);
    stage.events().stop(root, Fade::NONE).unwrap();
    for _ in 0..STOP_ROUNDS {
        stage.output(HEARD);
    }
    assert_eq!(stage.events().state(root), EventState::Stopped);
    Ok((reference, output))
}

/// How many starts the panel's test promised of `line`.
fn promised(result: &str, line: &str) -> usize {
    result
        .lines()
        .find_map(|shown| shown.strip_prefix(&format!("{line}: ")))
        .and_then(|counted| counted.strip_suffix(" of 400"))
        .unwrap_or_else(|| panic!("{line} in {result}"))
        .parse()
        .unwrap()
}

/// The stage's bank holding each line as an event of its own, and the saved text
/// with only its references turned to that bank.
fn staged(saved: &str) -> (Stage, String, HashMap<&'static str, String>) {
    let stage = Stage::new();
    let mut text = saved.to_owned();
    let mut lines = HashMap::new();
    for (reference, name, sample) in LINES {
        let clip = stage.clip_of(&format!("{name}_clip"), &wave(&[sample; FRAMES]));
        let event = event_text(name).replace("project://assets/step.wav", &clip);
        let line = stage.event(name, &event);
        text = text.replace(reference, &line);
        lines.insert(name, line);
    }
    (stage, text, lines)
}

#[test]
fn lines_typed_here_play_by_their_labels_at_the_weights_the_test_counts() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(WINDOW, |_| {});
    for (name, asset) in ASSETS {
        add_asset(&editor, asset, event_text(name));
    }
    editor.settle("the project lists the lines", |editor| {
        ASSETS.iter().all(|(_, asset)| listed(editor, asset))
    });
    create(&mut editor, "scene", EVENT);
    show_dialogue(&mut editor);
    settle_on(&mut editor, ARGUMENTS, "speaker: anyone");
    let arguments = "speaker: hero, villain\nmood: calm, angry";
    editor.type_into(ARGUMENTS, arguments);
    settle_on(&mut editor, ARGUMENTS, arguments);
    let entries = format!("hero, calm = {CALM} @ 3\nhero, calm = {STERN}\nhero, * = {ANY}");
    editor.type_into(ENTRIES, &entries);
    settle_on(&mut editor, ENTRIES, &entries);
    settle_in(&mut editor, TREE, ANY);

    test_with(&mut editor, "hero, calm", "7");
    settle_in(&mut editor, RESULT, " of 400");
    let drawn = editor.shown(RESULT);
    test_with(&mut editor, "hero, angry", "7");
    settle_on(&mut editor, RESULT, &format!("{ANY}: 400 of 400"));
    test_with(&mut editor, "villain, calm", "7");
    settle_on(
        &mut editor,
        RESULT,
        &format!("{EVENT} (fallback): 400 of 400"),
    );
    save(&mut editor);
    let saved = editor.disk(SCENE);
    editor.stop();

    let (mut stage, text, lines) = staged(&saved);
    let events =
        AudioEvents::new(&stage.engine.app.world.resource::<AudioState>(), 512, 7).unwrap();
    *stage.events() = events;
    let root = stage.events().create(Arc::new(parse(&text))).unwrap();

    // The most exact path wins, and what no path matches takes the fallback.
    for (speaker, mood, line) in [("hero", "angry", "any"), ("villain", "calm", "fallback")] {
        let (reference, output) = say(&mut stage, root, speaker, mood).unwrap();
        assert_eq!(reference, lines[line]);
        assert_eq!(line_at(&output), line, "{speaker}, {mood}");
    }

    // Lines of one path take the turns the panel's test counted, seed for seed.
    let events =
        AudioEvents::new(&stage.engine.app.world.resource::<AudioState>(), 512, 7).unwrap();
    *stage.events() = events;
    let root = stage.events().create(Arc::new(parse(&text))).unwrap();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for _ in 0..STARTS {
        let (reference, output) = say(&mut stage, root, "hero", "calm").unwrap();
        let line = line_at(&output);
        assert_eq!(reference, lines[line]);
        *counts.entry(line).or_default() += 1;
    }
    assert_eq!(counts["calm"], promised(&drawn, CALM), "{drawn}");
    assert_eq!(counts["stern"], promised(&drawn, STERN), "{drawn}");
    assert!(counts["calm"] > counts["stern"], "{counts:?}");
}

/// The panel used to count a clip as a line and let it save, and the engine stopped
/// on it when a game came to that line.
#[test]
fn a_clip_typed_as_a_line_stops_at_the_panel_as_it_would_stop_the_game() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(WINDOW, |_| {});
    create(&mut editor, "scene", EVENT);
    show_dialogue(&mut editor);
    settle_on(&mut editor, ARGUMENTS, "speaker: anyone");
    let arguments = "speaker: hero, villain\nmood: calm, angry";
    editor.type_into(ARGUMENTS, arguments);
    settle_on(&mut editor, ARGUMENTS, arguments);
    editor.type_into(ENTRIES, &format!("hero, calm = {EVENT}"));
    settle_in(&mut editor, TREE, "mood: calm");
    save(&mut editor);
    let saved = editor.disk(SCENE);

    let refusal = format!("'{CLIP}' is not an event");
    editor.type_into(ENTRIES, &format!("hero, calm = {CLIP}"));
    settle_in(&mut editor, TREE, CLIP);
    test_with(&mut editor, "hero, calm", "7");
    settle_in(&mut editor, RESULT, &refusal);
    editor.click(SAVE);
    settle_in(&mut editor, DIAGNOSTICS, &refusal);
    assert_eq!(editor.disk(SCENE), saved);
    editor.stop();

    // What the panel spares a game: the saved event, a clip standing for its line.
    let mut stage = Stage::new();
    let clip = stage.clip_of("step", &wave(&[16_384; FRAMES]));
    let text = saved.replace(EVENT, &clip);
    let root = stage.events().create(Arc::new(parse(&text))).unwrap();
    let why = say(&mut stage, root, "hero", "calm").unwrap_err();
    assert!(why.contains("does not match"), "{why}");
}
