//! The record one contract run leaves behind: every call the suite made, and
//! what the backend answered.
//!
//! [`Recording`] is a [`PlayModeBackend`] that wraps another one, forwards every
//! call unchanged, and writes down the answer in the words the contract can
//! observe: frame counts, world identity, flags, and the kind and text of an
//! error. Free-form payloads a backend is entitled to word its own way -- the
//! logs a session emits, above all -- are left out, because the contract makes
//! no claim about them and two backends that disagree only there still agree on
//! the play lifecycle.
//!
//! Two backends driven through the same cases therefore leave two transcripts
//! that are equal exactly when the two agree on everything the contract can see,
//! and [`difference`] names the first step where they part ways.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use acacia_node::{NodeData, NodeFile};

use crate::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayCursor, PlayError, PlayInput, PlayInputState, PlayLog,
    PlayModeBackend, PlayProgress, PlayRunMode, PlaySessionStart, PlayStepResult, PlayTextInput, PlayUICanvasSnapshot,
    PlayViewport, PlayWorldDiff, PlayWorldQuery, PresentTarget, RenderedFrame, ScriptReloadResult, SharedFrameSlots,
};

/// The step a fresh backend is recorded as, so a transcript shows where one
/// case's backend ends and the next one's begins.
const FRESH_BACKEND: &str = "(a fresh backend)";

/// One call, and the observable answer it produced.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Step {
    /// The call as the suite made it: the method, and the arguments that make it
    /// that call rather than another.
    pub call: String,
    /// What came back, projected onto what the contract can observe.
    pub outcome: String,
}

/// Every step of one contract run, in order.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Transcript {
    pub steps: Vec<Step>,
}

/// The shared page a [`Recording`] writes its steps onto.
///
/// Shared because a run makes a fresh backend per case and all of them write to
/// one transcript; a cell rather than a lock because a run is one thread.
pub type Steps = Rc<RefCell<Vec<Step>>>;

/// The first step where two transcripts disagree, rendered for a reader.
///
/// Each side is given the name it should be called by in the report. The two
/// steps before the mismatch are printed with it: what the suite was doing is
/// usually clear from the call that came just before.
pub fn difference(left: (&str, &Transcript), right: (&str, &Transcript)) -> Option<String> {
    let ((left_name, left_run), (right_name, right_run)) = (left, right);
    let (left_steps, right_steps) = (&left_run.steps, &right_run.steps);
    let index =
        (0..left_steps.len().max(right_steps.len())).find(|&index| left_steps.get(index) != right_steps.get(index))?;

    let width = left_name.len().max(right_name.len());
    let mut report = format!(
        "the {left_name} and {right_name} backends answer the play contract \
         differently, first at step {}\n{left_name} recorded {} step(s), \
         {right_name} recorded {}\n",
        index + 1,
        left_steps.len(),
        right_steps.len(),
    );
    for (earlier, step) in left_steps.iter().enumerate().take(index).skip(index.saturating_sub(2)) {
        report.push_str(&format!(
            "  step {:>3}  {} -> {}\n",
            earlier + 1,
            step.call,
            step.outcome
        ));
    }
    report.push_str(&format!("  step {:>3}\n", index + 1));
    report.push_str(&side(left_name, width, left_steps.get(index)));
    report.push_str(&side(right_name, width, right_steps.get(index)));
    Some(report)
}

/// One side of the mismatching step, or the fact that this side had no such
/// step because its run was shorter.
fn side(name: &str, width: usize, step: Option<&Step>) -> String {
    match step {
        Some(step) => format!("    {name:<width$}  {} -> {}\n", step.call, step.outcome),
        None => format!("    {name:<width$}  (the run ended before this step)\n"),
    }
}

/// A backend that answers by forwarding, and writes down what came back.
pub struct Recording<B> {
    backend: B,
    steps: Steps,
}

impl<B: PlayModeBackend> Recording<B> {
    /// Wrap `backend` and append its answers to `steps`.
    pub fn new(backend: B, steps: Steps) -> Self {
        steps.borrow_mut().push(Step {
            call: FRESH_BACKEND.to_owned(),
            outcome: "the next case starts here".to_owned(),
        });
        Self { backend, steps }
    }

