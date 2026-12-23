use acacia_inspection::{InspectionReply, InspectionRequest, InspectionUnavailable, PlaySessionId};

use crate::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayCursor, PlayError, PlayInput, PlayInputDiff, PlayInputQuery,
    PlayInputState, PlayLog, PlayProgress, PlayRunMode, PlaySessionStart, PlayStepResult, PlayTextInput,
    PlayUICanvasSnapshot, PlayViewport, PlayWorldDiff, PlayWorldQuery, PresentTarget, RenderedFrame,
    ScriptReloadResult, SharedFrameSlots,
};
use acacia_node::{NodeData, NodeFile};
use std::path::Path;

/// A runtime that powers headless editor play mode.
///
/// Implementations own a live engine world. The host drives the session through
/// these calls and forwards the resulting logs to the editor console and the
/// readback [`NodeFile`] to agents. Object-safe by construction.
pub trait PlayModeBackend: std::fmt::Debug {
    /// Set the play viewport before the next play tick. A backend that exposes
    /// runtime window APIs must make it visible to gameplay as the active
    /// window: its size, its scale factor and whether it is focused.
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError>;

    /// Begin play on `start.world`, loading it into a fresh live world rooted at
    /// `start.project_root` (used to resolve assets/scripts/csharp) and running
    /// entry lifecycle, with the launch values in place before any of it.
    /// Returns initial logs. Errors if a session is already active, and if a
    /// launch value's key is not a valid one.
    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError>;

    /// Advance `frames` deterministic fixed-step frames. Errors if not active,
    /// and while the session's own loop is running (see
    /// [`set_run_mode`](Self::set_run_mode)).
    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError>;

    /// Stop the session and tear down the live world. No-op if not active.
    fn exit(&mut self) -> Result<(), PlayError>;

