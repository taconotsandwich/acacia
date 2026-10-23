//! The game's own loop, driven over real pipes: the loop runs on its own
//! thread, as it does in the child, and the case plays the host.

use std::io::{self, BufRead, BufReader, PipeWriter, Write};
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use acacia_editor_play::backend_contract::{minimal_world, ROOT_NODE_NAME};
use acacia_editor_play::ipc::{self, Request, RequestEnvelope, Response, ResponseEnvelope};
use acacia_editor_play::{
    PlayCursor, PlayCursorLock, PlayError, PlayInput, PlayLog, PlayModeBackend, PlayProgress,
    PlayRunMode, PlayStepResult, PlayTextInput, PlayViewport, PlayWorldQuery,
};
use acacia_node::NodeFile;

use crate::serve;

const PROJECT_ROOT: &str = "/projects/demo";
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// A game that counts its frames and logs each one.
#[derive(Debug, Default)]
struct TickingBackend {
    active: bool,
    frame: u64,
    /// Every `step` the loop or the host asked for, in order.
    steps: Vec<u32>,
    /// The frame whose script panics, ending the session.
    panic_on_frame: Option<u64>,
    frame_rate: Option<u32>,
    /// The camera the game draws with.
    camera: Option<String>,
    /// The cursor the game asks its window for.
    cursor: PlayCursor,
    /// The text input the game asks its window for.
    text_input: PlayTextInput,
}

