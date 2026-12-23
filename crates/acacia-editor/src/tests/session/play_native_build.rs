use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use acacia_node::{NodeFile, NodeHeader, NodeSettings};
use acacia_project::bundle_staging::host_platform_token;
use acacia_project::native_build::native_step_output_dir;
use uuid::Uuid;

use crate::play::{PlayError, PlayModeBackend, PlaySessionStart, PlaySessionState, PlayStepResult, PlayViewport};
use crate::session::EditorSession;
use crate::state::{EditorState, Node, NodeDimension};

#[derive(Debug)]
struct OrderingPlayBackend {
    active: bool,
    world: Option<NodeFile>,
    entered: Arc<AtomicBool>,
    expected_output: std::path::PathBuf,
    output_existed_before_enter: Arc<AtomicBool>,
}

impl PlayModeBackend for OrderingPlayBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart { world, .. } = start;
        self.entered.store(true, Ordering::SeqCst);
        self.output_existed_before_enter
            .store(self.expected_output.is_file(), Ordering::SeqCst);
        self.active = true;
        self.world = Some(world.clone());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        Ok(PlayStepResult::default())
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

fn session_for_project(project_dir: &Path, extra: &str) -> EditorSession {
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"[project]
name = "play-native-step"
version = "0.1.0"

[engine.packages]
enabled = []

{extra}
"#
        ),
    )
    .unwrap();
    let mut state = EditorState::default();
    state.set_project("Play", project_dir.to_string_lossy().as_ref(), "Loaded");
    state.set_world_document(
        "assets/worlds/main.acacia",
        &NodeHeader {
            id: Uuid::new_v4(),
            name: "main".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
    );
    state.set_nodes(vec![Node::new_with_dimension(
        Uuid::new_v4().to_string(),
        "Root",
        NodeDimension::D3,
    )]);
    EditorSession::from_state(state)
}

#[test]
fn play_runs_native_build_step_before_sending_enter_to_backend() {
    let project = tempfile::tempdir().unwrap();
    let host = host_platform_token();
    let mut session = session_for_project(
        project.path(),
        &format!(
            r#"[build.native.prep]
run = ["/bin/sh", "-c", "printf 'ready' > \"$ACACIA_OUT/libprep.dylib\""]
targets = ["{host}"]

[build.native.prep.outputs]
{host} = ["libprep.dylib"]
"#
        ),
    );

    let canonical = std::fs::canonicalize(project.path()).unwrap();
    let expected_output = native_step_output_dir(&canonical, "prep", host, "dev").join("libprep.dylib");
    let entered = Arc::new(AtomicBool::new(false));
    let output_existed = Arc::new(AtomicBool::new(false));

    session
        .install_play_backend(OrderingPlayBackend {
            active: false,
            world: None,
            entered: Arc::clone(&entered),
            expected_output,
            output_existed_before_enter: Arc::clone(&output_existed),
        })
        .unwrap();

    assert!(session.enter_play_mode().unwrap().is_success());
    assert!(entered.load(Ordering::SeqCst));
    assert!(output_existed.load(Ordering::SeqCst));
    session.exit_play_mode().unwrap();
}

#[test]
fn failing_native_build_step_blocks_play_before_backend_enter() {
    let project = tempfile::tempdir().unwrap();
    let host = host_platform_token();
    let mut session = session_for_project(
        project.path(),
        &format!(
            r#"[build.native.broken]
run = ["/bin/sh", "-c", "echo play-fail >&2; exit 4"]
targets = ["{host}"]

[build.native.broken.outputs]
{host} = ["libbroken.dylib"]
"#
        ),
    );

    let entered = Arc::new(AtomicBool::new(false));
    let output_existed = Arc::new(AtomicBool::new(false));

    session
        .install_play_backend(OrderingPlayBackend {
            active: false,
            world: None,
            entered: Arc::clone(&entered),
            expected_output: project.path().join("unused"),
            output_existed_before_enter: Arc::clone(&output_existed),
        })
        .unwrap();

    let error = session.enter_play_mode().unwrap_err().to_string();
    assert!(error.contains("broken"), "{error}");
    assert!(error.contains(host), "{error}");
    assert!(error.contains("play-fail"), "{error}");
    assert!(!entered.load(Ordering::SeqCst));
    assert_eq!(session.play_session_state(), PlaySessionState::Failed);
}
