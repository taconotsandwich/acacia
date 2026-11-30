//! Key labels reach the play session in order with its other commands.

use super::*;
use acacia_editor::play::PlayInput;
use acacia_editor::test_play_backend::{Backend, session};

#[test]
fn label_updates_do_not_wait_for_a_busy_editor_session() {
    crate::initialize_editor_registry();
    let thread = SessionThread::spawn(|| session(Backend::default())).unwrap();
    let handle = thread.handle();
    let busy = handle.clone();
    let (entered, started) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let job = std::thread::spawn(move || {
        busy.with_session(move |_| {
            entered.send(()).unwrap();
            wait.recv().unwrap();
        })
    });
    started.recv().unwrap();
    assert!(handle.set_play_key_labels(vec![("KeyW".into(), "Z".into())]));
    release.send(()).unwrap();
    job.join().unwrap().unwrap();
    handle
        .with_session(|session| {
            session.enter_play_mode().unwrap();
            session.exit_play_mode().unwrap();
        })
        .unwrap();
    thread.stop().unwrap();
}

#[derive(Debug, Default)]
struct ReloadBackend {
    backend: Backend,
    trace: std::sync::Arc<std::sync::Mutex<Vec<&'static str>>>,
}

impl acacia_editor::play::PlayModeBackend for ReloadBackend {
    fn set_viewport(
        &mut self,
        viewport: acacia_editor::play::PlayViewport,
    ) -> Result<(), acacia_editor::play::PlayError> {
        self.backend.set_viewport(viewport)
    }
    fn enter(
        &mut self,
        world: &acacia_node::NodeFile,
        root: &std::path::Path,
    ) -> Result<acacia_editor::play::PlayStepResult, acacia_editor::play::PlayError> {
        self.backend.enter(world, root)
    }
    fn step(
        &mut self,
        frames: u32,
    ) -> Result<acacia_editor::play::PlayStepResult, acacia_editor::play::PlayError> {
        self.backend.step(frames)
    }
    fn exit(&mut self) -> Result<(), acacia_editor::play::PlayError> {
        self.backend.exit()
    }
    fn snapshot(&self) -> Result<acacia_node::NodeFile, acacia_editor::play::PlayError> {
        self.backend.snapshot()
    }
    fn is_active(&self) -> bool {
        self.backend.is_active()
    }
    fn scripts_loaded(&self) -> bool {
        self.backend.scripts_loaded()
    }
    fn send_input(&mut self, input: PlayInput) -> Result<(), acacia_editor::play::PlayError> {
        if matches!(input, PlayInput::KeyLabels(_)) {
            self.trace.lock().unwrap().push("labels");
        }
        self.backend.send_input(input)
    }
    fn set_run_mode(
        &mut self,
        mode: acacia_editor::play::PlayRunMode,
    ) -> Result<(), acacia_editor::play::PlayError> {
        self.trace.lock().unwrap().push(match mode {
            acacia_editor::play::PlayRunMode::Running => "running",
            acacia_editor::play::PlayRunMode::Paused => "paused",
        });
        Ok(())
    }
    fn reload_scripts(
        &mut self,
        root: &std::path::Path,
    ) -> Result<acacia_editor::play::ScriptReloadResult, acacia_editor::play::PlayError> {
        self.trace.lock().unwrap().push("reload");
        self.backend.reload_scripts(root)
    }
}

#[test]
fn reload_resends_labels_before_the_child_can_run() {
    crate::initialize_editor_registry();
    let backend = ReloadBackend::default();
    let trace = backend.trace.clone();
    let mut session = session(backend);
    session
        .set_play_key_labels(vec![("KeyW".into(), "Z".into())])
        .unwrap();
    session.enter_play_mode().unwrap();
    assert_eq!(*trace.lock().unwrap(), ["labels", "paused"]);
    session.pause_play_mode().unwrap();
    session.resume_play_mode().unwrap();
    trace.lock().unwrap().clear();
    session.reload_active_play_scripts().unwrap();
    assert_eq!(
        *trace.lock().unwrap(),
        ["paused", "reload", "labels", "running"]
    );
    session.pause_play_mode().unwrap();
    trace.lock().unwrap().clear();
    session.reload_active_play_scripts().unwrap();
    assert_eq!(*trace.lock().unwrap(), ["reload", "labels"]);
    session.exit_play_mode().unwrap();
}
