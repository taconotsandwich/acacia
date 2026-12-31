//! The game in Play: a fader moved live and heard, the move written to the mix,
//! a capture proven by its replay, and the profiler reading what the game plays.

use acacia_audio::engine::AudioBanksInternal as _;
use acacia_audio::engine::AudioMixerInternal as _;
use std::cell::RefCell;
use std::f32::consts::FRAC_1_SQRT_2;

use acacia_audio::{AudioBankLoadOptions, AudioClipLoadType, AudioCodec};

use super::*;
use crate::audio_authoring::audio_event::stage::LONG;
use crate::audio_authoring::audio_mixer::drag;
use crate::audio_authoring::audio_monitor::game::{Game, RATE};

const MIXER_WINDOW: &str = "acacia-audio.mixer";
const CAPTURE_WINDOW: &str = "acacia-audio.capture";
const PROFILER_WINDOW: &str = "acacia-audio.profiler";
const METERS: &str = "mixer-console-meters";
const CONSOLE_STATUS: &str = "mixer-console-status";
const FADER: &str = "mixer-console-bus-fader";
const RECORDING_STATUS: &str = "recording-status";
const PROFILER_STATUS: &str = "profiler-status";

/// The game on the saved mix, looping the baked sound on Music.
fn game_of(flow: &Flow) -> RefCell<Game> {
    let game = Game::start_on(flow.editor.project.path(), flow.mixer());
    game.borrow_mut().keep_captures(flow.editor.project.path());
    {
        let game = game.borrow();
        game.with_world(|world| {
            let bus = world.resource::<acacia_audio::AudioMixer>().find_bus("Music").unwrap();
            let mut audio = world.resource_mut::<acacia_audio::Audio>();
            let state = acacia_audio::engine::AudioState::of_mut(&mut audio);
            let banks = state.banks();
            let bank = banks.create("qualification").unwrap();
            let options = AudioBankLoadOptions {
                codec: AudioCodec::Wav,
                load_type: AudioClipLoadType::Buffer,
                max_frames: u64::from(LONG),
            };
            acacia_audio::engine::load_clip_bytes(banks, bank, "tone", &flow.sound, options).unwrap();
            let sound = banks.asset::<AudioClip>(bank, "tone").unwrap().get().unwrap();
            let options = AudioPlayOptions {
                bus,
                looping: true,
                ..Default::default()
            };
            state.play(&sound, &options).unwrap();
        });
    }
    game
}

/// A frame of the game, and the level a centred mono sound comes out at.
fn heard(game: &RefCell<Game>) -> f32 {
    let mut game = game.borrow_mut();
    game.frame();
    let output = game.with_world(|world| {
        acacia_audio::engine::AudioState::of(&world.resource::<acacia_audio::Audio>())
            .render(RATE / 100)
            .unwrap()
    });
    output[output.len() - 2] / FRAC_1_SQRT_2
}

/// The decibels of `Music at -11.2 dB: Apply writes it, ...`.
fn fader_db(status: &str) -> Option<f32> {
    status.strip_prefix("Music at ")?.split_once(" dB")?.0.parse().ok()
}

