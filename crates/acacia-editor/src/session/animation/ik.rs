use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_animation3d::graph::authoring::{
    AnimationGraphDescriptorKeys as Keys, ik_edit, ik_rows, ik_skeleton,
};
use acacia_core::AssetId;
use acacia_graph::{
    DescriptorKey, GraphAssetValue, GraphCommand, GraphDocument, GraphNode, GraphValue,
    GraphVariable, NodeId, OpaqueTable, VariableId, VariableScope, descriptor,
};

use crate::ik_authoring::{
    IkEdit, IkPanelInput, IkRow, IkRowKind, IkSkeleton, panel_view, selected_ik_node,
};
use crate::project;
use crate::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
    PreviewDisposition, PreviewEvent, PreviewHooks, PreviewSubject,
};
use crate::state::EditorPanelSnapshot;

const REFRESH: &[EditorRefreshHint] = &[EditorRefreshHint::Inspector, EditorRefreshHint::Console];

#[cfg(test)]
#[path = "../../tests/session/ik.rs"]
mod tests;

/// The panel over one graph. Every field edit goes straight to the document, so
/// the only thing held here that a save would miss is a target moved in the
/// preview, and that is disposable until it is kept.
#[derive(Debug)]
struct IkEditor {
    graph: AssetId,
    named: Option<AssetId>,
    skeleton: Option<IkSkeleton>,
    skeleton_error: Option<String>,
    moved: BTreeMap<VariableId, [f64; 3]>,
    revision: u64,
}

impl IkEditor {
    /// Follow `document`: which skeleton it names, and which variables remain.
    /// Reading the skeleton again each time also picks up its reimport.
    fn follow(&mut self, document: &GraphDocument, session: &EditorSession) {
        self.moved
            .retain(|id, _| document.variables.iter().any(|found| found.id == *id));
        self.named = ik_skeleton(document);
        let read = self.named.map(|id| read_skeleton(session, id)).transpose();
        (self.skeleton, self.skeleton_error) = match read {
            Ok(skeleton) => (skeleton, None),
            Err(error) => (None, Some(error)),
        };
        self.revision += 1;
    }
}

fn read_skeleton(session: &EditorSession, id: AssetId) -> Result<IkSkeleton, String> {
    let service = session
        .project_import_service()
        .map_err(|error| error.to_string())?;
    let skeleton = project::read_imported_skeleton(&session.workspace.state, service.target(), id)?;
    let pose = project::inspect_skeleton(&skeleton)?;
    Ok(IkSkeleton {
        id,
        skeleton,
        pose: Arc::new(pose),
    })
}

/// The panel solves outside any world, so Play can start and stop around it.
impl PreviewHooks for IkEditor {
    fn on_event(&mut self, event: PreviewEvent, session: &mut EditorSession) -> PreviewDisposition {
        match event {
            PreviewEvent::PlayEntered | PreviewEvent::PlayExited => PreviewDisposition::Keep,
            PreviewEvent::AssetReplaced => {
                // A commit tells previews before the open session takes the new
                // source, so the file on disk is the one that is current.
                let id = self.graph.to_string();
                match project::open_graph_asset_source(&session.workspace.state, &id) {
                    Ok((_, _, source)) => {
                        self.follow(source.graph(), session);
                        PreviewDisposition::Keep
                    }
                    Err(_) => PreviewDisposition::TearDown,
                }
            }
            _ => PreviewDisposition::TearDown,
        }
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        let graph = snapshot
            .graph_editor
            .as_ref()
            .filter(|graph| graph.asset_id == self.graph);
        let Some(graph) = graph else {
            return;
        };
        let view = panel_view(IkPanelInput {
            graph,
            skeleton: self.skeleton.as_ref(),
            skeleton_error: self.skeleton_error.as_deref(),
            moved: &self.moved,
            preview_revision: self.revision,
        });
        snapshot.ik_panel = Some(view);
    }

    fn watched_assets(&self) -> Vec<AssetId> {
        self.named.into_iter().collect()
    }
}

