//! The running world as the editor's panels read it, sent as what changed.
//!
//! A session holds a [`PlayWorldTracker`] that remembers what it last sent,
//! and the editor holds a [`PlayWorldMirror`] that rebuilds the world from
//! the diffs. A diff names the revision it brings the mirror to, so a mirror
//! that missed one, or a session that started over, is answered with the
//! whole world instead.
//!
//! Only the node the Inspector shows travels whole. Every other node travels
//! as its outline: its place in the tree, its transform, and its component
//! and script keys with their enable bits, which is what the Hierarchy and
//! the scene view read.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use acacia_binary::Value;
use acacia_node::{COMPONENT_METADATA_TABLE, NodeData};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::PlayUICanvasSnapshot;

/// What of the running world the editor shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayWorldView {
    /// The node the Inspector shows, which travels with every field.
    pub inspect: Option<Uuid>,
    /// Whether the UI canvases travel too, for a view that draws the world.
    pub ui_canvases: bool,
}

/// A request for what changed since the mirror's `since` revision; 0 asks for
/// the whole world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayWorldQuery {
    pub since: u64,
    pub view: PlayWorldView,
}

/// What changed in the running world since a revision.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct PlayWorldDiff {
    /// The revision this diff brings the mirror to.
    pub revision: u64,
    /// The diff holds the whole world, and the mirror drops what it had.
    pub reset: bool,
    /// The nodes that are new or changed, in the world's order.
    pub nodes: Vec<NodeData>,
    /// The nodes that left the world.
    pub removed: Vec<Uuid>,
    /// The UI canvases, when they were asked for and changed.
    pub ui_canvases: Option<Vec<PlayUICanvasSnapshot>>,
}

impl PlayWorldDiff {
    /// The whole world, for a session that keeps no record of what it sent.
    pub fn whole(query: PlayWorldQuery, nodes: Vec<NodeData>, ui_canvases: Option<Vec<PlayUICanvasSnapshot>>) -> Self {
        Self {
            revision: query.since + 1,
            reset: true,
            nodes,
            removed: Vec::new(),
            ui_canvases,
        }
    }

    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        !self.reset && self.nodes.is_empty() && self.removed.is_empty() && self.ui_canvases.is_none()
    }
}

/// What a session last sent the editor, so it can send only what changed.
#[derive(Debug, Default)]
pub struct PlayWorldTracker {
    revision: u64,
    sent: BTreeMap<Uuid, NodeData>,
    /// The node that was last sent with every field.
    inspected: Option<Uuid>,
    ui_canvases: Option<Vec<PlayUICanvasSnapshot>>,
}

impl PlayWorldTracker {
    /// The nodes [`diff_changed`](Self::diff_changed) needs whether they
    /// changed or not, because their fields travel or did last time. `None`
    /// when `query` is answered with the whole world, by
    /// [`diff`](Self::diff).
    pub fn fields_read(&self, query: PlayWorldQuery) -> Option<Vec<Uuid>> {
        (!self.starts_over(query)).then(|| self.inspected.into_iter().chain(query.view.inspect).collect())
    }

    fn starts_over(&self, query: PlayWorldQuery) -> bool {
        query.since == 0 || query.since != self.revision
    }

    /// The diff from what the editor holds to `nodes`, the whole running
    /// world, and `ui_canvases` when the view asks for them.
    pub fn diff(
        &mut self,
        query: PlayWorldQuery,
        nodes: Vec<NodeData>,
        ui_canvases: Option<Vec<PlayUICanvasSnapshot>>,
    ) -> PlayWorldDiff {
        let reset = self.starts_over(query);
        if reset {
            self.sent.clear();
            self.ui_canvases = None;
        }
        let live: HashSet<Uuid> = nodes.iter().map(|node| node.id).collect();
        let removed = self.sent.keys().filter(|id| !live.contains(id)).copied().collect();
        self.send(query, reset, nodes, removed, ui_canvases)
    }

    /// [`diff`](Self::diff) from the nodes that may have changed, in the
    /// world's order, and those that left it. `nodes` holds every node that
    /// differs from what was sent and all that
    /// [`fields_read`](Self::fields_read) names and the world has.
    pub fn diff_changed(
        &mut self,
        query: PlayWorldQuery,
        nodes: Vec<NodeData>,
        mut removed: Vec<Uuid>,
        ui_canvases: Option<Vec<PlayUICanvasSnapshot>>,
    ) -> PlayWorldDiff {
        removed.sort_unstable();
        self.send(query, false, nodes, removed, ui_canvases)
    }

