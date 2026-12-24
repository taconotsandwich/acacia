//! Test doubles for the service loop.
//!
//! Two backends are enough to pin the protocol. [`RecordingBackend`] implements
//! every trait method, notes the arguments it was handed, and answers each call
//! with a value derived from those arguments, so a round trip proves both
//! directions. [`DefaultOnlyBackend`] implements just the required methods, so
//! the defaulted bodies are what the wire carries -- the case that would
//! silently pass if a defaulted method had been left out of the dispatch.

use std::path::Path;

use acacia_editor_play::backend_contract::{minimal_node, minimal_world};
use acacia_editor_play::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError, PlayInput, PlayInputState, PlayLog, PlayModeBackend,
    PlaySessionStart, PlayStepResult, PlayUICanvasSnapshot, PlayViewport, PlayWorldDiff, PlayWorldQuery, PresentTarget,
    RenderedFrame, ScriptReloadResult,
};
use acacia_inspection::{InspectionReply, InspectionRequest, InspectionUnavailable};
use acacia_node::{NodeData, NodeFile};
use acacia_scripting_core::ScriptReloadMode;

#[derive(Debug, Default)]
pub struct RecordingBackend {
    /// One line per call, in the order the loop dispatched them.
    pub calls: Vec<String>,
    pub active: bool,
    pub scripts_loaded: bool,
    /// Refuse every input after recording it, as a session without scripts does.
    pub refuse_input: bool,
    pub frame_rate: Option<u32>,
    /// Why every inspection is refused.
    pub refusal: String,
}

impl RecordingBackend {
    fn record(&mut self, call: impl Into<String>) {
        self.calls.push(call.into());
    }
}

impl PlayModeBackend for RecordingBackend {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        let PlayViewport {
            width,
            height,
            scale_factor,
            focused,
        } = viewport;
        self.record(format!(
            "set_viewport({width}, {height}, scale {scale_factor}, focused {focused})"
        ));
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart {
            world,
            project_root,
            launch_values,
            unloaded_components,
            ..
        } = start;
        self.record(format!(
            "enter({}, {} node(s), {}, without {} component(s))",
            world.header.name,
            world.nodes.len(),
            project_root.display(),
            unloaded_components.len()
        ));
        Ok(PlayStepResult {
            frame: 0,
            logs: vec![PlayLog::info("entered")],
            published_values: launch_values.to_vec(),
            ..PlayStepResult::default()
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.record(format!("step({frames})"));
        Ok(PlayStepResult {
            frame: u64::from(frames) * 10,
            ..PlayStepResult::default()
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.record("exit()");
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Ok(minimal_world())
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
        Ok(vec![PlayUICanvasSnapshot {
            node_id: minimal_node().id,
            presentation: vec![0, 1, 127, 255],
        }])
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        Ok(PlayWorldDiff {
            revision: query.since + 1,
            nodes: vec![minimal_node()],
            removed: query.view.inspect.into_iter().collect(),
            ..PlayWorldDiff::default()
        })
    }

    fn camera_status(&self) -> Option<String> {
        Some(format!("Camera3D | priority {}", self.calls.len()))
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

    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        self.record(match input {
            PlayInput::KeyLabels(labels) => format!("key_labels({})", labels.len()),
            PlayInput::Keys(keys) => format!("send_input({})", keys.join("+")),
            PlayInput::Text(text) => format!("send_text({text})"),
            PlayInput::KeyText { key, text } => format!("send_key_text({key}, {text})"),
            PlayInput::Pointer { x, y, buttons } => {
                format!("send_pointer({x}, {y}, {})", buttons.join("+"))
            }
            PlayInput::Scroll { x, y } => format!("send_scroll({x}, {y})"),
            PlayInput::MouseMotion { x, y } => format!("send_mouse_motion({x}, {y})"),
            PlayInput::Composition(step) => format!("send_composition({step:?})"),
            PlayInput::Gamepad { pad, control, value } => format!("send_gamepad({pad}, {control}, {value:?})"),
            PlayInput::FreeCursor => "free_cursor()".to_owned(),
        });
        if self.refuse_input {
            return Err(PlayError::backend("this session takes no input"));
        }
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
            failed_loads: Vec::new(),
        })
    }

    fn bake_nav_mesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        self.record(format!(
            "bake_nav_mesh({} floats, {} indices, radius {:?})",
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

    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        self.record(format!("apply_node({}, {edit:?})", node.name));
        Ok(())
    }

    fn delete_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<(), PlayError> {
        self.record(format!("delete_nodes({ids:?})"));
        Ok(())
    }

    fn duplicate_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<Vec<uuid::Uuid>, PlayError> {
        self.record(format!("duplicate_nodes({ids:?})"));
        Ok(ids.to_vec())
    }

    fn reload_scripts(&mut self, project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        self.record(format!("reload_scripts({})", project_root.display()));
        Ok(ScriptReloadResult {
            mode: ScriptReloadMode::Patch,
            message: format!("patched from {}", project_root.display()),
        })
    }

    fn refresh_imports(&mut self) -> Result<(), PlayError> {
        self.record("refresh_imports()");
        Ok(())
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        let PresentTarget {
            ring_path,
            descriptor,
            scale,
        } = present;
        self.record(format!(
            "set_present({}, generation {}, {}x{}, scale {scale})",
            ring_path.display(),
            descriptor.generation(),
            descriptor.width(),
            descriptor.height()
        ));
        Ok(())
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        Err(InspectionUnavailable::ProviderFailed {
            domain: request.domain,
            detail: self.refusal.clone(),
        })
    }

    fn target_frame_rate(&self) -> Option<u32> {
        self.frame_rate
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
        Err(PlayError::AlreadyActive)
    }

    fn is_active(&self) -> bool {
        false
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}