impl EditorSession {
    /// Open the panel on the graph whose inverse kinematics node is selected.
    pub fn open_ik_editor(&mut self) -> EditorCommandResult {
        let Some(graph) = self.graph_snapshot() else {
            return self.report_ik_error("Open an animation graph first.");
        };
        if selected_ik_node(&graph).is_none() {
            return self.report_ik_error("Select an inverse kinematics node first.");
        }
        if let Some((owner, editor)) = self.preview::<IkEditor>() {
            if editor.graph == graph.asset_id {
                return EditorCommandResult::no_op(
                    "Inverse kinematics is already open.",
                    "ik",
                    REFRESH.to_vec(),
                );
            }
            self.close_preview(owner);
        }
        let mut editor = IkEditor {
            graph: graph.asset_id,
            named: None,
            skeleton: None,
            skeleton_error: None,
            moved: BTreeMap::new(),
            revision: 0,
        };
        editor.follow(&graph.document, self);
        let subject = PreviewSubject::Asset(graph.asset_id);
        self.open_preview("ik", subject, Box::new(editor));
        EditorCommandResult::succeeded("Opened inverse kinematics.", "ik", REFRESH.to_vec())
    }

    pub fn close_ik_editor(&mut self) -> EditorCommandResult {
        let Some((owner, _)) = self.preview::<IkEditor>() else {
            return EditorCommandResult::no_op(
                "Inverse kinematics is closed.",
                "ik",
                REFRESH.to_vec(),
            );
        };
        self.close_preview(owner);
        EditorCommandResult::succeeded("Closed inverse kinematics.", "ik", REFRESH.to_vec())
    }

    /// Commit one edit of a node's row as one history entry.
    pub fn edit_ik_field(&mut self, node: NodeId, edit: IkEdit<'_>) -> EditorCommandResult {
        let found = match self.ik_node(node) {
            Ok(found) => found,
            Err(failure) => return failure,
        };
        let change = match ik_edit(&found, edit) {
            Ok(change) => change,
            Err(message) => return self.report_ik_error(message),
        };
        let label = edit_label(&found, edit);
        let command = GraphCommand::SetNodeProperty {
            node,
            property: change.property,
            value: change.value,
        };
        self.apply_graph_commands(label, vec![command]).0
    }

    /// Create a variable for an unbound row and bind the row to it, as one
    /// history entry. A new target starts on the last bone the node names, so
    /// the solve it causes is one the node can reach.
    pub fn bind_new_ik_variable(&mut self, node: NodeId, path: &str) -> EditorCommandResult {
        let found = match self.ik_node(node) {
            Ok(found) => found,
            Err(failure) => return failure,
        };
        let rows = ik_rows(&found);
        let Some(row) = rows.iter().find(|row| row.path == path) else {
            return self.report_ik_error("That field no longer exists.");
        };
        let IkRowKind::Variable { data_type, .. } = row.kind else {
            return self.report_ik_error("That field does not take a variable.");
        };
        let kind = match descriptor(data_type) {
            Ok(kind) => kind,
            Err(error) => return self.report_ik_error(error.to_string()),
        };
        let graph = self.graph_snapshot();
        let document = graph.as_ref().map(|graph| &graph.document);
        let default_value = if data_type == Keys::TYPE_VEC3 {
            GraphValue::Vec3(self.new_target(&rows))
        } else {
            GraphValue::F64(1.0)
        };
        let last = document.and_then(|document| {
            document
                .variables
                .iter()
                .map(|variable| variable.order)
                .max()
        });
        let order = last.map_or(0, |last| last + 1);
        let variable = GraphVariable {
            id: VariableId::new(),
            name: unused_name(document, &row.label),
            data_type: kind,
            scope: VariableScope::Input,
            default_value: Some(default_value),
            order,
            extensions: OpaqueTable::new(),
        };
        let id = variable.id.to_string();
        let edit = IkEdit::Set { path, value: &id };
        let change = match ik_edit(&found, edit) {
            Ok(change) => change,
            Err(message) => return self.report_ik_error(message),
        };
        let label = format!("New {}", row.title);
        let commands = vec![
            GraphCommand::CreateVariable { variable },
            GraphCommand::SetNodeProperty {
                node,
                property: change.property,
                value: change.value,
            },
        ];
        self.apply_graph_commands(label, commands).0
    }

    /// Name the skeleton the graph solves against, in the graph's own settings.
    pub fn set_ik_skeleton(&mut self, asset: AssetId) -> EditorCommandResult {
        let setting = match DescriptorKey::new(Keys::PROPERTY_SKELETON) {
            Ok(setting) => setting,
            Err(error) => return self.report_ik_error(error.to_string()),
        };
        let command = GraphCommand::SetGraphSetting {
            setting,
            value: Some(GraphValue::Asset(GraphAssetValue {
                asset,
                expected: None,
            })),
        };
        self.apply_graph_commands("Set Skeleton", vec![command]).0
    }

