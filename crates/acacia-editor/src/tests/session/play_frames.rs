//! A play session that draws its own frames presents them into a ring the
//! session makes for the Game View's size and scale, and the ring goes with
//! the session. A ring's file goes as soon as the session maps it, so a crash
//! leaves none behind. With textures the Game View shares, the ring keeps
//! its frames on the GPU, and a session that cannot draw into them is
//! presented through memory instead, which the console says once.

use std::path::Path;
use std::sync::{Arc, Mutex};

use acacia_editor_protocol::EditorHostRequest;
use acacia_node::NodeFile;

use crate::host::EditorHost;
use crate::play::frame_handles::SharedTextureMemory;
use crate::play::frame_ring::{FrameRing, FrameStorage, ring_directory};
use crate::play::{
    FrameDescriptor, PlayError, PlayLog, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport,
    PresentTarget, RenderedFrame, ScriptReloadResult, SharedFrameSlots,
};
use crate::session::FrameSlotExporter;
use acacia_scripting_core::ScriptReloadMode;

use super::EditorSession;

/// Every target a backend was told to present into, oldest first.
type Targets = Arc<Mutex<Vec<PresentTarget>>>;

/// Every size a backend was asked to render a frame at, oldest first.
type Rendered = Arc<Mutex<Vec<(u32, u32)>>>;

/// The generation of every ring whose slot textures a backend took, oldest
/// first.
type Shared = Arc<Mutex<Vec<u64>>>;

/// Every size an exporter made slot textures at, oldest first.
type Exports = Arc<Mutex<Vec<(u32, u32)>>>;

/// A backend that draws its own frames, as the play child does: every step
/// presents a frame into the ring it was last told to present into.
#[derive(Debug, Default)]
struct PresentingBackend {
    world: Option<NodeFile>,
    ring: Option<FrameRing>,
    targets: Targets,
    rendered: Rendered,
    fail_enter: bool,
    scripts: bool,
    shared: Shared,
    /// Refuse the slot textures the editor shares, as a session that cannot
    /// map them does.
    refuse_slots: bool,
    /// Fail entering a ring on the GPU as unable to draw into its textures,
    /// as a session on another adapter does.
    refuse_gpu_enter: bool,
    /// What the process of the last enter wrote to its stderr.
    stderr: Vec<PlayLog>,
}

