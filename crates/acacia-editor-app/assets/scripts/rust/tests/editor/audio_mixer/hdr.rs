//! The HDR page: a window reaches the file and comes back from it, one edit is
//! one undo step, and the view and the game read the file's window.

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use acacia_audio_editor::audio::{
    AudioInspection, AudioLiveEdit, AudioMixer, AudioPlugin, AudioState, HdrConfig, HdrReleaseMode,
};
use acacia_audio_editor::live::LiveObservation;
use acacia_audio_editor::mixer::{MixSource, load_mixer, set_mix_source};

use super::{
    DIAGNOSTICS, MIXER_PATH, MIXER_WINDOW, REDO, UNDO, click, disk, show_panel, type_into,
};
use crate::audio_documents::Documents;
use crate::managed_session_turn;

const WINDOWS: &str = "mixer-hdr-windows";
const VIEW_TEXT: &str = "mixer-hdr-view-text";
const LIVE: &str = "mixer-hdr-live";
const BUS: &str = "mixer-hdr-bus";
const THRESHOLD: &str = "mixer-hdr-threshold";
const RATIO: &str = "mixer-hdr-ratio";
const ATTACK: &str = "mixer-hdr-attack";
const RELEASE: &str = "mixer-hdr-release";
const MODE: &str = "mixer-hdr-mode";
const SET: &str = "mixer-hdr-set";
const REMOVE: &str = "mixer-hdr-remove";
const VIEW: &str = "mixer-hdr-view";
const SEND: &str = "mixer-hdr-send";
const CHECK: &str = "mixer-hdr-check";

const BARE: &str = "type = \"AudioMixerSettings\"\nfuture_key = \"kept\"\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses]]\nname = \"Voice\"\nid = 2\n";

const WINDOW: HdrConfig = HdrConfig {
    threshold_db: -12.0,
    ratio: 4.0,
    attack_seconds: 0.0,
    release_seconds: 0.5,
    release_mode: HdrReleaseMode::Linear,
};
const SHOWN: &str = "Music: threshold -12 dB, ratio 4, attack 0 s, release 0.5 s linear";
/// At 0 dB, 12 dB over this window, it holds 9 dB.
const VIEWED: &str = "0.0 dB, 9.0 dB, -9.0 dB";

fn hdr_page(text: &'static str) -> Documents {
    let write = move |session: &mut acacia_editor::session::EditorSession| {
        let path = std::path::Path::new(session.project_path()).join(MIXER_PATH);
        std::fs::write(path, text).unwrap();
    };
    let mut editor = Documents::package_window(MIXER_WINDOW, write);
    show_panel(&mut editor, WINDOWS);
    editor
}

fn type_window(editor: &mut Documents, bus: &str) {
    type_into(editor, BUS, bus);
    type_into(editor, THRESHOLD, "-12");
    type_into(editor, RATIO, "4");
    type_into(editor, ATTACK, "0");
    type_into(editor, RELEASE, "0.5");
    type_into(editor, MODE, "linear");
}

fn window_on_disk(editor: &Documents, bus: usize) -> Option<HdrConfig> {
    load_mixer(&disk(editor, MIXER_PATH)).unwrap().buses[bus].hdr
}

#[test]
fn a_window_writes_undoes_and_reads_back_from_the_file() {
    let _turn = managed_session_turn();
    let mut editor = hdr_page(BARE);
    editor.settle("nothing holds a window", |editor| {
        editor.shown(WINDOWS) == "No bus has an HDR window."
    });

    type_window(&mut editor, "Music");
    click(&mut editor, SET);
    editor.settle("the window shows", |editor| editor.shown(WINDOWS) == SHOWN);
    assert_eq!(window_on_disk(&editor, 0), Some(WINDOW));
    assert_eq!(window_on_disk(&editor, 1), None);
    let written = disk(&editor, MIXER_PATH);
    assert!(written.contains("future_key = \"kept\""), "{written}");
    // Setting it also shows what it holds, measured through the runtime.
    assert!(
        editor.shown(VIEW_TEXT).contains(VIEWED),
        "{}",
        editor.shown(VIEW_TEXT)
    );

    // One edit, however many values it took: one undo takes the whole window.
    click(&mut editor, UNDO);
    editor.settle("the window is undone", |editor| {
        editor.shown(WINDOWS) == "No bus has an HDR window."
    });
    assert_eq!(window_on_disk(&editor, 0), None);
    click(&mut editor, REDO);
    editor.settle("the window is back", |editor| {
        editor.shown(WINDOWS) == SHOWN
    });
    assert_eq!(disk(&editor, MIXER_PATH), written);

    type_into(&mut editor, BUS, "Music");
    click(&mut editor, REMOVE);
    editor.settle("the window is removed", |editor| {
        editor.shown(WINDOWS) == "No bus has an HDR window."
    });
    assert_eq!(window_on_disk(&editor, 0), None);
    click(&mut editor, UNDO);
    editor.settle("the removal is undone", |editor| {
        editor.shown(WINDOWS) == SHOWN
    });
    assert_eq!(disk(&editor, MIXER_PATH), written);
    editor.stop();

    let saved: &'static str = Box::leak(written.into_boxed_str());
    let mut reopened = hdr_page(saved);
    reopened.settle("the window reads back", |editor| {
        editor.shown(WINDOWS) == SHOWN
    });
    // A view of the file's window takes nothing typed.
    type_into(&mut reopened, BUS, "Music");
    click(&mut reopened, VIEW);
    reopened.settle("the view shows", |editor| {
        editor.shown(VIEW_TEXT).contains(VIEWED)
    });
    reopened.stop();
}

