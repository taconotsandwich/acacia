use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::play::LiveNodeEdit;
use crate::presentation::asset_structure::AssetStructurePanel;
use crate::presentation::inspector::{
    InspectorOptions, InspectorPanel, InspectorRow, inspected_node_ids, inspector_row,
};
use crate::state::{
    ComponentArrayOp, ConsoleEntry, EditorPanelSnapshot, EditorState, EditorStateError, SectionKind,
    component_descriptor_matches_name,
};

pub enum InspectorFieldEdit<'a> {
    Value(&'a str),
    Channel { index: usize, value: &'a str },
    Array(ComponentArrayOp),
    LayerBit { bit: u8, checked: bool },
}

/// A write to one field of a script on a node.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptFieldWrite<'a> {
    /// A value in the inspector's text form.
    Value(&'a str),
    /// The type of the reference the field holds, or none.
    ReferenceType(Option<u64>),
}

pub enum InspectorNodeAction<'a> {
    AttachComponent(&'a str),
    AttachScript(&'a str),
    RemoveComponent(&'a str),
    ResetComponent(&'a str),
    DetachScript(&'a str),
    SetSectionEnabled { section: &'a str, enabled: bool },
    SetActive(bool),
    RevertProperty { component: &'a str, field: &'a str },
    RevertAll,
    ApplyNodeAsset,
    UnpackNodeAsset,
}

impl EditorSession {
    pub fn act_on_inspector_row(&mut self, stamp: &str, action: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
        let Some(row) = panel.rows.iter().find(|row| row.stamp == stamp) else {
            return rejected("Inspector target changed; the stale edit was discarded.");
        };
        let providers = crate::package::inspector_actions();
        providers
            .into_iter()
            .find_map(|provider| (provider.action)(self, row, action))
            .unwrap_or_else(|| rejected("This inspector field has no authoring action."))
    }

    pub fn act_on_inspector_node(&mut self, stamp: &str, action: InspectorNodeAction<'_>) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
        if panel.target.stamp != stamp || panel.target.target_type != "node" {
            return rejected("Inspector node changed or is not editable.");
        }
        let targets = inspector_target_node_ids(&snapshot, &panel);
        if targets.len() > 1 {
            if matches!(
                action,
                InspectorNodeAction::RevertProperty { .. }
                    | InspectorNodeAction::RevertAll
                    | InspectorNodeAction::ApplyNodeAsset
                    | InspectorNodeAction::UnpackNodeAsset
            ) {
                return rejected("Instance override actions require a single selected node.");
            }
            if matches!(
                action,
                InspectorNodeAction::AttachComponent(_) | InspectorNodeAction::AttachScript(_)
            ) {
                self.presentation.inspector.component_filter.clear();
            }
            let label = multi_node_action_label(&action);
            let scope = self.workspace.state.begin_multi_edit_scope(&label);
            let mut combined: Option<EditorCommandResult> = None;
            for target_id in &targets {
                let result = self.act_on_node(target_id, clone_node_action(&action));
                if !result.is_success() {
                    self.workspace.state.abort_multi_edit_scope(scope);
                    return result;
                }
                match &mut combined {
                    Some(existing) => existing.extend_refresh(result.refresh_hints),
                    None => combined = Some(result),
                }
            }
            self.workspace.state.commit_multi_edit_scope(scope);
            return combined.unwrap_or_else(|| rejected("No inspector target nodes are selected."));
        }
        if matches!(
            action,
            InspectorNodeAction::AttachComponent(_) | InspectorNodeAction::AttachScript(_)
        ) {
            self.presentation.inspector.component_filter.clear();
        }
        self.act_on_node(&panel.target.id, action)
    }

    /// Revision of the expanded world nodes, matching `snapshot.nodes.revision()`.
    pub(crate) fn nodes_revision(&self) -> u64 {
        self.workspace.state.expanded_revision()
    }

    /// Run `write` on each of `nodes` as one undo step that keeps the
    /// selection. The first write that fails takes back the others and is
    /// returned; otherwise every result is, in order.
    pub(crate) fn write_each_node<T>(
        &mut self,
        label: &str,
        nodes: &[String],
        mut write: impl FnMut(&mut Self, &str) -> Result<T, T>,
    ) -> Result<Vec<T>, T> {
        let scope = self.workspace.state.begin_multi_edit_scope(label);
        let mut written = Vec::with_capacity(nodes.len());
        for node in nodes {
            match write(self, node) {
                Ok(result) => written.push(result),
                Err(failure) => {
                    self.workspace.state.abort_multi_edit_scope(scope);
                    return Err(failure);
                }
            }
        }
        self.workspace.state.commit_multi_edit_scope(scope);
        Ok(written)
    }

    /// Do `action` to `node` as the Inspector does. During play the running
    /// game gets what it changed, and a node only the game holds takes the
    /// actions that reach the game.
    pub(crate) fn act_on_node(&mut self, node: &str, action: InspectorNodeAction<'_>) -> EditorCommandResult {
        if self.is_running_only_node(node) {
            return self.act_on_running_node(node, action);
        }
        let section_name = match &action {
            InspectorNodeAction::SetSectionEnabled { section, .. } if !section.starts_with("script:") => self
                .workspace
                .state
                .component_manifest()
                .and_then(|manifest| {
                    manifest
                        .components
                        .iter()
                        .find(|descriptor| component_descriptor_matches_name(descriptor, section))
                })
                .map(|descriptor| descriptor.name.clone()),
            _ => None,
        };
        let action = match (action, section_name.as_deref()) {
            (InspectorNodeAction::SetSectionEnabled { enabled, .. }, Some(section)) => {
                InspectorNodeAction::SetSectionEnabled { section, enabled }
            }
            (action, _) => action,
        };
        let named = named_live_edit(&action);
        self.acting_on_game(node, named, |session| match action {
            InspectorNodeAction::AttachComponent(component) => session.attach_component_to_node(node, component),
            InspectorNodeAction::AttachScript(script) => session.attach_script_to_node(node, script),
            InspectorNodeAction::RemoveComponent(component) => session.remove_component_from_node(node, component),
            InspectorNodeAction::ResetComponent(component) => session.reset_component_on_node(node, component),
            InspectorNodeAction::DetachScript(script) => session.detach_script_from_node(node, script),
            InspectorNodeAction::SetSectionEnabled { section, enabled } => {
                session.set_section_enabled_on_node(node, section, enabled)
            }
            InspectorNodeAction::SetActive(active) => session.set_node_active(node, active),
            InspectorNodeAction::RevertProperty { component, field } => {
                session.revert_instance_property(node, component, field)
            }
            InspectorNodeAction::RevertAll => session.revert_all_instance_overrides(node),
            InspectorNodeAction::ApplyNodeAsset => session.apply_node_asset_overrides(node),
            InspectorNodeAction::UnpackNodeAsset => session.unpack_node_instance(node),
        })
    }

    pub fn rename_inspector_target(&mut self, stamp: &str, name: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
        if panel.target.stamp != stamp || !panel.target.can_rename {
            return rejected("Inspector target changed or cannot be renamed.");
        }
        match panel.target.target_type.as_str() {
            "node" if snapshot.inspector_selection_count <= 1 => self.rename_node(&panel.target.id, name),
            "asset" => self.rename_asset(&panel.target.id, name),
            _ => rejected("This inspector target cannot be renamed."),
        }
    }

    pub fn set_inspector_asset_labels(&mut self, stamp: &str, labels: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
        if panel.target.stamp != stamp || panel.target.target_type != "asset" {
            return rejected("Inspector asset changed; the stale labels were discarded.");
        }
        self.set_asset_labels(&panel.target.id, crate::presentation::assets::parse_labels(labels))
    }

    /// Resolve the original displayed row against the current document before
    /// choosing its authoring command. Frontends pass the row identity unchanged.
    pub fn edit_inspector_field(&mut self, stamp: &str, edit: InspectorFieldEdit<'_>) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let structure = AssetStructurePanel::from_snapshot(&snapshot);
        let panel = InspectorPanel::from_snapshot(&snapshot, &structure);
        let Some(row) = panel.rows.iter().find(|row| row.stamp == stamp) else {
            return rejected("Inspector target changed; the stale edit was discarded.");
        };
        if !row.editable {
            return rejected("This inspector field is read-only.");
        }
        let targets = inspector_target_node_ids(&snapshot, &panel);
        if targets.len() > 1 {
            return self.edit_inspector_field_multi(&snapshot, &panel, row, &targets, &edit);
        }
        let live_edit = (panel.target.target_type == "node")
            .then(|| live_edit_for_row(row))
            .flatten();
        let write = match RowWrite::resolve(&panel, row, &edit) {
            Ok(write) => write,
            Err(message) => return rejected(message),
        };
        if panel.target.target_type == "node" && self.is_running_only_node(&panel.target.id) {
            let (id, Some(live_edit)) = (&panel.target.id, live_edit) else {
                return rejected("This inspector field is read-only.");
            };
            if row.script || !row.component.is_empty() {
                let changed = write.changed_field(row).to_owned();
                return self.edit_running_node_with_editors(id, Some(live_edit), Some(&changed), |state| {
                    write.apply(state, id, row)
                });
            }
            return self.edit_running_node(id, Some(live_edit), |state| write.apply(state, id, row));
        }
        let mut result = self.commit_row_write(&panel, &panel.target.id, row, write);
        if let Some(edit) = live_edit.filter(|_| result.is_success())
            && let Err(error) = self.apply_live_node_edit(&panel.target.id, &edit)
        {
            self.push_console_entry(ConsoleEntry::warn(error.to_string(), "play"));
            result.extend_refresh([EditorRefreshHint::Console]);
        }
        result
    }

    fn edit_inspector_field_multi(
        &mut self,
        snapshot: &EditorPanelSnapshot,
        panel: &InspectorPanel,
        row: &InspectorRow,
        targets: &[String],
        edit: &InspectorFieldEdit<'_>,
    ) -> EditorCommandResult {
        let live_edit = live_edit_for_row(row);
        let per_target_row = needs_per_target_row(row, edit);
        let label = if row.component.is_empty() {
            format!("Edit {}", row.name)
        } else {
            format!("Edit {}.{}", row.component, row.name)
        };
        let scope = self.workspace.state.begin_multi_edit_scope(&label);
        let mut combined: Option<EditorCommandResult> = None;
        for target_id in targets {
            let target_row_owned = if per_target_row {
                let Some(resolved) = target_row_for_node(snapshot, &self.workspace.state, target_id, row) else {
                    self.workspace.state.abort_multi_edit_scope(scope);
                    return rejected("Inspector target changed; the stale edit was discarded.");
                };
                Some(resolved)
            } else {
                None
            };
            let target_row = target_row_owned.as_ref().unwrap_or(row);
            let write = match RowWrite::resolve(panel, target_row, edit) {
                Ok(write) => write,
                Err(message) => {
                    self.workspace.state.abort_multi_edit_scope(scope);
                    return rejected(message);
                }
            };
            let result = if self.is_running_only_node(target_id) {
                let Some(live_edit) = live_edit.clone() else {
                    self.workspace.state.abort_multi_edit_scope(scope);
                    return rejected("This inspector field is read-only.");
                };
                if target_row.script || !target_row.component.is_empty() {
                    let changed = write.changed_field(target_row).to_owned();
                    self.edit_running_node_with_editors(target_id, Some(live_edit), Some(&changed), |state| {
                        write.apply(state, target_id, target_row)
                    })
                } else {
                    self.edit_running_node(target_id, Some(live_edit), |state| {
                        write.apply(state, target_id, target_row)
                    })
                }
            } else {
                self.commit_row_write(panel, target_id, target_row, write)
            };
            if !result.is_success() {
                self.workspace.state.abort_multi_edit_scope(scope);
                return result;
            }
            match &mut combined {
                Some(existing) => existing.extend_refresh(result.refresh_hints),
                None => combined = Some(result),
            }
        }
        self.workspace.state.commit_multi_edit_scope(scope);
        let mut result = combined.unwrap_or_else(|| rejected("No inspector target nodes are selected."));
        if let Some(live_edit) = live_edit {
            for target_id in targets {
                if !self.is_running_only_node(target_id)
                    && let Err(error) = self.apply_live_node_edit(target_id, &live_edit)
                {
                    self.push_console_entry(ConsoleEntry::warn(error.to_string(), "play"));
                    result.extend_refresh([EditorRefreshHint::Console]);
                }
            }
        }
        result
    }

    fn commit_row_write(
        &mut self,
        panel: &InspectorPanel,
        target_id: &str,
        row: &InspectorRow,
        write: RowWrite<'_>,
    ) -> EditorCommandResult {
        match write {
            RowWrite::Value { field, value } => self.commit_inspector_value(panel, target_id, row, field, &value),
            RowWrite::ReferenceType { type_id } if panel.target.target_type == "asset" => {
                self.set_asset_field(target_id, &row.field_key, &type_id.unwrap_or(0).to_string())
            }
            RowWrite::ReferenceType { type_id } if row.script => {
                self.set_node_script_reference_type(target_id, &row.component, &row.field_key, type_id)
            }
            RowWrite::ReferenceType { type_id } => {
                self.set_node_component_reference_type(target_id, &row.component, &row.field_key, type_id)
            }
            RowWrite::Array { path, op } if panel.target.target_type == "asset" => {
                self.edit_asset_array(target_id, path, op)
            }
            RowWrite::Array { path, op } if panel.target.target_type == "project-settings" => {
                self.edit_project_setting_list(path, op)
            }
            RowWrite::Array { path, op } if row.script => {
                self.mutate_node_script_array(target_id, &row.component, path, op)
            }
            RowWrite::Array { path, op } => self.mutate_node_component_array(target_id, &row.component, path, op),
        }
    }

    /// Write `field` of script `script` on world node `node` as its default
    /// row writes it: the script's component editor runs on the commit,
    /// which is one undo step, and during play the running game gets the
    /// node's scripts.
    pub fn write_node_script_field(
        &mut self,
        node: &str,
        script: &str,
        field: &str,
        write: ScriptFieldWrite<'_>,
    ) -> EditorCommandResult {
        let mut result = match write {
            ScriptFieldWrite::Value(value) => self.set_node_script_field(node, script, field, value),
            ScriptFieldWrite::ReferenceType(type_id) => {
                self.set_node_script_reference_type(node, script, field, type_id)
            }
        };
        if result.is_success()
            && let Err(error) = self.apply_live_node_edit(node, &LiveNodeEdit::Scripts)
        {
            self.push_console_entry(ConsoleEntry::warn(error.to_string(), "play"));
            result.extend_refresh([EditorRefreshHint::Console]);
        }
        result
    }

    fn commit_inspector_value(
        &mut self,
        panel: &InspectorPanel,
        target_id: &str,
        row: &InspectorRow,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match row.editor_kind.as_str() {
            kind if kind.starts_with("node-asset-") => {
                self.presentation_mut().select_structure(&row.raw_value, &row.component);
                return self.set_node_asset_node_field(&row.raw_value, &row.component, field, value);
            }
            _ => {}
        }
        if let Some(provider) = crate::package::inspector_edit(row) {
            return (provider.set)(self, panel, row, field, value);
        }
        match panel.target.target_type.as_str() {
            "asset" => self.set_asset_field(target_id, field, value),
            "project-settings" => self.set_project_setting(field, value),
            "node" if row.script => self.set_node_script_field(target_id, &row.component, field, value),
            "node" if row.component.is_empty() => self.set_node_transform_field(target_id, field, value),
            "node" => self.set_node_component_field(target_id, &row.component, field, value),
            _ => rejected("This inspector field has no authoring target."),
        }
    }

    /// Act on `node`, a node only the running game holds. Its components and
    /// scripts, and turning it or one of its sections on or off, reach the
    /// game. It links to no node asset, as Unity drops the link from what a
    /// game instantiates, so the actions on that link do not apply.
    fn act_on_running_node(&mut self, node: &str, action: InspectorNodeAction<'_>) -> EditorCommandResult {
        let named = named_live_edit(&action);
        match action {
            InspectorNodeAction::AttachComponent(component) => {
                self.edit_running_node_with_editors(node, named, None, |state| {
                    state.attach_component_to_node(node, component)
                })
            }
            InspectorNodeAction::AttachScript(script) => {
                self.edit_running_node_with_editors(node, named, None, |state| {
                    state.attach_script_to_node(node, script)
                })
            }
            InspectorNodeAction::DetachScript(script) => {
                self.edit_running_node(node, named, |state| state.detach_script_from_node(node, script))
            }
            InspectorNodeAction::RemoveComponent(component) => {
                self.edit_running_node(node, named, |state| state.remove_component_from_node(node, component))
            }
            InspectorNodeAction::ResetComponent(component) => {
                self.edit_running_node(node, named, |state| state.reset_component_on_node(node, component))
            }
            InspectorNodeAction::SetActive(active) => {
                self.edit_running_node(node, named, |state| state.set_node_active(node, active))
            }
            InspectorNodeAction::SetSectionEnabled { section, enabled } => {
                self.edit_running_node(node, named, |state| {
                    state.set_section_enabled_on_node(node, section, enabled)
                })
            }
            InspectorNodeAction::RevertProperty { .. }
            | InspectorNodeAction::RevertAll
            | InspectorNodeAction::ApplyNodeAsset
            | InspectorNodeAction::UnpackNodeAsset => {
                rejected("A node the running game created links to no node asset.")
            }
        }
    }
}

/// What a field edit writes through its row, resolved from the row as the
/// Inspector showed it.
enum RowWrite<'a> {
    /// A value for one of the row's fields.
    Value { field: &'a str, value: String },
    /// The type of the reference the row holds, or none.
    ReferenceType { type_id: Option<u64> },
    /// A change to the array the row heads or belongs to.
    Array { path: &'a str, op: ComponentArrayOp },
}

impl<'a> RowWrite<'a> {
    fn resolve(
        panel: &InspectorPanel,
        row: &'a InspectorRow,
        edit: &InspectorFieldEdit<'_>,
    ) -> Result<Self, &'static str> {
        Ok(match *edit {
            InspectorFieldEdit::Value(value) if row.editor_kind == "reference-type" => {
                let type_id = value.parse::<u64>().map_err(|_| "Invalid reference type.")?;
                Self::ReferenceType {
                    type_id: (type_id != 0).then_some(type_id),
                }
            }
            InspectorFieldEdit::Value(value) => Self::Value {
                field: &row.field_key,
                value: value.to_owned(),
            },
            InspectorFieldEdit::Channel { index, value } => {
                let count = match row.editor_kind.as_str() {
                    "vec2" => 2,
                    "vec3" | "euler" => 3,
                    "vec4" | "quat" | "rgba" => 4,
                    _ => 0,
                };
                if index >= count {
                    return Err("This inspector row has no such channel.");
                }
                let keys = [&row.field_key_x, &row.field_key_y, &row.field_key_z, &row.field_key_w];
                if row.editor_kind == "rgba" && keys.iter().any(|key| *key != keys[0]) {
                    Self::Value {
                        field: keys[index],
                        value: value.to_owned(),
                    }
                } else {
                    let mut values = [
                        row.value_x.as_str(),
                        row.value_y.as_str(),
                        row.value_z.as_str(),
                        row.value_w.as_str(),
                    ];
                    // An unset field shows no channels: the ones not typed
                    // start at zero, a colour opaque and a quaternion unturned.
                    if values.iter().all(|channel| channel.is_empty()) {
                        let last = if matches!(row.editor_kind.as_str(), "rgba" | "quat") {
                            "1"
                        } else {
                            "0"
                        };
                        values = ["0", "0", "0", last];
                    }
                    values[index] = value;
                    Self::Value {
                        field: &row.field_key,
                        value: values[..count].join(", "),
                    }
                }
            }
            InspectorFieldEdit::Array(op) => {
                let header = row.editor_kind == "array-header";
                if !matches!(panel.target.target_type.as_str(), "node" | "asset" | "project-settings")
                    || row.fixed_size
                    || (!header && row.array_index < 0)
                {
                    return Err("This inspector row has no editable array structure.");
                }
                Self::Array {
                    // A header row names its array; an element row names an
                    // element or a value inside one.
                    path: if header {
                        &row.field_key
                    } else {
                        crate::presentation::inspector::array_path_from_field_key(&row.field_key)
                    },
                    op,
                }
            }
            InspectorFieldEdit::LayerBit { bit, checked } => {
                if row.editor_kind != "flags" || bit >= 32 {
                    return Err("Invalid layer-mask bit.");
                }
                let current = row.raw_value.trim().parse::<u32>().unwrap_or(0);
                let mask = if checked {
                    current | (1u32 << bit)
                } else {
                    current & !(1u32 << bit)
                };
                Self::Value {
                    field: &row.field_key,
                    value: mask.to_string(),
                }
            }
        })
    }

    /// The field path this write changes on `row`.
    fn changed_field<'b>(&'b self, row: &'b InspectorRow) -> &'b str {
        match self {
            Self::Value { field, .. } => field,
            Self::ReferenceType { .. } => &row.field_key,
            Self::Array { path, .. } => path,
        }
    }

    /// Write this to node `id` of `state`, through `row` of a world node.
    fn apply(self, state: &mut EditorState, id: &str, row: &InspectorRow) -> Result<(), EditorStateError> {
        let owner = row.component.as_str();
        match self {
            Self::Value { field, value } if row.script => state.set_node_script_field(id, owner, field, &value),
            Self::Value { field, value } if owner.is_empty() => state.set_node_transform_field(id, field, &value),
            Self::Value { field, value } => state.set_node_component_field(id, owner, field, &value),
            Self::ReferenceType { type_id } if row.script => {
                state.set_node_script_reference_type(id, owner, &row.field_key, type_id)
            }
            Self::ReferenceType { type_id } => {
                state.set_node_component_reference_type(id, owner, &row.field_key, type_id)
            }
            Self::Array { path, op } if row.script => state.mutate_node_script_array(id, owner, path, op),
            Self::Array { path, op } => state.mutate_node_component_array(id, owner, path, op),
        }
    }
}

/// The part of the node `action` names. The game gets it even where the
/// authored node already held what the action writes, since the game may
/// have changed that part itself.
fn named_live_edit(action: &InspectorNodeAction<'_>) -> Option<LiveNodeEdit> {
    match action {
        InspectorNodeAction::SetActive(_) => Some(LiveNodeEdit::Active),
        InspectorNodeAction::SetSectionEnabled { section, .. } => Some(section_live_edit(section)),
        InspectorNodeAction::ResetComponent(component) => Some(LiveNodeEdit::ComponentFields(component.to_string())),
        _ => None,
    }
}

/// The part of a node that turning `section` on or off writes.
fn section_live_edit(section: &str) -> LiveNodeEdit {
    if section.starts_with("script:") {
        LiveNodeEdit::Scripts
    } else {
        LiveNodeEdit::ComponentEnabled(section.to_string())
    }
}

/// The part of the world node a field row writes, or `None` for a row that
/// authors an asset the node only displays.
fn live_edit_for_row(row: &InspectorRow) -> Option<LiveNodeEdit> {
    let kind = row.editor_kind.as_str();
    if kind.starts_with("node-asset-") || crate::package::inspector_edit(row).is_some() {
        return None;
    }
    Some(if row.script {
        LiveNodeEdit::Scripts
    } else if row.component.is_empty() {
        LiveNodeEdit::Transform
    } else {
        LiveNodeEdit::ComponentFields(row.component.clone())
    })
}

fn rejected(message: &str) -> EditorCommandResult {
    EditorCommandResult::failed(
        message,
        "inspector",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Inspector],
    )
}

fn inspector_target_node_ids(snapshot: &EditorPanelSnapshot, panel: &InspectorPanel) -> Vec<String> {
    if panel.target.target_type != "node" {
        return Vec::new();
    }
    inspected_node_ids(snapshot).into_iter().map(str::to_owned).collect()
}

fn clone_node_action<'a>(action: &InspectorNodeAction<'a>) -> InspectorNodeAction<'a> {
    match *action {
        InspectorNodeAction::AttachComponent(component) => InspectorNodeAction::AttachComponent(component),
        InspectorNodeAction::AttachScript(script) => InspectorNodeAction::AttachScript(script),
        InspectorNodeAction::RemoveComponent(component) => InspectorNodeAction::RemoveComponent(component),
        InspectorNodeAction::ResetComponent(component) => InspectorNodeAction::ResetComponent(component),
        InspectorNodeAction::DetachScript(script) => InspectorNodeAction::DetachScript(script),
        InspectorNodeAction::SetSectionEnabled { section, enabled } => {
            InspectorNodeAction::SetSectionEnabled { section, enabled }
        }
        InspectorNodeAction::SetActive(active) => InspectorNodeAction::SetActive(active),
        InspectorNodeAction::RevertProperty { component, field } => {
            InspectorNodeAction::RevertProperty { component, field }
        }
        InspectorNodeAction::RevertAll => InspectorNodeAction::RevertAll,
        InspectorNodeAction::ApplyNodeAsset => InspectorNodeAction::ApplyNodeAsset,
        InspectorNodeAction::UnpackNodeAsset => InspectorNodeAction::UnpackNodeAsset,
    }
}

fn multi_node_action_label(action: &InspectorNodeAction<'_>) -> String {
    match action {
        InspectorNodeAction::AttachComponent(component) => format!("Attach {component}"),
        InspectorNodeAction::AttachScript(script) => format!("Attach {script}"),
        InspectorNodeAction::RemoveComponent(component) => format!("Remove {component}"),
        InspectorNodeAction::ResetComponent(component) => format!("Reset {component}"),
        InspectorNodeAction::DetachScript(script) => format!("Detach {script}"),
        InspectorNodeAction::SetSectionEnabled { section, enabled } => {
            format!("{} {section}", if *enabled { "Enable" } else { "Disable" })
        }
        InspectorNodeAction::SetActive(active) => {
            if *active {
                "Enable nodes".to_string()
            } else {
                "Disable nodes".to_string()
            }
        }
        InspectorNodeAction::RevertProperty { .. }
        | InspectorNodeAction::RevertAll
        | InspectorNodeAction::ApplyNodeAsset
        | InspectorNodeAction::UnpackNodeAsset => "Inspector action".to_string(),
    }
}

fn needs_per_target_row(row: &InspectorRow, edit: &InspectorFieldEdit<'_>) -> bool {
    match edit {
        InspectorFieldEdit::LayerBit { .. } => true,
        InspectorFieldEdit::Channel { .. } => {
            let keys = [&row.field_key_x, &row.field_key_y, &row.field_key_z, &row.field_key_w];
            !(row.editor_kind == "rgba" && keys.iter().any(|key| *key != keys[0]))
        }
        InspectorFieldEdit::Value(_) | InspectorFieldEdit::Array(_) => false,
    }
}

fn target_row_for_node(
    snapshot: &EditorPanelSnapshot,
    state: &EditorState,
    node_id: &str,
    row: &InspectorRow,
) -> Option<InspectorRow> {
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .or_else(|| snapshot.play_nodes.as_deref()?.iter().find(|node| node.id == node_id))?;
    let options = InspectorOptions::from_snapshot(snapshot);
    let expected_component_id = (!row.script && !row.component.is_empty()).then(|| {
        snapshot
            .component_descriptors
            .iter()
            .find(|descriptor| component_descriptor_matches_name(descriptor, &row.component))
            .map(|descriptor| descriptor.id)
    });
    let expected_script_id = (row.script && !row.component.is_empty()).then(|| {
        snapshot
            .script_behaviors
            .iter()
            .find(|behavior| behavior.is_named(&row.component))
            .map(|behavior| behavior.descriptor.id)
    });
    for section in state.node_inspector_sections(node) {
        let section_matches = match section.kind {
            SectionKind::Transform => row.component.is_empty() && !row.script,
            SectionKind::Component if !row.script => {
                section.component == row.component
                    || expected_component_id.flatten().is_some_and(|id| {
                        snapshot
                            .component_descriptors
                            .iter()
                            .find(|descriptor| component_descriptor_matches_name(descriptor, &section.component))
                            .is_some_and(|descriptor| descriptor.id == id)
                    })
            }
            SectionKind::Script if row.script => {
                section.component == row.component
                    || expected_script_id.flatten().is_some_and(|id| {
                        snapshot
                            .script_behaviors
                            .iter()
                            .find(|behavior| behavior.is_named(&section.component))
                            .is_some_and(|behavior| behavior.descriptor.id == id)
                    })
            }
            _ => false,
        };
        if !section_matches {
            continue;
        }
        for field in &section.fields {
            if field.field_key == row.field_key {
                return Some(inspector_row(field, &options));
            }
        }
    }
    None
}

#[cfg(test)]
#[path = "../tests/session/inspector_fields.rs"]
mod tests;
