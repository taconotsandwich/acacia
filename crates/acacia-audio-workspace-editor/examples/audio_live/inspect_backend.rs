//! Test [`PlayModeBackend`] wrapper forwarding inspection routes over [`RemoteInspectionClient`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use acacia_editor_play::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayCursor, PlayError, PlayInput, PlayInputDiff, PlayInputQuery,
    PlayInputState, PlayModeBackend, PlayProgress, PlayRunMode, PlaySessionStart, PlayStepResult, PlayTextInput,
    PlayUICanvasSnapshot, PlayViewport, PlayWorldDiff, PlayWorldQuery, PresentTarget, RenderedFrame,
    ScriptReloadResult, SharedFrameSlots,
};
use acacia_inspection::{
    ConnectionStatus, InspectToken, InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable,
    PendingReply, PlaySessionId, RemoteClientOptions, RemoteEndpoint, RemoteInspectionClient,
};
use acacia_node::{NodeData, NodeFile};

const CAPTURE_WAIT_SLICE: Duration = Duration::from_millis(25);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct InspectTarget {
    pub endpoint: RemoteEndpoint,
    pub token: InspectToken,
    pub stall_timeout: Duration,
}

fn registry() -> &'static Mutex<HashMap<PathBuf, InspectTarget>> {
    static TARGETS: OnceLock<Mutex<HashMap<PathBuf, InspectTarget>>> = OnceLock::new();
    TARGETS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn canonical_root(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

pub fn register_inspect_target(
    project_root: &Path,
    endpoint: RemoteEndpoint,
    token: InspectToken,
    stall_timeout: Duration,
) {
    registry().lock().unwrap().insert(
        canonical_root(project_root),
        InspectTarget {
            endpoint,
            token,
            stall_timeout,
        },
    );
}

pub fn clear_inspect_target(project_root: &Path) {
    registry().lock().unwrap().remove(&canonical_root(project_root));
}

pub struct InspectingBackend<B> {
    inner: B,
    client: Option<RemoteInspectionClient>,
    pending_capture: Option<PendingReply>,
    active_root: Option<PathBuf>,
    last_target: Option<(RemoteEndpoint, InspectToken)>,
    placeholder_session: PlaySessionId,
}

impl<B> std::fmt::Debug for InspectingBackend<B>
where
    B: std::fmt::Debug,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InspectingBackend")
            .field("inner", &self.inner)
            .field("connected", &self.client.is_some())
            .finish()
    }
}

impl<B> InspectingBackend<B> {
    pub fn new(inner: B) -> Self {
        Self {
            inner,
            client: None,
            pending_capture: None,
            active_root: None,
            last_target: None,
            placeholder_session: PlaySessionId::fresh(),
        }
    }

    fn sync_client(&mut self) {
        let Some(root) = &self.active_root else {
            return;
        };
        let target = registry().lock().unwrap().get(root).cloned();
        let Some(target) = target else {
            return;
        };
        let needs_reconnect = match &self.last_target {
            Some((ep, tok)) => ep != &target.endpoint || tok != &target.token,
            None => true,
        };
        if needs_reconnect || self.client.is_none() {
            self.pending_capture = None;
            self.last_target = Some((target.endpoint.clone(), target.token.clone()));
            let opts = RemoteClientOptions::default()
                .with_connect_timeout(Duration::from_secs(60))
                .with_request_timeout(Duration::from_secs(60))
                .with_stall_timeout(target.stall_timeout)
                .with_reconnect(Duration::from_millis(20));
            self.client = Some(RemoteInspectionClient::connect_with_options(
                target.endpoint,
                target.token,
                opts,
            ));
        }
    }
}

