//! Test doubles for the service loop.
//!
//! Two backends are enough to pin the protocol. [`RecordingBackend`] implements
//! every trait method, notes the arguments it was handed, and answers each call
//! with a value derived from those arguments, so a round trip proves both
//! directions. [`DefaultOnlyBackend`] implements just the required methods, so
//! the defaulted bodies are what the wire carries -- the case that would
//! silently pass if a defaulted method had been left out of the dispatch.

mod serve;

use std::path::Path;

use acacia_editor_play::backend_contract::{minimal_node, minimal_world};
use acacia_editor_play::{
    NavBakeParams, NavBakeReport, PlayError, PlayInputState, PlayLog, PlayModeBackend,
    PlayStepResult, PlayUiCanvasSnapshot, PlayUiDocumentSnapshot, PlayUiNodeKind,
    PlayUiNodeSnapshot, PlayUiPseudoState, RenderedFrame, ScriptReloadMode, ScriptReloadResult,
};
use acacia_node::{NodeData, NodeFile};

#[derive(Debug, Default)]
pub struct RecordingBackend {
    /// One line per call, in the order the loop dispatched them.
    pub calls: Vec<String>,
    pub active: bool,
    pub scripts_loaded: bool,
}

impl RecordingBackend {
    fn record(&mut self, call: impl Into<String>) {
        self.calls.push(call.into());
    }
}

impl PlayModeBackend for RecordingBackend {
    fn set_viewport_size(&mut self, width: u32, height: u32) -> Result<(), PlayError> {
        self.record(format!("set_viewport_size({width}, {height})"));
        Ok(())
    }

    fn enter(
        &mut self,
        world: &NodeFile,
        project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.record(format!(
            "enter({}, {} node(s), {})",
            world.header.name,
            world.nodes.len(),
            project_root.display()
        ));
        Ok(PlayStepResult {
            frame: 0,
            logs: vec![PlayLog::info("entered")],
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.record(format!("step({frames})"));
        Ok(PlayStepResult {
            frame: u64::from(frames) * 10,
            logs: Vec::new(),
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.record("exit()");
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Ok(minimal_world())
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
        Ok(vec![PlayUiCanvasSnapshot {
            node_id: minimal_node().id,
            document: PlayUiDocumentSnapshot {
                root: 0,
                nodes: vec![PlayUiNodeSnapshot {
                    kind: PlayUiNodeKind::Element,
                    tag: "root".to_owned(),
                    id: Some("canvas".to_owned()),
                    classes: Vec::new(),
                    attributes: Vec::new(),
                    text_content: None,
                    children: Vec::new(),
                    pseudo_state: PlayUiPseudoState::default(),
                    scroll_offset: [0.0, 0.0],
                }],
            },
        }])
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        Ok(PlayInputState {
            keyboard_text: "typed".to_owned(),
            pending_events: 9,
            ..PlayInputState::default()
        })
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        self.record(format!("send_command({script}, {field}, {value})"));
        Ok(())
    }

    fn send_input(&mut self, keys: &[String]) -> Result<(), PlayError> {
        self.record(format!("send_input({})", keys.join("+")));
        Ok(())
    }

    fn send_text(&mut self, text: &str) -> Result<(), PlayError> {
        self.record(format!("send_text({text})"));
        Ok(())
    }

    fn send_pointer(&mut self, x: f32, y: f32, buttons: &[String]) -> Result<(), PlayError> {
        self.record(format!("send_pointer({x}, {y}, {})", buttons.join("+")));
        Ok(())
    }

    fn render_frame(
        &mut self,
        world: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        self.record(format!(
            "render_frame({}, {}, {width}x{height}, {})",
            world.header.name,
            project_root.display(),
            output.display()
        ));
        Ok(RenderedFrame {
            path: output.to_path_buf(),
            width,
            height,
            non_blank: true,
            mean_luma: 0.5,
        })
    }

    fn bake_navmesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        self.record(format!(
            "bake_navmesh({} floats, {} indices, radius {:?})",
            vertices.len(),
            indices.len(),
            params.agent_radius
        ));
        Ok(NavBakeReport {
            polygon_count: indices.len() / 3,
            vertex_count: vertices.len() / 3,
            bounds_min: [-1.0, -2.0, -3.0],
            bounds_max: [1.0, 2.0, 3.0],
        })
    }

    fn apply_node(&mut self, node: &NodeData) -> Result<(), PlayError> {
        self.record(format!("apply_node({})", node.name));
        Ok(())
    }

    fn reload_scripts(&mut self, project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        self.record(format!("reload_scripts({})", project_root.display()));
        Ok(ScriptReloadResult {
            mode: ScriptReloadMode::Patch,
            message: format!("patched from {}", project_root.display()),
        })
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        self.scripts_loaded
    }
}

/// A backend that leaves every defaulted method alone, so the wire carries the
/// defaulted bodies rather than an implementation's answers.
#[derive(Debug, Default)]
pub struct DefaultOnlyBackend;

impl PlayModeBackend for DefaultOnlyBackend {
    fn set_viewport_size(&mut self, _width: u32, _height: u32) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        _world: &NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::AlreadyActive)
    }

    fn is_active(&self) -> bool {
        false
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}