    /// Serialize the current live world back to a [`NodeFile`] so an agent can
    /// read component values the simulation produced. Errors if not active.
    fn snapshot(&self) -> Result<NodeFile, PlayError>;

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
        Ok(Vec::new())
    }

    /// What changed in the live world since the editor's `query.since`
    /// revision, in the form `query.view` shows it. Errors if not active.
    ///
    /// The default implementation keeps no record of what it sent, so it
    /// answers with the whole world every time.
    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        let nodes = self.snapshot()?.nodes;
        let ui_canvases = if query.view.ui_canvases {
            Some(self.ui_canvas_snapshots()?)
        } else {
            None
        };
        Ok(PlayWorldDiff::whole(query, nodes, ui_canvases))
    }

    /// The camera the session draws its frames with, described for the Game
    /// View, or `None` when it draws none.
    fn camera_status(&self) -> Option<String> {
        None
    }

    /// The cursor the game asks its window for.
    fn cursor(&self) -> PlayCursor {
        PlayCursor::default()
    }

    /// The text input the game asks its window for.
    fn text_input(&self) -> PlayTextInput {
        PlayTextInput::default()
    }

    fn input_state_since(&mut self, query: PlayInputQuery) -> Result<PlayInputDiff, PlayError> {
        Ok(PlayInputDiff::whole(query, self.input_state()?))
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        Err(PlayError::backend("this play backend does not expose input state"))
    }

    /// Deliver `value` into a live script's public string `field` so the running
    /// script reads it on the next [`step`](Self::step). This is the headless
    /// "input" channel for turn-based / command-driven games (e.g. feeding a
    /// chess move): there is no keyboard, so an agent injects commands instead.
    ///
    /// `script` is the script class name as it appears in the world `scripts`
    /// table; `field` is a public `string` field on that script. Errors if not
    /// active, if the script/field is unknown, or if the backend cannot inject.
    ///
    /// The default implementation reports that injection is unsupported, so
    /// backends that only observe (and test doubles) need not implement it.
    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        let _ = (script, field, value);
        Err(PlayError::backend(
            "this play backend does not support command injection",
        ))
    }

    /// Queue one input event for the next [`step`](Self::step), behind every
    /// event queued before it -- the headless "input" path for real-time,
    /// input-driven games. The backend acts as a virtual keyboard and mouse
    /// feeding raw device state, so a script reading the normal
    /// `Keyboard.Current.IsPressed(..)` API receives input with no window: the
    /// agent *is* the player. This is the action-game counterpart to
    /// [`send_command`](Self::send_command)'s command-driven channel.
    ///
    /// Held keys and buttons persist until the next event of the same kind, so
    /// an agent holds a key by repeating it each step and releases it by
    /// omitting it. A backend in another process takes the event without
    /// answering; an event the game refuses is reported in the logs of the next
    /// step instead. Errors if not active.
    ///
    /// The default implementation reports that input injection is unsupported,
    /// so observe-only backends and test doubles need not implement it.
    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        let _ = input;
        Err(PlayError::backend("this play backend does not support input injection"))
    }

    /// Render `world` to an image file at `output` (a headless "screenshot") so
    /// an agent can *see* what it is building, not just read state back. Renders
    /// offscreen — no window required. `project_root` resolves any world assets.
    ///
    /// The default implementation reports that rendering is unsupported, so
    /// non-rendering backends and test doubles need not implement it.
    fn render_frame(
        &mut self,
        world: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        let _ = (world, project_root, width, height, output);
        Err(PlayError::backend(
            "this play backend does not support headless rendering",
        ))
    }

    /// Bake a navmesh from triangle geometry — the headless authoring path for
    /// navigation. `vertices` is flat `x, y, z` triples; `indices` is triangle
    /// indices (3 per triangle) into those vertices. Unlike the play methods
    /// this needs no active session: it is a pure CPU bake, so an agent can ask
    /// the editor to bake nav over arbitrary geometry and read back the mesh
    /// stats. Errors on malformed geometry or if the backend has no navigation
    /// support.
    ///
    /// The default implementation reports that baking is unsupported, so
    /// observe-only backends and test doubles need not implement it.
    fn bake_nav_mesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        let _ = (vertices, indices, params);
        Err(PlayError::backend("this play backend does not support navmesh baking"))
    }

    /// Apply the part of one authoring node that `edit` names into the active
    /// play world, leaving the rest of the live node as play has it. The editor
    /// uses this for edit-during-play after the authoring state accepts an
    /// inspector write.
    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        let _ = (node, edit);
        Err(PlayError::backend("this play backend does not support live node edits"))
    }

    /// Delete nodes and their subtrees from the active world.
    fn delete_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<(), PlayError> {
        let _ = ids;
        Err(PlayError::backend("this play backend does not support node deletion"))
    }

    /// Duplicate subtrees, returning their new root ids in request order.
    fn duplicate_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<Vec<uuid::Uuid>, PlayError> {
        let _ = ids;
        Err(PlayError::backend(
            "this play backend does not support node duplication",
        ))
    }

    /// Reload the active play session's managed scripts after Build Scripts has
    /// produced a new assembly. Implementations that own CoreCLR must keep the
    /// reload inside the live play session so the editor never re-initializes the
    /// process-global runtime.
    fn reload_scripts(&mut self, project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        let _ = project_root;
        Err(PlayError::backend("this play backend does not support script reload"))
    }

    /// Serve the active session the project's imports as the editor last
    /// published them. The editor calls this after an import changed while
    /// Play runs, a file another program wrote included: every asset the game
    /// holds whose imported output changed loads again, and every one the
    /// import removed goes missing, the way the session's own asset server
    /// reports any reload. Errors if not active.
    fn refresh_imports(&mut self) -> Result<(), PlayError> {
        Err(PlayError::backend("this play backend does not refresh imported assets"))
    }

    /// Show the session's frames through `present`: from the next `enter`, or
    /// from the next frame when a session is active. A new target replaces the
    /// one before it, as a resized Game View does; `exit` clears it, because
    /// the ring it names goes away with the session.
    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        let _ = present;
        Err(PlayError::backend("this play backend does not present frames"))
    }

    /// Take the memory of the GPU textures behind the slots of the ring
    /// `slots.descriptor` describes, before that ring is presented into. A backend
    /// that cannot use them answers [`PlayError::FramesNotShared`], here or
    /// when the ring is presented into.
    fn share_frame_slots(&mut self, slots: SharedFrameSlots) -> Result<(), PlayError> {
        let _ = slots;
        Err(PlayError::FramesNotShared(
            "this play backend does not take frame textures".to_string(),
        ))
    }

    /// Let the session's own loop tick the game (`Running`), or hold it for
    /// [`step`](Self::step) (`Paused`). A session starts paused.
    ///
    /// The default implementation reports that the backend has no loop of its
    /// own, so a host that gets this refusal advances the game by stepping it.
    fn set_run_mode(&mut self, mode: PlayRunMode) -> Result<(), PlayError> {
        let _ = mode;
        Err(PlayError::backend("this play backend has no loop of its own"))
    }

    /// What the session's own loop did since the last poll: the frame it has
    /// reached, the logs it produced, and the error that stopped it, if one did.
    /// It answers `world` as [`snapshot_since`](Self::snapshot_since) does, so
    /// the world rides on the poll rather than on a call of its own.
    fn poll(&mut self, world: Option<PlayWorldQuery>) -> Result<PlayProgress, PlayError> {
        let _ = world;
        Err(PlayError::backend("this play backend has no loop of its own"))
    }

    /// The lines the game's process wrote to its standard error since the last
    /// call, in order, as logs with the source `stderr`. A host asks after a
    /// call that failed too: the last lines of a process that died are there
    /// when the call reports it. A log the session also returned from `enter`,
    /// `step` or `poll` is left out.
    ///
    /// The default implementation has none: a backend in the host's own process
    /// writes to the host's standard error.
    fn take_stderr_logs(&mut self) -> Vec<PlayLog> {
        Vec::new()
    }

    /// The frame rate the session's player settings ask for, when they name
    /// one. A loop that ticks this backend paces itself by it.
    fn target_frame_rate(&self) -> Option<u32> {
        None
    }

    /// The session running now, which an inspection request must name: a fresh
    /// id from every `enter`, and `None` while no session runs.
    fn inspection_session(&self) -> Option<PlaySessionId> {
        None
    }

    /// Capture what `request` asks of the session running now. A request that
    /// cannot be met is answered [`InspectionUnavailable`], never left open.
    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        let _ = request;
        Err(InspectionUnavailable::Unsupported)
    }

    /// Hand a domain of the session running now a command: `request.query` holds
    /// it, in the domain's own format, and the answer is what the domain reports
    /// having done. The only way a panel changes a running game.
    fn inspection_command(&mut self, request: InspectionRequest) -> InspectionReply {
        let _ = request;
        Err(InspectionUnavailable::Unsupported)
    }

    /// Make a backend of the same kind, with no session, that runs one more
    /// game beside this one's.
    ///
    /// The default implementation answers `None`: the backend runs one game
    /// only.
    fn new_instance(&self) -> Option<Box<dyn PlayModeBackend + Send>> {
        None
    }

    /// Whether a play session is currently active.
    fn is_active(&self) -> bool;

    /// Whether the active play session has loaded managed scripts.
    fn scripts_loaded(&self) -> bool;
}
