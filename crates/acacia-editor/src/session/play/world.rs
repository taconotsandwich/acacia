//! The running world as the Hierarchy, the Inspector and the scene view read
//! it, kept in step with the session through diffs.
//!
//! The editor asks for the world while a panel shows it, or an explicit edit
//! needs its complete target.
//! A step asks with the step itself, and a session that does not advance
//! is asked only when a panel wants what the editor does not hold. A
//! session on a loop of its own advances with no step, so what the editor
//! holds of it may be behind once that loop stops.

use std::sync::Arc;

use acacia_node::NODE_FILE_FORMAT;

use crate::play::{PlayWorldDiff, PlayWorldMirror, PlayWorldQuery, PlayWorldView};
use crate::state::Node;

use super::{PlayDomain, PlayFrame};

/// The editor's copy of the running world.
#[derive(Debug, Default)]
pub(super) struct PlayWorld {
    mirror: PlayWorldMirror,
    /// The mirror's nodes as the panels read them, rebuilt when it changes.
    nodes: Arc<Vec<Node>>,
    /// What the panels shown now read of the world, or `None` while none of
    /// them is shown.
    view: Option<PlayWorldView>,
    /// The view the mirror was last brought up to date for.
    fetched: Option<PlayWorldView>,
    /// The world may have moved on since the mirror was brought up to date.
    stale: bool,
    /// The camera the session draws its own frames with, as it last
    /// described it.
    camera_status: Option<String>,
    /// Rises with every change to the world the editor holds, and never
    /// falls, so a surface can tell whether it drew the newest one.
    generation: u64,
}

impl PlayWorld {
    /// What to ask the session for, while a panel shows the world.
    fn query(&self) -> Option<PlayWorldQuery> {
        self.view.map(|view| PlayWorldQuery {
            since: self.mirror.revision(),
            view,
        })
    }

    fn wants_fetch(&self) -> bool {
        self.view.is_some() && (self.stale || self.fetched != self.view)
    }

    /// Take what the session answered to `query`, and say whether the world
    /// the editor holds changed.
    fn accept(&mut self, view: PlayWorldView, diff: PlayWorldDiff) -> bool {
        self.fetched = Some(view);
        self.stale = false;
        if !self.mirror.apply(diff) {
            return false;
        }
        self.nodes = Arc::new(
            self.mirror
                .nodes()
                .iter()
                .map(|node| Node::from_node_data(node.clone(), NODE_FILE_FORMAT))
                .collect(),
        );
        self.generation += 1;
        true
    }

    /// Drop the world of a session that ended or started over.
    fn reset(&mut self) {
        let held_world = self.mirror.revision() != 0;
        self.mirror = PlayWorldMirror::default();
        self.nodes = Arc::default();
        self.fetched = None;
        self.stale = false;
        self.camera_status = None;
        if held_world {
            self.generation += 1;
        }
    }
}

impl PlayDomain {
    /// Say what of the running world the panels shown now read.
    pub(super) fn set_world_view(&mut self, view: Option<PlayWorldView>) {
        self.world.view = view;
    }

    /// Bring the editor's copy of the running world up to date for a panel
    /// that reads what the editor does not hold yet, and say whether it
    /// changed. A session that advances, its own loop running included, does
    /// this as it steps.
    pub(super) fn sync_world(&mut self) -> Result<bool, String> {
        if !matches!(
            self.session_state,
            crate::play::PlaySessionState::Playing | crate::play::PlaySessionState::Paused
        ) || !self.world.wants_fetch()
        {
            return Ok(false);
        }
        let query = self.world.query().expect("a view wants the world");
        self.read_world(query.view)
    }

    pub(super) fn refresh_world(&mut self) -> Result<bool, String> {
        self.read_world(self.world.view.unwrap_or_default())
    }

    pub(super) fn read_world(&mut self, view: PlayWorldView) -> Result<bool, String> {
        if !self.session_state.is_active() {
            return Err("No active play session.".to_string());
        }
        let query = PlayWorldQuery {
            since: self.world.mirror.revision(),
            view,
        };
        let backend = self
            .backend
            .as_mut()
            .ok_or_else(|| "No play backend is installed.".to_string())?;
        let diff = backend
            .snapshot_since(query)
            .map_err(|error| format!("Play world update failed: {error}"))?;
        Ok(self.world.accept(query.view, diff))
    }

