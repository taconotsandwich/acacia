use acacia_node::validate_dimension_edge_kinds;

use super::node_instances::{build_expansion, resolve_node_asset};
use super::node_model::resolve_node_data_dimension;
use super::node_placement::DimensionEdgeFraming;
use super::node_validation::{truncate_utf8, validate_node_graph, validate_node_name};
use super::{
    dimension_label, EditorState, EditorStateError, Node, NodeDimension, MAX_NODE_NAME_LEN,
};

impl EditorState {
    /// Rebuild [`Self::expanded_nodes`] and [`Self::expansion`] from the authored
    /// [`Self::nodes`], materializing any node instances. Cheap identity
    /// rebuild when no instances are present.
    pub(super) fn rebuild_expanded(&mut self) {
        let authored = self.nodes.clone();
        let project_path = self.project_path.clone();
        let mut sources = std::mem::take(&mut self.node_asset_sources);
        let expansion_result = build_expansion(
            &authored,
            &project_path,
            &mut sources,
            self.component_manifest.as_ref(),
        );
        self.node_asset_sources = sources;
        match expansion_result {
            Ok((expanded, expansion, failures)) => {
                self.expanded_nodes = expanded;
                self.expansion = expansion;
                for failure in failures {
                    self.report_error_once(
                        format!(
                            "node-instance:{}:{}",
                            failure.node_id,
                            failure.discriminator()
                        ),
                        format!(
                            "Node instance expansion failed for node '{}': {}",
                            failure.node_id, failure.reason
                        ),
                        "node-instance",
                    );
                }
            }
            Err(error) => {
                self.expanded_nodes.clear();
                self.expansion.clear();
                self.report_error(
                    format!("Node instance expansion failed: {error}"),
                    "node-instance",
                );
            }
        }
    }

    /// The expanded world view (node instances materialized). Equals the
    /// authored nodes when no instances are present.
    pub fn expanded_nodes(&self) -> &[Node] {
        &self.expanded_nodes
    }

    pub(super) fn validate_world_graph(&self) -> Result<(), EditorStateError> {
        validate_node_graph(&self.nodes)
    }

    /// Dimension of the node with `id`, or [`NodeDimension::D3`] if no such node
    /// exists (callers only pass ids that resolve; the default keeps the helper
    /// total). Returns the node's explicit, authoritative kind.
    pub(super) fn node_dimension_for_id(&self, id: &str) -> NodeDimension {
        self.nodes
            .iter()
            .find(|node| node.id == id)
            .map(Node::dimension)
            .unwrap_or(NodeDimension::D3)
    }

    /// Resolve the nearest frameable node for a Frame-Selected request on `id`.
    ///
    /// A 2D or 3D node frames itself. A general node has no transform and cannot
    /// be framed, so this walks up its parent chain to the nearest dimensional
    /// ancestor and returns that id. It returns `None` when `id` is unknown or
    /// when no dimensional node exists on the chain (a general-rooted file of pure
    /// logic) -- the viewport then no-ops with a status. A cycle guard bounds the
    /// walk defensively.
    pub fn frameable_node_id(&self, id: &str) -> Option<String> {
        let mut current = self.nodes.iter().find(|node| node.id == id)?;
        let mut guard = self.nodes.len() + 1;
        loop {
            if current.dimension() != NodeDimension::General {
                return Some(current.id.clone());
            }
            let parent_id = current.parent_id.as_deref()?;
            current = self.nodes.iter().find(|node| node.id == parent_id)?;
            guard = guard.checked_sub(1)?;
            if guard == 0 {
                return None;
            }
        }
    }

    /// The single structural edge guard every parent-changing path routes
    /// through. Validates that a child of kind `child_dim` may attach under
    /// `parent_id` (or the file root when `None`) under the strict v1 hierarchy
    /// rules, delegating the kind-vs-kind decision to
    /// [`acacia_node::validate_dimension_edge_kinds`] so the rule itself lives in
    /// exactly one place engine-wide:
    ///
    /// - a 2D or 3D child needs a same-dimension parent (or no parent / root);
    /// - a general child may hang off any parent;
    /// - any child under a general parent must be general.
    ///
    /// On violation returns a dimension-edge error framed by `framing`: a
    /// [`DimensionEdgeFraming::Reparent`] names the moved child id
    /// ([`EditorStateError::MixedDimensionReparent`]); a
    /// [`DimensionEdgeFraming::Create`] frames it as a creation error that never
    /// names the transient new id ([`EditorStateError::MixedDimensionCreate`]).
    /// Both name the two kinds (general included) and carry the prospective
    /// parent id; the rule clause itself comes from the one
    /// [`acacia_node::validate_dimension_edge_kinds`] source. Attaching to the
    /// root (`parent_id == None`) is always allowed. Messaging/console output is
    /// the caller's responsibility.
    pub(super) fn check_dimension_edge(
        &self,
        framing: DimensionEdgeFraming<'_>,
        child_dim: NodeDimension,
        parent_id: Option<&str>,
    ) -> Result<(), EditorStateError> {
        let Some(parent_id) = parent_id else {
            return Ok(());
        };
        let parent_dim = self.node_dimension_for_id(parent_id);
        if validate_dimension_edge_kinds(child_dim, parent_dim).is_ok() {
            return Ok(());
        }
        let child_dim = dimension_label(child_dim);
        let parent = parent_id.to_string();
        let parent_dim = dimension_label(parent_dim);
        Err(match framing {
            DimensionEdgeFraming::Reparent { child_id } => {
                EditorStateError::MixedDimensionReparent {
                    child: child_id.to_string(),
                    child_dim,
                    parent,
                    parent_dim,
                }
            }
            DimensionEdgeFraming::Create => EditorStateError::MixedDimensionCreate {
                child_dim,
                parent,
                parent_dim,
            },
        })
    }