impl PlayModeBackend for PresentingBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        let ring = FrameRing::open(&present.ring_path, present.descriptor)
            .map_err(|error| PlayError::backend(error.to_string()))?;
        let shared = self.shared.lock().unwrap().contains(&present.descriptor.generation());
        if ring.storage() == FrameStorage::Gpu && !shared {
            return Err(PlayError::backend(
                "told to present on the GPU before the ring's textures were shared",
            ));
        }
        self.ring = Some(ring);
        self.targets.lock().unwrap().push(present);
        Ok(())
    }

    fn share_frame_slots(&mut self, slots: SharedFrameSlots) -> Result<(), PlayError> {
        if self.refuse_slots {
            return Err(PlayError::FramesNotShared(
                "the session cannot map the textures".to_owned(),
            ));
        }
        self.shared.lock().unwrap().push(slots.descriptor.generation());
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart { world, .. } = start;
        self.stderr.clear();
        let storage = self.ring.as_ref().map(FrameRing::storage);
        if storage.is_none() {
            return Err(PlayError::backend("entered without a ring to present into"));
        }
        if self.refuse_gpu_enter && storage == Some(FrameStorage::Gpu) {
            self.ring = None;
            self.stderr.push(PlayLog::info("no such adapter"));
            return Err(PlayError::FramesNotShared(
                "the textures are on another adapter".to_owned(),
            ));
        }
        if self.fail_enter {
            self.ring = None;
            return Err(PlayError::backend("entry callback failed"));
        }
        self.world = Some(world.clone());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        if let Some(slot) = self.ring.as_ref().and_then(FrameRing::begin_write) {
            slot.commit();
        }
        Ok(PlayStepResult {
            frame: u64::from(frames),
            ..PlayStepResult::default()
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.world = None;
        self.ring = None;
        Ok(())
    }

    fn take_stderr_logs(&mut self) -> Vec<PlayLog> {
        std::mem::take(&mut self.stderr)
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.world.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        self.scripts
    }

    /// A reload restarts the session, as the play child does for Rust
    /// scripts, and the new session maps the ring it was last told about by
    /// its path.
    fn reload_scripts(&mut self, _root: &Path) -> Result<ScriptReloadResult, PlayError> {
        let present = self
            .targets
            .lock()
            .unwrap()
            .last()
            .cloned()
            .ok_or_else(|| PlayError::backend("reloaded without a ring to present into"))?;
        let ring = FrameRing::open(&present.ring_path, present.descriptor)
            .map_err(|error| PlayError::backend(format!("the restarted session cannot map its ring: {error}")))?;
        self.ring = Some(ring);
        Ok(ScriptReloadResult {
            mode: ScriptReloadMode::Full,
            message: "Restarted Play".to_owned(),
        })
    }

    fn render_frame(
        &mut self,
        _world: &NodeFile,
        _root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        self.rendered.lock().unwrap().push((width, height));
        Ok(RenderedFrame {
            path: output.to_path_buf(),
            width,
            height,
            non_blank: false,
            mean_luma: 0.0,
            failed_loads: Vec::new(),
        })
    }
}

/// Makes slot textures as the Game View does, or fails to as a device that
/// cannot export memory does.
#[derive(Debug, Default)]
struct Exporter {
    exports: Exports,
    fail: bool,
}

impl FrameSlotExporter for Exporter {
    fn export(
        &self,
        descriptor: FrameDescriptor,
    ) -> Result<Vec<SharedTextureMemory>, crate::session::FrameSlotExportError> {
        let (width, height) = (descriptor.width(), descriptor.height());
        self.exports.lock().unwrap().push((width, height));
        if self.fail {
            return Err(crate::session::FrameSlotExportError::DeviceCannotExport);
        }
        Ok(Vec::new())
    }
}

fn presenting_session(backend: PresentingBackend) -> (tempfile::TempDir, EditorSession) {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = EditorSession::create_project(temp.path().join("play-project"), None).unwrap();
    session.install_play_backend(backend).unwrap();
    (temp, session)
}

fn viewport(width: u32, height: u32, scale_factor: f64) -> PlayViewport {
    PlayViewport {
        width,
        height,
        scale_factor,
        focused: true,
    }
}

/// The generation of the ring the Game View shows.
fn shown(session: &EditorSession) -> Option<u64> {
    session.play_frames().map(FrameRing::generation)
}

/// Where the ring the Game View shows keeps its frames.
fn storage(session: &EditorSession) -> Option<FrameStorage> {
    session.play_frames().map(FrameRing::storage)
}

/// How often the console said frames go through memory.
fn memory_reports(session: &EditorSession) -> usize {
    session
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.message.contains("through memory"))
        .count()
}

fn target(targets: &Targets, index: usize) -> PresentTarget {
    let targets = targets.lock().unwrap();
    targets
        .get(index)
        .cloned()
        .unwrap_or_else(|| panic!("the session named {} rings, not {}", targets.len(), index + 1))
}

#[test]
fn play_presents_into_a_ring_the_size_and_scale_of_the_game_view() {
    let targets = Targets::default();
    let (_temp, mut session) = presenting_session(PresentingBackend {
        targets: Arc::clone(&targets),
        ..PresentingBackend::default()
    });
    session.set_play_viewport(viewport(64, 32, 2.0)).unwrap();
    session.enter_play_mode().unwrap();

    let entered = target(&targets, 0);
    assert_eq!(
        (entered.descriptor.width(), entered.descriptor.height(), entered.scale),
        (64, 32, 2.0)
    );
    assert_eq!(entered.ring_path.parent(), Some(ring_directory().unwrap().as_path()));
    assert!(
        !entered.ring_path.exists(),
        "the ring's file outlived the session mapping it"
    );
    assert_eq!(shown(&session), Some(entered.descriptor.generation()));
    session.set_play_viewport(viewport(64, 32, 2.0)).unwrap();
    assert_eq!(
        targets.lock().unwrap().len(),
        1,
        "a Game View that kept its size and scale keeps its ring"
    );

    session.exit_play_mode().unwrap();
    assert_eq!(shown(&session), None, "the ring stayed behind the session");
}

