//! The hub's live line in the running editor: it follows Play, speaks to the
//! game's service over a real socket, and never holds up a frame.

use std::cell::RefCell;
use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use acacia_audio_editor::audio::{
    AudioLiveContext, AudioLiveUpdate, AudioLiveUpdateOptions, AudioMixer, AudioPlugin, AudioState,
};
use acacia_audio_editor::live::endpoint_path;

use super::audio_documents::{AUDIO_WINDOW, Documents};
use super::*;

const LINE: &str = "audio-live-status";
const TOKEN: &str = "12345678901234567890123456789012";
const NEXT_TOKEN: &str = "abcdefghijklmnopqrstuvwxyz012345";
fn publish(project: &Path, address: SocketAddr, token: &str) {
    let path = endpoint_path(project);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text = format!(r#"{{"address":"{address}","token":"{token}"}}"#);
    std::fs::write(path, text).unwrap();
}

/// The game's audio and service, polled from this thread as its frames would.
struct Game {
    _app: App,
    state: AudioState,
    mixer: AudioMixer,
    service: AudioLiveUpdate,
}

impl Game {
    fn start(project: &Path, token: &str) -> Self {
        let mut app = App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        let state = app.world.remove_resource::<AudioState>().unwrap();
        let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
        let service = AudioLiveUpdate::bind(AudioLiveUpdateOptions {
            token: token.to_owned(),
            ..AudioLiveUpdateOptions::default()
        })
        .unwrap();
        publish(project, service.status().address, token);
        Self {
            _app: app,
            state,
            mixer,
            service,
        }
    }

    /// One frame of the game, and how many clients it has.
    fn frame(&mut self) -> usize {
        let mut context = AudioLiveContext {
            audio: &mut self.state,
            mixer: &mut self.mixer,
            events: None,
            beat: None,
            input: None,
            processors: None,
            capture: None,
        };
        self.service.poll(&mut context).unwrap().clients
    }
}

fn editor() -> Documents {
    let editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    // After the services start, which install the default backend of their own.
    editor
        .thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            session
                .install_play_backend(super::transport::Backend::default())
                .unwrap();
        })
        .unwrap();
    editor
}

/// Run the editor and the game's frames until the line reads as asked.
fn settle_line(editor: &mut Documents, game: &RefCell<Game>, part: &str) {
    editor.settle(&format!("the line says {part}"), |editor| {
        game.borrow_mut().frame();
        editor.shown(LINE).contains(part)
    });
}

#[test]
fn the_hub_follows_the_game_across_play_and_stop() {
    let _turn = managed_session_turn();
    let mut editor = editor();
    editor.settle("the line is shown", |editor| {
        editor.shown(LINE).contains("Not playing")
    });

    let game = RefCell::new(Game::start(editor.project.path(), TOKEN));
    editor.enter_play();
    settle_line(&mut editor, &game, "Live:");
    assert!(
        editor.shown(LINE).contains("0 voices"),
        "{}",
        editor.shown(LINE)
    );

    // Stop closes the connection with no help from the game's side.
    editor.exit_play();
    editor.settle("the line says the game has stopped", |editor| {
        game.borrow_mut().frame();
        editor.shown(LINE).contains("Not playing")
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    while game.borrow_mut().frame() != 0 {
        assert!(Instant::now() < deadline, "The connection stayed open");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::fs::remove_file(endpoint_path(editor.project.path())).unwrap();
    drop(game);

    // The next Play is a new game on a new port, with a new token.
    let game = RefCell::new(Game::start(editor.project.path(), NEXT_TOKEN));
    editor.enter_play();
    settle_line(&mut editor, &game, "Live:");
    editor.exit_play();
    editor.stop();
}

#[path = "../../../../acacia-editor-app/assets/scripts/rust/examples/audio_live/main.rs"]
#[allow(dead_code)]
mod workload;

#[test]
fn a_stalled_game_keeps_the_live_line_and_stop_state() {
    let _turn = managed_session_turn();
    workload::check();
}
