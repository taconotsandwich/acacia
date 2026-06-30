use acacia_api_desc::DescriptorManifest;
use acacia_node::NodeData;

use crate::{
    project,
    state::{DropPosition, EditorStateError, NewNodeParent, NodeDimension},
};

use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorService};

impl EditorService {
    pub fn create_node(&mut self) -> EditorCommandResult {
        self.state.create_node();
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
                self.state.report_error(&message, "world nodes");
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
                self.state.report_error(&message, "world nodes");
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

    pub fn duplicate_selected_node(&mut self) -> EditorCommandResult {
        self.state.duplicate_selected_node();
        EditorCommandResult::succeeded(
            "Duplicated selected node.",
            "world nodes",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    pub fn delete_selected_node(&mut self) -> EditorCommandResult {
        self.state.delete_selected_node();
        EditorCommandResult::succeeded(
            "Deleted selected node.",
            "world nodes",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    /// Delete a set of nodes (and their subtrees) in one undoable command. Used
    /// by the hierarchy panel's multi-selection delete. Reports a no-op when the
    /// request changed nothing (e.g. only-root protection refused it).
    pub fn delete_nodes(&mut self, ids: &[&str]) -> EditorCommandResult {
        let before_nodes = self.snapshot().nodes;
        match self.state.delete_nodes(ids) {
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
                self.state.report_error(&message, "world nodes");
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
    /// the hierarchy panel's drag-and-drop reorder. Rejected moves (cycles, or a
    /// move that would create a second root) come back as a `Failed` result whose
    /// hints still refresh the console.
    pub fn move_node(
        &mut self,
        source_id: &str,
        target_id: &str,
        position: DropPosition,
    ) -> EditorCommandResult {
        let before_nodes = self.snapshot().nodes;
        match self.state.move_node(source_id, target_id, position) {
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
                // Map the structural rejections to gesture-relative wording; the
                // raw EditorStateError Display ("found 2 roots", "cycle involving
                // <uuid>") is opaque from a drag-and-drop.
                let message = match err {
                    crate::state::EditorStateError::InvalidRootCount(_) => {
                        "Move blocked: the world must keep at least one root node.".to_string()
                    }
                    crate::state::EditorStateError::CyclicHierarchy(_) => {
                        "Move blocked: a node cannot be moved into its own descendant.".to_string()
                    }
                    other => format!("Move failed: {other}"),
                };
                self.state.report_error(&message, "world nodes");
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
        match self.state.rename_selected_node(name) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Renamed selected node to {name}."),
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
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    pub fn rename_node(&mut self, node_id: &str, name: &str) -> EditorCommandResult {
        match self.state.rename_node(node_id, name) {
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
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn reparent_node(
        &mut self,
        child_id: &str,
        new_parent_id: Option<&str>,
    ) -> EditorCommandResult {
        let before_nodes = self.snapshot().nodes;
        match self.state.reparent_node(child_id, new_parent_id) {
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
                self.state.report_error(&message, "world nodes");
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
        match self.state.reorder_node(node_id, sibling_index) {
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
                self.state.report_error(&message, "world nodes");
                EditorCommandResult::failed(
                    message,
                    "world nodes",
                    EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }

    pub fn set_node_transform(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> EditorCommandResult {
        match self
            .state
            .set_node_transform(node_id, position, rotation, scale)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited node {node_id} transform."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Transform edit blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn set_node_transform_2d(
        &mut self,
        node_id: &str,
        position: [f32; 2],
        rotation: f32,
        scale: [f32; 2],
    ) -> EditorCommandResult {
        match self
            .state
            .set_node_transform_2d(node_id, position, rotation, scale)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited node {node_id} transform."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Transform edit blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn set_node_transform_3d(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> EditorCommandResult {
        match self
            .state
            .set_node_transform_3d(node_id, position, rotation, scale)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited node {node_id} transform."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Transform edit blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn set_node_transform_preview(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> EditorCommandResult {
        match self
            .state
            .set_node_transform_preview(node_id, position, rotation, scale)
        {
            Ok(()) => EditorCommandResult::succeeded(
                String::new(),
                "inspector",
                vec![EditorRefreshHint::World, EditorRefreshHint::Inspector],
            ),
            Err(err) => {
                let message = format!("Transform edit blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn commit_node_transform(
        &mut self,
        node_id: &str,
        start_position: [f32; 3],
        start_rotation: [f32; 4],
        start_scale: [f32; 3],
    ) -> EditorCommandResult {
        match self
            .state
            .commit_node_transform(node_id, start_position, start_rotation, start_scale)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited node {node_id} transform."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Transform edit blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn set_node_active(&mut self, node_id: &str, active: bool) -> EditorCommandResult {
        match self.state.set_node_active(node_id, active) {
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
                self.state.report_error(&message, "world hierarchy");
                EditorCommandResult::failed(
                    message,
                    "world hierarchy",
                    EditorCommandErrorKind::State,
                    // World refresh rebuilds the World Hierarchy rows so the row
                    // CheckBox snaps back to the real unchanged active state on
                    // a rejected toggle.
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::Inspector,
                    ],
                )
            }
        }
    }

    pub fn flush_selected_node_inspector(
        &mut self,
        name: &str,
        position: &str,
        rotation: &str,
        scale: &str,
    ) -> EditorCommandResult {
        if self.snapshot().selected_node_id.is_empty() {
            return EditorCommandResult::no_op(
                "No selected node inspector to flush.",
                "inspector",
                vec![],
            );
        }

        let result = self
            .state
            .flush_selected_node_inspector(name, position, rotation, scale);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                "Flushed selected node inspector.",
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Pending inspector edit blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn set_component_manifest(&mut self, manifest: DescriptorManifest) {
        self.state.set_component_manifest(manifest);
    }

    pub fn attach_component_to_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> EditorCommandResult {
        match self.state.attach_component_to_node(node_id, component) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Attached {component}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Component attach blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn remove_component_from_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> EditorCommandResult {
        match self.state.remove_component_from_node(node_id, component) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Removed {component}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Component remove blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn reset_component_on_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> EditorCommandResult {
        match self.state.reset_component_on_node(node_id, component) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Reset {component}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Component reset blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn set_selected_node_component_field(
        &mut self,
        component: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .state
            .set_selected_node_component_field(component, field, value)
        {
            Ok(()) => self.component_field_success(component, field),
            Err(err) => self.component_field_failure(err),
        }
    }

    pub fn set_node_component_field(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .state
            .set_node_component_field(node_id, component, field, value)
        {
            Ok(()) => self.component_field_success(component, field),
            Err(err) => self.component_field_failure(err),
        }
    }

    fn component_field_success(&self, component: &str, field: &str) -> EditorCommandResult {
        EditorCommandResult::succeeded(
            format!("Edited {component}.{field}."),
            "inspector",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    fn component_field_failure(&mut self, err: EditorStateError) -> EditorCommandResult {
        let message = format!("Component edit blocked: {err}");
        self.state.report_error(&message, "inspector");
        EditorCommandResult::failed(
            message,
            "inspector",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
        )
    }

    /// Insert / remove / reorder an element of an array field on the selected
    /// node's component.
    pub fn mutate_selected_node_component_array(
        &mut self,
        component: &str,
        path: &str,
        op: crate::state::ComponentArrayOp,
    ) -> EditorCommandResult {
        let result = self
            .state
            .mutate_selected_node_component_array(component, path, op);
        self.component_array_result(component, path, result)
    }

    /// Insert / remove / reorder an element of an array field on the named node's
    /// component, without changing the selection. The selected variant delegates
    /// here after resolving the active node.
    pub fn mutate_node_component_array(
        &mut self,
        node_id: &str,
        component: &str,
        path: &str,
        op: crate::state::ComponentArrayOp,
    ) -> EditorCommandResult {
        let result = self
            .state
            .mutate_node_component_array(node_id, component, path, op);
        self.component_array_result(component, path, result)
    }

    fn component_array_result(
        &mut self,
        component: &str,
        path: &str,
        result: Result<(), EditorStateError>,
    ) -> EditorCommandResult {
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited {component}.{path} array."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Array edit blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn revert_instance_property(
        &mut self,
        entity: &str,
        component: &str,
        field: &str,
    ) -> EditorCommandResult {
        match self
            .state
            .revert_instance_property(entity, component, field)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Reverted {component}.{field}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Revert blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn revert_all_instance_overrides(&mut self, entity: &str) -> EditorCommandResult {
        match self.state.revert_all_instance_overrides(entity) {
            Ok(()) => EditorCommandResult::succeeded(
                "Reverted all overrides.",
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Revert all blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn apply_node_asset_overrides(&mut self, entity: &str) -> EditorCommandResult {
        let (path, node_asset) = match self.state.applied_node_asset_file_for_instance(entity) {
            Ok(value) => value,
            Err(err) => {
                let message = format!("Apply node asset blocked: {err}");
                self.state.report_error(&message, "inspector");
                return EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                );
            }
        };

        let normalized_path =
            match project::write_existing_node_asset(&mut self.state, &path, &node_asset) {
                Ok(path) => path,
                Err(err) => {
                    let message = format!("Apply node asset write failed: {err}");
                    self.state.report_error(&message, "assets");
                    return EditorCommandResult::failed(
                        message,
                        "assets",
                        EditorCommandErrorKind::Project,
                        vec![EditorRefreshHint::Console, EditorRefreshHint::Assets],
                    );
                }
            };

        match self
            .state
            .finish_apply_node_asset_overrides(entity, path, node_asset)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Applied overrides to {normalized_path}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::Assets,
                ],
            ),
            Err(err) => {
                let message = format!("Apply node asset refresh failed: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn unpack_node_instance(&mut self, entity: &str) -> EditorCommandResult {
        match self.state.unpack_node_instance(entity) {
            Ok(()) => EditorCommandResult::succeeded(
                "Unpacked node instance.",
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Unpack node instance blocked: {err}");
                self.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    /// Toggle an inspector section's collapsed state. Pure UI state: returns an
    /// Inspector-only refresh and is never pushed to the undo history.
    pub fn toggle_section_fold(&mut self, fold_key: &str) -> EditorCommandResult {
        self.state.toggle_section_fold(fold_key);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    /// Collapse or expand all inspector sections of the selected node.
    pub fn set_all_sections_folded(&mut self, collapsed: bool) -> EditorCommandResult {
        self.state.set_all_sections_folded(collapsed);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    pub fn set_inspector_locked(&mut self, locked: bool) -> EditorCommandResult {
        self.state.set_inspector_locked(locked);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    pub fn set_inspector_debug(&mut self, debug: bool) -> EditorCommandResult {
        self.state.set_inspector_debug(debug);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    pub fn instantiate_node_asset(
        &mut self,
        node_asset_path: &str,
        parent_id: Option<String>,
    ) -> Result<String, EditorCommandResult> {
        match self
            .state
            .instantiate_node_asset(node_asset_path, parent_id)
        {
            Ok(id) => Ok(id),
            Err(err) => {
                let message = format!("Instantiate node asset blocked: {err}");
                self.state.report_error(&message, "world");
                Err(EditorCommandResult::failed(
                    message,
                    "world",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                ))
            }
        }
    }

    pub fn instantiate_node_asset_at(
        &mut self,
        node_asset_path: &str,
        parent_id: Option<String>,
        position: [f32; 3],
    ) -> Result<String, EditorCommandResult> {
        match self
            .state
            .instantiate_node_asset_at(node_asset_path, parent_id, position)
        {
            Ok(id) => Ok(id),
            Err(err) => {
                let message = format!("Instantiate node asset blocked: {err}");
                self.state.report_error(&message, "world");
                Err(EditorCommandResult::failed(
                    message,
                    "world",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                ))
            }
        }
    }

    pub fn node_data_for_live_edit(&self, node_id: &str) -> Result<NodeData, EditorStateError> {
        self.state.node_data_for_live_edit(node_id)
    }

    pub fn set_selected_node_script_field(
        &mut self,
        script: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .state
            .set_selected_node_script_field(script, field, value)
        {
            Ok(()) => self.script_field_success(script, field),
            Err(err) => self.script_field_failure(err),
        }
    }

    pub fn set_node_script_field(
        &mut self,
        node_id: &str,
        script: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .state
            .set_node_script_field(node_id, script, field, value)
        {
            Ok(()) => self.script_field_success(script, field),
            Err(err) => self.script_field_failure(err),
        }
    }

    fn script_field_success(&self, script: &str, field: &str) -> EditorCommandResult {
        EditorCommandResult::succeeded(
            format!("Edited {script}.{field}."),
            "inspector",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    fn script_field_failure(&mut self, err: EditorStateError) -> EditorCommandResult {
        let message = format!("Script edit blocked: {err}");
        self.state.report_error(&message, "inspector");
        EditorCommandResult::failed(
            message,
            "inspector",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
        )
    }

    /// Insert / remove / reorder an element of an array field on the selected
    /// node's attached script.
    pub fn mutate_selected_node_script_array(
        &mut self,
        script: &str,
        path: &str,
        op: crate::state::ComponentArrayOp,
    ) -> EditorCommandResult {
        let result = self
            .state
            .mutate_selected_node_script_array(script, path, op);
        self.script_array_result(script, path, result)
    }

    /// Insert / remove / reorder an element of an array field on the named node's
    /// attached script, without changing the selection.
    pub fn mutate_node_script_array(
        &mut self,
        node_id: &str,
        script: &str,
        path: &str,
        op: crate::state::ComponentArrayOp,
    ) -> EditorCommandResult {
        let result = self
            .state
            .mutate_node_script_array(node_id, script, path, op);
        self.script_array_result(script, path, result)
    }

    fn script_array_result(
        &mut self,
        script: &str,
        path: &str,
        result: Result<(), EditorStateError>,
    ) -> EditorCommandResult {
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited {script}.{path} array."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => self.script_field_failure(err),
        }
    }

    pub fn set_selected_node_transform_field(
        &mut self,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self.state.set_selected_node_transform_field(field, value) {
            Ok(()) => self.transform_field_success(field),
            Err(err) => self.transform_field_failure(err),
        }
    }

    pub fn set_node_transform_field(
        &mut self,
        node_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self.state.set_node_transform_field(node_id, field, value) {
            Ok(()) => self.transform_field_success(field),
            Err(err) => self.transform_field_failure(err),
        }
    }

    fn transform_field_success(&self, field: &str) -> EditorCommandResult {
        EditorCommandResult::succeeded(
            format!("Edited transform {field}."),
            "inspector",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    fn transform_field_failure(&mut self, err: EditorStateError) -> EditorCommandResult {
        let message = format!("Transform edit blocked: {err}");
        self.state.report_error(&message, "inspector");
        EditorCommandResult::failed(
            message,
            "inspector",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
        )
    }
}
