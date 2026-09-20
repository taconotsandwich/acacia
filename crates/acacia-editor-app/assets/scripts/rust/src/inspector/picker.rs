use acacia_ui::script::{UiCollectionRow, UiCollectionRows};
use std::collections::HashSet;

use acacia_editor::{
    presentation::{inspector::InspectorRow, options},
    session::{InspectorFieldEdit, InspectorNodeAction},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{arena_slice, arena_str, UiActionEvent, UiPresentationCommands};
use acacia_ui_api::{UiActionKind, UiActionPayloadData, UiDocumentInstanceId};

use crate::{
    actions,
    presentation::{flag, text},
};

#[derive(Clone)]
enum Target {
    Field(InspectorRow),
    Components(String),
}

#[derive(Clone)]
pub(super) struct Picker {
    target: Target,
    filter: String,
}

struct OptionRow {
    label: String,
    value: String,
    kind: String,
}

impl Picker {
    pub fn components(stamp: String) -> Self {
        Self {
            target: Target::Components(stamp),
            filter: String::new(),
        }
    }
    pub fn field(row: InspectorRow) -> Self {
        Self {
            target: Target::Field(row),
            filter: String::new(),
        }
    }

    fn options(&self, snapshot: &EditorPanelSnapshot) -> Vec<OptionRow> {
        match &self.target {
            Target::Components(_) => options::component_options(snapshot, &self.filter)
                .into_iter()
                .map(|row| OptionRow {
                    label: row.name,
                    value: row.value,
                    kind: row.kind,
                })
                .collect(),
            Target::Field(row) if matches!(row.editor_kind.as_str(), "asset" | "node") => {
                options::reference_options(
                    snapshot,
                    &row.editor_kind,
                    &row.asset_type,
                    &self.filter,
                    &HashSet::new(),
                )
                .into_iter()
                .filter(|row| !row.is_folder)
                .map(|row| OptionRow {
                    label: row.label,
                    value: row.value,
                    kind: row.kind,
                })
                .collect()
            }
            Target::Field(row) => row
                .variants
                .iter()
                .enumerate()
                .filter(|(_, label)| label.to_lowercase().contains(&self.filter.to_lowercase()))
                .map(|(index, label)| OptionRow {
                    label: label.clone(),
                    value: if row.editor_kind == "flags" {
                        index.to_string()
                    } else {
                        row.option_values.get(index).unwrap_or(label).clone()
                    },
                    kind: String::new(),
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
    flag(commands, document, "picker-open", picker.is_some());
    let Some(picker) = picker else { return };
    text(
        commands,
        document,
        "picker-title",
        match &picker.target {
            Target::Components(_) => "Add Component",
            Target::Field(row) => &row.name,
        },
    );
    text(commands, document, "picker-filter", &picker.filter);
    let rows = picker
        .options(snapshot)
        .into_iter()
        .map(|option| {
            UiCollectionRow::new(format!("{}\n{}", option.kind, option.value))
                .text("name", option.label)
                .text("kind", option.kind)
        })
        .collect();
    collections.publish(commands, document, "field-options", rows);
}

pub(super) fn handle(
    picker: &mut Option<Picker>,
    event: &UiActionEvent,
    session: &SessionHandle,
) -> Option<Result<(), String>> {
    let current = picker.as_mut()?;
    if event.authored_id() == "picker-cancel" && event.kind() == UiActionKind::Command {
        *picker = None;
        return Some(Ok(()));
    }
    if event.authored_id() == "picker-filter" && event.kind() == UiActionKind::TextChanged {
        current.filter = event.text()?.to_owned();
        return Some(Ok(()));
    }
    if event.authored_id() != "field-options" {
        return None;
    };
    let UiActionPayloadData::Selection(selection) = event.payload()? else {
        return None;
    };
    let keys = arena_slice(event.arena(), selection.selected_keys)?;
    let value = arena_str(event.arena(), keys.first()?.text)?;
    let (kind, value) = value.split_once('\n')?;
    let kind = kind.to_owned();
    let value = value.to_owned();
    let target = current.target.clone();
    *picker = None;
    Some(
        session
            .command(move |session| match target {
                Target::Components(stamp) => session.act_on_inspector_node(
                    &stamp,
                    if kind == "Script" {
                        InspectorNodeAction::AttachScript(&value)
                    } else {
                        InspectorNodeAction::AttachComponent(&value)
                    },
                ),
                Target::Field(row) if row.editor_kind == "flags" => {
                    let bit = value.parse::<u8>().unwrap_or(32);
                    let checked = !acacia_editor::presentation::inspector::layer_mask_bit_set(
                        &row.raw_value,
                        i32::from(bit),
                    );
                    session.edit_inspector_field(
                        &row.stamp,
                        InspectorFieldEdit::LayerBit { bit, checked },
                    )
                }
                Target::Field(row) => {
                    session.edit_inspector_field(&row.stamp, InspectorFieldEdit::Value(&value))
                }
            })
            .map(actions::result)
            .unwrap_or_else(|| Err("Editor session has stopped.".to_owned())),
    )
}