    pub(super) fn node_for_edit(&mut self, id: &str) -> Result<Node, String> {
        if !self.world.stale {
            if let Some(node) = self.inspected_live_node(id) {
                return Ok(node.clone());
            }
        }
        let inspect = id
            .parse::<uuid::Uuid>()
            .map_err(|error| format!("Invalid node id: {error}"))?;
        self.read_world(PlayWorldView {
            inspect: Some(inspect),
            ui_canvases: false,
        })?;
        self.inspected_live_node(id)
            .cloned()
            .ok_or_else(|| "the running node no longer exists".to_string())
    }

    /// What to ask a step for, while a panel shows the world.
    pub(super) fn world_query(&self) -> Option<PlayWorldQuery> {
        self.world.query()
    }

    /// Take what a step that asked `query` heard of the world, and say
    /// whether the world the editor holds changed.
    pub(super) fn accept_stepped_world(
        &mut self,
        query: Option<PlayWorldQuery>,
        world: Option<Result<PlayWorldDiff, String>>,
        camera_status: Option<String>,
    ) -> Result<bool, String> {
        if camera_status.is_some() {
            self.world.camera_status = camera_status;
        }
        match (query, world) {
            (Some(query), Some(Ok(diff))) => Ok(self.world.accept(query.view, diff)),
            (_, Some(Err(error))) => {
                self.world.stale = true;
                Err(format!("Play world update failed: {error}"))
            }
            // A step that did not ask, or a session that did not answer,
            // leaves the world it moved on unread.
            _ => {
                self.world.stale = true;
                Ok(false)
            }
        }
    }

    /// A live edit or a command may change the world without a step.
    pub(super) fn world_may_change(&mut self) {
        self.world.stale = true;
    }

    pub(super) fn reset_world(&mut self) {
        self.world.reset();
        self.input.reset();
    }

    /// The whole running world with its UI canvases, read now, for a
    /// surface that draws it outside a tick; and whether the world the
    /// editor holds changed.
    pub(super) fn fetch_frame(&mut self) -> Result<(PlayFrame, bool), String> {
        if !self.session_state.is_active() {
            return Err("No active play session.".to_string());
        }
        let view = PlayWorldView {
            ui_canvases: true,
            ..self.world.view.unwrap_or_default()
        };
        let query = PlayWorldQuery {
            since: self.world.mirror.revision(),
            view,
        };
        let backend = self
            .backend
            .as_mut()
            .ok_or_else(|| "No play backend is installed.".to_string())?;
        let diff = backend
            .snapshot_since(query)
            .map_err(|error| format!("Play snapshot failed: {error}"))?;
        let changed = self.world.accept(view, diff);
        let frame = self
            .live_frame()
            .expect("the editor holds the world it just read");
        Ok((frame, changed))
    }

    /// The running world for a surface that draws it, once the editor holds
    /// one.
    pub(super) fn live_frame(&self) -> Option<PlayFrame> {
        (self.session_state.is_active() && self.world.mirror.revision() != 0).then(|| PlayFrame {
            generation: self.world.generation,
            live: Arc::clone(self.world.mirror.nodes()),
            ui_canvases: Arc::clone(self.world.mirror.ui_canvases()),
        })
    }

    /// The running world as the Hierarchy lists it, once the editor holds
    /// one.
    pub(super) fn live_nodes(&self) -> Option<Arc<Vec<Node>>> {
        (self.session_state.is_active() && self.world.mirror.revision() != 0)
            .then(|| Arc::clone(&self.world.nodes))
    }

    /// The running node `id`, with every field, while the Inspector shows it.
    pub(super) fn inspected_live_node(&self, id: &str) -> Option<&Node> {
        let inspected = self.world.fetched?.inspect?;
        if !self.session_state.is_active() || inspected.to_string() != id {
            return None;
        }
        self.world.nodes.iter().find(|node| node.id == id)
    }

    pub(super) fn camera_status(&self) -> Option<&str> {
        self.world
            .camera_status
            .as_deref()
            .filter(|_| self.session_state.is_active())
    }
}