    /// Stand a target somewhere else in the preview, or back where the document
    /// has it for `None`. The document stays as it is until the targets are kept.
    pub fn move_ik_target(
        &mut self,
        variable: VariableId,
        position: Option<[f64; 3]>,
    ) -> EditorCommandResult {
        let Some((_, editor)) = self.preview_mut::<IkEditor>() else {
            return self.report_ik_error("Inverse kinematics is closed.");
        };
        match position {
            Some(position) => editor.moved.insert(variable, position),
            None => editor.moved.remove(&variable),
        };
        editor.revision += 1;
        EditorCommandResult::succeeded("Moved target.", "ik", REFRESH.to_vec())
    }

    /// Write every moved target into its variable's default, as one history entry.
    pub fn keep_ik_targets(&mut self) -> EditorCommandResult {
        let Some((_, editor)) = self.preview::<IkEditor>() else {
            return self.report_ik_error("Inverse kinematics is closed.");
        };
        let commands: Vec<_> = editor
            .moved
            .iter()
            .map(|(variable, position)| GraphCommand::SetVariableDefault {
                variable: *variable,
                value: Some(GraphValue::Vec3(*position)),
            })
            .collect();
        let (result, _) = self.apply_graph_commands("Move Targets", commands);
        if result.is_success() {
            self.reset_ik_targets();
        }
        result
    }

    pub fn reset_ik_targets(&mut self) -> EditorCommandResult {
        let Some((_, editor)) = self.preview_mut::<IkEditor>() else {
            return self.report_ik_error("Inverse kinematics is closed.");
        };
        editor.moved.clear();
        editor.revision += 1;
        EditorCommandResult::succeeded("Reset targets.", "ik", REFRESH.to_vec())
    }

    fn ik_node(&mut self, node: NodeId) -> Result<GraphNode, EditorCommandResult> {
        let found = self
            .graph_snapshot()
            .and_then(|graph| graph.document.node(node).cloned());
        found.ok_or_else(|| self.report_ik_error("That node no longer exists."))
    }

    /// Where the last bone these rows name rests, or the origin before there is one.
    fn new_target(&self, rows: &[IkRow]) -> [f64; 3] {
        let pose = self
            .preview::<IkEditor>()
            .and_then(|(_, editor)| editor.skeleton.as_ref())
            .map(|skeleton| &skeleton.pose);
        let bone = rows
            .iter()
            .rev()
            .filter(|row| row.kind == IkRowKind::Bone)
            .find_map(|row| row.value.parse::<usize>().ok());
        let rest = pose
            .zip(bone)
            .and_then(|(pose, bone)| pose.bones.get(bone))
            .map(|bone| &bone.rest_model);
        rest.map_or([0.0; 3], |model| {
            [
                f64::from(model[12]),
                f64::from(model[13]),
                f64::from(model[14]),
            ]
        })
    }

    fn report_ik_error(&mut self, message: impl Into<String>) -> EditorCommandResult {
        let message = message.into();
        self.workspace.state.report_error(&message, "ik");
        EditorCommandResult::failed(
            message,
            "ik",
            EditorCommandErrorKind::Validation,
            REFRESH.to_vec(),
        )
    }
}

fn edit_label(node: &GraphNode, edit: IkEdit<'_>) -> String {
    let (verb, path) = match edit {
        IkEdit::Set { path, .. } => ("Set", path),
        IkEdit::Add { path } => ("Add to", path),
        IkEdit::Remove { path } => ("Remove", path),
    };
    let rows = ik_rows(node);
    let title = rows.iter().find(|row| row.path == path);
    format!("{verb} {}", title.map_or("field", |row| row.title.as_str()))
}

/// `name`, or `name 2` and on while another variable has it.
fn unused_name(document: Option<&GraphDocument>, name: &str) -> String {
    let taken = |candidate: &str| {
        document.is_some_and(|document| {
            let mut variables = document.variables.iter();
            variables.any(|variable| variable.name == candidate)
        })
    };
    if !taken(name) {
        return name.to_owned();
    }
    (2..)
        .map(|index| format!("{name} {index}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_default()
}
