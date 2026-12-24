//! The game's own loop, driven over real pipes: the loop runs on its own
//! thread, as it does in the child, and the case plays the host.

use std::io::{self, BufRead, BufReader, PipeWriter, Write};
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use acacia_asset::RuntimeRole;
use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_play::ipc::{self, Request, RequestEnvelope, Response, ResponseEnvelope};
use acacia_editor_play::{
    PlayCursor, PlayError, PlayFailedLoad, PlayInput, PlayLaunchValue, PlayLog, PlayModeBackend, PlayProgress,
    PlayRunMode, PlaySessionStart, PlayStepResult, PlayTextInput, PlayViewport, ScriptReloadResult,
};
use acacia_node::NodeFile;
use acacia_script_host::editor::AssetId;

use crate::serve;

const PROJECT_ROOT: &str = "/projects/demo";
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// A game that counts its frames and logs each one.
#[derive(Debug, Default)]
pub(crate) struct TickingBackend {
    pub(crate) active: bool,
    pub(crate) frame: u64,
    /// Every `step` the loop or the host asked for, in order.
    pub(crate) steps: Vec<u32>,
    /// The frame whose script panics, ending the session.
    pub(crate) panic_on_frame: Option<u64>,
    pub(crate) frame_rate: Option<u32>,
    /// The camera the game draws with.
    pub(crate) camera: Option<String>,
    /// The cursor the game asks its window for.
    pub(crate) cursor: PlayCursor,
    /// The text input the game asks its window for.
    pub(crate) text_input: PlayTextInput,
    /// The frame that fails to decode an imported asset.
    pub(crate) fail_to_decode_on_frame: Option<u64>,
    /// Whether the game publishes the number of each frame, the one it enters
    /// with included.
    pub(crate) publishes: bool,
    /// What a reload of the game's scripts did, for a game that can reload.
    pub(crate) reload: Option<ScriptReloadResult>,
}

impl TickingBackend {
    fn published(&self, frame: u64) -> Option<PlayLaunchValue> {
        self.publishes.then(|| published_frame(frame))
    }
}

