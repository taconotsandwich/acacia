//! What the keyboard, the pointer and the input method began in one game of
//! Play ends there, and not in the game that gets the focus after it.

use std::path::Path;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use acacia_editor::play::{
    PlayComposition, PlayError, PlayInput, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport,
};
use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;
use acacia_window::WindowTextEvent;

use super::ViewportInput;
use crate::viewport_input::GameKey;

/// What a test sees of one game, and what it wants of it.
#[derive(Clone, Debug, Default)]
struct Stage {
    inputs: Arc<Mutex<Vec<PlayInput>>>,
    /// Whether the game ends in its next step.
    ends: Arc<AtomicBool>,
}

#[derive(Debug, Default)]
struct Game {
    stage: Stage,
    /// The games made beside this one, in the order they were made.
    others: Arc<Mutex<Vec<Stage>>>,
    active: bool,
}

impl PlayModeBackend for Game {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, _start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        self.active = true;
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        if self.stage.ends.load(Ordering::SeqCst) {
            self.active = false;
            return Err(PlayError::backend("the game ended"));
        }
        Ok(PlayStepResult::default())
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::backend("no test reads the world"))
    }

    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        self.stage.inputs.lock().unwrap().push(input);
        Ok(())
    }

    fn new_instance(&self) -> Option<Box<dyn PlayModeBackend + Send>> {
        let game = Self::default();
        self.others.lock().unwrap().push(game.stage.clone());
        Some(Box::new(game))
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

/// The Game View's input with the games "red" and "blue" in Play. Red has the
/// focus.
struct Duel {
    _project: tempfile::TempDir,
    session: EditorSession,
    input: ViewportInput,
    red: Stage,
    blue: Stage,
}

impl Duel {
    fn start() -> Self {
        Self::with_view("window")
    }

    /// The games with the view `view` for blue.
    fn with_view(view: &str) -> Self {
        crate::initialize_editor_registry();
        let project = tempfile::tempdir().unwrap();
        let root = project.path().join("duel");
        EditorSession::create_project(&root, None).unwrap();
        plan(
            &acacia_project::manifest::find_project_manifest(std::path::Path::new(&root)).unwrap(),
            view,
        );
        let (mut session, _) = EditorSession::open_project(&root, None).unwrap();
        let red = Game::default();
        let (stage, others) = (red.stage.clone(), Arc::clone(&red.others));
        session.install_play_backend(red).unwrap();
        session.enter_play_plan(Some("duel")).unwrap();
        session
            .set_play_viewport(PlayViewport {
                focused: true,
                ..session.play_viewport()
            })
            .unwrap();
        let blue = others.lock().unwrap()[0].clone();
        let duel = Self {
            _project: project,
            session,
            input: ViewportInput::default(),
            red: stage,
            blue,
        };
        duel.sent();
        duel
    }

    /// What red and blue were sent since the last time this was read.
    fn sent(&self) -> [Vec<PlayInput>; 2] {
        [&self.red, &self.blue].map(|game| std::mem::take(&mut *game.inputs.lock().unwrap()))
    }

    fn focus(&mut self, game: &str) {
        self.session.focus_play_game(game).unwrap();
    }

    fn down(&mut self, control: &str) {
        self.key(
            control,
            GameKey::Down {
                typed: "",
                repeat: false,
            },
        );
    }

    fn repeat(&mut self, control: &str, typed: &str) {
        self.key(control, GameKey::Down { typed, repeat: true });
    }

    fn up(&mut self, control: &str) {
        self.key(control, GameKey::Up);
    }

    fn key(&mut self, control: &str, key: GameKey<'_>) {
        self.input.forward_game_key(&mut self.session, control, key);
    }

    fn pointer(&mut self, button: Option<(&str, &str)>) {
        self.input.forward_game_pointer(&mut self.session, [2.0, 4.0], button);
    }

    fn text(&mut self, event: WindowTextEvent) {
        self.input.forward_game_text(&mut self.session, event);
    }

    fn wheel(&mut self) {
        self.input.forward_game_wheel(&mut self.session, [0.0, 3.0]);
    }

    fn motion(&mut self) {
        self.input.forward_game_motion(&mut self.session, [5.0, 6.0]);
    }
}

fn plan(manifest: &Path, view: &str) {
    let mut text = std::fs::read_to_string(manifest).unwrap();
    text.push_str(&format!(
        "\n[[plans.duel.instance]]\nname = \"red\"\n\
         \n[[plans.duel.instance]]\nname = \"blue\"\nessential = true\nview = \"{view}\"\n",
    ));
    std::fs::write(manifest, text).unwrap();
}

fn keys(held: &[&str]) -> PlayInput {
    PlayInput::Keys(held.iter().map(|key| (*key).to_owned()).collect())
}

fn pointer(held: &[&str]) -> PlayInput {
    PlayInput::Pointer {
        x: 2.0,
        y: 4.0,
        buttons: held.iter().map(|button| (*button).to_owned()).collect(),
    }
}

fn composed(text: &str) -> (WindowTextEvent, PlayInput) {
    (
        WindowTextEvent::CompositionUpdated {
            text: text.to_owned(),
            selection: None,
        },
        PlayInput::Composition(PlayComposition::Updated {
            text: text.to_owned(),
            selection: None,
        }),
    )
}

const NOTHING: Vec<PlayInput> = Vec::new();

#[test]
fn a_key_held_as_the_focus_moves_is_up_in_the_next_game_until_it_goes_down_there() {
    let mut duel = Duel::start();
    duel.down("KeyW");
    duel.repeat("KeyW", "w");
    let typed = PlayInput::KeyText {
        key: "KeyW".into(),
        text: "w".into(),
    };
    assert_eq!(duel.sent(), [vec![keys(&["KeyW"]), typed], NOTHING]);

    duel.focus("blue");
    assert_eq!(duel.sent(), [vec![keys(&[])], NOTHING], "red lets go of it");
    duel.repeat("KeyW", "w");
    assert_eq!(duel.sent(), [NOTHING, NOTHING], "the key repeats what it began in red");
    duel.down("KeyD");
    assert_eq!(duel.sent(), [NOTHING, vec![keys(&["KeyD"])]]);
    duel.up("KeyW");
    assert_eq!(duel.sent(), [NOTHING, NOTHING], "its release ends nothing in blue");
    duel.down("KeyW");
    duel.up("KeyD");
    assert_eq!(duel.sent(), [NOTHING, vec![keys(&["KeyD", "KeyW"]), keys(&["KeyW"])]]);
}

#[test]
fn a_key_that_goes_down_again_after_the_focus_moved_is_the_next_games() {
    let mut duel = Duel::start();
    duel.down("KeyW");
    duel.focus("blue");
    duel.sent();
    duel.down("KeyW");
    duel.repeat("KeyW", "");
    duel.up("KeyW");
    assert_eq!(
        duel.sent(),
        [NOTHING, vec![keys(&["KeyW"]), keys(&["KeyW"]), keys(&[])]],
        "a release the editor did not see leaves the key usable"
    );
}

#[test]
fn a_button_held_as_the_focus_moves_is_up_in_the_next_game() {
    let mut duel = Duel::start();
    duel.pointer(Some(("left", "down")));
    assert_eq!(duel.sent(), [vec![pointer(&["LeftButton"])], NOTHING]);

    duel.focus("blue");
    assert_eq!(duel.sent(), [vec![pointer(&[])], NOTHING], "red lets go of it");
    duel.pointer(None);
    duel.pointer(Some(("right", "down")));
    duel.pointer(Some(("left", "up")));
    assert_eq!(
        duel.sent(),
        [
            NOTHING,
            vec![pointer(&[]), pointer(&["RightButton"]), pointer(&["RightButton"])]
        ]
    );
}

#[test]
fn text_composed_as_the_focus_moves_ends_in_the_game_it_began_in() {
    let mut duel = Duel::start();
    let (begun, begun_in_game) = composed("に");
    duel.text(WindowTextEvent::CompositionStarted);
    duel.text(begun);
    assert_eq!(
        duel.sent(),
        [
            vec![PlayInput::Composition(PlayComposition::Started), begun_in_game],
            NOTHING
        ]
    );

    duel.focus("blue");
    let ended = || PlayInput::Composition(PlayComposition::Ended);
    assert_eq!(duel.sent(), [vec![ended()], NOTHING]);
    duel.text(composed("にほ").0);
    duel.text(WindowTextEvent::Committed("日本".into()));
    duel.text(WindowTextEvent::CompositionEnded);
    assert_eq!(duel.sent(), [NOTHING, NOTHING], "the rest of it reaches no game");

    let (next, next_in_game) = composed("ご");
    duel.text(next);
    duel.text(WindowTextEvent::Committed("語".into()));
    duel.text(WindowTextEvent::CompositionEnded);
    assert_eq!(
        duel.sent(),
        [NOTHING, vec![next_in_game, PlayInput::Text("語".into()), ended()]]
    );
}

#[test]
fn a_composition_that_starts_after_the_focus_moved_is_the_next_games() {
    let mut duel = Duel::start();
    duel.text(WindowTextEvent::CompositionStarted);
    duel.focus("blue");
    duel.sent();
    duel.text(WindowTextEvent::KeyText("a".into()));
    duel.text(WindowTextEvent::CompositionStarted);
    let (next, next_in_game) = composed("ご");
    duel.text(next);
    assert_eq!(
        duel.sent(),
        [
            NOTHING,
            vec![
                PlayInput::Text("a".into()),
                PlayInput::Composition(PlayComposition::Started),
                next_in_game
            ]
        ],
        "a key's own text is no part of a composition"
    );
}

#[test]
fn input_held_in_a_game_that_ends_does_not_go_on_in_the_game_shown_after_it() {
    let mut duel = Duel::start();
    duel.down("KeyW");
    duel.pointer(Some(("left", "down")));
    duel.red.ends.store(true, Ordering::SeqCst);
    let _ = duel.session.step_play_mode(1);
    assert_eq!(duel.session.focused_play_instance(), Some(1), "blue plays on");
    duel.sent();

    duel.repeat("KeyW", "w");
    duel.down("KeyD");
    duel.pointer(None);
    assert_eq!(duel.sent(), [NOTHING, vec![keys(&["KeyD"]), pointer(&[])]]);
}

#[test]
fn a_game_view_that_gives_up_the_input_ends_what_its_game_holds_once() {
    let mut duel = Duel::start();
    duel.pointer(None);
    duel.down("KeyW");
    duel.text(WindowTextEvent::CompositionStarted);
    duel.sent();
    duel.input.leave_game(&mut duel.session);
    duel.input.leave_game(&mut duel.session);
    assert_eq!(
        duel.sent(),
        [
            vec![PlayInput::Composition(PlayComposition::Ended), keys(&[]), pointer(&[])],
            NOTHING
        ]
    );

    duel.down("KeyW");
    duel.text(WindowTextEvent::CompositionStarted);
    duel.focus("blue");
    duel.sent();
    duel.input.leave_game(&mut duel.session);
    assert_eq!(duel.sent(), [NOTHING, NOTHING], "blue holds nothing of red's");
}

#[test]
fn input_after_play_stopped_reaches_no_game() {
    let mut duel = Duel::start();
    duel.down("KeyW");
    duel.text(WindowTextEvent::CompositionStarted);
    duel.session.exit_play_mode().unwrap();
    duel.sent();
    duel.down("KeyD");
    duel.up("KeyW");
    duel.text(WindowTextEvent::KeyText("a".into()));
    duel.input.leave_game(&mut duel.session);
    assert_eq!(duel.sent(), [NOTHING, NOTHING]);
}

#[test]
fn the_wheel_and_the_raw_motion_reach_the_focused_game() {
    let mut duel = Duel::start();
    let moved = || {
        vec![
            PlayInput::Scroll { x: 0.0, y: 3.0 },
            PlayInput::MouseMotion { x: 5.0, y: 6.0 },
        ]
    };
    duel.wheel();
    duel.motion();
    assert_eq!(duel.sent(), [moved(), NOTHING]);
    duel.focus("blue");
    duel.wheel();
    duel.motion();
    assert_eq!(duel.sent(), [NOTHING, moved()]);
}

#[test]
fn a_key_the_editor_took_reaches_no_game_until_it_goes_down_again() {
    let mut duel = Duel::start();
    duel.key("PageDown", GameKey::Taken);
    duel.focus("blue");
    duel.repeat("PageDown", "");
    duel.up("PageDown");
    assert_eq!(duel.sent(), [NOTHING, NOTHING]);
    duel.down("PageDown");
    assert_eq!(duel.sent(), [NOTHING, vec![keys(&["PageDown"])]]);

    duel.down("KeyW");
    duel.sent();
    duel.key("PageDown", GameKey::Taken);
    assert_eq!(
        duel.sent(),
        [NOTHING, vec![keys(&["KeyW"])]],
        "a game that holds the key lets go of it"
    );
    duel.up("PageDown");
    assert_eq!(duel.sent(), [NOTHING, NOTHING]);
}

#[test]
fn a_headless_game_with_the_focus_hears_nothing_of_the_game_view() {
    let mut duel = Duel::with_view("headless");
    duel.down("KeyW");
    duel.pointer(Some(("left", "down")));
    duel.focus("blue");
    duel.sent();

    duel.down("KeyD");
    duel.up("KeyW");
    duel.pointer(Some(("right", "down")));
    duel.text(WindowTextEvent::KeyText("d".into()));
    duel.text(WindowTextEvent::CompositionStarted);
    duel.text(composed("に").0);
    duel.wheel();
    duel.motion();
    assert_eq!(duel.sent(), [NOTHING, NOTHING]);

    duel.focus("red");
    duel.repeat("KeyD", "d");
    duel.up("KeyD");
    duel.text(composed("にほ").0);
    duel.text(WindowTextEvent::CompositionEnded);
    assert_eq!(duel.sent(), [NOTHING, NOTHING], "what began over blue stays out of red");
    duel.down("KeyD");
    duel.pointer(None);
    assert_eq!(duel.sent(), [vec![keys(&["KeyD"]), pointer(&[])], NOTHING]);
}

#[test]
fn a_game_view_with_a_headless_game_gives_up_nothing() {
    let mut duel = Duel::with_view("headless");
    duel.focus("blue");
    duel.down("KeyW");
    duel.sent();
    duel.input.leave_game(&mut duel.session);
    assert_eq!(duel.sent(), [NOTHING, NOTHING]);
}
