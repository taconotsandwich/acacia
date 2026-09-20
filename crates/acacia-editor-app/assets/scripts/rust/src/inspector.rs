use acacia_editor::{
    presentation::{
        asset_structure::AssetStructurePanel,
        inspector::{InspectorPanel, InspectorRow},
    },
    session::{InspectorFieldEdit, InspectorNodeAction},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationCommands};
use acacia_ui::script::{UiCollectionRow, UiCollectionRows};
use acacia_ui_api::{
    UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiValueData,
};

use crate::{
    actions,
    presentation::{flag, text},
};
use acacia_ui_controls::field::{FieldContext, FieldEdit, FieldEvent};

mod picker;

#[derive(Clone)]
enum Edit {
    Name(String),
    Field {
        stamp: String,
        channel: Option<usize>,
    },
}

#[derive(Clone)]
struct Draft {
    edit: Edit,
    value: String,
    bound: String,
    state: FieldEdit,
}

impl Draft {
    fn new(edit: Edit, value: String, bound: String) -> Self {
        let mut draft = Self {
            edit,
            value,
            bound,
            state: FieldEdit::default(),
        };
        draft.transition(FieldEvent::Edit);
        draft
    }

    fn transition(&mut self, event: FieldEvent) -> acacia_ui_controls::field::FieldEffect {
        let target = match &self.edit {
            Edit::Name(stamp) | Edit::Field { stamp, .. } => stamp,
        };
        self.state.transition(
            event,
            &FieldContext {
                text: &self.value,
                bound: &self.bound,
                target,
                focused: event != FieldEvent::Blur,
                commit_on_blur: true,
                clear_on_accept: false,
                rejected: false,
            },
        )
    }
}

#[derive(Clone, Default)]
pub struct Inspector {
    panel: Option<InspectorPanel>,
    draft: Option<(UiElementId, Draft)>,
    picker: Option<picker::Picker>,
    picker_popup: Option<UiElementId>,
    replacements: Vec<(UiElementId, String)>,
    reset_picker: bool,
    clear_focus: Option<u64>,
}

impl Inspector {
    pub fn picker_open(&self) -> bool {
        self.picker.is_some()
    }

    pub fn take_picker_build(&mut self, event: &UiActionEvent, session: &SessionHandle) -> bool {
        if event.authored_id() == "picker-build"
            && event.kind() == UiActionKind::Command
            && self
                .picker
                .as_ref()
                .is_some_and(|picker| picker.can_build(&session.read().snapshot))
        {
            self.picker = None;
            true
        } else {
            false
        }
    }

