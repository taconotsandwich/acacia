//! The HDR and bus bindings pages played from the files saved: what a window lowers
//! and for how long, what a parameter does to its bus, and what a meter reads.

use acacia_audio::{Audio, AudioFade, AudioInspection, AudioMixer, engine::AudioState};
use acacia_audio_session_editor::catalog::load_mixer;

use super::bus_bindings::{bind_volume, declare, meter};
use super::hdr::{BARE, SET, SHOWN, WINDOWS, type_window};
use super::{MIXER_PATH, MIXER_WINDOW};
use crate::audio_authoring::audio_event::stage::{Stage, assert_follows, assert_level, rises_from};
use crate::audio_documents::Documents;
use crate::managed_session_turn;

const CENTRE: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// The mixer window on the mixer of two buses, showing the panel titled `title`.
fn page(title: &str) -> Documents {
    let mut editor = Documents::package_window(MIXER_WINDOW, |session| {
        let path = std::path::Path::new(session.project_path()).join(MIXER_PATH);
        std::fs::write(path, BARE).unwrap();
    });
    editor.choose_panel(title);
    editor
}

/// A tone on `bus`. A window reads a voice's gain and not its samples, so `gain`
/// is what it sees of this one.
fn tone_on(stage: &Stage, name: &str, level: f32, gain: f32, bus: &str) -> String {
    let clip = stage.tone_clip(name, level);
    format!(
        r#"type = "acacia.audio.audioevent"
name = "{name}"
bus = "{bus}"
priority = 128
max_instances = 4
stealing = "none"

[instrument]
type = "single"
clip = "{clip}"

[[parameters]]
name = "trim"
kind = {{ type = "continuous", min = 0.0, max = 1.0, default = {gain:?} }}

[[automation]]
parameter = "trim"
target = "volume"
points = [[0.0, 0.0], [1.0, 1.0]]
"#
    )
}

/// What the window on this bus holds now.
fn reduction(stage: &Stage) -> f32 {
    let state_audio = stage.app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    let mixer = stage.app.world.resource::<AudioMixer>();
    let inspection = AudioInspection::capture(state, &mixer, None, None);
    let mix = inspection.mix.expect("the window shows in the mix");
    assert_eq!(mix.hdr.len(), 1, "{:?}", mix.hdr);
    assert_eq!(mix.hdr[0].threshold_db, -12.0);
    assert_eq!(mix.hdr[0].ratio, 4.0);
    mix.hdr[0].reduction_db
}

#[test]
fn a_saved_hdr_window_lowers_its_bus_and_lets_go_at_its_release() {
    /// A voice at unity sits 12 dB over the window, at a ratio of 4.
    const HOLDS_DB: f32 = 9.0;
    /// A linear release falls 10 dB in its 0.5 s.
    const RELEASE_DB_PER_FRAME: f32 = 20.0 / 48_000.0;
    const OUTSIDE: f32 = 0.125;
    const QUIET: f32 = 0.1;
    const LOUD: f32 = 0.25;
    let lowered = |db: f32| 10f32.powf(-db / 20.0);
    let _turn = managed_session_turn();
    let mut editor = page("HDR");
    type_window(&mut editor, "Music");
    editor.click(SET);
    editor.settle("the window shows", |editor| editor.shown(WINDOWS) == SHOWN);
    let saved = editor.disk(MIXER_PATH);
    editor.stop();

    let mut stage = Stage::with(load_mixer(&saved).unwrap());
    let outside = tone_on(&stage, "outside", OUTSIDE, 1.0, "Voice");
    let quiet = tone_on(&stage, "quiet", 1.0, QUIET, "Music");
    let loud = tone_on(&stage, "loud", LOUD, 1.0, "Music");
    stage.start(&outside, 1);
    stage.start(&quiet, 2);
    assert_level(stage.rest(1_024), OUTSIDE + QUIET, "under the window");
    assert_eq!(reduction(&stage), 0.0);

    let id = stage.start(&loud, 3);
    let held = lowered(HOLDS_DB);
    assert_level(
        stage.rest(1_024),
        OUTSIDE + (QUIET + LOUD) * held,
        "all of its bus, and nothing else",
    );
    assert!((reduction(&stage) - HOLDS_DB).abs() < 0.01);

    stage.events().stop(id, AudioFade::IMMEDIATE).unwrap();
    let frames = (HOLDS_DB / RELEASE_DB_PER_FRAME) as usize;
    let heard = stage.play(frames + 2_048);
    let from = rises_from(&heard);
    assert_follows(&heard, from, frames, |frame| {
        OUTSIDE + QUIET * lowered(HOLDS_DB - RELEASE_DB_PER_FRAME * frame as f32)
    });
    assert_level(*heard.last().unwrap(), OUTSIDE + QUIET, "let go");
    assert_eq!(reduction(&stage), 0.0);
}

