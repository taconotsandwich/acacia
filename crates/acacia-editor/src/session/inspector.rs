use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::play::LiveNodeEdit;
use crate::presentation::asset_structure::AssetStructurePanel;
use crate::presentation::inspector::{InspectorPanel, InspectorRow};
use crate::state::{
    ComponentArrayOp, ConsoleEntry, EditorState, EditorStateError,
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
    pub fn act_on_inspector_node(
        &mut self,
        stamp: &str,
        action: InspectorNodeAction<'_>,
    ) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let panel = InspectorPanel::from_snapshot(
            &snapshot,
            &AssetStructurePanel::from_snapshot(&snapshot),
        );
        if panel.target.stamp != stamp
            || panel.target.target_type != "node"
            || snapshot.inspector_selection_count > 1
        {
            return rejected("Inspector node changed or is not individually editable.");
        }
        if matches!(
            action,
            InspectorNodeAction::AttachComponent(_) | InspectorNodeAction::AttachScript(_)
        ) {
            self.presentation.inspector.component_filter.clear();
        }
        self.act_on_node(&panel.target.id, action)
    }

    /// Do `action` to `node` as the Inspector does. During play the running
    /// game gets what it changed, and a node only the game holds takes the
    /// actions that reach the game.
    pub(crate) fn act_on_node(
        &mut self,
        node: &str,
        action: InspectorNodeAction<'_>,
    ) -> EditorCommandResult {
        if self.is_running_only_node(node) {
            return self.act_on_running_node(node, action);
        }
        let section_name = match &action {
            InspectorNodeAction::SetSectionEnabled { section, .. }
                if !section.starts_with("script:") =>
            {
                self.workspace
                    .state
                    .component_manifest()
                    .and_then(|manifest| {
                        manifest.components.iter().find(|descriptor| {
                            component_descriptor_matches_name(descriptor, section)
                        })
                    })
                    .map(|descriptor| descriptor.name.clone())
            }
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
            InspectorNodeAction::AttachComponent(component) => {
                session.attach_component_to_node(node, component)
            }
            InspectorNodeAction::AttachScript(script) => {
                session.attach_script_to_node(node, script)
            }
            InspectorNodeAction::RemoveComponent(component) => {
                session.remove_component_from_node(node, component)
            }
            InspectorNodeAction::ResetComponent(component) => {
                session.reset_component_on_node(node, component)
            }
            InspectorNodeAction::DetachScript(script) => {
                session.detach_script_from_node(node, script)
            }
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
        let panel = InspectorPanel::from_snapshot(
            &snapshot,
            &AssetStructurePanel::from_snapshot(&snapshot),
        );
        if panel.target.stamp != stamp || !panel.target.can_rename {
            return rejected("Inspector target changed or cannot be renamed.");
        }
        match panel.target.target_type.as_str() {
            "node" if snapshot.inspector_selection_count <= 1 => {
                self.rename_node(&panel.target.id, name)
            }
            "asset" => self.rename_asset(&panel.target.id, name),
            _ => rejected("This inspector target cannot be renamed."),
        }
    }

    pub fn set_inspector_asset_labels(&mut self, stamp: &str, labels: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let panel = InspectorPanel::from_snapshot(
            &snapshot,
            &AssetStructurePanel::from_snapshot(&snapshot),
        );
        if panel.target.stamp != stamp || panel.target.target_type != "asset" {
            return rejected("Inspector asset changed; the stale labels were discarded.");
        }
        self.set_asset_labels(
            &panel.target.id,
            crate::presentation::assets::parse_labels(labels),
        )
    }

    /// Resolve the original displayed row against the current document before
    /// choosing its authoring command. Frontends pass the row identity unchanged.
    pub fn edit_inspector_field(
        &mut self,
        stamp: &str,
        edit: InspectorFieldEdit<'_>,
    ) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let structure = AssetStructurePanel::from_snapshot(&snapshot);
        let panel = InspectorPanel::from_snapshot(&snapshot, &structure);
        let Some(row) = panel.rows.iter().find(|row| row.stamp == stamp) else {
            return rejected("Inspector target changed; the stale edit was discarded.");
        };
        if !row.editable
            || (panel.target.target_type == "node" && snapshot.inspector_selection_count > 1)
        {
            return rejected("This inspector field is read-only.");
        }
        let live_edit = (panel.target.target_type == "node")
            .then(|| live_edit_for_row(row))
            .flatten();
        let write = match RowWrite::resolve(&panel, row, edit) {
            Ok(write) => write,
            Err(message) => return rejected(message),
        };
        if panel.target.target_type == "node" && self.is_running_only_node(&panel.target.id) {
            let (id, Some(live_edit)) = (&panel.target.id, live_edit) else {
                return rejected("This inspector field is read-only.");
            };
            return self
                .edit_running_node(id, Some(live_edit), |state| write.apply(state, id, row));
        }
        let mut result = match write {
            RowWrite::Value { field, value } => {
                self.commit_inspector_value(&panel, row, field, &value)
            }
            RowWrite::ReferenceType { type_id } if panel.target.target_type == "asset" => self
                .set_asset_field(
                    &panel.target.id,
                    &row.field_key,
                    &type_id.unwrap_or(0).to_string(),
                ),
            RowWrite::ReferenceType { type_id } if row.script => self
                .set_node_script_reference_type(
                    &panel.target.id,
                    &row.component,
                    &row.field_key,
                    type_id,
                ),
            RowWrite::ReferenceType { type_id } => self.set_node_component_reference_type(
                &panel.target.id,
                &row.component,
                &row.field_key,
                type_id,
            ),
            RowWrite::Array { path, op } if panel.target.target_type == "asset" => {
                self.edit_asset_array(&panel.target.id, path, op)
            }
            RowWrite::Array { path, op } if panel.target.target_type == "project-settings" => {
                self.edit_project_setting_list(path, op)
            }
            RowWrite::Array { path, op } if row.script => {
                self.mutate_node_script_array(&panel.target.id, &row.component, path, op)
            }
            RowWrite::Array { path, op } => {
                self.mutate_node_component_array(&panel.target.id, &row.component, path, op)
            }
        };
        if let Some(edit) = live_edit.filter(|_| result.is_success())
            && let Err(error) = self.apply_live_node_edit(&panel.target.id, &edit)
        {
            self.push_console_entry(ConsoleEntry::warn(error, "play"));
            result.extend_refresh([EditorRefreshHint::Console]);
        }
        result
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
            ScriptFieldWrite::Value(value) => {
                self.set_node_script_field(node, script, field, value)
            }
            ScriptFieldWrite::ReferenceType(type_id) => {
                self.set_node_script_reference_type(node, script, field, type_id)
            }
        };
        if result.is_success()
            && let Err(error) = self.apply_live_node_edit(node, &LiveNodeEdit::Scripts)
        {
            self.push_console_entry(ConsoleEntry::warn(error, "play"));
            result.extend_refresh([EditorRefreshHint::Console]);
        }
        result
    }

    fn commit_inspector_value(
        &mut self,
        panel: &InspectorPanel,
        row: &InspectorRow,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match row.editor_kind.as_str() {
            kind if kind.starts_with("node-asset-") => {
                self.presentation_mut()
                    .select_structure(&row.raw_value, &row.component);
                return self.set_node_asset_node_field(
                    &row.raw_value,
                    &row.component,
                    field,
                    value,
                );
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "ui-element-field" => {
                self.presentation_mut()
                    .select_ui_element(&row.raw_value, &row.component);
                return self.set_ui_document_element_field(
                    &row.raw_value,
                    &row.component,
                    field,
                    value,
                );
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "ui-stylesheet-field" => {
                self.presentation_mut()
                    .select_ui_element(&row.raw_value, &panel.ui_selection.element_id);
                return self.set_ui_document_stylesheet_field(
                    &row.raw_value,
                    &row.component,
                    field,
                    value,
                );
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "css-stylesheet-field" => {
                self.presentation_mut()
                    .select_structure(&row.raw_value, field);
                return self.set_css_stylesheet_field(&row.raw_value, field, value);
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            kind if kind.starts_with("ui-style-") => {
                self.presentation_mut()
                    .select_ui_element(&row.raw_value, &row.component);
                return self.set_ui_document_style_property(
                    &row.raw_value,
                    &row.component,
                    field,
                    value,
                );
            }
            _ => {}
        }
        match panel.target.target_type.as_str() {
            "asset" => self.set_asset_field(&panel.target.id, field, value),
            "project-settings" => self.set_project_setting(field, value),
            "node" if row.script => {
                self.set_node_script_field(&panel.target.id, &row.component, field, value)
            }
            "node" if row.component.is_empty() => {
                self.set_node_transform_field(&panel.target.id, field, value)
            }
            "node" => self.set_node_component_field(&panel.target.id, &row.component, field, value),
            _ => rejected("This inspector field has no authoring target."),
        }
    }

    /// Act on `node`, a node only the running game holds. Its components and
    /// scripts, and turning it or one of its sections on or off, reach the
    /// game. It links to no node asset, as Unity drops the link from what a
    /// game instantiates, so the actions on that link do not apply.
    fn act_on_running_node(
        &mut self,
        node: &str,
        action: InspectorNodeAction<'_>,
    ) -> EditorCommandResult {
        let named = named_live_edit(&action);
        match action {
            InspectorNodeAction::AttachComponent(component) => {
                self.edit_running_node(node, named, |state| {
                    state.attach_component_to_node(node, component)
                })
            }
            InspectorNodeAction::AttachScript(script) => {
                self.edit_running_node(node, named, |state| {
                    state.attach_script_to_node(node, script)
                })
            }
            InspectorNodeAction::DetachScript(script) => {
                self.edit_running_node(node, named, |state| {
                    state.detach_script_from_node(node, script)
                })
            }
            InspectorNodeAction::RemoveComponent(component) => {
                self.edit_running_node(node, named, |state| {
                    state.remove_component_from_node(node, component)
                })
            }
            InspectorNodeAction::ResetComponent(component) => {
                self.edit_running_node(node, named, |state| {
                    state.reset_component_on_node(node, component)
                })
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
        edit: InspectorFieldEdit<'_>,
    ) -> Result<Self, &'static str> {
        Ok(match edit {
            InspectorFieldEdit::Value(value) if row.editor_kind == "reference-type" => {
                let type_id = value
                    .parse::<u64>()
                    .map_err(|_| "Invalid reference type.")?;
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
                let keys = [
                    &row.field_key_x,
                    &row.field_key_y,
                    &row.field_key_z,
                    &row.field_key_w,
                ];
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
                    values[index] = value;
                    Self::Value {
                        field: &row.field_key,
                        value: values[..count].join(", "),
                    }
                }
            }
            InspectorFieldEdit::Array(op) => {
                let header = row.editor_kind == "array-header";
                if !matches!(
                    panel.target.target_type.as_str(),
                    "node" | "asset" | "project-settings"
                ) || row.fixed_size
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

    /// Write this to node `id` of `state`, through `row` of a world node.
    fn apply(
        self,
        state: &mut EditorState,
        id: &str,
        row: &InspectorRow,
    ) -> Result<(), EditorStateError> {
        let owner = row.component.as_str();
        match self {
            Self::Value { field, value } if row.script => {
                state.set_node_script_field(id, owner, field, &value)
            }
            Self::Value { field, value } if owner.is_empty() => {
                state.set_node_transform_field(id, field, &value)
            }
            Self::Value { field, value } => {
                state.set_node_component_field(id, owner, field, &value)
            }
            Self::ReferenceType { type_id } if row.script => {
                state.set_node_script_reference_type(id, owner, &row.field_key, type_id)
            }
            Self::ReferenceType { type_id } => {
                state.set_node_component_reference_type(id, owner, &row.field_key, type_id)
            }
            Self::Array { path, op } if row.script => {
                state.mutate_node_script_array(id, owner, path, op)
            }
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
        InspectorNodeAction::ResetComponent(component) => {
            Some(LiveNodeEdit::ComponentFields(component.to_string()))
        }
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
    if kind.starts_with("node-asset-") || kind.starts_with("ui-") || kind == "css-stylesheet-field"
    {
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

#[cfg(test)]
#[path = "../tests/session/inspector_fields.rs"]
mod tests;