    pub fn open_components(&mut self) {
        if let Some(panel) = &self.panel {
            if panel.target.target_type == "node" {
                self.picker = Some(picker::Picker::components(panel.target.stamp.clone(), None));
                self.reset_picker = true;
            }
        }
    }
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UiCollectionRows,
        elements: &crate::elements::Elements,
    ) {
        let structure = AssetStructurePanel::from_snapshot(snapshot);
        let panel = InspectorPanel::from_snapshot(snapshot, &structure);
        if self
            .picker
            .as_ref()
            .is_some_and(|picker| !picker.matches(snapshot))
        {
            self.picker = None;
        }
        for (name, value) in [
            ("inspector-name", panel.target.name.as_str()),
            ("inspector-source", panel.target.source.as_str()),
            (
                "inspector-error",
                snapshot
                    .presentation
                    .inspector
                    .field_feedback
                    .message
                    .as_str(),
            ),
        ] {
            text(commands, document, name, value);
        }
        for (name, value) in [
            ("inspector-has-selection", panel.target.has_selection),
            ("inspector-can-rename", panel.target.can_rename),
            ("inspector-enabled-visible", panel.target.has_enabled_toggle),
            ("inspector-enabled", panel.target.enabled),
            ("inspector-locked", snapshot.inspector_locked),
            ("inspector-debug", snapshot.inspector_debug),
            (
                "inspector-can-add",
                panel.target.target_type == "node" && snapshot.inspector_selection_count <= 1,
            ),
        ] {
            flag(commands, document, name, value);
        }
        // A field's stamp changes after an edit. Keep the controls that opened
        // a picker mounted until it closes, so a flags edit cannot recycle its
        // anchor and dismiss the popup. The picker reads each fresh snapshot;
        // the field projection catches up as soon as the choice session ends.
        if self.picker.is_none() {
            let rows = panel
                .rows
                .iter()
                .filter(|row| row.editor_kind != "inspector-actions")
                .map(field_row)
                .collect();
            collections.publish(commands, document, "inspector-fields", rows);
        }
        picker::publish(
            self.picker.as_ref(),
            commands,
            document,
            snapshot,
            collections,
        );
        if let Some(picker) = &self.picker {
            if let Some(popup) = elements.get("field-picker-popup") {
                if self.reset_picker || self.picker_popup != Some(popup) {
                    commands.open_popup(
                        popup,
                        picker.anchor.or_else(|| elements.get("inspector-add")),
                    );
                    if let Some(view) = elements.get("field-options") {
                        commands.set_selected_keys(view, &[]);
                    }
                    if let Some(filter) = elements.get("picker-filter") {
                        commands.focus(filter);
                    }
                    self.picker_popup = Some(popup);
                    self.reset_picker = false;
                }
            }
        } else if let Some(popup) = self.picker_popup.take() {
            commands.close_popup(popup);
        }
        for (element, value) in self.replacements.drain(..) {
            commands.declare_access(element);
            commands.set_text(element, &value);
            commands.release_access(element);
        }
        if let Some(window) = self.clear_focus.take() {
            commands.clear_focus(window);
        }
        self.panel = Some(panel);
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if self.picker.is_some() {
            return picker::handle(&mut self.picker, event, session);
        }
        let id = event.authored_id();
        if event.kind() == UiActionKind::TextChanged
            && (id == "inspector-name" || id == "field-value" || id.starts_with("field-channel-"))
        {
            let edit = if id == "inspector-name" {
                Edit::Name(self.panel.as_ref()?.target.stamp.clone())
            } else {
                Edit::Field {
                    stamp: event.item_text_key()?.to_owned(),
                    channel: id
                        .strip_prefix("field-channel-")
                        .and_then(|index| index.parse().ok()),
                }
            };
            let panel = self.panel.as_ref()?;
            let bound = match &edit {
                Edit::Name(_) => panel.target.name.clone(),
                Edit::Field { stamp, channel } => {
                    let row = panel.rows.iter().find(|row| &row.stamp == stamp)?;
                    match channel {
                        Some(index) => [&row.value_x, &row.value_y, &row.value_z, &row.value_w]
                            .get(*index)?
                            .to_string(),
                        None => row.value.clone(),
                    }
                }
            };
            self.draft = Some((
                event.source(),
                Draft::new(edit, event.text()?.to_owned(), bound),
            ));
            return Some(Ok(()));
        }
        if matches!(event.kind(), UiActionKind::Blur | UiActionKind::Submit) {
            if self
                .draft
                .as_ref()
                .is_some_and(|(source, _)| *source == event.source())
            {
                let (source, mut draft) = self.draft.take().unwrap();
                let effect = draft.transition(if event.kind() == UiActionKind::Submit {
                    FieldEvent::Accept
                } else {
                    FieldEvent::Blur
                });
                if let Some(value) = effect.replacement {
                    self.replacements.push((source, value));
                }
                if effect.commit {
                    let bound = draft.bound.clone();
                    let result = commit(session, draft);
                    if result.is_err() {
                        self.replacements.push((source, bound));
                    }
                    return Some(result);
                }
                return Some(Ok(()));
            }
        }
        if event.kind() == UiActionKind::Cancel
            && self
                .draft
                .as_ref()
                .is_some_and(|(source, _)| *source == event.source())
        {
            if let Some((source, mut draft)) = self.draft.take() {
                if let Some(value) = draft.transition(FieldEvent::Cancel).replacement {
                    self.replacements.push((source, value));
                }
                self.clear_focus = Some(event.window());
                return Some(Ok(()));
            }
        }
        if let Some(UiActionPayloadData::Value(value)) = event.payload() {
            let Ok(UiValueData::Boolean(value)) = value.data() else {
                return None;
            };
            let value = value.get();
            let result = match id {
                "field-toggle" => {
                    let stamp = event.item_text_key()?.to_owned();
                    return Some(commit(
                        session,
                        Draft::new(
                            Edit::Field {
                                stamp,
                                channel: None,
                            },
                            value.to_string(),
                            String::new(),
                        ),
                    ));
                }
                "inspector-enabled" => {
                    let stamp = self.panel.as_ref()?.target.stamp.clone();
                    session.command(move |session| {
                        session.act_on_inspector_node(&stamp, InspectorNodeAction::SetActive(value))
                    })?
                }
                "inspector-lock" => {
                    session.command(move |session| session.set_inspector_locked(value))?
                }
                "inspector-debug" => {
                    session.command(move |session| session.set_inspector_debug(value))?
                }
                _ => return None,
            };
            return Some(actions::result(result));
        }
        let Some(UiActionPayloadData::Command(_)) = event.payload() else {
            return None;
        };
        if id == "inspector-add" {
            self.open_components();
            if let Some(picker) = &mut self.picker {
                picker.anchor = Some(event.source());
            }
            return Some(Ok(()));
        }
        let row = self
            .panel
            .as_ref()?
            .rows
            .iter()
            .find(|row| Some(row.stamp.as_str()) == event.item_text_key())?
            .clone();
        match id {
            "field-picker" => {
                self.picker = Some(picker::Picker::field(
                    row,
                    self.panel.as_ref()?.target.stamp.clone(),
                    event.source(),
                ));
                self.reset_picker = true;
                Some(Ok(()))
            }
            "field-section" => {
                if row.editor_kind == "ui-section-header" {
                    session.with_session(|session| {
                        let view = &mut session.presentation_mut().inspector.ui_document;
                        view.collapsed = !view.collapsed;
                    })?;
                    return Some(Ok(()));
                }
                Some(actions::result(session.command(move |session| {
                    session.toggle_section_fold(&row.field_key)
                })?))
            }
            "field-ui-prepare" => Some(actions::result(session.command(move |session| {
                session.prepare_ui_document_authoring_ids(&row.raw_value)
            })?)),
            "field-ui-element" => {
                session.with_session(move |session| {
                    session
                        .presentation_mut()
                        .select_ui_element(&row.raw_value, &row.field_key);
                })?;
                Some(Ok(()))
            }
            "field-revert" => {
                let stamp = self.panel.as_ref()?.target.stamp.clone();
                Some(actions::result(session.command(move |session| {
                    session.act_on_inspector_node(
                        &stamp,
                        InspectorNodeAction::RevertProperty {
                            component: &row.component,
                            field: &row.field_key,
                        },
                    )
                })?))
            }
            "field-remove" => {
                let stamp = self.panel.as_ref()?.target.stamp.clone();
                Some(actions::result(session.command(move |session| {
                    session.act_on_inspector_node(
                        &stamp,
                        if row.script {
                            InspectorNodeAction::DetachScript(&row.component)
                        } else {
                            InspectorNodeAction::RemoveComponent(&row.component)
                        },
                    )
                })?))
            }
            "field-array-add" | "field-array-remove" | "field-array-up" | "field-array-down" => {
                let operation = match id {
                    "field-array-add" => "insert",
                    "field-array-up" => "move-up",
                    "field-array-down" => "move-down",
                    _ => "remove",
                };
                let operation = acacia_editor::presentation::inspector::component_array_op_from(
                    operation,
                    row.array_index,
                )?;
                Some(actions::result(session.command(move |session| {
                    session.edit_inspector_field(&row.stamp, InspectorFieldEdit::Array(operation))
                })?))
            }
            _ => None,
        }
    }
}

