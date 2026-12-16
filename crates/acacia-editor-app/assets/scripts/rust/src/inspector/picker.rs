use acacia_editor::{
    presentation::{
        TreeView,
        asset_structure::AssetStructurePanel,
        inspector::{InspectorPanel, InspectorRow},
        options,
    },
    session::{EditorCommandResult, EditorSession, InspectorFieldEdit, InspectorNodeAction},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UIDocumentInstanceId, UIElementId, UIEventId, UIEventPhase, UIPropertyId};
use acacia_ui_script::{
    UIActionEvent, UICollectionRow, UICollectionRows, UIPresentationCommands, UIPresentationSnapshot,
};

use crate::{
    actions,
    component_icons::{self, IconImages, IconView},
    elements::Elements,
    presentation::{flag, text},
    reference_field::{OptionRow, ReferenceField, ReferenceTarget},
};
use acacia_script_rs::script::EditorIcons;
use std::sync::Arc;

/// What the popup edits; the inspector's own targets carry the stamp of the
/// inspector target they opened on.
#[derive(Clone)]
#[allow(clippy::large_enum_variant)]
enum Target {
    Field(InspectorRow, String),
    Components(String),
    Reference(ReferenceField),
}

/// An inspector row's reference: its value goes through the row's stamp.
struct InspectorReference {
    target_stamp: String,
    stamp: String,
}

impl ReferenceTarget for InspectorReference {
    fn current(&self, snapshot: &EditorPanelSnapshot) -> bool {
        let panel = InspectorPanel::from_snapshot(snapshot, &AssetStructurePanel::from_snapshot(snapshot));
        self.target_stamp == panel.target.stamp && panel.rows.iter().any(|row| row.stamp == self.stamp && row.editable)
    }

    fn commit(&self, session: &SessionHandle, value: &str) -> Result<(), crate::actions::ShellActionError> {
        let stamp = self.stamp.clone();
        let value = value.to_owned();
        command(session, move |session| {
            session.edit_inspector_field(&stamp, InspectorFieldEdit::Value(&value))
        })
    }
}

fn command(
    session: &SessionHandle,
    edit: impl FnOnce(&mut EditorSession) -> EditorCommandResult + Send + 'static,
) -> Result<(), crate::actions::ShellActionError> {
    session
        .command(edit)
        .map(actions::result)
        .unwrap_or_else(|| Err(crate::actions::ShellActionError::refused("Editor session has stopped.")))
}

#[derive(Clone)]
pub(super) struct Picker {
    target: Target,
    view: TreeView,
    pub anchor: Option<UIElementId>,
    /// The width of the field that opened the picker, measured the frame after
    /// the click; the popup opens once it is known and follows it after.
    pub width: Option<f32>,
    /// The popup size last applied.
    fitted: Option<[f32; 2]>,
}

impl Picker {
    fn new(target: Target, anchor: Option<UIElementId>) -> Self {
        Self {
            target,
            view: TreeView::default(),
            anchor,
            width: None,
            fitted: None,
        }
    }

    pub fn components(stamp: String, anchor: Option<UIElementId>) -> Self {
        Self::new(Target::Components(stamp), anchor)
    }

    pub fn field(row: InspectorRow, target_stamp: String, anchor: UIElementId) -> Self {
        let target = if matches!(row.editor_kind.as_str(), "asset" | "node") {
            Target::Reference(ReferenceField {
                kind: row.editor_kind.clone(),
                filter: row.asset_type.clone(),
                value: row.raw_value.clone(),
                target: Arc::new(InspectorReference {
                    target_stamp,
                    stamp: row.stamp.clone(),
                }),
            })
        } else {
            Target::Field(row, target_stamp)
        };
        Self::new(target, Some(anchor))
    }

    pub fn reference(field: ReferenceField, anchor: UIElementId) -> Self {
        Self::new(Target::Reference(field), Some(anchor))
    }

    pub fn matches(&self, snapshot: &EditorPanelSnapshot) -> bool {
        let panel = || InspectorPanel::from_snapshot(snapshot, &AssetStructurePanel::from_snapshot(snapshot));
        match &self.target {
            Target::Reference(field) => field.target.current(snapshot),
            Target::Components(stamp) => {
                let panel = panel();
                *stamp == panel.target.stamp && panel.target.target_type == "node"
            }
            Target::Field(field, stamp) => {
                let panel = panel();
                *stamp == panel.target.stamp && panel.rows.iter().any(|row| row.stamp == field.stamp && row.editable)
            }
        }
    }

