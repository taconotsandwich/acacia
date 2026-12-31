//! The hub's live line in the running editor: it follows Play, speaks to the
//! game's remote inspection server over loopback, and never holds up a frame.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acacia_audio::AudioPlugin;
use acacia_inspection::{InspectToken, PlaySessionId, RemoteInspectConfig, RemoteInspectionServer};

use super::audio_documents::{AUDIO_WINDOW, Documents};
use super::transport::inspect_backend;
use super::*;

const LINE: &str = "audio-live-status";
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const NEXT_TOKEN: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

/// The game's audio and remote inspection server, polled from this thread as its frames would.
struct Game {
    app: App,
    server: RemoteInspectionServer,
    project: PathBuf,
    frame_count: u64,
}

impl Game {
    fn start(project: &Path, tok_hex: &str) -> Self {
        let mut app = App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        let token = InspectToken::from_hex(tok_hex).unwrap();
        let server = RemoteInspectionServer::bind_from_world(
            RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token.clone()),
            PlaySessionId::fresh(),
            &app.world,
        )
        .unwrap();
        inspect_backend::register_inspect_target(project, server.endpoint(), token, std::time::Duration::from_secs(1));
        Self {
            app,
            server,
            project: project.to_path_buf(),
            frame_count: 0,
        }
    }

    /// One frame of the game, and how many requests it drained.
    fn frame(&mut self) -> usize {
        self.frame_count += 1;
        self.server.drain(&mut self.app.world, self.frame_count)
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        inspect_backend::clear_inspect_target(&self.project);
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
                .install_play_backend(inspect_backend::InspectingBackend::new(
                    super::transport::Backend::default(),
                ))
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
    editor.settle("the line is shown", |editor| editor.shown(LINE).contains("Not playing"));

    let game = RefCell::new(Game::start(editor.project.path(), TOKEN));
    editor.enter_play();
    // One reading holds both: the line says it is connecting again as soon as
    // the game stops running frames.
    settle_line(&mut editor, &game, "Live: 0 voices");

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
    drop(game);

    // The next Play is a new game on a new port, with a new token.
    let game = RefCell::new(Game::start(editor.project.path(), NEXT_TOKEN));
    editor.enter_play();
    settle_line(&mut editor, &game, "Live:");
    editor.exit_play();
    editor.stop();
}

#[path = "../../../examples/audio_live/main.rs"]
#[allow(dead_code)]
mod workload;

#[test]
fn a_stalled_game_keeps_the_live_line_and_stop_state() {
    let _turn = managed_session_turn();
    crate::initialize_editor_registry();
    workload::check();
}
