//! The bus bindings page: the table reaches the file and comes back from it, one
//! edit is one undo step, and the global rule holds on the page, in the file, in
//! the project's events, and in the game.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use acacia_app::App;
use acacia_audio_editor::audio::{
    AudioEvents, AudioInspection, AudioLiveContext, AudioLiveEdit, AudioMixer, AudioPlugin,
    AudioState, AutomationTarget, ParameterKind,
};
use acacia_audio_editor::live::LiveObservation;
use acacia_audio_editor::mixer::{MixSource, load_mixer, set_mix_source};

use super::{
    DIAGNOSTICS, MIXER_PATH, MIXER_WINDOW, REDO, UNDO, click, disk, show_panel, type_into,
};
use crate::audio_documents::{Documents, EVENT_PATH};
use crate::managed_session_turn;

const TABLE: &str = "mixer-bindings-table";
const PROBLEMS: &str = "mixer-bindings-problems";
const LIVE: &str = "mixer-bindings-live";
const NAME: &str = "mixer-bindings-name";
const SCOPE: &str = "mixer-bindings-scope";
const MIN: &str = "mixer-bindings-min";
const MAX: &str = "mixer-bindings-max";
const DEFAULT: &str = "mixer-bindings-default";
const SET_PARAMETER: &str = "mixer-bindings-set-parameter";
const REMOVE_PARAMETER: &str = "mixer-bindings-remove-parameter";
const PARAMETER: &str = "mixer-bindings-parameter";
const KIND: &str = "mixer-bindings-kind";
const BUS: &str = "mixer-bindings-bus";
const POINTS: &str = "mixer-bindings-points";
const SHAPE: &str = "mixer-bindings-shape";
const SET_BINDING: &str = "mixer-bindings-set-binding";
const METER_BUS: &str = "mixer-bindings-meter-bus";
const METER_PARAMETER: &str = "mixer-bindings-meter-parameter";
const ATTACK: &str = "mixer-bindings-attack";
const SET_METER: &str = "mixer-bindings-set-meter";
const ENTRY: &str = "mixer-bindings-entry";
const REMOVE_BINDING: &str = "mixer-bindings-remove-binding";
const SEND: &str = "mixer-bindings-send";
const CHECK: &str = "mixer-bindings-check";

const BARE: &str = "type = \"AudioMixerSettings\"\nfuture_key = \"kept\"\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses]]\nname = \"Voice\"\nid = 2\n";

fn bindings_page(text: &'static str) -> Documents {
    let write = move |session: &mut acacia_editor::session::EditorSession| {
        let path = std::path::Path::new(session.project_path()).join(MIXER_PATH);
        std::fs::write(path, text).unwrap();
    };
    let mut editor = Documents::package_window(MIXER_WINDOW, write);
    show_panel(&mut editor, TABLE);
    editor
}

fn declare(editor: &mut Documents, name: &str, min: &str, max: &str, default: &str) {
    type_into(editor, NAME, name);
    type_into(editor, MIN, min);
    type_into(editor, MAX, max);
    type_into(editor, DEFAULT, default);
    click(editor, SET_PARAMETER);
    let shown = format!("{name}: continuous from {min} to {max}, default {default}");
    editor.settle(&format!("{name} shows"), |editor| {
        editor.shown(TABLE).contains(&shown)
    });
}

fn bind_volume(editor: &mut Documents, parameter: &str, bus: &str) {
    type_into(editor, PARAMETER, parameter);
    type_into(editor, KIND, "volume");
    type_into(editor, BUS, bus);
    type_into(editor, POINTS, "0=0, 1=0.5");
    type_into(editor, SHAPE, "s_curve");
    click(editor, SET_BINDING);
    let shown = format!("{parameter} drives the volume of {bus}: 0=0, 1=0.5 s_curve");
    editor.settle("the binding shows", |editor| {
        editor.shown(TABLE).contains(&shown)
    });
}

fn meter(editor: &mut Documents, bus: &str, parameter: &str) {
    type_into(editor, METER_BUS, bus);
    type_into(editor, METER_PARAMETER, parameter);
    type_into(editor, ATTACK, "5");
    click(editor, SET_METER);
    let shown = format!("{bus} feeds {parameter}: attack 5 ms");
    editor.settle("the meter shows", |editor| {
        editor.shown(TABLE).contains(&shown)
    });
}