    pub fn components_open(&self) -> bool {
        matches!(self.target, Target::Components(_))
    }

    pub fn is_combo(&self) -> bool {
        matches!(&self.target, Target::Field(row, _) if row.editor_kind != "flags")
    }

    pub fn selected_combo_value(&self) -> Option<&str> {
        let Target::Field(row, _) = &self.target else {
            return None;
        };
        if row.editor_kind == "flags" || row.selected_index < 0 {
            return None;
        }
        let index = row.selected_index as usize;
        row.option_values
            .get(index)
            .or_else(|| row.variants.get(index))
            .map(String::as_str)
    }

    fn combo_options(&self) -> Vec<(String, String)> {
        let Target::Field(row, _) = &self.target else {
            return Vec::new();
        };
        if row.editor_kind == "flags" {
            return Vec::new();
        }
        row.variants
            .iter()
            .enumerate()
            .map(|(index, label)| {
                let value = row.option_values.get(index).unwrap_or(label);
                (value.clone(), label.clone())
            })
            .collect()
    }

    fn has_combo_value(&self, value: &str) -> bool {
        let Target::Field(row, _) = &self.target else {
            return false;
        };
        row.variants
            .iter()
            .enumerate()
            .any(|(index, label)| row.option_values.get(index).unwrap_or(label) == value)
    }

    /// What the field popup lists: the layer checklist or the assets or nodes
    /// a reference takes. Finite single-choice fields open through the
    /// `#field-enum-select` control instead.
    fn class(&self) -> &'static str {
        match &self.target {
            Target::Components(_) => "components",
            Target::Reference(field) if field.kind == "node" => "nodes",
            Target::Reference(_) => "assets",
            Target::Field(row, _) if row.editor_kind == "flags" => "flags",
            Target::Field(..) => "choices",
        }
    }

    fn placeholder(&self) -> &'static str {
        match &self.target {
            Target::Reference(field) if field.kind == "node" => "Search nodes",
            Target::Reference(field) if field.kind != "asset" => "Search",
            _ => "Search assets",
        }
    }

    /// Reads the width of the field that opened the picker as the snapshot
    /// carries it, the frame after the field is laid out. Returns whether it
    /// changed.
    pub fn measure(&mut self, snapshot: &UIPresentationSnapshot) -> bool {
        if self.components_open() {
            return false;
        }
        let width = self
            .anchor
            .and_then(|anchor| snapshot.element(anchor))
            .and_then(|record| record.rect.get())
            .map(|rect| rect.width.get());
        let changed = width.is_some() && width != self.width;
        if changed {
            self.width = width;
        }
        changed
    }

    /// The field popup's size, as Slint sizes each popup against its field:
    /// a reference list is 320x400 at least, the layer checklist 200 wide and
    /// a combo list 120 wide, each with rows of 26 and 24 pixels.
    pub fn popup_size(&self) -> Option<[f32; 2]> {
        let width = self.width?;
        Some(match &self.target {
            Target::Components(_) => return None,
            Target::Reference(_) => [width.max(320.0), 400.0],
            Target::Field(row, _) => {
                let count = row.variants.len() as f32;
                if row.editor_kind == "flags" {
                    [width.max(200.0), (count * 26.0 + 12.0).min(360.0)]
                } else {
                    [width.max(120.0), (count * 24.0 + 2.0).min(260.0)]
                }
            }
        })
    }

    /// Sizes a field popup to the field it opens from and marks that field
    /// open, as Slint's field popups clear the field's hover border.
    pub fn fit(&mut self, commands: &mut UIPresentationCommands, document: UIDocumentInstanceId) {
        let (Some(size), Some(anchor)) = (self.popup_size(), self.anchor) else {
            return;
        };
        self.fitted = Some(size);
        let prefix = if self.is_combo() {
            "field-enum-select"
        } else {
            "field-picker-popup"
        };
        crate::presentation::size(commands, document, prefix, size);
        commands.set_class(anchor, "picker-open", true);
    }

    /// Fits an open field popup again once its field changed width.
    pub fn refit(&mut self, commands: &mut UIPresentationCommands, document: UIDocumentInstanceId) {
        if self.popup_size() != self.fitted {
            self.fit(commands, document);
        }
    }

    pub fn searchable(&self) -> bool {
        matches!(self.target, Target::Reference(_))
    }

    pub fn can_build(&self, snapshot: &EditorPanelSnapshot) -> bool {
        self.components_open()
            && self.matches(snapshot)
            && options::component_options(snapshot, &self.view.filter).is_empty()
            && options::component_picker_needs_build(snapshot)
    }

    fn refresh_field(&mut self, snapshot: &EditorPanelSnapshot) -> bool {
        let panel = InspectorPanel::from_snapshot(snapshot, &AssetStructurePanel::from_snapshot(snapshot));
        let Target::Field(previous, stamp) = &self.target else {
            return false;
        };
        if panel.target.stamp != *stamp {
            return false;
        }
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
        self.target = Target::Field(row, stamp.clone());
        true
    }

    fn options(&self, snapshot: &EditorPanelSnapshot) -> Vec<OptionRow> {
        match &self.target {
            Target::Components(_) => {
                let rows = options::component_options(snapshot, &self.view.filter);
                let grouped = rows
                    .first()
                    .is_some_and(|row| row.kind == options::COMPONENT_GROUP_KIND);
                rows.into_iter()
                    .map(|row| {
                        let group = row.kind == options::COMPONENT_GROUP_KIND;
                        OptionRow {
                            key: format!("{}\n{}", row.kind, row.value),
                            label: row.name,
                            icon: if group {
                                ""
                            } else {
                                component_icons::token(&row.icon, EditorIcons::DOCUMENT)
                            },
                            icon_path: row.icon,
                            kind: row.kind,
                            path: row.path,
                            state: match (group, grouped) {
                                (true, _) => "group",
                                (false, true) => "grouped",
                                (false, false) => "",
                            },
                            folder: None,
                        }
                    })
                    .collect()
            }
            Target::Reference(field) => field.options(snapshot, &self.view),
            Target::Field(row, _) => {
                let flags = row.editor_kind == "flags";
                row.variants
                    .iter()
                    .enumerate()
                    .map(|(index, label)| {
                        let value = row.option_values.get(index).unwrap_or(label);
                        let checked = if flags {
                            acacia_editor::presentation::inspector::layer_mask_bit_set(&row.raw_value, index as i32)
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
                            icon: "",
                            icon_path: String::new(),
                            state: match (checked, flags) {
                                (false, _) => "",
                                (true, true) => "checked",
                                (true, false) => "current",
                            },
                            folder: None,
                        }
                    })
                    .collect()
            }
        }
    }
}