impl PlayModeBackend for TickingBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, _start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        self.active = true;
        self.frame = 0;
        Ok(PlayStepResult {
            published_values: self.published(0).into_iter().collect(),
            ..PlayStepResult::default()
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        if !self.active {
            return Err(PlayError::NotActive);
        }
        self.steps.push(frames);
        let mut logs = Vec::new();
        let mut failed_loads = Vec::new();
        let mut published_values = Vec::new();
        for _ in 0..frames {
            let frame = self.frame + 1;
            if self.panic_on_frame == Some(frame) {
                self.active = false;
                return Err(PlayError::backend(format!("script panic on frame {frame}: boom")));
            }
            self.frame = frame;
            logs.push(PlayLog::info(format!("frame {frame}")));
            published_values.extend(self.published(frame));
            if self.fail_to_decode_on_frame == Some(frame) {
                failed_loads.push(failed_load(frame));
            }
        }
        Ok(PlayStepResult {
            frame: self.frame,
            logs,
            failed_loads,
            published_values,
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

    fn reload_scripts(&mut self, _project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        self.reload
            .clone()
            .ok_or_else(|| PlayError::backend("the game reloads no scripts"))
    }

    /// The game takes any input and keeps the cursor it asks for, as a game
    /// that locks its cursor again at once does.
    fn send_input(&mut self, _input: PlayInput) -> Result<(), PlayError> {
        Ok(())
    }
}

/// The imported asset a [`TickingBackend`] fails to decode on `frame`.
pub(crate) fn failed_load(frame: u64) -> PlayFailedLoad {
    PlayFailedLoad {
        asset_id: AssetId::from_stable_name("assets/ui/hud.html"),
        object_sha256: "ab".repeat(32),
        message: format!("the document does not decode on frame {frame}"),
    }
}

/// What a [`TickingBackend`] publishes on `frame`.
pub(crate) fn published_frame(frame: u64) -> PlayLaunchValue {
    PlayLaunchValue::new("game.frame", frame.to_string())
}

/// The service loop on its own thread, with the case holding the host's ends
/// of both pipes.
pub(crate) struct Served {
    pub(crate) input: PipeWriter,
    pub(crate) answers: Receiver<ResponseEnvelope>,
    pub(crate) finished: Receiver<(io::Result<()>, TickingBackend)>,
    pub(crate) next_id: u64,
}

impl Served {
    pub(crate) fn start(mut backend: TickingBackend) -> Self {
        let (input_reader, input) = io::pipe().expect("an input pipe");
        let (output, output_writer) = io::pipe().expect("an output pipe");
        let (done, finished) = mpsc::channel();
        thread::spawn(move || {
            let outcome = serve::run(
                BufReader::new(input_reader),
                output_writer,
                &mut backend,
                RuntimeRole::Client,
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

    pub(crate) fn write(&mut self, envelope: &RequestEnvelope) {
        let frame = ipc::encode(envelope).expect("a request must encode");
        self.input
            .write_all(frame.as_bytes())
            .expect("the loop must be reading");
    }

    pub(crate) fn call(&mut self, request: Request) -> Response {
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

    pub(crate) fn enter(&mut self) {
        let response = self.call(Request::Enter {
            world: minimal_world(),
            project_root: PROJECT_ROOT.into(),
            launch_values: Vec::new(),
            unloaded_components: Vec::new(),
        });
        assert!(
            matches!(response, Response::Entered { result: Ok(_), .. }),
            "{response:?}"
        );
    }

    /// Leave the session and enter a fresh one.
    #[cfg(test)]
    pub(crate) fn enter_again(&mut self) {
        assert!(matches!(self.call(Request::Exit), Response::Ack(Ok(()))));
        self.enter();
    }

    /// Send `request` one way, as the editor sends input.
    #[cfg(test)]
    pub(crate) fn send(&mut self, request: Request) {
        self.write(&RequestEnvelope::oneway(request));
    }

    pub(crate) fn set_run_mode(&mut self, mode: PlayRunMode) {
        let response = self.call(Request::SetRunMode { mode });
        assert!(matches!(response, Response::Ack(Ok(()))), "{response:?}");
    }

    pub(crate) fn poll(&mut self) -> PlayProgress {
        match self.call(Request::Poll { world: None }) {
            Response::Progress(Ok(progress)) => progress,
            other => panic!("expected the progress since the last poll, got {other:?}"),
        }
    }

    /// Poll until `done` holds, and return every progress seen on the way.
    pub(crate) fn poll_until(&mut self, done: impl Fn(&PlayProgress) -> bool) -> Vec<PlayProgress> {
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        let mut seen = Vec::new();
        loop {
            let progress = self.poll();
            let finished = done(&progress);
            seen.push(progress);
            if finished {
                return seen;
            }
            assert!(Instant::now() < deadline, "the loop never got there: {seen:?}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// Wait for the loop to end, and hand back the backend it served.
    pub(crate) fn finish(self) -> TickingBackend {
        let Self { input, finished, .. } = self;
        drop(input);
        let (outcome, backend) = finished.recv_timeout(ANSWER_TIMEOUT).expect("the loop must end");
        outcome.expect("the loop must end without a transport error");
        backend
    }
}

pub(crate) fn messages(progress: &[PlayProgress]) -> Vec<String> {
    progress
        .iter()
        .flat_map(|progress| progress.logs.iter().map(|log| log.message.clone()))
        .collect()
}

pub fn run(timed: bool) -> Duration {
    let mut served = Served::start(TickingBackend {
        frame_rate: Some(100),
        ..TickingBackend::default()
    });
    served.enter();

    let started = timed.then(Instant::now);
    served.set_run_mode(PlayRunMode::Running);
    let seen = served.poll_until(|progress| progress.frame >= 3);
    let elapsed = started.map(|start| start.elapsed()).unwrap_or_default();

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

    elapsed
}
