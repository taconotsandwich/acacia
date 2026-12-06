use std::path::Path;
use std::rc::Rc;

use acacia_node::NodeFile;

use crate::backend_contract::{self, Recording, Steps};
use crate::{
    PlayError, PlayLog, PlayModeBackend, PlayStepResult, PlayViewport, PlayWorldDiff, PlayWorldQuery, PlayWorldTracker,
};

/// A backend that implements only the required trait methods and leaves every
/// defaulted one alone, so the defaulted bodies are what the suite observes.
#[derive(Debug)]
struct DefaultOnlyBackend;

impl PlayModeBackend for DefaultOnlyBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, _world: &NodeFile, _project_root: &Path) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        false
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

/// A stateful stand-in for a live backend: it owns a session, counts frames, and
/// reads the entered world back, without an engine behind it. It exists so the
/// contract suite is exercised against a real session lifecycle inside this
/// crate, where no engine dependency is allowed.
///
/// It is also the in-process side of the backend-equivalence case, which drives
/// this and an out-of-process backend through the same suite: what makes it the
/// right comparison is that it owns its session here, in this process, the way
/// the engine backend the play child holds owns one over there.
#[derive(Debug, Default)]
pub(super) struct StatefulFakeBackend {
    session: Option<FakeSession>,
    viewport: PlayViewport,
}

#[derive(Debug)]
struct FakeSession {
    world: NodeFile,
    frame: u64,
    scripts_loaded: bool,
    sent: PlayWorldTracker,
}

impl PlayModeBackend for StatefulFakeBackend {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        self.viewport = PlayViewport {
            width: viewport.width.max(1),
            height: viewport.height.max(1),
            ..viewport
        };
        Ok(())
    }

    fn enter(&mut self, world: &NodeFile, project_root: &Path) -> Result<PlayStepResult, PlayError> {
        if self.session.is_some() {
            return Err(PlayError::AlreadyActive);
        }
        let PlayViewport { width, height, .. } = self.viewport;
        let scripts_loaded = world.nodes.iter().any(|node| !node.scripts.is_empty());
        self.session = Some(FakeSession {
            world: world.clone(),
            frame: 0,
            scripts_loaded,
            sent: PlayWorldTracker::default(),
        });
        Ok(PlayStepResult {
            frame: 0,
            logs: vec![PlayLog::info(format!(
                "Entered play mode: loaded {} node(s) from {} at {width}x{height}.",
                world.nodes.len(),
                project_root.display(),
            ))],
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        session.frame += u64::from(frames);
        Ok(PlayStepResult {
            frame: session.frame,
            logs: Vec::new(),
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.session = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.session
            .as_ref()
            .map(|session| session.world.clone())
            .ok_or(PlayError::NotActive)
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        Ok(session.sent.diff(query, session.world.nodes.clone(), None))
    }

    fn is_active(&self) -> bool {
        self.session.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        self.session.as_ref().is_some_and(|session| session.scripts_loaded)
    }
}

#[test]
fn backend_contract_holds_for_a_stateful_backend() {
    backend_contract::run_all(Path::new("."), StatefulFakeBackend::default);
}

#[test]
fn backend_contract_inactive_clauses_hold_for_a_default_only_backend() {
    backend_contract::inactive_backend_is_stopped(&mut DefaultOnlyBackend);
    backend_contract::viewport_is_accepted_before_enter(&mut DefaultOnlyBackend);
}

#[test]
fn backend_contract_defaulted_capabilities_hold_for_a_default_only_backend() {
    backend_contract::defaulted_capabilities_report_their_documented_defaults(
        Path::new("/project"),
        &mut DefaultOnlyBackend,
    );
}

#[test]
fn a_recording_passes_the_camera_status_through_and_notes_it() {
    let steps = Steps::default();
    let recording = Recording::new(DefaultOnlyBackend, Rc::clone(&steps));
    assert_eq!(recording.camera_status(), None);
    let noted = steps.borrow().last().cloned().expect("a noted step");
    assert_eq!(noted.call, "camera_status()");
    assert_eq!(noted.outcome, "None");
}
