//! HDR windows: what a plan writes, what a level does through one as the runtime
//! measures it, and what a sent window does to the game's PCM.

use acacia_audio::{AudioHdrConfig, AudioHdrReleaseMode};

use super::console::{AUDITION, BLOCK, Game, NoGame};
use crate::mixer::hdr::{
    live_window_text, parse_release_mode, plan_remove_window, plan_set_window, send_window, window_of, window_view,
    window_view_text, windows_text,
};
use crate::mixer::{LiveMixError, MixSource, MixerPlanError};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::FieldEdit;

const MIXER: &str = "type = \"acacia.audio.audiomixersettings\"\n\n[[buses]]\nname = \"Music\"\nid = 1\n";
const HELD: &str = "type = \"acacia.audio.audiomixersettings\"\n\n[master.hdr]\nthreshold_db = -6.0\nratio = 2.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[buses.hdr]\nthreshold_db = -12.0\nratio = 4.0\nattack_seconds = 0.0\nrelease_seconds = 0.0\nrelease_mode = \"exponential\"\n";

const WINDOW: AudioHdrConfig = AudioHdrConfig {
    threshold_db: -12.0,
    ratio: 4.0,
    attack_seconds: 0.0,
    release_seconds: 0.0,
    release_mode: AudioHdrReleaseMode::Exponential,
};
/// A voice at full level sits 12 dB over `WINDOW`, so it holds 9 dB.
const REDUCTION_DB: f32 = 9.0;

fn set(path: &str, value: &str) -> FieldEdit {
    FieldEdit::set(path, value)
}

fn leaves(path: &str, window: &AudioHdrConfig, mode: &str) -> Vec<FieldEdit> {
    vec![
        set(&format!("{path}.threshold_db"), &window.threshold_db.to_string()),
        set(&format!("{path}.ratio"), &window.ratio.to_string()),
        set(&format!("{path}.attack_seconds"), &window.attack_seconds.to_string()),
        set(&format!("{path}.release_seconds"), &window.release_seconds.to_string()),
        set(&format!("{path}.release_mode"), mode),
    ]
}

fn level_db(block: &[f32]) -> f32 {
    let energy: f32 = block.iter().map(|sample| sample * sample).sum();
    10.0 * (energy / block.len() as f32).log10()
}

fn playing(mixer: &str) -> Game {
    Game::of(mixer, vec![1.0; AUDITION * BLOCK])
}

#[test]
fn a_bus_window_is_planned_whole_and_in_place_once_it_exists() {
    let mut first = vec![set("buses[0].hdr", "{}")];
    first.extend(leaves("buses[0].hdr", &WINDOW, "exponential"));
    assert_eq!(plan_set_window(MIXER, "Music", &WINDOW).unwrap(), first);

    let linear = AudioHdrConfig {
        release_seconds: 0.5,
        release_mode: AudioHdrReleaseMode::Linear,
        ..WINDOW
    };
    assert_eq!(
        plan_set_window(HELD, "Music", &linear).unwrap(),
        leaves("buses[0].hdr", &linear, "linear"),
    );
}

#[test]
fn a_master_window_makes_its_section_when_the_file_has_none() {
    let mut first = vec![set("master", "{}"), set("master.hdr", "{}")];
    first.extend(leaves("master.hdr", &WINDOW, "exponential"));
    assert_eq!(plan_set_window(MIXER, "Master", &WINDOW).unwrap(), first);
    assert_eq!(
        plan_set_window(HELD, "Master", &WINDOW).unwrap(),
        leaves("master.hdr", &WINDOW, "exponential"),
    );
}

#[test]
fn removal_takes_the_window_and_refuses_what_is_not_there() {
    assert_eq!(
        plan_remove_window(HELD, "Music").unwrap(),
        vec![set("buses[0].hdr", "")],
    );
    assert_eq!(plan_remove_window(HELD, "Master").unwrap(), vec![set("master.hdr", "")],);
    let none = plan_remove_window(MIXER, "Music").unwrap_err();
    assert!(
        matches!(none, MixerPlanError::NoHdrWindow { ref bus } if bus == "Music"),
        "{none}"
    );
    assert!(plan_remove_window(MIXER, "Band").is_err());
    assert!(plan_set_window(MIXER, "Band", &WINDOW).is_err());
}

