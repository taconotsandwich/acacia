use acacia_editor::{
    presentation::{
        asset_structure::AssetStructurePanel,
        inspector::{InspectorPanel, InspectorRow},
        options, TreeView,
    },
    session::{InspectorFieldEdit, InspectorNodeAction},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiActionKind, UiDocumentInstanceId, UiElementId};

use crate::{
    actions,
    presentation::{flag, text},
};

#[derive(Clone)]
enum Target {
    Field(InspectorRow),
    Components,
}

#[derive(Clone)]
pub(super) struct Picker {
    target: Target,
    target_stamp: String,
    view: TreeView,
    pub anchor: Option<UiElementId>,
}

struct OptionRow {
    key: String,
    label: String,
    kind: String,
    path: String,
    mark: String,
}

impl Picker {
    pub fn components(stamp: String, anchor: Option<UiElementId>) -> Self {
        Self {
            target: Target::Components,
            target_stamp: stamp,
            view: TreeView::default(),
            anchor,
        }
    }

    pub fn field(row: InspectorRow, target_stamp: String, anchor: UiElementId) -> Self {
        Self {
            target: Target::Field(row),
            target_stamp,
            view: TreeView::default(),
            anchor: Some(anchor),
        }
    }

    pub fn matches(&self, snapshot: &EditorPanelSnapshot) -> bool {
        let panel =
            InspectorPanel::from_snapshot(snapshot, &AssetStructurePanel::from_snapshot(snapshot));
        self.target_stamp == panel.target.stamp
            && match &self.target {
                Target::Components => panel.target.target_type == "node",
                Target::Field(field) => panel
                    .rows
                    .iter()
                    .any(|row| row.stamp == field.stamp && row.editable),
            }
    }

    pub fn components_open(&self) -> bool {
        matches!(self.target, Target::Components)
    }

    pub fn can_build(&self, snapshot: &EditorPanelSnapshot) -> bool {
        matches!(self.target, Target::Components)
            && self.matches(snapshot)
            && options::component_options(snapshot, &self.view.filter).is_empty()
            && options::component_picker_needs_build(snapshot)
    }

    fn refresh_field(&mut self, snapshot: &EditorPanelSnapshot) -> bool {
        let panel =
            InspectorPanel::from_snapshot(snapshot, &AssetStructurePanel::from_snapshot(snapshot));
        if panel.target.stamp != self.target_stamp {
            return false;
        }
        let Target::Field(previous) = &self.target else {
            return false;
        };
        let Some(row) = panel.rows.into_iter().find(|row| {
            row.component == previous.component
                && row.field_key == previous.field_key
                && row.group == previous.group
                && row.name == previous.name
                && row.editor_kind == previous.editor_kind
                && row.editable
        }) else {
            return false;
        };
        self.target = Target::Field(row);
        true
    }

    fn options(&self, snapshot: &EditorPanelSnapshot) -> Vec<OptionRow> {
        match &self.target {
            Target::Components => options::component_options(snapshot, &self.view.filter)
                .into_iter()
                .map(|row| OptionRow {
                    key: format!("{}\n{}", row.kind, row.value),
                    label: row.name,
                    kind: row.kind,
                    path: row.path,
                    mark: String::new(),
                })
                .collect(),
            Target::Field(row) if matches!(row.editor_kind.as_str(), "asset" | "node") => {
                options::reference_options(
                    snapshot,
                    &row.editor_kind,
                    &row.asset_type,
                    &self.view.filter,
                    &self.view.collapsed,
                )
                .into_iter()
                .map(|option| OptionRow {
                    key: if option.is_folder {
                        format!("folder\n{}", option.value)
                    } else {
                        format!("value\n{}", option.value)
                    },
                    label: format!(
                        "{}{}",
                        "  ".repeat(option.depth.max(0) as usize),
                        option.label
                    ),
                    kind: option.kind,
                    path: option.path,
                    mark: if option.is_folder {
                        if option.expanded {
                            "v"
                        } else {
                            ">"
                        }
                    } else if option.value == row.raw_value {
                        "*"
                    } else {
                        ""
                    }
                    .into(),
                })
                .collect()
            }
            Target::Field(row) => row
                .variants
                .iter()
                .enumerate()
                .filter(|(_, label)| {
                    label
                        .to_lowercase()
                        .contains(&self.view.filter.to_lowercase())
                })
                .map(|(index, label)| {
                    let flags = row.editor_kind == "flags";
                    let value = row.option_values.get(index).unwrap_or(label);
                    let checked = if flags {
                        acacia_editor::presentation::inspector::layer_mask_bit_set(
                            &row.raw_value,
                            index as i32,
                        )
                    } else {
                        row.selected_index == index as i32
                    };
                    OptionRow {
                        key: if flags {
                            format!("bit\n{index}")
                        } else {
                            format!("value\n{value}")
                        },
                        label: label.clone(),
                        kind: String::new(),
                        path: String::new(),
                        mark: if flags {
                            if checked {
                                "[x]"
                            } else {
                                "[ ]"
                            }
                        } else if checked {
                            "*"
                        } else {
                            ""
                        }
                        .into(),
                    }
                })
                .collect(),
        }
    }
}