#[test]
fn the_table_writes_undoes_and_reads_back_from_the_file() {
    let _turn = managed_session_turn();
    let mut editor = bindings_page(BARE);
    declare(&mut editor, "Level", "0", "1", "0.5");
    let parameter_only = disk(&editor, MIXER_PATH);
    assert!(
        parameter_only.contains("[bus_bindings]"),
        "{parameter_only}"
    );
    assert!(
        parameter_only.contains("[[bus_bindings.parameters]]"),
        "{parameter_only}"
    );
    assert!(
        parameter_only.contains("future_key = \"kept\""),
        "{parameter_only}"
    );

    bind_volume(&mut editor, "Level", "Music");
    declare(&mut editor, "Loudness", "-60", "0", "-60");
    meter(&mut editor, "Voice", "Loudness");
    let whole = disk(&editor, MIXER_PATH);
    let table = load_mixer(&whole).unwrap().bus_bindings;
    assert_eq!(table.parameters.len(), 2);
    assert_eq!(
        table.parameters[0].kind,
        ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.5
        }
    );
    assert_eq!(
        table.bindings[0].target,
        AutomationTarget::BusVolume {
            bus: "Music".to_string()
        }
    );
    assert_eq!(table.bindings[0].points(), [(0.0, 0.0), (1.0, 0.5)]);
    assert_eq!(table.meters[0].bus, "Voice");
    assert_eq!(table.meters[0].envelope.attack_ms, 5.0);

    // One edit, however many values it took: undo takes the meter whole.
    click(&mut editor, UNDO);
    editor.settle("the meter is undone", |editor| {
        !editor.shown(TABLE).contains("Voice feeds Loudness")
    });
    assert!(
        load_mixer(&disk(&editor, MIXER_PATH))
            .unwrap()
            .bus_bindings
            .meters
            .is_empty()
    );
    click(&mut editor, REDO);
    editor.settle("the meter is back", |editor| {
        editor.shown(TABLE).contains("Voice feeds Loudness")
    });
    assert_eq!(disk(&editor, MIXER_PATH), whole);

    // A parameter in use stays until what reads it goes.
    type_into(&mut editor, NAME, "Level");
    click(&mut editor, REMOVE_PARAMETER);
    editor.settle("a parameter in use is refused", |editor| {
        editor
            .shown(DIAGNOSTICS)
            .contains("still drives the volume of Music")
    });
    assert_eq!(disk(&editor, MIXER_PATH), whole);
    type_into(&mut editor, ENTRY, "0");
    click(&mut editor, REMOVE_BINDING);
    editor.settle("the binding is gone", |editor| {
        !editor.shown(TABLE).contains("drives the volume")
    });
    click(&mut editor, UNDO);
    editor.settle("the binding is back", |editor| {
        editor.shown(TABLE).contains("drives the volume of Music")
    });
    assert_eq!(disk(&editor, MIXER_PATH), whole);
    editor.stop();

    let saved: &'static str = Box::leak(whole.into_boxed_str());
    let mut reopened = bindings_page(saved);
    reopened.settle("the table reads back", |editor| {
        let shown = editor.shown(TABLE);
        shown.contains("Level: continuous from 0 to 1, default 0.5")
            && shown.contains("Level drives the volume of Music: 0=0, 1=0.5 s_curve")
            && shown.contains("Voice feeds Loudness: attack 5 ms")
    });
    assert_eq!(reopened.shown(PROBLEMS), "");
    reopened.stop();
}

#[test]
fn the_page_refuses_a_parameter_that_is_not_global() {
    let _turn = managed_session_turn();
    let mut editor = bindings_page(BARE);
    type_into(&mut editor, NAME, "Level");
    type_into(&mut editor, SCOPE, "instance");
    type_into(&mut editor, MIN, "0");
    type_into(&mut editor, MAX, "1");
    click(&mut editor, SET_PARAMETER);
    editor.settle("the instance scope is refused", |editor| {
        editor
            .shown(DIAGNOSTICS)
            .contains("must read a global parameter")
    });
    type_into(&mut editor, SCOPE, "owner");
    click(&mut editor, SET_PARAMETER);
    editor.settle("the owner scope is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("each owner")
    });
    assert_eq!(disk(&editor, MIXER_PATH), BARE);

    type_into(&mut editor, SCOPE, "global");
    click(&mut editor, SET_PARAMETER);
    editor.settle("the global scope is taken", |editor| {
        editor
            .shown(TABLE)
            .contains("Level: continuous from 0 to 1")
    });
    assert_eq!(editor.shown(DIAGNOSTICS), "");
    let written = disk(&editor, MIXER_PATH);
    assert!(written.contains("flags = \"GLOBAL\""), "{written}");
    editor.stop();
}

#[test]
fn a_file_binding_a_parameter_that_is_not_global_says_so_and_stays() {
    let _turn = managed_session_turn();
    const SCOPED: &str = "type = \"AudioMixerSettings\"\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[bus_bindings.parameters]]\nname = \"Level\"\nflags = \"\"\nkind = { type = \"continuous\", min = 0.0, max = 1.0, default = 0.0 }\n";
    let mut editor = bindings_page(SCOPED);
    editor.settle("the file's problem shows", |editor| {
        editor.shown(TABLE).contains("must read a global parameter")
    });
    type_into(&mut editor, NAME, "Other");
    type_into(&mut editor, MAX, "1");
    click(&mut editor, SET_PARAMETER);
    editor.settle("the edit is refused", |editor| {
        editor
            .shown(DIAGNOSTICS)
            .contains("must read a global parameter")
    });
    assert_eq!(disk(&editor, MIXER_PATH), SCOPED);
    editor.stop();
}

