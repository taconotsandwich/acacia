//! The voice graph window on a game under an HDR window.

use acacia_audio::engine::RawId as _;
use acacia_audio::{AudioBusId, AudioHdrConfig, AudioHdrReleaseMode};

use super::game::{Game, editor};
use crate::*;

const WINDOW: &str = "acacia-audio.voice-graph";
const STATUS: &str = "voice-graph-status";
const WINDOWS: &str = "voice-graph-windows";
const VOICES: &str = "voice-graph-voices";

#[test]
fn the_window_reads_a_voice_through_its_hdr_window() {
    let _turn = managed_session_turn();
    let mut editor = editor(WINDOW);
    editor.settle("the window says nothing is playing", |editor| {
        editor.shown(STATUS).contains("Not playing")
    });

    let game = Game::start(editor.project.path());
    game.borrow_mut().set_bus_hdr(
        AudioBusId::MASTER,
        Some(
            AudioHdrConfig::default()
                .with_threshold_db(-12.0)
                .with_ratio(4.0)
                .with_attack_seconds(0.0)
                .with_release_seconds(0.0)
                .with_release_mode(AudioHdrReleaseMode::Exponential),
        ),
    );
    let voice = game.borrow_mut().hold(0.5);
    editor.enter_play();
    let row = format!("Voice {}: gain -12.0 dB, peak -18.0 dB, RMS -18.0 dB", voice.raw());
    editor.settle("the voice reads through the window", |editor| {
        game.borrow_mut().frame();
        editor.shown(VOICES).contains(&row)
    });
    assert_eq!(
        editor.shown(WINDOWS),
        "Master: window at -12.0 dB, 4.0:1, lowering 9.0 dB"
    );
    assert!(
        editor
            .shown(VOICES)
            .ends_with("  Through Master: window at -12.0 dB, 4.0:1, lowering 9.0 dB")
    );
    assert!(editor.shown("voice-graph-listeners").contains("Listener 0"));
    assert!(!editor.shown("voice-graph-reverb-sends").is_empty());

    editor.type_into("voice-graph-voice", "4096");
    editor.settle("the box narrows to no voice", |editor| {
        game.borrow_mut().frame();
        editor.shown(VOICES) == "Voice 4096 is not sounding."
    });

    editor.exit_play();
    editor.settle("the window says the game has stopped", |editor| {
        game.borrow_mut().frame();
        editor.shown(STATUS).contains("Not playing")
    });
    assert_eq!(editor.shown(VOICES), "");
    assert_eq!(editor.shown("voice-graph-listeners"), "");
    assert_eq!(editor.shown("voice-graph-reverb-sends"), "");
    editor.stop();
}