pub(super) fn publish(
    picker: Option<&Picker>,
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    collections: &mut UiCollectionRows,
) {
    let Some(picker) = picker else { return };
    let component = matches!(picker.target, Target::Components);
    let reference = matches!(&picker.target, Target::Field(row) if matches!(row.editor_kind.as_str(), "asset" | "node"));
    text(
        commands,
        document,
        "picker-class",
        if reference { "references" } else { "choices" },
    );
    text(
        commands,
        document,
        "picker-title",
        match &picker.target {
            Target::Components => "Add Component",
            Target::Field(row) => &row.name,
        },
    );
    text(commands, document, "picker-filter", &picker.view.filter);
    let options = picker.options(snapshot);
    flag(commands, document, "picker-empty", options.is_empty());
    flag(
        commands,
        document,
        "picker-has-options",
        !options.is_empty(),
    );
    flag(
        commands,
        document,
        "picker-can-build",
        picker.can_build(snapshot),
    );
    let empty_message = if component {
        options::component_picker_message(snapshot)
    } else {
        "No matching options".into()
    };
    text(
        commands,
        document,
        "picker-message-tone",
        if empty_message == "No attachable components" {
            ""
        } else {
            "error"
        },
    );
    text(commands, document, "picker-empty-message", &empty_message);
    let rows = options
        .into_iter()
        .map(|option| {
            let icon = if option.kind == "Script" {
                "document-text"
            } else {
                "document"
            };
            UiCollectionRow::new(option.key)
                .text("name", option.label)
                .text("kind", option.kind)
                .text("path", option.path)
                .text("mark", option.mark)
                .text("icon", icon)
        })
        .collect();
    collections.publish(
        commands,
        document,
        if component {
            "component-options"
        } else {
            "field-options"
        },
        rows,
    );
}

pub(super) fn handle(
    picker: &mut Option<Picker>,
    event: &UiActionEvent,
    session: &SessionHandle,
) -> Option<Result<(), String>> {
    let current = picker.as_mut()?;
    let id = event.authored_id();
    if (matches!(id, "picker-cancel" | "component-cancel") && event.kind() == UiActionKind::Command)
        || (matches!(id, "field-picker-popup" | "component-picker-popup")
            && event.kind() == UiActionKind::PopupClosed)
    {
        *picker = None;
        return Some(Ok(()));
    }
    if matches!(id, "picker-filter" | "component-filter")
        && event.kind() == UiActionKind::TextChanged
    {
        current.view.filter = event.text()?.to_owned();
        return Some(Ok(()));
    }
    if !matches!(id, "field-option" | "component-option") || event.kind() != UiActionKind::Command {
        return None;
    }
    let key = event.item_text_key()?;
    let snapshot = session.read().snapshot;
    if !current.matches(&snapshot) {
        *picker = None;
        return Some(Err(
            "The picker target changed; the selection was discarded.".into(),
        ));
    }
    if !current.options(&snapshot).iter().any(|row| row.key == key) {
        return Some(Err("The option is no longer available.".into()));
    }
    let (kind, value) = key.split_once('\n')?;
    if kind == "folder" {
        current.view.toggle(value);
        return Some(Ok(()));
    }
    let kind = kind.to_owned();
    let value = value.to_owned();
    let target = current.target.clone();
    let target_stamp = current.target_stamp.clone();
    let keep_open = matches!(&target, Target::Field(row) if row.editor_kind == "flags");
    let result = session
        .command(move |session| match target {
            Target::Components => session.act_on_inspector_node(
                &target_stamp,
                if kind == "Script" {
                    InspectorNodeAction::AttachScript(&value)
                } else {
                    InspectorNodeAction::AttachComponent(&value)
                },
            ),
            Target::Field(row) if row.editor_kind == "flags" => {
                let bit = value
                    .parse::<u8>()
                    .expect("the option came from the flags list");
                let checked = !acacia_editor::presentation::inspector::layer_mask_bit_set(
                    &row.raw_value,
                    i32::from(bit),
                );
                session
                    .edit_inspector_field(&row.stamp, InspectorFieldEdit::LayerBit { bit, checked })
            }
            Target::Field(row) => {
                session.edit_inspector_field(&row.stamp, InspectorFieldEdit::Value(&value))
            }
        })
        .map(actions::result)
        .unwrap_or_else(|| Err("Editor session has stopped.".into()));
    if !keep_open || result.is_err() || !current.refresh_field(&session.read().snapshot) {
        *picker = None;
    }
    Some(result)
}