    fn note(&self, call: String, outcome: String) {
        self.steps.borrow_mut().push(Step { call, outcome });
    }
}

/// A recording is invisible to the cases it drives: a failure message must print
/// the backend behind it, not the paperwork in front of it.
impl<B: std::fmt::Debug> std::fmt::Debug for Recording<B> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.backend, formatter)
    }
}

impl<B: PlayModeBackend> PlayModeBackend for Recording<B> {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        let result = self.backend.set_viewport(viewport);
        self.note(format!("set_viewport({viewport:?})"), ack(&result));
        result
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let result = self.backend.enter(start);
        self.note(format!("enter({})", start.world.header.name), advanced(&result));
        result
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        let result = self.backend.step(frames);
        self.note(format!("step({frames})"), advanced(&result));
        result
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        let result = self.backend.exit();
        self.note("exit()".to_owned(), ack(&result));
        result
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        let result = self.backend.snapshot();
        self.note("snapshot()".to_owned(), read_back(&result));
        result
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
        let result = self.backend.ui_canvas_snapshots();
        self.note("ui_canvas_snapshots()".to_owned(), payload(&result));
        result
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        let result = self.backend.snapshot_since(query);
        self.note(format!("snapshot_since({})", query.since), world_diff(&result));
        result
    }

    fn camera_status(&self) -> Option<String> {
        let status = self.backend.camera_status();
        self.note("camera_status()".to_owned(), format!("{status:?}"));
        status
    }

    fn cursor(&self) -> PlayCursor {
        let cursor = self.backend.cursor();
        self.note("cursor()".to_owned(), format!("{cursor:?}"));
        cursor
    }

    fn text_input(&self) -> PlayTextInput {
        let text_input = self.backend.text_input();
        self.note("text_input()".to_owned(), format!("{text_input:?}"));
        text_input
    }

    fn input_state_since(&mut self, query: crate::PlayInputQuery) -> Result<crate::PlayInputDiff, PlayError> {
        let result = self.backend.input_state_since(query);
        self.note(format!("input_state_since({query:?})"), payload(&result));
        result
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        let result = self.backend.input_state();
        self.note("input_state()".to_owned(), payload(&result));
        result
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        let result = self.backend.send_command(script, field, value);
        self.note(format!("send_command({script}.{field}={value})"), ack(&result));
        result
    }

    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        let call = format!("send_input({input:?})");
        let result = self.backend.send_input(input);
        self.note(call, ack(&result));
        result
    }

    fn render_frame(
        &mut self,
        world: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        let result = self.backend.render_frame(world, project_root, width, height, output);
        self.note(
            format!("render_frame({} {width}x{height})", world.header.name),
            payload(&result),
        );
        result
    }

    fn bake_nav_mesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        let result = self.backend.bake_nav_mesh(vertices, indices, params);
        self.note(
            format!("bake_nav_mesh({} vertices, {} indices)", vertices.len(), indices.len()),
            payload(&result),
        );
        result
    }

    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        let result = self.backend.apply_node(node, edit);
        self.note(format!("apply_node({})", node.name), ack(&result));
        result
    }

    fn delete_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<(), PlayError> {
        let result = self.backend.delete_nodes(ids);
        self.note(format!("delete_nodes({ids:?})"), ack(&result));
        result
    }

    fn duplicate_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<Vec<uuid::Uuid>, PlayError> {
        let result = self.backend.duplicate_nodes(ids);
        self.note(format!("duplicate_nodes({ids:?})"), payload(&result));
        result
    }

    fn reload_scripts(&mut self, project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        let result = self.backend.reload_scripts(project_root);
        self.note("reload_scripts()".to_owned(), payload(&result));
        result
    }

    fn refresh_imports(&mut self) -> Result<(), PlayError> {
        let result = self.backend.refresh_imports();
        self.note("refresh_imports()".to_owned(), ack(&result));
        result
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        let call = format!(
            "set_present({}x{} @ {})",
            present.descriptor.width(),
            present.descriptor.height(),
            present.scale
        );
        let result = self.backend.set_present(present);
        self.note(call, ack(&result));
        result
    }

    fn share_frame_slots(&mut self, slots: SharedFrameSlots) -> Result<(), PlayError> {
        let call = format!(
            "share_frame_slots({} slots @ generation {})",
            slots.memories.len(),
            slots.descriptor.generation()
        );
        let result = self.backend.share_frame_slots(slots);
        self.note(call, ack(&result));
        result
    }

    fn set_run_mode(&mut self, mode: PlayRunMode) -> Result<(), PlayError> {
        let result = self.backend.set_run_mode(mode);
        self.note(format!("set_run_mode({mode:?})"), ack(&result));
        result
    }

    fn poll(&mut self, world: Option<PlayWorldQuery>) -> Result<PlayProgress, PlayError> {
        let result = self.backend.poll(world);
        let outcome = match &result {
            Ok(progress) => format!("frame {}", progress.frame),
            Err(error) => failure(error),
        };
        let call = match world {
            Some(query) => format!("poll(since {})", query.since),
            None => "poll()".to_owned(),
        };
        self.note(call, outcome);
        result
    }

    fn target_frame_rate(&self) -> Option<u32> {
        let rate = self.backend.target_frame_rate();
        self.note("target_frame_rate()".to_owned(), format!("{rate:?}"));
        rate
    }

    /// Not a step of the transcript: only a backend with a process of its own
    /// has lines to answer with.
    fn take_stderr_logs(&mut self) -> Vec<PlayLog> {
        self.backend.take_stderr_logs()
    }

    fn is_active(&self) -> bool {
        let active = self.backend.is_active();
        self.note("is_active()".to_owned(), active.to_string());
        active
    }

    fn scripts_loaded(&self) -> bool {
        let loaded = self.backend.scripts_loaded();
        self.note("scripts_loaded()".to_owned(), loaded.to_string());
        loaded
    }
}