/// Enter Play, slide Music's fader, hear the game follow it, and apply it to the
/// mix. Gives back the game, still playing, and the gain written.
pub(super) fn edit_in_play(flow: &mut Flow) -> (RefCell<Game>, f32) {
    let game = game_of(flow);
    flow.editor.enter_play();
    // The mixer's chrome is the only one left for the console's panels to answer to.
    flow.editor.close_hub_document();
    flow.visit(MIXER_WINDOW, "mixer-rack-chain");
    let editor = &mut flow.editor;
    editor.open_panel(METERS);
    editor.settle("the meters read the game", |editor| {
        game.borrow_mut().frame();
        editor.shown(METERS).contains("Music: peak")
    });
    editor.settle("the game plays the mix as saved", |_| {
        (heard(&game) - LEVEL * EFFECT).abs() < 1e-3
    });

    let before = editor.disk(MIXER_PATH);
    editor.type_into("mixer-console-bus", "Music");
    drag(editor, FADER, 0.75);
    editor.settle("the console says where the fader is", |editor| {
        game.borrow_mut().frame();
        fader_db(&editor.shown(CONSOLE_STATUS)).is_some()
    });
    let shown = fader_db(&editor.shown(CONSOLE_STATUS)).unwrap();
    assert!(shown < -1.0, "the fader came down: {shown} dB");
    // The status rounds to a tenth of a decibel.
    editor.settle("the game plays what the console says", |_| {
        let db = 20.0 * (heard(&game) / (LEVEL * EFFECT)).log10();
        (db - shown).abs() <= 0.06
    });
    assert_eq!(editor.disk(MIXER_PATH), before, "a gesture writes nothing");

    editor.click("mixer-console-apply");
    editor.settle("the move is written to the mix", |editor| {
        game.borrow_mut().frame();
        editor.disk(MIXER_PATH) != before
    });
    let written = flow
        .mixer()
        .buses
        .iter()
        .find(|bus| bus.name == "Music")
        .unwrap()
        .volume_db;
    assert!(
        (written - shown).abs() <= 0.06,
        "the file holds {written} dB, the console said {shown} dB"
    );
    let gain = 10f32.powf(written / 20.0);
    assert_near(heard(&game), LEVEL * EFFECT * gain, "the game after Apply");
    (game, gain)
}

/// The linear number after `label` in a profiler row.
fn reading(row: &str, label: &str) -> f32 {
    let (_, value) = row.split_once(label).unwrap_or_else(|| panic!("no {label} in {row:?}"));
    value.split(',').next().unwrap().trim().parse().unwrap()
}

/// Capture the game and prove the capture, then read the voice and the bus in
/// the profiler, and leave Play.
pub(super) fn record_and_profile(flow: &mut Flow, game: &RefCell<Game>, gain: f32) {
    flow.visit(CAPTURE_WINDOW, RECORDING_STATUS);
    let editor = &mut flow.editor;
    editor.settle("the capture window sees the game", |editor| {
        game.borrow_mut().frame();
        editor.shown(RECORDING_STATUS).contains("Live.")
    });
    editor.click("recording-capture");
    editor.settle("the capture runs", |editor| {
        game.borrow_mut().frame();
        editor.shown(RECORDING_STATUS).contains("Capturing")
    });
    let voice = game.borrow_mut().tone(1500.0, 0.25);
    game.borrow_mut().frame();
    editor.click("recording-capture-stop");
    editor.settle("the capture is proven by its replay", |editor| {
        game.borrow_mut().frame();
        editor.shown("recording-verdict").contains(": exact replay.")
    });
    assert!(
        editor.shown("recording-detail").contains("Commands: 1 accepted"),
        "{}",
        editor.shown("recording-detail")
    );
    game.borrow_mut().silence(voice);

    flow.visit(PROFILER_WINDOW, PROFILER_STATUS);
    let editor = &mut flow.editor;
    editor.settle("the profiler reads the game's one voice on Music", |editor| {
        game.borrow_mut().frame();
        editor.shown(PROFILER_STATUS).contains("Live.")
            && editor.shown("profiler-voices").contains(" on Music")
            && editor.shown("profiler-summary").starts_with("1 voices, ")
    });
    let wanted = LEVEL * EFFECT * gain * FRAC_1_SQRT_2;
    editor.settle("the profiler reads the level the game renders", |editor| {
        game.borrow_mut().frame();
        let buses = editor.shown("profiler-buses");
        buses
            .lines()
            .find(|row| row.contains("Music: peak"))
            .is_some_and(|row| {
                (reading(row, "peak ") - wanted).abs() <= 0.002 && (reading(row, "volume ") - gain).abs() <= 0.006
            })
    });

    editor.exit_play();
    editor.settle("the window says the game has stopped", |editor| {
        game.borrow_mut().frame();
        editor.shown(PROFILER_STATUS).contains("Not playing")
    });
}
