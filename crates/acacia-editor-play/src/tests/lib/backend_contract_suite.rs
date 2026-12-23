use std::path::Path;
use std::rc::Rc;

use acacia_node::NodeFile;

use crate::backend_contract::{self, Recording, Steps};
use crate::{
    FrameDescriptor, PlayError, PlayLog, PlayModeBackend, PlayRunMode, PlaySessionStart, PlayStepResult,
    PlayUICanvasSnapshot, PlayViewport, PlayWorldDiff, PlayWorldQuery, PlayWorldTracker, PresentTarget,
};

/// A backend that implements only the required trait methods and leaves every
/// defaulted one alone, so the defaulted bodies are what the suite observes.
#[derive(Debug)]
struct DefaultOnlyBackend;

impl PlayModeBackend for DefaultOnlyBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, _start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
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

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart {
            world, project_root, ..
        } = start;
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
            ..PlayStepResult::default()
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        session.frame += u64::from(frames);
        Ok(PlayStepResult {
            frame: session.frame,
            ..PlayStepResult::default()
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

#[test]
#[should_panic(expected = "step(1) must advance exactly one frame")]
fn stepping_contract_rejects_a_backend_whose_frame_counter_stalls() {
    #[derive(Debug, Default)]
    struct StalledFrameBackend(StatefulFakeBackend);

    impl PlayModeBackend for StalledFrameBackend {
        fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
            self.0.set_viewport(viewport)
        }

        fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
            self.0.enter(start)
        }

        fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
            Ok(PlayStepResult {
                frame: 0,
                ..PlayStepResult::default()
            })
        }

        fn exit(&mut self) -> Result<(), PlayError> {
            self.0.exit()
        }

        fn snapshot(&self) -> Result<NodeFile, PlayError> {
            self.0.snapshot()
        }

        fn is_active(&self) -> bool {
            self.0.is_active()
        }

        fn scripts_loaded(&self) -> bool {
            self.0.scripts_loaded()
        }
    }

    let mut backend = StalledFrameBackend::default();
    backend_contract::stepping_reports_monotonic_frames(Path::new("."), &mut backend);
}

#[test]
fn recording_forwards_ui_snapshots_deletes_and_loaded_scripts() {
    #[derive(Debug)]
    struct RecordingProbeBackend {
        snapshot: PlayUICanvasSnapshot,
    }

    impl PlayModeBackend for RecordingProbeBackend {
        fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
            Ok(())
        }

        fn enter(&mut self, _start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
            Ok(PlayStepResult {
                frame: 0,
                ..PlayStepResult::default()
            })
        }

        fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
            Ok(PlayStepResult {
                frame: u64::from(frames),
                ..PlayStepResult::default()
            })
        }

        fn exit(&mut self) -> Result<(), PlayError> {
            Ok(())
        }

        fn snapshot(&self) -> Result<NodeFile, PlayError> {
            Ok(backend_contract::minimal_world())
        }

        fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
            Ok(vec![self.snapshot.clone()])
        }

        fn delete_nodes(&mut self, _ids: &[uuid::Uuid]) -> Result<(), PlayError> {
            Err(PlayError::NotActive)
        }

        fn set_present(&mut self, _present: PresentTarget) -> Result<(), PlayError> {
            Err(PlayError::NotActive)
        }

        fn take_stderr_logs(&mut self) -> Vec<PlayLog> {
            vec![PlayLog::info("a line")]
        }

        fn is_active(&self) -> bool {
            true
        }

        fn scripts_loaded(&self) -> bool {
            true
        }
    }

    let steps: Steps = Rc::default();
    let expected = PlayUICanvasSnapshot {
        node_id: uuid::Uuid::from_u128(0xabc),
        presentation: vec![1, 2, 3],
    };
    let mut recording = Recording::new(
        RecordingProbeBackend {
            snapshot: expected.clone(),
        },
        Rc::clone(&steps),
    );
    assert_eq!(recording.ui_canvas_snapshots().unwrap(), vec![expected]);
    assert!(matches!(
        recording.delete_nodes(&[uuid::Uuid::from_u128(1)]),
        Err(PlayError::NotActive)
    ));
    let present = PresentTarget {
        ring_path: std::path::PathBuf::new(),
        descriptor: FrameDescriptor::new(1, 32, 16).expect("valid descriptor"),
        scale: 1.0,
    };
    assert!(matches!(recording.set_present(present), Err(PlayError::NotActive)));
    assert!(recording.snapshot().is_ok());
    assert!(recording.scripts_loaded());
    assert_eq!(recording.take_stderr_logs().len(), 1);
    let recorded = steps.borrow();
    assert_eq!(recorded.len(), 6, "the lines of a process are no part of the contract");
    assert_eq!(recorded[1].call, "ui_canvas_snapshots()");
    assert!(recorded[2].call.starts_with("delete_nodes("));
    assert_eq!(recorded[3].call, "set_present(32x16 @ 1)");
    assert_eq!(recorded[3].outcome, "error not-active: no play session is active");
    assert_eq!(recorded[4].call, "snapshot()");
    assert!(recorded[4].outcome.starts_with("world "));
    assert_eq!(recorded[5].call, "scripts_loaded()");
    assert_eq!(recorded[5].outcome, "true");
}

#[test]
fn recording_forwards_set_run_mode_and_records_payload_outcomes() {
    #[derive(Debug)]
    struct ModeAndPayloadBackend {
        snapshot: PlayUICanvasSnapshot,
    }

    impl PlayModeBackend for ModeAndPayloadBackend {
        fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
            Ok(())
        }

        fn enter(&mut self, _start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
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

        fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
            Ok(vec![self.snapshot.clone()])
        }

        fn duplicate_nodes(&mut self, _ids: &[uuid::Uuid]) -> Result<Vec<uuid::Uuid>, PlayError> {
            Err(PlayError::NotActive)
        }

        fn set_run_mode(&mut self, _mode: PlayRunMode) -> Result<(), PlayError> {
            Err(PlayError::NotActive)
        }

        fn is_active(&self) -> bool {
            false
        }

        fn scripts_loaded(&self) -> bool {
            false
        }
    }

    let expected = PlayUICanvasSnapshot {
        node_id: uuid::Uuid::from_u128(0xdef),
        presentation: vec![7, 8, 9],
    };
    let steps: Steps = Rc::default();
    let mut recording = Recording::new(
        ModeAndPayloadBackend {
            snapshot: expected.clone(),
        },
        Rc::clone(&steps),
    );

    assert_eq!(recording.ui_canvas_snapshots().unwrap(), vec![expected.clone()]);
    assert!(matches!(
        recording.duplicate_nodes(&[uuid::Uuid::from_u128(5)]),
        Err(PlayError::NotActive)
    ));
    assert!(matches!(
        recording.set_run_mode(PlayRunMode::Running),
        Err(PlayError::NotActive)
    ));

    let recorded = steps.borrow();
    assert_eq!(recorded.len(), 4);
    assert_eq!(recorded[1].call, "ui_canvas_snapshots()");
    assert_eq!(recorded[1].outcome, format!("{:?}", vec![expected]));
    assert!(recorded[2].call.starts_with("duplicate_nodes("));
    assert_eq!(recorded[2].outcome, "error not-active: no play session is active");
    assert_eq!(recorded[3].call, "set_run_mode(Running)");
    assert_eq!(recorded[3].outcome, "error not-active: no play session is active");
}
