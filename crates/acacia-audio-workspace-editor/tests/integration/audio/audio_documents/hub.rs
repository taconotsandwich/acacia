//! The hub is how a project reaches the audio windows: every one of them opens
//! from a button.

use super::*;

const GRAPH_UNAVAILABLE: &str = "Audio graphs need an editor built with the Graph package.";

fn window_shows(editor: &Documents, window: &'static str) -> bool {
    editor
        .thread
        .handle()
        .with_services(move |services| {
            let dock = services.dock().borrow();
            dock.is_panel_visible(window) || dock.is_floating(window)
        })
        .unwrap()
}

#[test]
fn the_hub_opens_every_audio_window() {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(Backend::Rust);
    let mut shown = AUDIO_WINDOW;
    for (button, window, landmark) in [
        ("audio-open-mixer", "acacia-audio.mixer", "audio-doc-title"),
        ("audio-open-graph", "acacia-audio.graph", "audio-graph"),
        (
            "audio-open-game-syncs",
            "acacia-audio.sync.game-syncs",
            "sync-manager-controls",
        ),
        ("audio-open-spatial", "acacia-audio.spatial", "spatial"),
        (
            "audio-open-delivery",
            "acacia-audio.delivery",
            "audio-delivery",
        ),
        ("audio-open-banks", "acacia-audio.banks", "audio-banks"),
        (
            "audio-open-analysis",
            "acacia-audio.analysis",
            "audio-analysis",
        ),
        (
            "audio-open-profiler",
            "acacia-audio.profiler",
            "audio-profiler",
        ),
        (
            "audio-open-voice-graph",
            "acacia-audio.voice-graph",
            "audio-voice-graph",
        ),
        (
            "audio-open-capture",
            "acacia-audio.capture",
            "recording-capture",
        ),
        (
            "audio-open-clip-audition",
            "acacia-audio.clip-audition",
            "audio-clip-audition",
        ),
        (
            "audio-open-input",
            "acacia-audio.audio-input",
            "audio-input",
        ),
        (
            "audio-open-recording",
            "acacia-audio.recording",
            "record-clip-next",
        ),
        ("audio-open-midi", "acacia-audio.midi-sampler", "midi-home"),
        ("audio-open-remote", "acacia-audio.remote", "audio-remote"),
    ] {
        show_window_over(&mut editor.app, &editor.thread, shown, AUDIO_WINDOW);
        assert!(!window_shows(&editor, window), "{window} is not open yet");
        editor.click(button);
        if window == "acacia-audio.graph" && !cfg!(feature = "graph") {
            editor.settle("the hub explains why Graph is unavailable", |editor| {
                editor.shown("audio-hub-status") == GRAPH_UNAVAILABLE
            });
            assert_eq!(editor.shown("audio-hub-status"), GRAPH_UNAVAILABLE);
            assert!(!window_shows(&editor, window));
            assert!(!editor.has(landmark));
            shown = AUDIO_WINDOW;
        } else {
            editor.settle(&format!("{button} opens {window}"), |editor| {
                window_shows(editor, window)
            });
            assert_eq!(editor.shown("audio-hub-status"), "", "{button}");
            // This driver has no app to carry the dock over to the shell.
            show_window_over(&mut editor.app, &editor.thread, AUDIO_WINDOW, window);
            editor.settle(&format!("{window} shows {landmark}"), |editor| {
                editor.has(landmark)
            });
            shown = window;
        }
    }
    editor.stop();
}

#[test]
fn the_hub_starts_a_graph_on_a_blank_canvas() {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(Backend::Rust);
    editor.type_into("audio-new-name", "blank");
    editor.click("audio-new-empty-graph");
    if cfg!(feature = "graph") {
        editor.settle("the hub creates the graph", |editor| {
            editor.file("assets/graphs/blank.acaciadata").exists()
        });
        assert_eq!(editor.shown("audio-hub-status"), "");
        let created = editor.disk("assets/graphs/blank.acaciadata");
        assert!(created.contains("acacia.audio"), "{created}");
    } else {
        editor.settle("the hub explains why Graph is unavailable", |editor| {
            editor.shown("audio-hub-status") == GRAPH_UNAVAILABLE
        });
        assert_eq!(editor.shown("audio-hub-status"), GRAPH_UNAVAILABLE);
        assert!(!editor.file("assets/graphs/blank.acaciadata").exists());
        assert!(!window_shows(&editor, "acacia-audio.graph"));
    }
    editor.stop();
}