impl<B: PlayModeBackend> PlayModeBackend for InspectingBackend<B> {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        self.inner.set_viewport(viewport)
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        self.inner.set_present(present)
    }

    fn share_frame_slots(&mut self, slots: SharedFrameSlots) -> Result<(), PlayError> {
        self.inner.share_frame_slots(slots)
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let result = self.inner.enter(start)?;
        self.placeholder_session = PlaySessionId::fresh();
        self.active_root = Some(canonical_root(start.project_root));
        self.last_target = None;
        self.pending_capture = None;
        self.client = None;
        self.sync_client();
        Ok(result)
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.inner.step(frames)
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.pending_capture = None;
        self.client = None;
        self.last_target = None;
        self.active_root = None;
        self.inner.exit()
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.inner.snapshot()
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
        self.inner.ui_canvas_snapshots()
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        self.inner.snapshot_since(query)
    }

    fn camera_status(&self) -> Option<String> {
        self.inner.camera_status()
    }

    fn cursor(&self) -> PlayCursor {
        self.inner.cursor()
    }

    fn text_input(&self) -> PlayTextInput {
        self.inner.text_input()
    }

    fn input_state_since(&mut self, query: PlayInputQuery) -> Result<PlayInputDiff, PlayError> {
        self.inner.input_state_since(query)
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        self.inner.input_state()
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        self.inner.send_command(script, field, value)
    }

    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        self.inner.send_input(input)
    }

    fn render_frame(
        &mut self,
        world: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        self.inner.render_frame(world, project_root, width, height, output)
    }

    fn bake_nav_mesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        self.inner.bake_nav_mesh(vertices, indices, params)
    }

    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        self.inner.apply_node(node, edit)
    }

    fn delete_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<(), PlayError> {
        self.inner.delete_nodes(ids)
    }

    fn duplicate_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<Vec<uuid::Uuid>, PlayError> {
        self.inner.duplicate_nodes(ids)
    }

    fn reload_scripts(&mut self, project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        self.inner.reload_scripts(project_root)
    }

    fn refresh_imports(&mut self) -> Result<(), PlayError> {
        self.inner.refresh_imports()
    }

    fn set_run_mode(&mut self, mode: PlayRunMode) -> Result<(), PlayError> {
        self.inner.set_run_mode(mode)
    }

    fn poll(&mut self, world: Option<PlayWorldQuery>) -> Result<PlayProgress, PlayError> {
        self.inner.poll(world)
    }

    fn target_frame_rate(&self) -> Option<u32> {
        self.inner.target_frame_rate()
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        let client = self.client.as_ref()?;
        client.session().or_else(|| {
            (client.is_auth_refused() || client.status() == ConnectionStatus::Stalled)
                .then_some(self.placeholder_session)
        })
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        self.sync_client();
        let Some(client) = &self.client else {
            return Err(InspectionUnavailable::NoSession);
        };
        if client.is_auth_refused() {
            return Err(InspectionUnavailable::ProviderFailed {
                domain: request.domain,
                detail: client.last_error().unwrap_or_else(|| "invalid bearer token".to_owned()),
            });
        }
        match client.status() {
            ConnectionStatus::Stalled => {
                return Err(InspectionUnavailable::ProviderFailed {
                    domain: request.domain,
                    detail: "The game's audio is not answering.".to_owned(),
                });
            }
            ConnectionStatus::Disconnected | ConnectionStatus::Refused => {
                self.pending_capture = None;
                return Err(InspectionUnavailable::SessionEnded {
                    detail: client
                        .last_error()
                        .unwrap_or_else(|| "Connecting to the game's audio.".to_owned()),
                });
            }
            ConnectionStatus::Connecting => {
                return Err(InspectionUnavailable::NoSession);
            }
            ConnectionStatus::Connected => {}
        }

        let domain = request.domain.clone();
        if self.pending_capture.is_none() {
            self.pending_capture = Some(client.try_capture(request)?);
        }
        let deadline = std::time::Instant::now() + CAPTURE_WAIT_SLICE;
        loop {
            if let Some(pending) = &self.pending_capture {
                match pending.try_recv() {
                    Ok(Some(reply)) => {
                        self.pending_capture = None;
                        return reply;
                    }
                    Err(unavailable) => {
                        self.pending_capture = None;
                        return Err(unavailable);
                    }
                    Ok(None) => {}
                }
            }
            if std::time::Instant::now() >= deadline {
                return Err(InspectionUnavailable::ProviderFailed {
                    domain,
                    detail: "Connecting to the game's audio.".to_owned(),
                });
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn inspection_command(&mut self, request: InspectionRequest) -> InspectionReply {
        self.sync_client();
        let Some(client) = &self.client else {
            return Err(InspectionUnavailable::NoSession);
        };
        let pending = client.try_command(request)?;
        pending.recv_timeout(COMMAND_TIMEOUT)
    }

    fn is_active(&self) -> bool {
        self.inner.is_active()
    }

    fn scripts_loaded(&self) -> bool {
        self.inner.scripts_loaded()
    }
}