#[test]
fn a_resized_game_view_shows_the_ring_before_until_play_presents_at_the_new_size() {
    let targets = Targets::default();
    let (_temp, mut session) = presenting_session(PresentingBackend {
        targets: Arc::clone(&targets),
        ..PresentingBackend::default()
    });
    session.set_play_viewport(viewport(64, 32, 1.0)).unwrap();
    session.enter_play_mode().unwrap();
    session.step_play_mode(1).unwrap();

    session.set_play_viewport(viewport(96, 48, 1.0)).unwrap();
    let (first, resized) = (target(&targets, 0), target(&targets, 1));
    assert_eq!((resized.descriptor.width(), resized.descriptor.height()), (96, 48));
    assert!(resized.descriptor.generation() > first.descriptor.generation());
    assert!(
        !resized.ring_path.exists(),
        "the new ring's file outlived the session mapping it"
    );
    assert_eq!(
        shown(&session),
        Some(first.descriptor.generation()),
        "the frame shown so far went before one at the new size came"
    );
    session.step_play_mode(1).unwrap();
    assert_eq!(
        shown(&session),
        Some(resized.descriptor.generation()),
        "the old ring stayed once the new one held a frame"
    );

    session.set_play_viewport(viewport(96, 48, 2.0)).unwrap();
    let rescaled = target(&targets, 2);
    assert_eq!(rescaled.scale, 2.0, "a new scale names a new ring");
    assert!(!rescaled.ring_path.exists());
    session.exit_play_mode().unwrap();
    assert_eq!(shown(&session), None);
}

#[test]
fn a_reload_that_restarts_the_session_gets_a_ring_it_can_map() {
    let targets = Targets::default();
    let (_temp, mut session) = presenting_session(PresentingBackend {
        targets: Arc::clone(&targets),
        scripts: true,
        ..PresentingBackend::default()
    });
    session.set_play_viewport(viewport(64, 32, 1.0)).unwrap();
    session.enter_play_mode().unwrap();
    session.step_play_mode(1).unwrap();

    session
        .reload_active_play_scripts()
        .expect("the restarted session maps a ring");

    let (entered, reloaded) = (target(&targets, 0), target(&targets, 1));
    assert!(reloaded.descriptor.generation() > entered.descriptor.generation());
    assert_eq!(
        (reloaded.descriptor.width(), reloaded.descriptor.height()),
        (entered.descriptor.width(), entered.descriptor.height())
    );
    assert!(
        !reloaded.ring_path.exists(),
        "the ring's file outlived the restarted session mapping it"
    );
    session.step_play_mode(1).unwrap();
    assert_eq!(shown(&session), Some(reloaded.descriptor.generation()));
}

#[test]
fn a_failed_enter_leaves_no_ring_behind() {
    let targets = Targets::default();
    let (_temp, mut session) = presenting_session(PresentingBackend {
        targets: Arc::clone(&targets),
        fail_enter: true,
        ..PresentingBackend::default()
    });
    assert!(session.enter_play_mode().is_err());
    let named = target(&targets, 0);
    assert!(!named.ring_path.exists());
}

#[test]
fn a_frame_rendered_in_play_is_drawn_at_the_size_play_presents_at() {
    let rendered = Rendered::default();
    let (temp, mut session) = presenting_session(PresentingBackend {
        rendered: Arc::clone(&rendered),
        ..PresentingBackend::default()
    });
    let output = temp.path().join("frame.png");
    let render = |session: &mut EditorSession| {
        let response = EditorHost::new().dispatch(
            session,
            EditorHostRequest::new("Acacia.Editor.Session.Application.RenderFrame")
                .with_argument("path", output.to_str().unwrap().into()),
        );
        assert!(response.error.is_none(), "{:?}", response.error);
    };
    session.set_play_viewport(viewport(64, 32, 1.0)).unwrap();
    session.enter_play_mode().unwrap();
    render(&mut session);
    session.set_play_viewport(viewport(96, 48, 2.0)).unwrap();
    render(&mut session);
    session.exit_play_mode().unwrap();
    render(&mut session);

    assert_eq!(
        *rendered.lock().unwrap(),
        [(64, 32), (96, 48), (640, 360)],
        "in Play the frame is drawn at the Game View's size, and outside it at the default"
    );
}