pub(super) fn publish(
    picker: Option<&Picker>,
    commands: &mut UIPresentationCommands,
    document: UIDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    collections: &mut UICollectionRows,
    icons: &mut IconImages,
    elements: &Elements,
) {
    let Some(picker) = picker else {
        icons.clear(commands);
        return;
    };
    if picker.is_combo() {
        icons.clear(commands);
        let rows = picker
            .combo_options()
            .into_iter()
            .map(|(value, label)| UICollectionRow::new(value).text("label", label))
            .collect();
        collections.publish(commands, document, "field-enum-options", rows);
        return;
    }
    let component = picker.components_open();
    let searchable = picker.searchable();
    text(commands, document, "picker-class", picker.class());
    flag(commands, document, "picker-searchable", searchable);
    text(commands, document, "picker-placeholder", picker.placeholder());
    flag(
        commands,
        document,
        "picker-placeholder-visible",
        searchable && picker.view.filter.is_empty(),
    );
    text(commands, document, "picker-filter", &picker.view.filter);
    let options = picker.options(snapshot);
    flag(commands, document, "picker-empty", options.is_empty());
    flag(commands, document, "picker-has-options", !options.is_empty());
    flag(commands, document, "picker-can-build", picker.can_build(snapshot));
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
        .iter()
        .map(|option| {
            UICollectionRow::new(&option.key)
                .text("name", &option.label)
                .text("kind", &option.kind)
                .text("path", &option.path)
                .text("icon", option.icon)
                .text("state", option.state)
                .flag("folder", option.folder.is_some())
                .flag("expanded", option.folder == Some(true))
                .flag("collapsed", option.folder == Some(false))
        })
        .collect();
    let refresh = collections.publish(
        commands,
        document,
        if component {
            "component-options"
        } else {
            "field-options"
        },
        rows,
    );
    icons.publish(
        commands,
        IconView {
            view: if component {
                elements.get("component-options")
            } else {
                None
            },
            image: "component-option-icon-image",
            container: "component-option-icon",
        },
        options
            .iter()
            .map(|option| (option.key.as_str(), option.icon_path.as_str())),
        &snapshot.assets,
        refresh,
    );
}

