//! The console page on a game it only sees through its source: a gesture plays
//! and writes nothing, Cancel puts back what played, Apply is one undo step, and
//! a page off show reads nothing.

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_audio::{Audio, AudioInspection, AudioLiveEdit, AudioMixer, AudioPlugin, engine::AudioState};
use acacia_audio_mixer_editor::mixer::{LiveMixError, MixSource, set_mix_source};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::live::LiveObservation;
use acacia_editor::dock::model::DockNode;
use acacia_ui_mount::UIDocumentStore;
use acacia_ui_mount::systems::{controls, coordinates};

use super::{MIXER_PATH, MIXER_WINDOW, UNDO, drag, mixer_editor};
use crate::audio_documents::Documents;
use crate::managed_session_turn;

const METERS: &str = "mixer-console-meters";
const STATUS: &str = "mixer-console-status";
const BUS: &str = "mixer-console-bus";
const FADER: &str = "mixer-console-bus-fader";
const APPLY: &str = "mixer-console-apply";
const CANCEL: &str = "mixer-console-cancel";
const BUSES_PAGE: &str = "mixer-buses";

/// A game the mixer `text` declares, as a console sees it.
struct Game {
    mix: AudioInspection,
    sent: Mutex<Vec<AudioLiveEdit>>,
    updates: AtomicU64,
}

impl Game {
    fn of(text: &str) -> Arc<Self> {
        let config = load_mixer(text).unwrap();
        let mut app = acacia_app::App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_resource(config);
        app.add_plugin(AudioPlugin::without_output());
        let mix = {
            let state_audio = app.world.resource::<Audio>();
            let state = AudioState::of(&state_audio);
            let mixer = app.world.resource::<AudioMixer>();
            AudioInspection::capture(state, &mixer, None, None)
        };
        Arc::new(Self {
            mix,
            sent: Mutex::default(),
            updates: AtomicU64::new(0),
        })
    }

    fn last_volume(&self) -> Option<f32> {
        match self.sent.lock().unwrap().last() {
            Some(AudioLiveEdit::BusVolume { volume, .. }) => Some(*volume),
            _ => None,
        }
    }

    fn updates(&self) -> u64 {
        self.updates.load(Ordering::Relaxed)
    }
}

struct Source(Arc<Game>);

impl MixSource for Source {
    fn update(&self) {
        self.0.updates.fetch_add(1, Ordering::Relaxed);
    }

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        Some(Arc::new(LiveObservation {
            sequence: 0,
            runtime: 0,
            received_at: Instant::now(),
            snapshot: Box::new(self.0.mix.clone()),
        }))
    }

    fn send(&self, edit: AudioLiveEdit) -> Result<(), LiveMixError> {
        self.0.sent.lock().unwrap().push(edit);
        Ok(())
    }

    fn refusal(&self) -> Option<String> {
        None
    }
}

/// The console on `game`.
fn console_on(game: &Arc<Game>, editor: &mut Documents) {
    let source = game.clone();
    editor
        .thread
        .handle()
        .with_services(move |_| set_mix_source(Rc::new(Source(source))))
        .unwrap();
    editor.open_panel(METERS);
    editor.settle("the meters read the game", |editor| {
        editor.shown(METERS).contains("Music: peak")
    });
}

/// Show the tab beside the window, which keeps its instance and takes it out of
/// view. The viewport may sit in another leaf, where selecting it hides nothing.
pub(super) fn hide_window(editor: &mut Documents) {
    editor
        .thread
        .handle()
        .with_services(|services| {
            {
                let mut dock = services.dock().borrow_mut();
                let (path, _) = dock.tree().find_panel(MIXER_WINDOW).unwrap();
                let DockNode::Leaf { tabs, .. } = dock.tree().node_at(&path).unwrap() else {
                    panic!("the window sits in a leaf");
                };
                let beside = tabs
                    .iter()
                    .find(|tab| tab.as_str() != MIXER_WINDOW)
                    .unwrap_or_else(|| panic!("nothing beside the window: {tabs:?}"))
                    .clone();
                assert!(dock.select_panel(&beside));
            }
            services.sync_extension_windows();
        })
        .unwrap();
}

/// Let the window's updates run for a while.
pub(super) fn run_frames(editor: &mut Documents) {
    let start = Instant::now();
    editor.settle("frames pass", |_| start.elapsed() > Duration::from_millis(400));
}