#[test]
fn the_file_reads_back_as_it_was_written() {
    let config = load_mixer(HELD).unwrap();
    assert_eq!(window_of(&config, "Music").unwrap(), Some(WINDOW));
    let master = window_of(&config, "Master").unwrap().unwrap();
    assert_eq!((master.threshold_db, master.ratio), (-6.0, 2.0));
    // What the file leaves out is the runtime's default.
    assert_eq!(master.release_seconds, AudioHdrConfig::default().release_seconds);

    let shown = windows_text(HELD);
    assert!(shown.contains("Master: threshold -6 dB, ratio 2"), "{shown}");
    assert!(shown.contains("Music: threshold -12 dB, ratio 4"), "{shown}");
    assert_eq!(windows_text(MIXER), "No bus has an HDR window.");

    let broken = "type = \"acacia.audio.audiomixersettings\"\n\n[master.hdr]\nratio = 0.5\n";
    assert!(load_mixer(broken).is_err());
    assert!(windows_text(broken).contains("ratio"), "{}", windows_text(broken));

    assert_eq!(parse_release_mode("linear").unwrap(), AudioHdrReleaseMode::Linear);
    assert!(matches!(
        parse_release_mode("sudden"),
        Err(MixerPlanError::InvalidReleaseMode { ref value }) if value == "sudden"
    ));
}

#[test]
fn a_view_is_what_the_runtime_holds_each_level_to() {
    let view = window_view(&WINDOW).unwrap();
    let held: Vec<_> = view.iter().map(|point| point.reduction_db).collect();
    for (reduction, expected) in held.iter().zip([0.0, 0.0, 0.0, 4.5, REDUCTION_DB]) {
        assert!((reduction - expected).abs() < 0.05, "{view:?}");
    }
    let inputs: Vec<_> = view.iter().map(|point| point.input_db).collect();
    assert_eq!(inputs, [-24.0, -18.0, -12.0, -6.0, 0.0]);
    let top = view[4];
    // 12 dB over at 4:1 comes out 3 dB over.
    assert!((top.output_db + 9.0).abs() < 0.05, "{view:?}");

    // How fast it gets there does not change where it holds.
    let slow = window_view(&AudioHdrConfig {
        attack_seconds: 2.0,
        release_seconds: 2.0,
        ..WINDOW
    })
    .unwrap();
    assert!((slow[4].reduction_db - REDUCTION_DB).abs() < 0.05, "{slow:?}");

    // Over unity too: a window's threshold need not leave headroom.
    let hot = window_view(&AudioHdrConfig {
        threshold_db: 0.0,
        ..WINDOW
    })
    .unwrap();
    assert!((hot[4].reduction_db - REDUCTION_DB).abs() < 0.05, "{hot:?}");

    let shown = window_view_text(&WINDOW).unwrap();
    assert!(shown.contains("0.0 dB, 9.0 dB, -9.0 dB"), "{shown}");

    let bad = AudioHdrConfig { ratio: 0.5, ..WINDOW };
    assert!(window_view(&bad).is_err());
}

#[test]
fn a_sent_window_moves_the_game_and_the_files_absence_takes_it_off() {
    let game = playing(MIXER);
    let open = level_db(&game.render());

    send_window(&game, HELD, "Music").unwrap();
    let held = level_db(&game.render());
    assert!((open - held - REDUCTION_DB).abs() < 0.05, "{open} {held}");

    let seen = game.observation().unwrap();
    let shown = live_window_text(&seen.snapshot, "Music");
    assert!(shown.contains("renders at -9.0 dB"), "{shown}");
    assert_eq!(
        live_window_text(&seen.snapshot, "Voice"),
        "No voice plays through 'Voice'.",
    );

    send_window(&game, MIXER, "Music").unwrap();
    let back = level_db(&game.render());
    assert!((open - back).abs() < 0.05, "{open} {back}");
    assert_eq!(game.sent.get(), 2);
}

#[test]
fn a_window_goes_nowhere_without_a_game_or_its_bus() {
    assert!(matches!(
        send_window(&NoGame, HELD, "Music"),
        Err(LiveMixError::NoGame { .. })
    ));

    let game = playing(MIXER);
    let moved = "type = \"acacia.audio.audiomixersettings\"\n\n[[buses]]\nname = \"Band\"\nid = 1\n";
    let refused = send_window(&game, moved, "Band").unwrap_err();
    assert!(
        matches!(refused, LiveMixError::MissingBus { ref bus } if bus == "Band"),
        "{refused}"
    );
    assert_eq!(game.sent.get(), 0);
}