#[test]
fn a_saved_binding_moves_its_bus_along_the_curve_the_page_shows() {
    const OUTSIDE: f32 = 0.125;
    const LEVEL: f32 = 0.5;
    /// The page's `0=0, 1=0.5 s_curve`.
    fn curve(input: f32) -> f32 {
        0.5 * input * input * (3.0 - 2.0 * input)
    }
    let _turn = managed_session_turn();
    let mut editor = page("Bus Bindings");
    declare(&mut editor, "Level", "0", "1", "0.5");
    bind_volume(&mut editor, "Level", "Music");
    let saved = editor.disk(MIXER_PATH);
    editor.stop();

    let mut stage = Stage::with(load_mixer(&saved).unwrap());
    let outside = tone_on(&stage, "outside", OUTSIDE, 1.0, "Voice");
    let music = tone_on(&stage, "music", LEVEL, 1.0, "Music");
    stage.start(&outside, 1);
    stage.start(&music, 2);
    assert_level(
        stage.rest(2_048),
        OUTSIDE + LEVEL * curve(0.5),
        "the default it declared",
    );
    for input in [0.25, 1.0, 0.0, 0.75] {
        stage.events().set_global_parameter("Level", input).unwrap();
        stage.rest(2_048);
        assert_level(
            stage.rest(1_024),
            OUTSIDE + LEVEL * curve(input),
            &format!("at {input}"),
        );
    }
}

#[test]
fn a_saved_meter_reads_its_bus_into_its_parameter() {
    const LEVEL: f32 = 0.5;
    /// How far a settled reading may sit from the level.
    const TOLERANCE_DB: f32 = 0.05;
    let _turn = managed_session_turn();
    let mut editor = page("Bus Bindings");
    declare(&mut editor, "Loudness", "-100", "12", "-100");
    meter(&mut editor, "Voice", "Loudness");
    let saved = editor.disk(MIXER_PATH);
    editor.stop();

    let mut stage = Stage::with(load_mixer(&saved).unwrap());
    let reading = |stage: &mut Stage| stage.events().global_parameter("Loudness").unwrap();
    assert_eq!(reading(&mut stage), -100.0);
    let elsewhere = tone_on(&stage, "elsewhere", 1.0, 1.0, "Music");
    let other = stage.start(&elsewhere, 1);
    stage.rest(4_096);
    assert_eq!(reading(&mut stage), -100.0, "another bus reads nothing");
    stage.events().stop(other, AudioFade::IMMEDIATE).unwrap();
    stage.rest(1_024);
    stage.settle_voices(0);

    let voice = tone_on(&stage, "voice", LEVEL, 1.0, "Voice");
    let id = stage.start(&voice, 1);
    assert_level(stage.rest(12_288), LEVEL, "the bus carries it");
    let expected = 20.0 * (LEVEL * CENTRE).log10();
    let read = reading(&mut stage);
    assert!(
        (read - expected).abs() < TOLERANCE_DB,
        "{read} dB against {expected} dB"
    );
    let row = stage.events().audio_bus_meter_inspection()[0].clone();
    assert_eq!(row.level_db, Some(read));
    assert!(row.started_envelope);
    assert_eq!(row.error, None);

    stage.events().stop(id, AudioFade::IMMEDIATE).unwrap();
    stage.rest(24_000);
    assert!(reading(&mut stage) < expected - 30.0, "it falls with the bus");
}