    /// The dimension of a node-asset file, **computed from its root**. A node file's
    /// kind is its root node's kind: a general-rooted file is general, a 2D-rooted
    /// file is 2D, a 3D-rooted file is 3D. The instantiate gate uses this to apply
    /// the edge rule at the attachment point, exactly as a structural reparent
    /// would. Reads the file through the node_asset cache first, then disk (relative to
    /// the open project), and resolves the root's dimension under the strict v1
    /// `dimension` key. Returns `None` when the file cannot be resolved or has no root
    /// node, in which case the caller declines to gate (the instantiate proceeds,
    /// and any deeper inconsistency surfaces at load/save).
    pub(super) fn node_asset_root_dimension(
        &mut self,
        node_asset_path: &str,
    ) -> Option<NodeDimension> {
        let node_file = resolve_node_asset(
            &self.project_path,
            &mut self.node_asset_sources,
            node_asset_path,
        )
        .ok()?;
        let version = node_file.header.format_version;
        let root = node_file.nodes.iter().find(|node| node.parent.is_none())?;
        Some(resolve_node_data_dimension(root, version))
    }

    pub(super) fn parent_for_new_node(&self) -> Result<Option<String>, EditorStateError> {
        if self.nodes.is_empty() {
            return Ok(None);
        }

        if !self.selected_node_id.is_empty()
            && self
                .nodes
                .iter()
                .any(|node| node.id == self.selected_node_id)
        {
            return Ok(Some(self.selected_node_id.clone()));
        }

        Ok(None)
    }

    pub(super) fn root_node_ids(&self) -> Vec<String> {
        self.nodes
            .iter()
            .filter(|node| node.parent_id.is_none())
            .map(|node| node.id.clone())
            .collect()
    }

    pub(super) fn next_node_name(&self, base: &str) -> String {
        if !self.nodes.iter().any(|node| node.name == base) {
            return base.to_string();
        }

        for suffix in 2.. {
            let candidate = format!("{base} {suffix}");
            if !self.nodes.iter().any(|node| node.name == candidate) {
                return candidate;
            }
        }

        unreachable!("unbounded suffix search should always find a name")
    }

    pub(super) fn next_sibling_order(&self, parent_id: Option<&str>) -> i32 {
        next_sibling_order_in(&self.nodes, parent_id)
    }

    pub(super) fn descendant_ids(&self, root_id: &str) -> Vec<String> {
        let mut deleted_ids = vec![root_id.to_string()];
        let mut cursor = 0;
        while let Some(parent_id) = deleted_ids.get(cursor).cloned() {
            for child in self
                .nodes
                .iter()
                .filter(|node| node.parent_id.as_deref() == Some(parent_id.as_str()))
            {
                if !deleted_ids.iter().any(|id| id == &child.id) {
                    deleted_ids.push(child.id.clone());
                }
            }
            cursor += 1;
        }
        deleted_ids
    }
}

/// Resolve a loader-valid, collision-free "Copy" name for a node named
/// `source_name`, checking uniqueness against `nodes`. Taking the node set as a
/// slice lets a batched duplicate resolve each copy's name against a working set
/// that already carries the copies made earlier in the same batch (keeping every
/// copy's name unique).
pub(super) fn next_duplicate_node_name_in(nodes: &[Node], source_name: &str) -> String {
    let base = if source_name.is_empty() {
        "Node"
    } else {
        source_name
    };
    for suffix in 0.. {
        let copy_suffix = if suffix == 0 {
            " Copy".to_string()
        } else {
            format!(" Copy {}", suffix + 1)
        };
        let Some(max_base_len) = MAX_NODE_NAME_LEN.checked_sub(copy_suffix.len()) else {
            continue;
        };
        let candidate = format!("{}{}", truncate_utf8(base, max_base_len), copy_suffix);
        if validate_node_name("", &candidate).is_ok()
            && !nodes.iter().any(|node| node.name == candidate)
        {
            return candidate;
        }
    }

    unreachable!("unbounded suffix search should always find a duplicate name")
}

/// The next free sibling order under `parent_id` within `nodes`. Backs
/// [`EditorState::next_sibling_order`]; taking the node set as a slice lets a
/// batched duplicate order each copy root against a working set that already
/// carries the copies made earlier in the same batch (so sibling copies land one
/// after another, not on top of each other).
pub(super) fn next_sibling_order_in(nodes: &[Node], parent_id: Option<&str>) -> i32 {
    nodes
        .iter()
        .filter(|node| node.parent_id.as_deref() == parent_id)
        .map(|node| node.order)
        .max()
        .unwrap_or(-1)
        + 1
}
