use super::*;
use crate::session_thread::SessionThread;
use crate::test_play_backend::{Backend, session};
use acacia_editor::play::PlayInput;
use acacia_input::injection::{InputQueue, PendingInput};

#[test]
fn editor_labels_reach_play_start_layout_changes_and_restart() {
    let backend = Backend::default();
    let inputs = backend.inputs.clone();
    let thread = SessionThread::spawn(move || session(backend)).unwrap();
    let handle = thread.handle();
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_input::InputPlugin);
    let queue = InputQueue::install(app.world.resource_mut::<InputResource>());
    PendingInput::default().apply_to(&app.world.resource::<InputResource>(), &queue);
    queue.set_key_labels(vec![("KeyW".into(), "Z".into())]);
    app.add_resource(handle.clone());
    install(&mut app);
    app.add_exclusive_system(Phase::Update, |world| {
        world
            .resource::<SessionHandle>()
            .with_session(|session| {
                if session.play_session_state().can_enter() {
                    session.enter_play_mode().unwrap();
                }
            })
            .unwrap();
    });
    let labels = || {
        inputs
            .lock()
            .unwrap()
            .iter()
            .filter_map(|message| {
                if let PlayInput::KeyLabels(labels) = message {
                    Some(labels.clone())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    app.update();
    assert_eq!(labels().len(), 1);
    assert!(labels()[0].contains(&("KeyW".into(), "Z".into())));
    app.update();
    assert_eq!(labels().len(), 1, "unchanged layouts are not resent");
    handle
        .with_session(|session| session.pause_play_mode().unwrap())
        .unwrap();
    queue.set_key_labels(vec![("KeyQ".into(), "A".into())]);
    app.update();
    assert_eq!(labels().len(), 2);
    assert!(labels()[1].contains(&("KeyW".into(), "W".into())));
    assert!(labels()[1].contains(&("KeyQ".into(), "A".into())));
    handle
        .with_session(|session| {
            session.exit_play_mode().unwrap();
            session.enter_play_mode().unwrap();
        })
        .unwrap();
    assert_eq!(
        labels().len(),
        3,
        "a new child receives the unchanged layout"
    );
    assert_eq!(labels()[1], labels()[2]);
    handle
        .with_session(|session| session.reload_active_play_scripts().unwrap())
        .unwrap();
    assert_eq!(
        labels().len(),
        4,
        "script reload resends the current layout"
    );
    assert_eq!(labels()[2], labels()[3]);
    assert!(
        handle
            .with_session(
                |session| session.set_play_key_labels(vec![("UnknownKey".into(), "?".into())])
            )
            .unwrap()
            .is_err()
    );
    assert_eq!(
        labels().len(),
        4,
        "invalid metadata leaves the installed table intact"
    );
    handle
        .with_session(|session| session.exit_play_mode().unwrap())
        .unwrap();
    thread.stop().unwrap();
}

#[test]
fn label_updates_do_not_wait_for_a_busy_editor_session() {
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