fn bus_volume_at(editor: &Documents, fraction: f32) -> f32 {
    let canvas = editor.canvas(FADER).expect("the bus fader is mounted");
    let store = editor.app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    let fader = document.element_handle(&editor.app.world, FADER).unwrap();
    let index = document.resolve(&editor.app.world, fader).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&editor.app.world);
    let view = views.tree(document);
    let layout = controls::absolute_layout_rect(&editor.app.world, document, index).unwrap();
    let node = view.taffy_node(index).unwrap();
    // The console fader's unstyled track fills its content box.
    let track = coordinates::content_rect(&document.layout_tree, node, layout);
    let thumb = controls::slider_thumb_rect(&editor.app.world, document, index).unwrap();
    let pointer_x = layout.x() + layout.width() * fraction;
    let start = track.x() + thumb.width() * 0.5;
    let travel = track.width() - thumb.width();
    assert!(travel > 0.0);
    let position = ((pointer_x - start) / travel).clamp(0.0, 1.0);
    let bound = |name| view.value(index, name).unwrap().parse::<f32>().unwrap();
    let min = bound("min");
    min + (bound("max") - min) * position
}

#[test]
fn a_gesture_plays_cancel_puts_back_and_apply_is_one_undo_step() {
    let _turn = managed_session_turn();
    let mut editor = mixer_editor();
    let working = editor.disk(MIXER_PATH);
    let game = Game::of(&working);
    console_on(&game, &mut editor);
    editor.type_into(BUS, "Music");

    drag(&mut editor, FADER, 0.25);
    drag(&mut editor, FADER, 0.5);
    editor.settle("the gesture shows", |editor| editor.shown(STATUS).contains("Music at"));
    assert_eq!(game.sent.lock().unwrap().len(), 2);
    assert_ne!(game.last_volume(), Some(1.0));
    assert_eq!(editor.disk(MIXER_PATH), working, "a gesture writes nothing");

    editor.click(CANCEL);
    editor.settle("the gesture closes", |editor| editor.shown(STATUS).is_empty());
    assert_eq!(game.last_volume(), Some(1.0), "what played goes back");
    assert_eq!(editor.disk(MIXER_PATH), working, "a cancel writes nothing");

    drag(&mut editor, FADER, 0.25);
    let apply_at = 0.75;
    let expected_db = bus_volume_at(&editor, apply_at);
    drag(&mut editor, FADER, apply_at);
    editor.click(APPLY);
    editor.settle("the gesture is written", |editor| {
        editor.disk(MIXER_PATH).contains("volume_db") && editor.disk(MIXER_PATH) != working
    });
    let written = load_mixer(&editor.disk(MIXER_PATH)).unwrap();
    let music = written.buses.iter().find(|bus| bus.name == "Music").unwrap();
    assert!(
        (music.volume_db - expected_db).abs() < 2.0,
        "expected {expected_db} dB, wrote {} dB",
        music.volume_db
    );

    editor.click(UNDO);
    editor.settle("one undo takes the whole gesture back", |editor| {
        editor.disk(MIXER_PATH) == working
    });
    editor.stop();
}

#[test]
fn a_page_off_show_reads_nothing_and_a_gesture_does_not_outlast_it() {
    let _turn = managed_session_turn();
    let mut editor = mixer_editor();
    let working = editor.disk(MIXER_PATH);
    let game = Game::of(&working);
    console_on(&game, &mut editor);
    editor.type_into(BUS, "Music");
    let before = game.updates();
    editor.settle("the page on show keeps reading", |_| game.updates() > before);

    drag(&mut editor, FADER, 0.25);
    assert_ne!(game.last_volume(), Some(1.0));
    editor.open_panel(BUSES_PAGE);
    assert_eq!(game.last_volume(), Some(1.0), "the gesture goes with its page");
    run_frames(&mut editor);
    let resting = game.updates();
    run_frames(&mut editor);
    assert_eq!(game.updates(), resting, "another page shows: nothing reads");

    editor.open_panel(METERS);
    editor.settle("the page reads again", |_| game.updates() > resting);

    drag(&mut editor, FADER, 0.25);
    assert_ne!(game.last_volume(), Some(1.0));
    hide_window(&mut editor);
    editor.settle("the gesture goes with the view", |_| game.last_volume() == Some(1.0));
    run_frames(&mut editor);
    let resting = game.updates();
    run_frames(&mut editor);
    assert_eq!(game.updates(), resting, "out of view: nothing reads");
    assert_eq!(editor.disk(MIXER_PATH), working);
    editor.stop();
}
