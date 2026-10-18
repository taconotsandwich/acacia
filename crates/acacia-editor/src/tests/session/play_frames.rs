//! A play session that draws its own frames presents them into a ring the
//! session makes for the Game View's size and scale, and the ring goes with
//! the session. A ring's file goes as soon as the session maps it, so a crash
//! leaves none behind.

use std::path::Path;
use std::sync::{Arc, Mutex};

use acacia_editor_protocol::EditorHostRequest;
use acacia_node::NodeFile;

use crate::host::EditorHost;
use crate::play::frame_ring::{ring_directory, FrameRing};
use crate::play::{
    PlayError, PlayModeBackend, PlayStepResult, PlayViewport, PresentTarget, RenderedFrame,
    ScriptReloadMode, ScriptReloadResult,
};

use super::EditorSession;

/// Every target a backend was told to present into, oldest first.
type Targets = Arc<Mutex<Vec<PresentTarget>>>;

/// Every size a backend was asked to render a frame at, oldest first.
type Rendered = Arc<Mutex<Vec<(u32, u32)>>>;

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
}

impl PlayModeBackend for PresentingBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        let ring = FrameRing::open(&present.ring_path, present.generation)
            .map_err(|error| PlayError::backend(error.to_string()))?;
        self.ring = Some(ring);
        self.targets.lock().unwrap().push(present);
        Ok(())
    }

    fn enter(&mut self, world: &NodeFile, _root: &Path) -> Result<PlayStepResult, PlayError> {
        if self.ring.is_none() {
            return Err(PlayError::backend("entered without a ring to present into"));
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
            logs: Vec::new(),
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.world = None;
        self.ring = None;
        Ok(())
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
        let ring = FrameRing::open(&present.ring_path, present.generation).map_err(|error| {
            PlayError::backend(format!(
                "the restarted session cannot map its ring: {error}"
            ))
        })?;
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
        })
    }
}

fn presenting_session(backend: PresentingBackend) -> (tempfile::TempDir, EditorSession) {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) =
        EditorSession::create_project(temp.path().join("play-project"), None).unwrap();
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

fn target(targets: &Targets, index: usize) -> PresentTarget {
    let targets = targets.lock().unwrap();
    targets.get(index).cloned().unwrap_or_else(|| {
        panic!(
            "the session named {} rings, not {}",
            targets.len(),
            index + 1
        )
    })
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
        (entered.width, entered.height, entered.scale),
        (64, 32, 2.0)
    );
    assert_eq!(entered.ring_path.parent(), Some(ring_directory().as_path()));
    assert!(
        !entered.ring_path.exists(),
        "the ring's file outlived the session mapping it"
    );
    assert_eq!(shown(&session), Some(entered.generation));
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
    assert_eq!((resized.width, resized.height), (96, 48));
    assert!(resized.generation > first.generation);
    assert!(
        !resized.ring_path.exists(),
        "the new ring's file outlived the session mapping it"
    );
    assert_eq!(
        shown(&session),
        Some(first.generation),
        "the frame shown so far went before one at the new size came"
    );
    session.step_play_mode(1).unwrap();
    assert_eq!(
        shown(&session),
        Some(resized.generation),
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
    assert!(reloaded.generation > entered.generation);
    assert_eq!(
        (reloaded.width, reloaded.height),
        (entered.width, entered.height)
    );
    assert!(
        !reloaded.ring_path.exists(),
        "the ring's file outlived the restarted session mapping it"
    );
    session.step_play_mode(1).unwrap();
    assert_eq!(shown(&session), Some(reloaded.generation));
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
            EditorHostRequest::new("Acacia.Editor.EditorApplication.RenderFrame")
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