impl PlayModeBackend for TickingBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        _world: &NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.active = true;
        self.frame = 0;
        Ok(PlayStepResult {
            frame: 0,
            logs: Vec::new(),
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        if !self.active {
            return Err(PlayError::NotActive);
        }
        self.steps.push(frames);
        let mut logs = Vec::new();
        for _ in 0..frames {
            let frame = self.frame + 1;
            if self.panic_on_frame == Some(frame) {
                self.active = false;
                return Err(PlayError::backend(format!(
                    "script panic on frame {frame}: boom"
                )));
            }
            self.frame = frame;
            logs.push(PlayLog::info(format!("frame {frame}")));
        }
        Ok(PlayStepResult {
            frame: self.frame,
            logs,
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Ok(minimal_world())
    }

    fn camera_status(&self) -> Option<String> {
        self.camera.clone()
    }

    fn cursor(&self) -> PlayCursor {
        self.cursor
    }

    fn text_input(&self) -> PlayTextInput {
        self.text_input
    }

    fn target_frame_rate(&self) -> Option<u32> {
        self.frame_rate
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    /// The game takes any input and keeps the cursor it asks for, as a game
    /// that locks its cursor again at once does.
    fn send_input(&mut self, _input: PlayInput) -> Result<(), PlayError> {
        Ok(())
    }
}

/// The service loop on its own thread, with the case holding the host's ends
/// of both pipes.
struct Served {
    input: PipeWriter,
    answers: Receiver<ResponseEnvelope>,
    finished: Receiver<(io::Result<()>, TickingBackend)>,
    next_id: u64,
}

impl Served {
    fn start(mut backend: TickingBackend) -> Self {
        let (input_reader, input) = io::pipe().expect("an input pipe");
        let (output, output_writer) = io::pipe().expect("an output pipe");
        let (done, finished) = mpsc::channel();
        thread::spawn(move || {
            let outcome = serve::run(
                BufReader::new(input_reader),
                output_writer,
                &mut backend,
                None,
            );
            let _ = done.send((outcome, backend));
        });
        let (answered, answers) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else { return };
                let envelope = ipc::decode(&line).expect("every answer must decode");
                if answered.send(envelope).is_err() {
                    return;
                }
            }
        });
        Self {
            input,
            answers,
            finished,
            next_id: 0,
        }
    }

    fn write(&mut self, envelope: &RequestEnvelope) {
        let frame = ipc::encode(envelope).expect("a request must encode");
        self.input
            .write_all(frame.as_bytes())
            .expect("the loop must be reading");
    }

    fn call(&mut self, request: Request) -> Response {
        self.next_id += 1;
        let id = self.next_id;
        self.write(&RequestEnvelope::call(id, request));
        let envelope = self
            .answers
            .recv_timeout(ANSWER_TIMEOUT)
            .expect("the loop must answer every call");
        assert_eq!(envelope.id, Some(id), "answers must come in order");
        envelope.response
    }

    fn enter(&mut self) {
        let response = self.call(Request::Enter {
            world: minimal_world(),
            project_root: PROJECT_ROOT.into(),
        });
        assert!(matches!(response, Response::Step(Ok(_))), "{response:?}");
    }

    /// Leave the session and enter a fresh one.
    fn enter_again(&mut self) {
        assert!(matches!(self.call(Request::Exit), Response::Ack(Ok(()))));
        self.enter();
    }

    /// Send `request` one way, as the editor sends input.
    fn send(&mut self, request: Request) {
        self.write(&RequestEnvelope::oneway(request));
    }

    fn set_run_mode(&mut self, mode: PlayRunMode) {
        let response = self.call(Request::SetRunMode { mode });
        assert!(matches!(response, Response::Ack(Ok(()))), "{response:?}");
    }

    fn poll(&mut self) -> PlayProgress {
        match self.call(Request::Poll { world: None }) {
            Response::Progress(Ok(progress)) => progress,
            other => panic!("expected the progress since the last poll, got {other:?}"),
        }
    }

    /// Poll until `done` holds, and return every progress seen on the way.
    fn poll_until(&mut self, done: impl Fn(&PlayProgress) -> bool) -> Vec<PlayProgress> {
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        let mut seen = Vec::new();
        loop {
            let progress = self.poll();
            let finished = done(&progress);
            seen.push(progress);
            if finished {
                return seen;
            }
            assert!(
                Instant::now() < deadline,
                "the loop never got there: {seen:?}"
            );
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// Wait for the loop to end, and hand back the backend it served.
    fn finish(self) -> TickingBackend {
        let Self {
            input, finished, ..
        } = self;
        drop(input);
        let (outcome, backend) = finished
            .recv_timeout(ANSWER_TIMEOUT)
            .expect("the loop must end");
        outcome.expect("the loop must end without a transport error");
        backend
    }
}

fn messages(progress: &[PlayProgress]) -> Vec<String> {
    progress
        .iter()
        .flat_map(|progress| progress.logs.iter().map(|log| log.message.clone()))
        .collect()
}

#[test]
fn running_play_advances_with_no_step() {
    let mut served = Served::start(TickingBackend {
        frame_rate: Some(100),
        ..TickingBackend::default()
    });
    served.enter();

    let started = Instant::now();
    served.set_run_mode(PlayRunMode::Running);
    let seen = served.poll_until(|progress| progress.frame >= 3);
    let elapsed = started.elapsed();

    assert!(
        elapsed >= Duration::from_millis(20),
        "three frames at 100 Hz take two intervals, took {elapsed:?}"
    );
    assert_eq!(
        messages(&seen)[..3],
        ["frame 1", "frame 2", "frame 3"],
        "every tick's logs arrive once, in order"
    );
    served.set_run_mode(PlayRunMode::Paused);
    let backend = served.finish();
    assert!(
        backend.steps.iter().all(|frames| *frames == 1),
        "the loop ticks one frame at a time: {:?}",
        backend.steps
    );
}

#[test]
fn paused_play_advances_only_on_step() {
    let mut served = Served::start(TickingBackend {
        frame_rate: Some(1000),
        ..TickingBackend::default()
    });
    served.enter();

    thread::sleep(Duration::from_millis(30));
    assert_eq!(served.poll().frame, 0, "a session starts paused");
    match served.call(Request::Step { frames: 2 }) {
        Response::Step(Ok(result)) => assert_eq!(result.frame, 2),
        other => panic!("expected the step result, got {other:?}"),
    }
    assert_eq!(served.poll().frame, 2);

    served.set_run_mode(PlayRunMode::Running);
    match served.call(Request::Step { frames: 1 }) {
        Response::Step(Err(PlayError::Backend(message))) => {
            assert!(message.contains("only while Play is paused"), "{message}");
        }
        other => panic!("a step while running must be refused, got {other:?}"),
    }
    served.set_run_mode(PlayRunMode::Paused);
    let paused_at = served.poll().frame;
    thread::sleep(Duration::from_millis(30));
    assert_eq!(served.poll().frame, paused_at, "a paused game stays put");

    let backend = served.finish();
    assert_eq!(
        backend.steps.first(),
        Some(&2),
        "the host's step came first"
    );
    assert_eq!(backend.frame, paused_at);
}

#[test]
fn a_script_panic_stops_ticking_and_surfaces_through_poll() {
    let mut served = Served::start(TickingBackend {
        frame_rate: Some(1000),
        panic_on_frame: Some(3),
        ..TickingBackend::default()
    });
    served.enter();

    served.set_run_mode(PlayRunMode::Running);
    let seen = served.poll_until(|progress| progress.runtime_error.is_some());

    let last = seen.last().expect("the poll that saw the panic");
    let error = last.runtime_error.as_deref().expect("the panic");
    assert!(error.contains("script panic on frame 3: boom"), "{error}");
    assert_eq!(last.frame, 2, "the panicking frame never completed");
    assert_eq!(messages(&seen), ["frame 1", "frame 2"]);

    thread::sleep(Duration::from_millis(20));
    let after = served.poll();
    assert_eq!(after.runtime_error, None, "a panic is reported once");
    assert_eq!(after.frame, 2);
    assert!(matches!(
        served.call(Request::IsActive),
        Response::Flag(false)
    ));

    let backend = served.finish();
    assert_eq!(backend.steps, [1, 1, 1], "nothing ticks after the panic");
}

#[test]
fn a_poll_carries_the_world_it_asks_for_and_a_changed_camera_once() {
    let mut served = Served::start(TickingBackend {
        camera: Some("Camera2D".to_owned()),
        ..TickingBackend::default()
    });
    served.enter();

    let asked = match served.call(Request::Poll {
        world: Some(PlayWorldQuery::default()),
    }) {
        Response::Progress(Ok(progress)) => progress,
        other => panic!("expected the progress since the last poll, got {other:?}"),
    };
    let diff = match asked.world {
        Some(Ok(diff)) => diff,
        other => panic!("the poll asked for the world, got {other:?}"),
    };
    assert!(diff.reset, "a diff from revision 0 holds the whole world");
    assert_eq!(&*diff.nodes[0].name, ROOT_NODE_NAME);
    assert_eq!(asked.camera_status.as_deref(), Some("Camera2D"));

    let unasked = served.poll();
    assert!(unasked.world.is_none(), "a poll that asks for no world");
    assert_eq!(
        unasked.camera_status, None,
        "an unchanged camera is not reported again"
    );

    served.enter_again();
    assert_eq!(
        served.poll().camera_status.as_deref(),
        Some("Camera2D"),
        "a new session reports its camera"
    );
    served.finish();
}

#[test]
fn a_poll_reports_the_cursor_the_game_asks_for_once_it_changes() {
    let locked = PlayCursor {
        visible: false,
        lock: PlayCursorLock::Locked,
        ..PlayCursor::FREE
    };
    let mut served = Served::start(TickingBackend {
        cursor: locked,
        ..TickingBackend::default()
    });
    served.enter();

    assert_eq!(served.poll().cursor, Some(locked));
    assert_eq!(
        served.poll().cursor,
        None,
        "an unchanged cursor is not reported again"
    );
    served.enter_again();
    assert_eq!(
        served.poll().cursor,
        Some(locked),
        "a new session reports its cursor"
    );
    served.finish();
}

#[test]
fn a_poll_reports_the_text_input_the_game_asks_for_once_it_changes() {
    let typing = PlayTextInput {
        enabled: true,
        candidate_area: Some([0.25, 0.75, 0.0, 0.05]),
    };
    let mut served = Served::start(TickingBackend {
        text_input: typing,
        ..TickingBackend::default()
    });
    served.enter();

    assert_eq!(served.poll().text_input, Some(typing));
    assert_eq!(
        served.poll().text_input,
        None,
        "an unchanged text input is not reported again"
    );
    served.enter_again();
    assert_eq!(
        served.poll().text_input,
        Some(typing),
        "a new session reports its text input"
    );
    served.finish();
}

/// The editor frees the game's cursor itself, so the loop reports the cursor
/// the game asks for after that even when it is the one it held before.
#[test]
fn a_poll_after_the_editor_frees_the_cursor_reports_the_game_holding_it_again() {
    let locked = PlayCursor {
        visible: false,
        lock: PlayCursorLock::Locked,
        ..PlayCursor::FREE
    };
    let mut served = Served::start(TickingBackend {
        cursor: locked,
        ..TickingBackend::default()
    });
    served.enter();
    assert_eq!(served.poll().cursor, Some(locked));

    served.send(Request::Input(PlayInput::FreeCursor));
    let progress = served.poll();
    assert_eq!(progress.cursor, Some(locked));
    assert!(progress.logs.is_empty(), "{:?}", progress.logs);
    served.finish();
}

#[test]
fn shutdown_ends_the_loop_while_running() {
    let mut served = Served::start(TickingBackend {
        frame_rate: Some(1000),
        ..TickingBackend::default()
    });
    served.enter();
    served.set_run_mode(PlayRunMode::Running);
    served.poll_until(|progress| progress.frame >= 1);

    assert!(matches!(
        served.call(Request::Shutdown),
        Response::ShutdownAck
    ));
    let backend = served.finish();
    assert!(backend.frame >= 1);
}
