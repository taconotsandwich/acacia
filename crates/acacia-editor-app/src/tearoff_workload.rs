use std::path::Path;

use acacia_app::{App, FrameExecution};
use acacia_editor_host::session_thread::SessionThread;
use acacia_editor_ui::dock::EditorDock;
use acacia_window::{WindowCommands, WindowId, Windows};

use crate::test_driver as driver;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TearoffPhase {
    CreateCanvas,
    AttachScripts,
    Update,
    Render,
}

#[derive(Clone, Copy)]
pub struct FrameObservation {
    pub trial: usize,
    pub tick: usize,
    pub laid_out: bool,
    pub chrome: bool,
    pub presentable: bool,
    pub main_batches: usize,
    pub secondary_batches: usize,
}

pub enum TearoffEvent {
    Trial(usize),
    Begin(TearoffPhase),
    End(TearoffPhase),
    Frame(FrameObservation),
}

#[derive(Debug)]
pub enum TearoffWorkloadError {
    InvalidDestination,
    IO(std::io::Error),
    Shutdown(Box<dyn std::error::Error + Send + Sync>),
}

impl std::fmt::Display for TearoffWorkloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidDestination => f.write_str("tearoff preparation requires a fresh absolute directory"),
            Self::IO(source) => write!(f, "{source}"),
            Self::Shutdown(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for TearoffWorkloadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidDestination => None,
            Self::IO(source) => Some(source),
            Self::Shutdown(source) => Some(source.as_ref()),
        }
    }
}

pub fn prepare_fixture(destination: &Path) -> Result<(), TearoffWorkloadError> {
    if !destination.is_absolute() || destination.exists() {
        return Err(TearoffWorkloadError::InvalidDestination);
    }
    std::fs::create_dir_all(destination).map_err(TearoffWorkloadError::IO)?;
    let bytes = driver::compiled_document_bytes(include_str!("../assets/ui/editor.html"));
    std::fs::write(destination.join("editor.acaciaui"), bytes).map_err(TearoffWorkloadError::IO)
}

pub struct TearoffWorkload {
    app: App,
    thread: Option<SessionThread>,
    finished: bool,
}

impl TearoffWorkload {
    pub fn new(document: &[u8]) -> Self {
        let (_, session) = acacia_editor_host::project_init::empty_editor().unwrap();
        let thread = driver::service_thread(session, acacia_editor::dock::controller::DockState::new());
        let (app, thread, _) = driver::fixture_with_document(
            thread,
            |app| {
                app.add_plugin(acacia_ui::UIPlugin);
            },
            driver::load_compiled_document(document),
        );
        Self {
            app,
            thread: Some(thread),
            finished: false,
        }
    }

    pub fn run(&mut self, mut observed: impl FnMut(TearoffEvent)) {
        for trial in 0..2 {
            observed(TearoffEvent::Trial(trial));
            observed(TearoffEvent::Begin(TearoffPhase::CreateCanvas));
            let (window, canvas) = crate::native_windows::create_canvas_window(&mut self.app.world, "Log")
                .expect("create the secondary canvas");
            observed(TearoffEvent::End(TearoffPhase::CreateCanvas));
            self.configure_secondary(window);
            observed(TearoffEvent::Begin(TearoffPhase::AttachScripts));
            acacia_runtime::NativeScriptHost::attach_authored(&mut self.app).unwrap();
            observed(TearoffEvent::End(TearoffPhase::AttachScripts));
            for tick in 1..=5 {
                observed(TearoffEvent::Begin(TearoffPhase::Update));
                self.app.run_frame(FrameExecution::UpdateOnly);
                observed(TearoffEvent::End(TearoffPhase::Update));
                let presentable = self
                    .app
                    .world
                    .resource::<acacia_window::WindowPreparation>()
                    .is_ready(&self.app.world, window);
                observed(TearoffEvent::Begin(TearoffPhase::Render));
                self.app.run_frame(FrameExecution::RenderOnly);
                observed(TearoffEvent::End(TearoffPhase::Render));
                self.app.world.resource_mut::<WindowCommands>().queue.clear();
                let store = self.app.world.resource::<acacia_ui_mount::UIDocumentStore>();
                let document = store.get(canvas);
                let chrome = document.is_some_and(|document| {
                    document
                        .element_handle(&self.app.world, "dock-redock")
                        .is_some_and(|element| document.semantics().get(element).is_some())
                });
                let laid_out = document
                    .and_then(|document| document.layout_rect(&self.app.world, document.root()))
                    .is_some_and(|rect| rect.width > 0.0 && rect.height > 0.0);
                let entries = &self.app.world.resource::<acacia_ui_paint::UIOverlayDrawList>().entries;
                let batches = |target| {
                    entries
                        .iter()
                        .filter(|entry| entry.target_window == target)
                        .map(|entry| entry.batch_count)
                        .sum()
                };
                observed(TearoffEvent::Frame(FrameObservation {
                    trial,
                    tick,
                    laid_out,
                    chrome,
                    presentable,
                    main_batches: batches(acacia_window::PRIMARY_WINDOW_ID),
                    secondary_batches: batches(window),
                }));
            }
            self.app.world.despawn(canvas);
            self.app.world.resource_mut::<Windows>().remove(window);
        }
    }

    fn configure_secondary(&mut self, window: WindowId) {
        self.app.world.resource_mut::<WindowCommands>().queue.clear();
        let mut frame = self.app.world.resource::<EditorDock>().frames[&0].clone();
        frame.owner = acacia_editor::dock::controller::DockWindow::Floating("log".into());
        frame.leaves.retain(|leaf| leaf.selected_panel == "inspector");
        let leaf = &mut frame.leaves[0];
        (leaf.x, leaf.y, leaf.w, leaf.h) = (0.0, 0.0, 520.0, 620.0);
        leaf.selected_panel = "log".into();
        leaf.tabs = vec![acacia_editor::dock::controller::DockTab {
            panel_id: "log".into(),
            title: "Log".into(),
            short_title: "Log".into(),
            active: true,
        }];
        frame.splitters.clear();
        self.app
            .world
            .resource_mut::<EditorDock>()
            .frames
            .insert(window.0, frame);
    }

    pub fn finish(mut self) -> Result<(), TearoffWorkloadError> {
        self.app
            .shutdown()
            .map_err(|error| TearoffWorkloadError::Shutdown(Box::new(error)))?;
        self.thread
            .take()
            .unwrap()
            .stop()
            .map_err(|error| TearoffWorkloadError::Shutdown(Box::new(error)))?;
        self.finished = true;
        Ok(())
    }
}

impl Drop for TearoffWorkload {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.app.shutdown();
            if let Some(thread) = self.thread.take() {
                let _ = thread.stop();
            }
        }
    }
}