pub(super) fn handle(
    picker: &mut Option<Picker>,
    event: &UIActionEvent,
    session: &SessionHandle,
) -> Option<Result<(), crate::actions::ShellActionError>> {
    use crate::actions::ShellActionError;
    let current = picker.as_mut()?;
    let id = event.authored_id();
    if (id == "component-cancel" && event.what() == (UIEventId::Command, UIEventPhase::End))
        || (matches!(
            id,
            "field-picker-popup" | "field-enum-select" | "component-picker-popup"
        ) && event.what() == (UIEventId::Popup, UIEventPhase::End))
    {
        *picker = None;
        return Some(Ok(()));
    }
    if id == "field-enum-select" && event.changed() == Some(UIPropertyId::SELECTED_KEYS) {
        let chosen = event
            .keys()
            .and_then(|keys| keys.into_iter().next())
            .and_then(|key| acacia_ui_script::arena_str(event.arena(), key.text))?;
        let snapshot = session.read().snapshot;
        if !current.matches(&snapshot) {
            *picker = None;
            return Some(Err(ShellActionError::refused(
                "The picker target changed; the selection was discarded.",
            )));
        }
        if !current.has_combo_value(chosen) {
            return Some(Err(ShellActionError::refused("The option is no longer available.")));
        }
        let Target::Field(row, _) = current.target.clone() else {
            return None;
        };
        let value = chosen.to_owned();
        let result = command(session, move |session| {
            session.edit_inspector_field(&row.stamp, InspectorFieldEdit::Value(&value))
        });
        *picker = None;
        return Some(result);
    }
    if matches!(id, "picker-filter" | "component-filter")
        && event.what() == (UIEventId::Input, UIEventPhase::End)
        && event.subject() == UIPropertyId::TEXT.value()
    {
        current.view.filter = event.text()?.to_owned();
        return Some(Ok(()));
    }
    if !matches!(id, "field-option" | "component-option") || event.what() != (UIEventId::Command, UIEventPhase::End) {
        return None;
    }
    let key = event.item_text_key()?;
    let snapshot = session.read().snapshot;
    if !current.matches(&snapshot) {
        *picker = None;
        return Some(Err(ShellActionError::refused(
            "The picker target changed; the selection was discarded.",
        )));
    }
    if !current.options(&snapshot).iter().any(|row| row.key == key) {
        return Some(Err(ShellActionError::refused("The option is no longer available.")));
    }
    let (kind, value) = key.split_once('\n')?;
    if kind == "folder" {
        current.view.toggle(value);
        return Some(Ok(()));
    }
    if kind == options::COMPONENT_GROUP_KIND {
        return Some(Ok(()));
    }
    let keep_open = matches!(&current.target, Target::Field(row, _) if row.editor_kind == "flags");
    let result = match current.target.clone() {
        Target::Reference(field) => field.target.commit(session, value),
        Target::Components(stamp) => {
            let script = kind == "Script";
            let value = value.to_owned();
            command(session, move |session| {
                session.act_on_inspector_node(
                    &stamp,
                    if script {
                        InspectorNodeAction::AttachScript(&value)
                    } else {
                        InspectorNodeAction::AttachComponent(&value)
                    },
                )
            })
        }
        Target::Field(row, _) if row.editor_kind == "flags" => {
            let bit = value.parse::<u8>().expect("the option came from the flags list");
            let checked = !acacia_editor::presentation::inspector::layer_mask_bit_set(&row.raw_value, i32::from(bit));
            command(session, move |session| {
                session.edit_inspector_field(&row.stamp, InspectorFieldEdit::LayerBit { bit, checked })
            })
        }
        Target::Field(row, _) => {
            let value = value.to_owned();
            command(session, move |session| {
                session.edit_inspector_field(&row.stamp, InspectorFieldEdit::Value(&value))
            })
        }
    };
    if !keep_open || result.is_err() || !current.refresh_field(&session.read().snapshot) {
        *picker = None;
    }
    Some(result)
}