/// An event of the project's whose global `Level` runs to 2.
const EVENT: &str = "type = \"acacia.audio.audioevent\"\nname = \"footstep\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[[parameters]]\nname = \"Level\"\nflags = \"GLOBAL\"\nkind = { type = \"continuous\", min = 0.0, max = 2.0, default = 0.0 }\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";

#[test]
fn a_global_the_project_s_events_declare_differently_is_an_error() {
    let _turn = managed_session_turn();
    let write = |session: &mut acacia_editor::session::EditorSession| {
        let root = std::path::Path::new(session.project_path());
        std::fs::write(root.join(MIXER_PATH), BARE).unwrap();
        std::fs::write(root.join(EVENT_PATH), EVENT).unwrap();
    };
    let mut editor = Documents::package_window(MIXER_WINDOW, write);
    show_panel(&mut editor, TABLE);
    type_into(&mut editor, NAME, "Level");
    type_into(&mut editor, MIN, "0");
    type_into(&mut editor, MAX, "1");
    click(&mut editor, SET_PARAMETER);
    editor.settle("the conflict is refused", |editor| {
        editor
            .shown(DIAGNOSTICS)
            .contains("conflicting global parameter definitions")
    });
    assert!(
        editor.shown(DIAGNOSTICS).contains(EVENT_PATH),
        "{}",
        editor.shown(DIAGNOSTICS)
    );
    assert_eq!(disk(&editor, MIXER_PATH), BARE);

    // The same definition is the same parameter, and the page takes it.
    type_into(&mut editor, MAX, "2");
    type_into(&mut editor, DEFAULT, "0");
    click(&mut editor, SET_PARAMETER);
    editor.settle("the same definition is taken", |editor| {
        editor
            .shown(TABLE)
            .contains("Level: continuous from 0 to 2")
    });
    assert_eq!(editor.shown(DIAGNOSTICS), "");
    editor.stop();
}

/// A game with its events, which hold the table a send replaces.
struct Running {
    audio: RefCell<(AudioState, AudioMixer, AudioEvents)>,
    _app: App,
}

impl MixSource for Running {
    fn update(&self) {}

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        let audio = self.audio.borrow();
        Some(Arc::new(LiveObservation {
            sequence: 0,
            runtime: 0,
            received_at: Instant::now(),
            snapshot: Box::new(AudioInspection::capture(
                &audio.0,
                &audio.1,
                Some(&audio.2),
                None,
            )),
        }))
    }

    fn send(&self, edit: AudioLiveEdit) -> Result<(), String> {
        let mut audio = self.audio.borrow_mut();
        let (audio, mixer, events) = &mut *audio;
        edit.apply(&mut AudioLiveContext {
            audio,
            mixer,
            events: Some(events),
            beat: None,
            input: None,
            processors: None,
            capture: None,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
    }

    fn refusal(&self) -> Option<String> {
        None
    }
}

fn running(text: &str) -> Running {
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(load_mixer(text).unwrap());
    app.add_plugin(AudioPlugin::without_output());
    let state = app.world.remove_resource::<AudioState>().unwrap();
    let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
    let events = app.world.remove_resource::<AudioEvents>().unwrap();
    Running {
        audio: RefCell::new((state, mixer, events)),
        _app: app,
    }
}

#[test]
fn the_game_takes_the_table_and_its_refusal_shows_as_an_error() {
    let _turn = managed_session_turn();
    let mut editor = bindings_page(BARE);
    declare(&mut editor, "Level", "0", "1", "0");
    bind_volume(&mut editor, "Level", "Music");

    let working = disk(&editor, MIXER_PATH);
    editor
        .thread
        .handle()
        .with_services(move |_| set_mix_source(Rc::new(running(&working))))
        .unwrap();
    click(&mut editor, SEND);
    editor.settle("the table goes to the game", |editor| {
        editor.shown(LIVE) == "Sent the table to the game."
    });
    click(&mut editor, CHECK);
    editor.settle("the game reads the table", |editor| {
        editor
            .shown(LIVE)
            .contains("Level drives the volume of Music")
    });
    assert_eq!(editor.shown(DIAGNOSTICS), "");

    // The game has this global's first definition now, and a global has one.
    declare(&mut editor, "Level", "0", "3", "0");
    click(&mut editor, SEND);
    editor.settle("the game's refusal shows", |editor| {
        editor
            .shown(DIAGNOSTICS)
            .contains("conflicting global parameter definitions")
    });
    editor.stop();
}