#[test]
fn a_blank_bus_is_master_and_its_window_makes_its_section() {
    let _turn = managed_session_turn();
    let mut editor = hdr_page(BARE);
    type_window(&mut editor, "");
    click(&mut editor, SET);
    editor.settle("master holds the window", |editor| {
        editor
            .shown(WINDOWS)
            .starts_with("Master: threshold -12 dB")
    });
    let written = disk(&editor, MIXER_PATH);
    assert_eq!(load_mixer(&written).unwrap().master.hdr, Some(WINDOW));
    click(&mut editor, UNDO);
    editor.settle("the window and its section are undone", |editor| {
        editor.shown(WINDOWS) == "No bus has an HDR window."
    });
    assert_eq!(disk(&editor, MIXER_PATH), BARE);
    editor.stop();
}

#[test]
fn a_window_the_mix_cannot_run_is_refused_and_writes_nothing() {
    let _turn = managed_session_turn();
    let mut editor = hdr_page(BARE);
    type_window(&mut editor, "Music");
    type_into(&mut editor, RATIO, "0.5");
    click(&mut editor, SET);
    editor.settle("a ratio under one is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("ratio")
    });
    type_into(&mut editor, RATIO, "4");
    type_into(&mut editor, MODE, "sudden");
    click(&mut editor, SET);
    editor.settle("an unknown mode is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("not a release mode")
    });
    type_into(&mut editor, MODE, "linear");
    type_into(&mut editor, BUS, "Band");
    click(&mut editor, SET);
    editor.settle("an unknown bus is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("Band")
    });
    assert_eq!(disk(&editor, MIXER_PATH), BARE);
    editor.stop();
}

/// A game seen only through its source, which keeps what it is sent.
struct Game {
    mix: AudioInspection,
    sent: Mutex<Vec<AudioLiveEdit>>,
}

struct Source(Arc<Game>);

impl MixSource for Source {
    fn update(&self) {}

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        Some(Arc::new(LiveObservation {
            sequence: 0,
            runtime: 0,
            received_at: Instant::now(),
            snapshot: Box::new(self.0.mix.clone()),
        }))
    }

    fn send(&self, edit: AudioLiveEdit) -> Result<(), String> {
        self.0.sent.lock().unwrap().push(edit);
        Ok(())
    }

    fn refusal(&self) -> Option<String> {
        None
    }
}

fn game_of(text: &str) -> Arc<Game> {
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(load_mixer(text).unwrap());
    app.add_plugin(AudioPlugin::without_output());
    let mix = {
        let state = app.world.resource::<AudioState>();
        let mixer = app.world.resource::<AudioMixer>();
        AudioInspection::capture(&state, &mixer, None, None)
    };
    Arc::new(Game {
        mix,
        sent: Mutex::default(),
    })
}

#[test]
fn the_file_s_window_goes_to_the_game_by_its_bus() {
    let _turn = managed_session_turn();
    let mut editor = hdr_page(BARE);
    type_window(&mut editor, "Music");
    click(&mut editor, SET);
    editor.settle("the window shows", |editor| editor.shown(WINDOWS) == SHOWN);

    let game = game_of(BARE);
    let source = game.clone();
    editor
        .thread
        .handle()
        .with_services(move |_| set_mix_source(Rc::new(Source(source))))
        .unwrap();
    click(&mut editor, SEND);
    editor.settle("the send shows", |editor| {
        editor.shown(LIVE) == "Sent the window of Music to the game."
    });
    {
        let sent = game.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        let wire = serde_json::to_value(&sent[0]).unwrap();
        assert_eq!(wire["operation"], "mix", "{wire}");
        assert_eq!(wire["edit"]["operation"], "bus_hdr", "{wire}");
        assert_eq!(wire["edit"]["bus"], 1, "{wire}");
        assert_eq!(wire["edit"]["config"]["threshold_db"], -12.0, "{wire}");
    }

    click(&mut editor, CHECK);
    editor.settle("the game answers", |editor| {
        editor.shown(LIVE) == "No voice is playing in the game."
    });
    assert_eq!(game.sent.lock().unwrap().len(), 1);

    type_into(&mut editor, BUS, "Voice");
    click(&mut editor, SEND);
    editor.settle("no window goes as none", |editor| {
        editor.shown(LIVE) == "Sent the window of Voice to the game."
    });
    let sent = game.sent.lock().unwrap();
    let wire = serde_json::to_value(&sent[1]).unwrap();
    assert!(wire["edit"]["config"].is_null(), "{wire}");
    assert_eq!(editor.shown(DIAGNOSTICS), "");
    drop(sent);
    editor.stop();
}
