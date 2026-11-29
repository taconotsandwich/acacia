//! Nested regions: where the graph view stands among the document's parent links,
//! what lands there, and moving nodes from one region to another.

use std::collections::HashSet;

use acacia_graph::{GRAPH_SOURCE_TYPE, GraphDocument, GraphFragment, GraphId};

use super::*;
use acacia_editor::session::EditorCommandStatus;

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// Whether `node` holds a nested region to enter: its kind is a parent the
    /// schema names, or for a domain no editor declares, it has children.
    pub fn graph_node_holds_region(&self, node: &str) -> bool {
        let (Ok(id), Some(session)) = (node.parse::<NodeId>(), self.graph().session.as_ref())
        else {
            return false;
        };
        let graph = session.source().graph();
        let Some(model) = graph.node(id) else {
            return false;
        };
        match self.graph().schemas.get(&graph.domain.key) {
            Some(schema) => schema.holds_region(&model.kind),
            None => !graph.children(Some(id)).is_empty(),
        }
    }

    /// The asset holding the document `graph` and the document as saved, leaving
    /// the open Graph as it is.
    pub fn find_graph_document(
        &self,
        graph: &str,
    ) -> Result<Option<(String, GraphDocument)>, GraphAuthoringError> {
        let id = graph
            .parse::<GraphId>()
            .map_err(|_| GraphAuthoringError::InvalidElementId(graph.to_string()))?;
        Ok(self.graph_document_held(id))
    }

    fn graph_document_held(&self, graph: GraphId) -> Option<(String, GraphDocument)> {
        self.editor()
            .editor_state()
            .assets()
            .iter()
            .filter(|asset| asset.data_type_name.as_deref() == Some(GRAPH_SOURCE_TYPE))
            .find_map(|asset| {
                let (_, _, source) =
                    project::open_graph_asset_source(self.editor().editor_state(), &asset.id)
                        .ok()?;
                (source.graph().id == graph).then(|| (asset.id.clone(), source.into_graph()))
            })
    }

    fn region_below(&self, node: &str) -> Result<Vec<NodeId>, GraphAuthoringError> {
        let session = self
            .graph()
            .session
            .as_ref()
            .ok_or(GraphAuthoringError::NoOpenGraph)?;
        let id = node
            .parse::<NodeId>()
            .map_err(|_| GraphAuthoringError::InvalidElementId(node.to_string()))?;
        let model = session
            .source()
            .graph()
            .node(id)
            .ok_or_else(|| GraphAuthoringError::InvalidElementId(node.to_string()))?;
        if model.parent != session.region() {
            return Err(GraphAuthoringError::InvalidEdit(format!(
                "node {id} is not in the region the view stands in"
            )));
        }
        if !self.graph_node_holds_region(node) {
            return Err(GraphAuthoringError::InvalidEdit(format!(
                "node {id} holds no nested region"
            )));
        }
        let mut path = session.region_path().to_vec();
        path.push(id);
        Ok(path)
    }

    /// Whether the schema lets `node` move into `parent` by dropping it there.
    pub fn graph_node_accepts(&self, parent: &str, node: &str) -> bool {
        let (Ok(parent), Ok(node), Some(session)) = (
            parent.parse::<NodeId>(),
            node.parse::<NodeId>(),
            self.graph().session.as_ref(),
        ) else {
            return false;
        };
        let graph = session.source().graph();
        let (Some(parent), Some(node), Some(schema)) = (
            graph.node(parent),
            graph.node(node),
            self.graph().schemas.get(&graph.domain.key),
        ) else {
            return false;
        };
        !graph.subtree(node.id).contains(&parent.id)
            && schema
                .node_kind(&node.kind.key)
                .is_some_and(|kind| kind.allows_parent(Some(&parent.kind)))
    }

    fn region_move(
        &self,
        node: &str,
        parent: Option<&str>,
    ) -> Result<Vec<GraphCommand>, GraphAuthoringError> {
        let graph = self
            .graph()
            .session
            .as_ref()
            .ok_or(GraphAuthoringError::NoOpenGraph)?
            .source()
            .graph();
        let resolve = |id: &str| {
            id.parse()
                .ok()
                .and_then(|id| graph.node(id))
                .ok_or_else(|| GraphAuthoringError::InvalidElementId(id.to_string()))
        };
        let moved = resolve(node)?;
        let target = parent.map(resolve).transpose()?;
        if moved.parent == target.map(|target| target.id) {
            return Ok(Vec::new());
        }
        if let Some(schema) = self.graph().schemas.get(&graph.domain.key) {
            let allowed = schema
                .node_kind(&moved.kind.key)
                .is_some_and(|kind| kind.allows_parent(target.map(|target| &target.kind)));
            if !allowed {
                return Err(GraphAuthoringError::InvalidEdit(format!(
                    "node kind '{}' cannot stand there",
                    moved.kind.key
                )));
            }
        }
        let subtree = graph.subtree(moved.id);
        let mut commands = graph
            .edges
            .iter()
            .filter(|edge| subtree.contains(&edge.from.node) != subtree.contains(&edge.to.node))
            .map(|edge| GraphCommand::Disconnect { edge: edge.id })
            .collect::<Vec<_>>();
        commands.extend(
            graph
                .groups
                .iter()
                .filter(|group| group.members.contains(&moved.id))
                .map(|group| GraphCommand::RemoveFromGroup {
                    group: group.id,
                    nodes: vec![moved.id],
                }),
        );
        commands.push(GraphCommand::SetNodeParent {
            node: moved.id,
            parent: target.map(|target| target.id),
            order: self.next_child_order(graph, target),
        });
        Ok(commands)
    }

    /// Where a new last child of `parent` stands, when its children are ordered.
    pub(super) fn next_child_order(
        &self,
        graph: &GraphDocument,
        parent: Option<&GraphNode>,
    ) -> Option<i32> {
        let parent = parent?;
        self.graph()
            .schemas
            .get(&graph.domain.key)?
            .orders_children(&parent.kind)
            .then(|| {
                graph
                    .children(Some(parent.id))
                    .iter()
                    .filter_map(|child| child.order)
                    .max()
                    .map_or(0, |last| last + 1)
            })
    }

    /// The new order of a parent's children once `node`, whose siblings stand
    /// ordered, moves to height `y`: it goes before the first sibling below it.
    pub(super) fn reorder_after_move(&self, node: NodeId, y: f32) -> Option<GraphCommand> {
        let graph = self.graph().session.as_ref()?.source().graph();
        let parent = graph.node(graph.node(node)?.parent?)?;
        if !self
            .graph()
            .schemas
            .get(&graph.domain.key)?
            .orders_children(&parent.kind)
        {
            return None;
        }
        let siblings = graph
            .children(Some(parent.id))
            .into_iter()
            .filter(|child| child.id != node)
            .collect::<Vec<_>>();
        let index = siblings
            .iter()
            .position(|sibling| sibling.position[1] > y)
            .unwrap_or(siblings.len());
        let mut children = siblings
            .iter()
            .map(|sibling| sibling.id)
            .collect::<Vec<_>>();
        children.insert(index, node);
        Some(GraphCommand::ReorderChildren {
            parent: parent.id,
            children,
        })
    }

    /// `fragment` as it lands in the region the view stands in, and that
    /// region's node. Its top nodes must be allowed there, and they stand after
    /// any ordered children, keeping the order they had among themselves.
    pub(super) fn fragment_for_region(
        &self,
        mut fragment: GraphFragment,
    ) -> Result<(GraphFragment, Option<NodeId>), GraphAuthoringError> {
        let session = self
            .graph()
            .session
            .as_ref()
            .ok_or(GraphAuthoringError::NoOpenGraph)?;
        let graph = session.source().graph();
        let parent = session.region().and_then(|region| graph.node(region));
        if let Some(schema) = self.graph().schemas.get(&graph.domain.key) {
            for node in fragment_top_nodes(&fragment) {
                let refused = schema
                    .node_kind(&node.kind.key)
                    .is_some_and(|kind| !kind.allows_parent(parent.map(|parent| &parent.kind)));
                if refused {
                    return Err(GraphAuthoringError::InvalidEdit(format!(
                        "node kind '{}' cannot stand in this region",
                        node.kind.key
                    )));
                }
            }
        }
        let mut top = fragment_top_nodes(&fragment)
            .map(|node| (node.order.unwrap_or(i32::MAX), node.id))
            .collect::<Vec<_>>();
        top.sort();
        let first = self.next_child_order(graph, parent);
        for (index, (_, id)) in top.into_iter().enumerate() {
            if let Some(node) = fragment.nodes.iter_mut().find(|node| node.id == id) {
                node.order = first.map(|first| first + index as i32);
            }
        }
        Ok((fragment, parent.map(|parent| parent.id)))
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    /// Stand the view in the nested region of `node`, directly inside the
    /// region it stands in now.
    pub fn enter_graph_region(&mut self, node: &str) -> EditorCommandResult {
        let region = self.region_below(node);
        match region {
            Ok(region) => self.stand_in_graph_region(region),
            Err(error) => self.report_graph_error("Graph region change failed", error),
        }
    }

    /// Stand the view in the region around the one it stands in.
    pub fn leave_graph_region(&mut self) -> EditorCommandResult {
        let Some(session) = self.graph().session.as_ref() else {
            return self.report_graph_error(
                "Graph region change failed",
                GraphAuthoringError::NoOpenGraph,
            );
        };
        let path = session.region_path();
        let Some(depth) = path.len().checked_sub(1) else {
            return no_region_change();
        };
        self.navigate_graph_region(depth)
    }

    /// Stand the view `depth` steps into the path it stands on, 0 being the top
    /// level.
    pub fn navigate_graph_region(&mut self, depth: usize) -> EditorCommandResult {
        let Some(session) = self.graph().session.as_ref() else {
            return self.report_graph_error(
                "Graph region change failed",
                GraphAuthoringError::NoOpenGraph,
            );
        };
        let Some(path) = session.region_path().get(..depth).map(<[NodeId]>::to_vec) else {
            return self.report_graph_error(
                "Graph region change failed",
                GraphAuthoringError::InvalidEdit(format!("the view is not {depth} regions deep")),
            );
        };
        self.stand_in_graph_region(path)
    }

    /// Show `node` of the document `graph`: open the asset holding that document
    /// when another Graph is open, stand the view in the region holding the node,
    /// then select and frame it.
    pub fn reveal_graph_node(&mut self, graph: &str, node: &str) -> EditorCommandResult {
        let (Ok(graph_id), Ok(node_id)) = (graph.parse::<GraphId>(), node.parse::<NodeId>()) else {
            return self.report_graph_error(
                "Graph navigation failed",
                GraphAuthoringError::InvalidElementId(format!("{graph} / {node}")),
            );
        };
        let open = self
            .graph()
            .session
            .as_ref()
            .is_some_and(|session| session.source().graph().id == graph_id);
        if !open {
            let Some((asset, _)) = self.graph_document_held(graph_id) else {
                return self.report_graph_error(
                    "Graph navigation failed",
                    GraphAuthoringError::InvalidEdit(format!(
                        "no Graph asset of this project holds document {graph_id}"
                    )),
                );
            };
            let opened = self.open_graph_asset(&asset);
            if opened.status == EditorCommandStatus::Failed {
                return opened;
            }
        }
        let region = self.graph().session.as_ref().and_then(|session| {
            let document = session.source().graph();
            let mut parent = document.node(node_id)?.parent;
            let mut region = Vec::new();
            while let Some(id) = parent {
                region.push(id);
                parent = document.node(id).and_then(|node| node.parent);
            }
            region.reverse();
            Some(region)
        });
        let Some(region) = region else {
            return self.report_graph_error(
                "Graph navigation failed",
                GraphAuthoringError::InvalidElementId(node.to_string()),
            );
        };
        self.stand_in_graph_region(region);
        let selected = self.select_graph_element_by_id("node", node, false);
        if selected.status == EditorCommandStatus::Failed {
            return selected;
        }
        self.frame_graph_selection()
    }

    fn stand_in_graph_region(&mut self, region: Vec<NodeId>) -> EditorCommandResult {
        let Some(session) = self.graph_mut().session.as_mut() else {
            return self.report_graph_error(
                "Graph region change failed",
                GraphAuthoringError::NoOpenGraph,
            );
        };
        if session.region_path() == region {
            return no_region_change();
        }
        session.stand_in_region(region);
        EditorCommandResult::succeeded(
            "Graph region changed.",
            "graph",
            vec![EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
        )
    }

    /// Move `node`, and everything inside it, into `parent`, or to the top level
    /// for `None`, as one edit. Regions see only their own nodes, so the edges it
    /// has to nodes it leaves behind disconnect, and it leaves its groups.
    pub fn move_graph_node_to_region(
        &mut self,
        node: &str,
        parent: Option<&str>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        match self.region_move(node, parent) {
            Ok(commands) => self.apply_graph_commands("Move Graph node to region", commands),
            Err(error) => (
                self.report_graph_error("Graph node move failed", error),
                None,
            ),
        }
    }

    /// Move `node` out to the region around the one it stands in.
    pub fn move_graph_node_out(
        &mut self,
        node: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let parent = self.graph().session.as_ref().and_then(|session| {
            let graph = session.source().graph();
            graph.node(node.parse().ok()?)?.parent
        });
        let around = parent
            .and_then(|parent| {
                let graph = self.graph().session.as_ref()?.source().graph();
                Some(graph.node(parent)?.parent)
            })
            .flatten();
        self.move_graph_node_to_region(node, around.map(|id| id.to_string()).as_deref())
    }
}

/// The nodes of `fragment` whose parents it does not hold.
pub(super) fn fragment_top_nodes(fragment: &GraphFragment) -> impl Iterator<Item = &GraphNode> {
    let held = fragment
        .nodes
        .iter()
        .map(|node| node.id)
        .collect::<HashSet<_>>();
    fragment
        .nodes
        .iter()
        .filter(move |node| !node.parent.is_some_and(|parent| held.contains(&parent)))
}

fn no_region_change() -> EditorCommandResult {
    EditorCommandResult::no_op(
        "The Graph view already stands in that region.",
        "graph",
        Vec::new(),
    )
}