fn commit(session: &SessionHandle, draft: Draft) -> Result<(), String> {
    session
        .command(move |session| {
            let stamp = match &draft.edit {
                Edit::Name(stamp) | Edit::Field { stamp, .. } => stamp,
            };
            let result = match &draft.edit {
                Edit::Name(stamp) => session.rename_inspector_target(stamp, &draft.value),
                Edit::Field {
                    stamp,
                    channel: None,
                } => session.edit_inspector_field(stamp, InspectorFieldEdit::Value(&draft.value)),
                Edit::Field {
                    stamp,
                    channel: Some(index),
                } => session.edit_inspector_field(
                    stamp,
                    InspectorFieldEdit::Channel {
                        index: *index,
                        value: &draft.value,
                    },
                ),
            };
            session
                .presentation_mut()
                .inspector
                .field_feedback
                .record(stamp, &result);
            result
        })
        .map(actions::result)
        .unwrap_or_else(|| Err("Editor session has stopped.".to_owned()))
}

fn field_row(row: &InspectorRow) -> UiCollectionRow {
    let kind = row.editor_kind.as_str();
    let channels = match kind {
        "vec2" => 2,
        "vec3" | "euler" => 3,
        "vec4" | "quat" | "rgba" => 4,
        _ => 0,
    };
    let section = matches!(kind, "section-header" | "ui-section-header");
    let prepare = kind == "ui-authoring-action-row";
    let ui_element = kind == "ui-element";
    let array = kind == "array-header";
    let toggle = matches!(kind, "bool" | "toggle" | "node-asset-bool");
    let picker = matches!(
        kind,
        "enum" | "asset" | "node" | "flags" | "reference-type" | "ui-style-enum"
    );
    UiCollectionRow::new(&row.stamp)
        .text("name", &row.name)
        .text("value", &row.value)
        .text(
            "section-title",
            format!("{} {}", if row.collapsed { ">" } else { "v" }, row.group),
        )
        .text("x", &row.value_x)
        .text("y", &row.value_y)
        .text("z", &row.value_z)
        .text("w", &row.value_w)
        .flag("editable", row.editable)
        .flag("section", section)
        .flag("field", !section)
        .flag(
            "scalar",
            !section && !array && !toggle && !picker && !prepare && !ui_element && channels == 0,
        )
        .flag("ui-prepare", prepare)
        .flag("ui-element", ui_element)
        .flag("ui-selectable", !row.field_key.is_empty())
        .flag("toggle", toggle)
        .flag("checked", row.value == "true")
        .flag("picker", picker)
        .flag("vector", channels > 0)
        .flag("z-visible", channels >= 3)
        .flag("w-visible", channels == 4)
        .flag("revert", row.is_overridden)
        .flag("removable", row.is_removable)
        .flag("array-add", array && !row.fixed_size)
        .flag("array-element", row.array_index >= 0 && !row.fixed_size)
}
