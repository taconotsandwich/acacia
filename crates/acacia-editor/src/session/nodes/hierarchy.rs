use crate::{
    session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession},
    state::{DropPosition, NewNodeParent, NodeDimension, ReparentPlacement},
};

impl EditorSession {
    pub fn create_node(&mut self) -> EditorCommandResult {
        self.workspace.state.create_node();
        EditorCommandResult::succeeded(
            "Created world node.",
            "world nodes",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    pub fn create_node_with_options(
        &mut self,
        name: Option<&str>,
        parent: NewNodeParent<'_>,
        transform: Option<([f32; 3], [f32; 4], [f32; 3])>,
        dimension: NodeDimension,
    ) -> (EditorCommandResult, Option<String>) {
        match self
            .workspace
            .state
            .create_node_with_options(name, parent, transform, dimension)
        {
            Ok(node_id) => (
                EditorCommandResult::succeeded(
                    "Created world node.",
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                ),
                Some(node_id),
            ),
            Err(err) => {
                let message = format!("Create node failed: {err}");
                self.workspace.state.report_error(&message, "world nodes");
                (
                    EditorCommandResult::failed(
                        message,
                        "world nodes",
                        EditorCommandErrorKind::State,
                        vec![EditorRefreshHint::Console],
                    ),
                    None,
                )
            }
        }
    }

    /// Create a node pre-fitted with `components` (a "typed node" preset) as one
    /// undoable action, returning the new node id alongside the result. Mirrors
    /// the hint set and selection behavior of [`Self::create_node`]; an
    /// unknown component aborts without mutating the world.
    pub fn create_node_with_preset(
        &mut self,
        base_name: &str,
        components: &[&str],
        dimension: NodeDimension,
    ) -> (EditorCommandResult, Option<String>) {
        match self
            .workspace
            .state
            .create_node_with_preset(base_name, components, dimension)
        {
            Ok(node_id) => (
                EditorCommandResult::succeeded(
                    "Created world node.",
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                ),
                Some(node_id),
            ),
            Err(err) => {
                let message = format!("Create node failed: {err}");
                self.workspace.state.report_error(&message, "world nodes");
                (
                    EditorCommandResult::failed(
                        message,
                        "world nodes",
                        EditorCommandErrorKind::State,
                        vec![EditorRefreshHint::Console],
                    ),
                    None,
                )
            }
        }
    }

    /// Create a `shape` primitive mesh asset AND a MeshFilter+MeshRenderer
    /// node referencing it, as one composed action (dogfood finding E9's
    /// mesh-primitive track: `create_primitive_mesh` already created the ASSET
    /// alone -- Node > Create had camera and UI presets but nothing composed
    /// asset creation with a scene node pointing at it). The asset write is a
    /// project-layer disk operation (non-undoable, exactly like
    /// `create_primitive_mesh`/`create_material`); the node it seeds is created
    /// as one additional undoable command, so Undo removes the node but leaves
    /// the (harmless, reusable) mesh asset on disk -- the same split every other
    /// asset-creating action in this file already has.
    pub fn create_primitive_mesh_node(
        &mut self,
        shape: &str,
        base_name: &str,
    ) -> (EditorCommandResult, Option<String>) {
        let (asset_result, asset_id) = self.create_primitive_mesh(shape, base_name);
        let Some(asset_id) = asset_id else {
            return (asset_result, None);
        };
        match self.workspace.state.create_primitive_mesh_node(base_name, &asset_id) {
            Ok(node_id) => {
                let mut refresh_hints = asset_result.refresh_hints;
                for hint in [
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::History,
                ] {
                    if !refresh_hints.contains(&hint) {
                        refresh_hints.push(hint);
                    }
                }
                (
                    EditorCommandResult::succeeded(
                        format!("{} Created node: {base_name}.", asset_result.message),
                        "world nodes",
                        refresh_hints,
                    ),
                    Some(node_id),
                )
            }
            Err(err) => {
                let message = format!("{} Create node failed: {err}", asset_result.message);
                self.workspace.state.report_error(&message, "world nodes");
                let mut refresh_hints = asset_result.refresh_hints;
                if !refresh_hints.contains(&EditorRefreshHint::Console) {
                    refresh_hints.push(EditorRefreshHint::Console);
                }
                (
                    EditorCommandResult::failed(message, "world nodes", EditorCommandErrorKind::State, refresh_hints),
                    None,
                )
            }
        }
    }

    /// Create a MeshFilter + MeshRenderer node that references an
    /// ALREADY-EXISTING mesh/model asset id, as one undoable command. Unlike
    /// [`Self::create_primitive_mesh_node`] this creates NO asset -- the dropped
    /// asset already lives on disk. Drag-to-instantiate uses it as the mesh-only
    /// fallback when an imported model emitted no `<source>#node.acacia` sibling
    /// (importer ran with generate_node=false, or a bare mesh asset). The node it
    /// seeds is the single undoable step, so Undo removes the node and leaves the
    /// existing asset untouched.
    pub fn create_mesh_node_for_existing_asset(
        &mut self,
        base_name: &str,
        mesh_asset_id: &str,
        parent: crate::state::NewNodeParent<'_>,
    ) -> (EditorCommandResult, Option<String>) {
        match self
            .workspace
            .state
            .create_mesh_node_for_existing_asset(base_name, mesh_asset_id, parent)
        {
            Ok(node_id) => self.mesh_node_created_result(base_name, node_id),
            Err(err) => self.mesh_node_failed_result(err),
        }
    }

    /// [`Self::create_mesh_node_for_existing_asset`] seeded at a viewport drop
    /// `position`.
    pub fn create_mesh_node_for_existing_asset_at(
        &mut self,
        base_name: &str,
        mesh_asset_id: &str,
        position: [f32; 3],
    ) -> (EditorCommandResult, Option<String>) {
        match self
            .workspace
            .state
            .create_mesh_node_for_existing_asset_at(base_name, mesh_asset_id, position)
        {
            Ok(node_id) => self.mesh_node_created_result(base_name, node_id),
            Err(err) => self.mesh_node_failed_result(err),
        }
    }

    fn mesh_node_created_result(&self, base_name: &str, node_id: String) -> (EditorCommandResult, Option<String>) {
        (
            EditorCommandResult::succeeded(
                format!("Instantiated {base_name}."),
                "world nodes",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Some(node_id),
        )
    }

    fn mesh_node_failed_result(
        &mut self,
        err: crate::state::EditorStateError,
    ) -> (EditorCommandResult, Option<String>) {
        let message = format!("Create node failed: {err}");
        self.workspace.state.report_error(&message, "world nodes");
        (
            EditorCommandResult::failed(
                message,
                "world nodes",
                EditorCommandErrorKind::State,
                vec![EditorRefreshHint::Console],
            ),
            None,
        )
    }

    pub fn duplicate_selected_node(&mut self) -> EditorCommandResult {
        let id = self.snapshot().selected_node_id;
        if id.is_empty() {
            return self.duplicate_nodes(&[]).0;
        }
        self.duplicate_nodes(&[id.as_str()]).0
    }

    /// Duplicate a set of nodes (each subtree) in one undoable command, returning
    /// the new root ids alongside the result so the hierarchy panel can select
    /// the copies. Used by the hierarchy panel's multi-selection duplicate.
    /// Mirrors [`Self::delete_nodes`]' wrapper: reports a no-op (with no new ids)
    /// when the request duplicated nothing.
    pub fn duplicate_nodes(&mut self, ids: &[&str]) -> (EditorCommandResult, Vec<String>) {
        if self.play_session_state().is_active() {
            return self.duplicate_play_nodes(ids);
        }
        let new_ids = self.workspace.state.duplicate_nodes(ids);
        if new_ids.is_empty() {
            return (
                EditorCommandResult::no_op("No nodes duplicated.", "world nodes", vec![EditorRefreshHint::Console]),
                Vec::new(),
            );
        }
        (
            EditorCommandResult::succeeded(
                "Duplicated selected nodes.",
                "world nodes",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            new_ids,
        )
    }

    pub fn delete_selected_node(&mut self) -> EditorCommandResult {
        let id = self.snapshot().selected_node_id;
        if id.is_empty() {
            return self.delete_nodes(&[]);
        }
        self.delete_nodes(&[id.as_str()])
    }

    /// Delete `id` alone as one undo step: its children take its place under
    /// its parent, keeping their world transforms.
    pub(crate) fn delete_node_keeping_children(&mut self, id: &str) -> EditorCommandResult {
        if self.play_session_state().is_active() {
            return EditorCommandResult::failed(
                "Play deletes whole subtrees; stop Play to keep a node's children.",
                "world nodes",
                EditorCommandErrorKind::State,
                vec![EditorRefreshHint::Console],
            );
        }
        let before_nodes = self.snapshot().nodes;
        match self.workspace.state.delete_node_keeping_children(id) {
            Ok(()) if self.snapshot().nodes == before_nodes => {
                EditorCommandResult::no_op("No nodes deleted.", "world nodes", vec![EditorRefreshHint::Console])
            }
            Ok(()) => EditorCommandResult::succeeded(
                format!("Deleted node {id} and kept its children."),
                "world nodes",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Delete failed: {err}");
                self.workspace.state.report_error(&message, "world nodes");
                EditorCommandResult::failed(
                    message,
                    "world nodes",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    /// Delete a set of nodes (and their subtrees) in one undoable command. Used
    /// by the hierarchy panel's multi-selection delete. Reports a no-op when the
    /// request changed nothing (e.g. only-root protection refused it).
    pub fn delete_nodes(&mut self, ids: &[&str]) -> EditorCommandResult {
        if self.play_session_state().is_active() {
            return self.delete_play_nodes(ids);
        }
        let before_nodes = self.snapshot().nodes;
        match self.workspace.state.delete_nodes(ids) {
            Ok(()) => {
                if self.snapshot().nodes == before_nodes {
                    return EditorCommandResult::no_op(
                        "No nodes deleted.",
                        "world nodes",
                        vec![EditorRefreshHint::Console],
                    );
                }
                EditorCommandResult::succeeded(
                    "Deleted selected nodes.",
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => {
                let message = format!("Delete failed: {err}");
                self.workspace.state.report_error(&message, "world nodes");
                EditorCommandResult::failed(
                    message,
                    "world nodes",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    /// Move a node before/inside/after a target in one undoable command. Used by
    /// the hierarchy panel's drag-and-drop reorder. Rejected moves (cycles or
    /// forbidden parent/child dimension edges) come back as a `Failed` result
    /// whose hints still refresh the console.
    pub fn move_node(&mut self, source_id: &str, target_id: &str, position: DropPosition) -> EditorCommandResult {
        let before_nodes = self.snapshot().nodes;
        match self.workspace.state.move_node(source_id, target_id, position) {
            Ok(()) => {
                if self.snapshot().nodes == before_nodes {
                    return EditorCommandResult::no_op(
                        format!("Node {source_id} already in that position."),
                        "world nodes",
                        vec![EditorRefreshHint::Console],
                    );
                }
                EditorCommandResult::succeeded(
                    format!("Moved node {source_id}."),
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => {
                let message = match err {
                    crate::state::EditorStateError::InvalidRootCount(_) => {
                        "Move blocked: the world must keep at least one root node.".to_string()
                    }
                    crate::state::EditorStateError::CyclicHierarchy(_) => {
                        "Move blocked: a node cannot be moved into its own descendant.".to_string()
                    }
                    other => format!("Move failed: {other}"),
                };
                self.workspace.state.report_error(&message, "world nodes");
                EditorCommandResult::failed(
                    message,
                    "world nodes",
                    EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    pub fn rename_selected_node(&mut self, name: &str) -> EditorCommandResult {
        let id = self.snapshot().selected_node_id;
        self.rename_node(&id, name)
    }

    pub fn rename_node(&mut self, node_id: &str, name: &str) -> EditorCommandResult {
        let named = Some(crate::play::LiveNodeEdit::Name);
        if self.is_running_only_node(node_id) {
            return self.edit_running_node(node_id, named, |state| state.rename_node(node_id, name));
        }
        self.acting_on_game(node_id, named, |session| session.rename_authored_node(node_id, name))
    }

    fn rename_authored_node(&mut self, node_id: &str, name: &str) -> EditorCommandResult {
        match self.workspace.state.rename_node(node_id, name) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Renamed node {node_id} to {name}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Rename failed: {err}");
                self.workspace.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn reparent_node(&mut self, child_id: &str, new_parent_id: Option<&str>) -> EditorCommandResult {
        self.reparent_node_placed(child_id, new_parent_id, ReparentPlacement::default())
    }

    /// Reparent `child_id` under `new_parent_id` as one undo step, at
    /// `placement`'s sibling index, keeping the transform it names.
    pub(crate) fn reparent_node_placed(
        &mut self,
        child_id: &str,
        new_parent_id: Option<&str>,
        placement: ReparentPlacement,
    ) -> EditorCommandResult {
        let before_nodes = self.snapshot().nodes;
        match self
            .workspace
            .state
            .reparent_node_placed(child_id, new_parent_id, placement)
        {
            Ok(()) => {
                if self.snapshot().nodes == before_nodes {
                    return EditorCommandResult::no_op(
                        format!("Node {child_id} already has that parent."),
                        "world nodes",
                        vec![EditorRefreshHint::Console],
                    );
                }
                EditorCommandResult::succeeded(
                    format!("Reparented node {child_id}."),
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => {
                let message = format!("Reparent failed: {err}");
                self.workspace.state.report_error(&message, "world nodes");
                EditorCommandResult::failed(
                    message,
                    "world nodes",
                    EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    pub fn reorder_node(&mut self, node_id: &str, sibling_index: i32) -> EditorCommandResult {
        let before_nodes = self.snapshot().nodes;
        match self.workspace.state.reorder_node(node_id, sibling_index) {
            Ok(()) => {
                if self.snapshot().nodes == before_nodes {
                    return EditorCommandResult::no_op(
                        format!("Node {node_id} already has that sibling index."),
                        "world nodes",
                        vec![EditorRefreshHint::Console],
                    );
                }
                EditorCommandResult::succeeded(
                    format!("Reordered node {node_id}."),
                    "world nodes",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => {
                let message = format!("Reorder failed: {err}");
                self.workspace.state.report_error(&message, "world nodes");
                EditorCommandResult::failed(
                    message,
                    "world nodes",
                    EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    pub fn set_node_active(&mut self, node_id: &str, active: bool) -> EditorCommandResult {
        match self.workspace.state.set_node_active(node_id, active) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Updated node {node_id} active state."),
                "world nodes",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Active state edit blocked: {err}");
                self.workspace.state.report_error(&message, "world hierarchy");
                EditorCommandResult::failed(
                    message,
                    "world hierarchy",
                    EditorCommandErrorKind::State,
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::Inspector,
                    ],
                )
            }
        }
    }
}