    fn send(
        &mut self,
        query: PlayWorldQuery,
        reset: bool,
        nodes: Vec<NodeData>,
        removed: Vec<Uuid>,
        ui_canvases: Option<Vec<PlayUICanvasSnapshot>>,
    ) -> PlayWorldDiff {
        self.inspected = query.view.inspect;
        let mut diff = PlayWorldDiff {
            revision: self.revision,
            reset,
            ..PlayWorldDiff::default()
        };
        for node in nodes {
            let node = if query.view.inspect == Some(node.id) {
                node
            } else {
                outline(node)
            };
            if self.sent.get(&node.id) != Some(&node) {
                self.sent.insert(node.id, node.clone());
                diff.nodes.push(node);
            }
        }
        diff.removed = removed
            .into_iter()
            .filter(|id| self.sent.remove(id).is_some())
            .collect();
        if let Some(canvases) = ui_canvases
            && self.ui_canvases.as_ref() != Some(&canvases)
        {
            self.ui_canvases = Some(canvases.clone());
            diff.ui_canvases = Some(canvases);
        }
        if !diff.is_empty() {
            self.revision += 1;
            diff.revision = self.revision;
        }
        diff
    }
}

/// The running world rebuilt from diffs, in the order the session sent it.
#[derive(Clone, Debug, Default)]
pub struct PlayWorldMirror {
    revision: u64,
    nodes: Arc<Vec<NodeData>>,
    index: HashMap<Uuid, usize>,
    ui_canvases: Arc<Vec<PlayUICanvasSnapshot>>,
}

impl PlayWorldMirror {
    /// The revision the mirror holds; 0 until it holds a world.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn nodes(&self) -> &Arc<Vec<NodeData>> {
        &self.nodes
    }

    pub fn ui_canvases(&self) -> &Arc<Vec<PlayUICanvasSnapshot>> {
        &self.ui_canvases
    }

    /// Apply `diff`, and say whether the world the mirror holds changed. A
    /// mirror that held no world before holds one now.
    pub fn apply(&mut self, diff: PlayWorldDiff) -> bool {
        let held_world = self.revision != 0;
        self.revision = diff.revision;
        if diff.reset {
            let canvases_changed = diff
                .ui_canvases
                .as_ref()
                .is_some_and(|canvases| *canvases != *self.ui_canvases);
            if held_world && *self.nodes == diff.nodes && !canvases_changed {
                return false;
            }
            self.nodes = Arc::new(diff.nodes);
            self.ui_canvases = Arc::new(diff.ui_canvases.unwrap_or_default());
            self.index = index_of(&self.nodes);
            return true;
        }
        if diff.is_empty() {
            return false;
        }
        let nodes = Arc::make_mut(&mut self.nodes);
        if !diff.removed.is_empty() {
            let removed: HashSet<Uuid> = diff.removed.into_iter().collect();
            nodes.retain(|node| !removed.contains(&node.id));
            self.index.clear();
        }
        if self.index.is_empty() {
            self.index = index_of(nodes);
        }
        for node in diff.nodes {
            match self.index.get(&node.id) {
                Some(&at) => nodes[at] = node,
                None => {
                    self.index.insert(node.id, nodes.len());
                    nodes.push(node);
                }
            }
        }
        if let Some(canvases) = diff.ui_canvases {
            self.ui_canvases = Arc::new(canvases);
        }
        true
    }
}

fn index_of(nodes: &[NodeData]) -> HashMap<Uuid, usize> {
    nodes.iter().enumerate().map(|(at, node)| (node.id, at)).collect()
}

/// `node` as the Hierarchy and the scene view read it: its components and
/// scripts keep their keys and enable bits but not their fields.
pub(crate) fn outline(mut node: NodeData) -> NodeData {
    for table in [&mut node.components, &mut node.scripts] {
        for value in table.values_mut() {
            if let Value::Table(owner) = value {
                owner.retain(|key, _| key == COMPONENT_METADATA_TABLE);
            }
        }
    }
    node.refs = Default::default();
    node.overrides = None;
    node
}