/// A call that reports only success or failure.
fn ack(result: &Result<(), PlayError>) -> String {
    match result {
        Ok(()) => "ok".to_owned(),
        Err(error) => failure(error),
    }
}

/// A call that reports advanced frames. The frame count is the observable part;
/// the logs riding along with it are the backend's own words.
fn advanced(result: &Result<PlayStepResult, PlayError>) -> String {
    match result {
        Ok(result) => format!("frame {}", result.frame),
        Err(error) => failure(error),
    }
}

/// A world read back out of a session, as the identity and contents the
/// contract compares: two backends need not agree on how they store a world,
/// only on which world it is and what is in it.
fn read_back(result: &Result<NodeFile, PlayError>) -> String {
    match result {
        Ok(world) => format!(
            "world {} named {} in format {} with nodes [{}]",
            world.header.id,
            world.header.name,
            world.header.format_version,
            super::node_names(world).join(", ")
        ),
        Err(error) => failure(error),
    }
}

/// A world diff, as its revision and the names of the nodes it carries. Two
/// backends agree on which nodes changed, not on how each one stores them.
fn world_diff(result: &Result<PlayWorldDiff, PlayError>) -> String {
    match result {
        Ok(diff) => format!(
            "revision {} reset {} with nodes [{}] and {} removed",
            diff.revision,
            diff.reset,
            diff.nodes
                .iter()
                .map(|node| node.name.as_ref())
                .collect::<Vec<_>>()
                .join(", "),
            diff.removed.len()
        ),
        Err(error) => failure(error),
    }
}

/// A call whose successful answer is compared as a whole.
fn payload<T: std::fmt::Debug>(result: &Result<T, PlayError>) -> String {
    match result {
        Ok(answer) => format!("{answer:?}"),
        Err(error) => failure(error),
    }
}

/// A refusal, as the kind the contract names plus the text a host would show.
fn failure(error: &PlayError) -> String {
    let kind = match error {
        PlayError::NotActive => "not-active",
        PlayError::AlreadyActive => "already-active",
        PlayError::NativePluginNotBuilt { .. } => "native-plugin-not-built",
        PlayError::NativeScriptsNotBuilt { .. } => "native-scripts-not-built",
        PlayError::ScriptsNotBuilt { .. } => "scripts-not-built",
        PlayError::WrongRole { .. } => "wrong-role",
        PlayError::FramesNotShared(_) => "frames-not-shared",
        PlayError::Undecodable { .. } => "undecodable",
        PlayError::Backend(_) => "backend",
    };
    format!("error {kind}: {error}")
}