#[test]
fn with_textures_to_share_play_presents_into_them_on_the_gpu() {
    let (targets, shared, exports) = (Targets::default(), Shared::default(), Exports::default());
    let (_temp, mut session) = presenting_session(PresentingBackend {
        targets: Arc::clone(&targets),
        shared: Arc::clone(&shared),
        ..PresentingBackend::default()
    });
    session.set_play_frame_exporter(Arc::new(Exporter {
        exports: Arc::clone(&exports),
        fail: false,
    }));
    session.set_play_viewport(viewport(64, 32, 1.0)).unwrap();
    session.enter_play_mode().unwrap();
    session.step_play_mode(1).unwrap();

    let first = target(&targets, 0).descriptor.generation();
    assert_eq!(storage(&session), Some(FrameStorage::Gpu));
    assert_eq!(shown(&session), Some(first));
    session.set_play_viewport(viewport(96, 48, 1.0)).unwrap();
    assert_eq!(
        shown(&session),
        Some(first),
        "the ring shown so far went before the session presented into the new one"
    );
    session.step_play_mode(1).unwrap();
    assert_eq!(storage(&session), Some(FrameStorage::Gpu));
    assert_eq!(shown(&session), Some(target(&targets, 1).descriptor.generation()));
    assert_eq!(*exports.lock().unwrap(), [(64, 32), (96, 48)]);
    assert_eq!(
        *shared.lock().unwrap(),
        [
            target(&targets, 0).descriptor.generation(),
            target(&targets, 1).descriptor.generation()
        ],
        "every ring's textures were shared with the session presenting into it"
    );
    assert_eq!(memory_reports(&session), 0);

    session.exit_play_mode().unwrap();
    assert!(session.play_frames().is_none(), "the ring stayed behind the session");
}

#[test]
fn textures_that_cannot_be_made_leave_play_in_memory_and_the_console_says_so_once() {
    let exports = Exports::default();
    let (_temp, mut session) = presenting_session(PresentingBackend::default());
    session.set_console_clear_on_play(false);
    session.set_play_frame_exporter(Arc::new(Exporter {
        exports: Arc::clone(&exports),
        fail: true,
    }));
    session.set_play_viewport(viewport(64, 32, 1.0)).unwrap();
    session.enter_play_mode().unwrap();

    assert_eq!(storage(&session), Some(FrameStorage::Memory));
    assert_eq!(memory_reports(&session), 1);

    session.exit_play_mode().unwrap();
    session.enter_play_mode().unwrap();
    session.set_play_viewport(viewport(96, 48, 1.0)).unwrap();
    session.step_play_mode(1).unwrap();
    assert_eq!(storage(&session), Some(FrameStorage::Memory));
    assert_eq!(
        *exports.lock().unwrap(),
        [(64, 32)],
        "the editor made textures again after they failed once"
    );
    assert_eq!(memory_reports(&session), 1, "the console said it twice");
}

#[test]
fn a_session_that_cannot_draw_into_the_textures_enters_through_memory() {
    let (targets, shared) = (Targets::default(), Shared::default());
    let (_temp, mut session) = presenting_session(PresentingBackend {
        targets: Arc::clone(&targets),
        shared: Arc::clone(&shared),
        refuse_gpu_enter: true,
        ..PresentingBackend::default()
    });
    session.set_play_frame_exporter(Arc::new(Exporter::default()));
    session.set_play_viewport(viewport(64, 32, 1.0)).unwrap();
    session.enter_play_mode().unwrap();
    session.step_play_mode(1).unwrap();

    let (on_gpu, in_memory) = (target(&targets, 0), target(&targets, 1));
    assert_eq!(*shared.lock().unwrap(), [on_gpu.descriptor.generation()]);
    assert!(
        !on_gpu.ring_path.exists(),
        "the ring the session refused left its file behind"
    );
    assert_eq!(storage(&session), Some(FrameStorage::Memory));
    assert_eq!(shown(&session), Some(in_memory.descriptor.generation()));
    assert_eq!(memory_reports(&session), 1);
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message == "no such adapter"),
        "the console did not say why the session refused"
    );
}

#[test]
fn a_session_that_refuses_the_textures_is_told_to_present_through_memory() {
    let (targets, shared) = (Targets::default(), Shared::default());
    let (_temp, mut session) = presenting_session(PresentingBackend {
        targets: Arc::clone(&targets),
        shared: Arc::clone(&shared),
        refuse_slots: true,
        ..PresentingBackend::default()
    });
    session.set_play_frame_exporter(Arc::new(Exporter::default()));
    session.set_play_viewport(viewport(64, 32, 1.0)).unwrap();
    session.enter_play_mode().unwrap();

    assert_eq!(
        targets.lock().unwrap().len(),
        1,
        "the session was told to present into a ring whose textures it refused"
    );
    assert!(shared.lock().unwrap().is_empty());
    assert_eq!(storage(&session), Some(FrameStorage::Memory));
    assert_eq!(memory_reports(&session), 1);
}
