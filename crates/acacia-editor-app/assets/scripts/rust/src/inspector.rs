use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel, options},
    session::{InspectorFieldEdit, InspectorNodeAction},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{
    UiActionEvent, UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot,
};
use acacia_ui_api::{
    UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase, UiPropertyId,
    UiValueData,
};

use crate::{
    actions,
    presentation::{flag, text},
};
use acacia_ui_controls::field::FieldEvent;
use draft::{Draft, Edit, commit};

mod draft;
mod fields;
mod menus;
mod park;
mod picker;
mod range;
mod rows;
mod settings_search;

#[derive(Clone, Default)]
pub struct Inspector {
    pub fields: fields::Fields,
    pub picker_icons: crate::component_icons::IconImages,
    pub menus: menus::Menus,
    panel: Option<InspectorPanel>,
    draft: Option<(UiElementId, Draft)>,
    picker: Option<picker::Picker>,
    picker_popup: Option<UiElementId>,
    /// The field a field popup opened from, read for its width and marked
    /// open while the popup shows.
    picker_anchor: Option<UiElementId>,
    replacements: Vec<(UiElementId, String)>,
    reset_picker: bool,
    clear_focus: Option<u64>,
    /// The target last shown, as `(id, type)`.
    target: Option<(String, String)>,
}

impl Inspector {
    pub fn picker_open(&self) -> bool {
        self.picker.is_some()
    }

    /// Opens the field popup for a reference field another panel shows. The
    /// inspector hosts the one popup, so its modal handling and staleness check
    /// are the ones every reference gets.
    pub(crate) fn open_reference(
        &mut self,
        field: crate::reference_field::ReferenceField,
        anchor: UiElementId,
    ) {
        self.picker = Some(picker::Picker::reference(field, anchor));
        self.reset_picker = true;
    }

    pub fn take_picker_build(&mut self, event: &UiActionEvent, session: &SessionHandle) -> bool {
        if event.authored_id() == "component-build"
            && event.what() == (UiEventId::Command, UiEventPhase::End)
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

    /// Reads the viewport and the width of the field a popup opens from.
    pub fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        elements: &crate::elements::Elements,
    ) -> bool {
        let measured = self
            .picker
            .as_mut()
            .is_some_and(|picker| picker.measure(snapshot));
        let view = self
            .picker
            .as_ref()
            .filter(|picker| picker.components_open())
            .and_then(|_| elements.get("component-options"));
        let icons = self.picker_icons.observe(snapshot, view);
        self.fields.observe(snapshot, elements) || measured || icons
    }

    /// The row an event from inside the field list came from.
    fn row(
        &self,
        event: &UiActionEvent,
    ) -> Option<&acacia_editor::presentation::inspector::InspectorRow> {
        let key = event.item_text_key()?;
        self.panel.as_ref()?.rows.iter().find(|row| row.key == key)
    }

    /// Asks the platform to open the page a section header's help button
    /// names, as Unity's book icon opens a component's reference.
    pub fn open_help(
        &self,
        event: &UiActionEvent,
        platform: &mut crate::platform::EditorPlatform,
    ) -> bool {
        let Some(row) = self
            .row(event)
            .filter(|row| event.authored_id() == "field-help" && !row.help_url.is_empty())
            .filter(|_| matches!(event.payload(), Some(UiActionPayloadData::Command(_))))
        else {
            return false;
        };
        platform
            .requests
            .push(crate::platform::PlatformRequest::OpenUrl(
                row.help_url.clone(),
            ));
        true
    }

    pub fn open_components(&mut self) {
        if let Some(panel) = &self.panel
            && panel.target.target_type == "node"
        {
            self.picker = Some(picker::Picker::components(panel.target.stamp.clone(), None));
            self.reset_picker = true;
        }
    }
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        collections: &mut UiCollectionRows,
        elements: &crate::elements::Elements,
        follow_up: &mut crate::follow_up::FollowUp,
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
        let anchor = self
            .picker
            .as_ref()
            .filter(|picker| !picker.components_open())
            .and_then(|picker| picker.anchor);
        if self.picker_anchor != anchor {
            if let Some(previous) = self.picker_anchor.take() {
                commands.set_class(previous, "picker-open", false);
                commands.release_access(previous);
            }
            if let Some(anchor) = anchor {
                commands.declare_access(anchor);
                follow_up.request(
                    commands,
                    "a field popup's field is measured on the next frame",
                );
            }
            self.picker_anchor = anchor;
        }
        let feedback = &snapshot.presentation.inspector.field_feedback;
        let field_error = if panel.rows.iter().any(|row| row.stamp == feedback.stamp) {
            feedback.message.as_str()
        } else {
            ""
        };
        let target = &panel.target;
        let node = target.target_type == "node";
        let multi = node && snapshot.inspector_selection_count > 1;
        let readonly = !target.can_rename || multi;
        let overrides = node && snapshot.selected_is_node_instance && !multi;
        let cx = rows::RowContext {
            node,
            asset: target.target_type == "asset",
            multi,
            asset_selected: !snapshot.selected_asset_id.is_empty(),
            can_add: node
                && (!options::component_options(snapshot, "").is_empty()
                    || options::component_picker_needs_build(snapshot)),
        };
        let state = format!("State: {}", target.asset_state);
        // A published binding rewrites its field: an edited one keeps what was typed.
        let (mut title, mut labels) = (target.name.as_str(), target.asset_labels.as_str());
        match self
            .draft
            .as_ref()
            .map(|(_, draft)| (&draft.edit, draft.value.as_str()))
        {
            Some((Edit::Name(_), typed)) => title = typed,
            Some((Edit::Labels(_), typed)) => labels = typed,
            _ => {}
        }
        for (name, value) in [
            ("inspector-name", target.name.as_str()),
            (
                "inspector-title",
                if multi { "Multiple Nodes" } else { title },
            ),
            (
                "inspector-name-class",
                if readonly {
                    "readonly"
                } else if overrides {
                    "overrides"
                } else {
                    ""
                },
            ),
            ("inspector-target-class", target.target_type.as_str()),
            (
                "inspector-icon",
                if node {
                    "node"
                } else if target.icon.is_empty() {
                    "info"
                } else {
                    target.icon.as_str()
                },
            ),
            (
                "inspector-enabled-tooltip",
                if multi {
                    "Multiple nodes selected"
                } else if target.enabled {
                    "Selected node is enabled"
                } else {
                    "Selected node is disabled"
                },
            ),
            (
                "inspector-lock-tooltip",
                if snapshot.inspector_locked {
                    "Unlock Inspector"
                } else {
                    "Lock Inspector to this target"
                },
            ),
            (
                "inspector-debug-tooltip",
                if snapshot.inspector_debug {
                    "Show normal Inspector"
                } else {
                    "Show Debug Inspector"
                },
            ),
            ("inspector-labels", labels),
            ("inspector-path", target.asset_path.as_str()),
            ("inspector-state-text", state.as_str()),
            (
                "inspector-type",
                if target.data_type.is_empty() {
                    target.kind.as_str()
                } else {
                    target.data_type.as_str()
                },
            ),
            ("inspector-error", field_error),
            (
                "inspector-lighting",
                snapshot.presentation.lighting_status.as_str(),
            ),
        ] {
            text(commands, document, name, value);
        }
        for (name, value) in [
            (
                "inspector-lighting-visible",
                node && !multi && !snapshot.presentation.lighting_status.is_empty(),
            ),
            ("inspector-has-selection", target.has_selection),
            ("inspector-empty", !target.has_selection),
            ("inspector-asset", cx.asset),
            ("inspector-overrides", overrides),
            ("inspector-has-error", !field_error.is_empty()),
            ("inspector-name-readonly", readonly),
            ("inspector-enabled-visible", target.has_enabled_toggle),
            (
                "inspector-enabled-editable",
                target.has_enabled_toggle && !multi,
            ),
            ("inspector-enabled", target.enabled),
            ("inspector-locked", snapshot.inspector_locked),
            ("inspector-debug", snapshot.inspector_debug),
        ] {
            flag(commands, document, name, value);
        }
        settings_search::publish(commands, document, snapshot);
        self.fields.publish(
            commands,
            document,
            &panel,
            &snapshot.presentation.inspector.field_feedback,
            &snapshot.assets,
            collections,
            elements,
            cx,
        );
        picker::publish(
            self.picker.as_ref(),
            commands,
            document,
            snapshot,
            collections,
            &mut self.picker_icons,
            elements,
        );
        if let Some(picker) = &mut self.picker {
            let (popup, view, filter) = if picker.components_open() {
                (
                    "component-picker-popup",
                    "component-options",
                    "component-filter",
                )
            } else {
                ("field-picker-popup", "field-options", "picker-filter")
            };
            // A field popup waits for its field's width.
            if let Some(popup) = elements
                .get(popup)
                .filter(|_| picker.components_open() || picker.popup_size().is_some())
            {
                if self.reset_picker || self.picker_popup != Some(popup) {
                    if let Some(open) = self.picker_popup.filter(|open| *open != popup) {
                        commands.close_popup(open);
                    }
                    let anchor = picker
                        .anchor
                        .or_else(|| self.fields.add_button())
                        .or_else(|| elements.get("inspector-fields"));
                    picker.fit(commands, popup);
                    commands.open_popup(popup, anchor);
                    // Slint builds the popup's content anew on each show, so
                    // its list opens at the top with nothing selected.
                    if let Some(view) = elements.get(view) {
                        commands.set_selected_keys(view, &[]);
                        commands.set_scroll_offset(view, [0.0, 0.0]);
                    }
                    if let Some(filter) = elements
                        .get(filter)
                        .filter(|_| picker.components_open() || picker.searchable())
                    {
                        commands.focus(filter);
                    }
                    self.picker_popup = Some(popup);
                    self.reset_picker = false;
                } else {
                    picker.refit(commands, popup);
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
        elements: &crate::elements::Elements,
        commands: &mut UiPresentationCommands,
    ) -> Option<Result<(), String>> {
        if self.picker.is_some() {
            // The first Escape in the component search only leaves the search,
            // as Slint's picker does; the popup's own Escape closes it.
            if matches!(event.authored_id(), "component-filter" | "picker-filter")
                && event.what() == (UiEventId::Submit, UiEventPhase::Cancel)
            {
                self.clear_focus = Some(event.window());
                return Some(Ok(()));
            }
            return picker::handle(&mut self.picker, event, session);
        }
        if let Some(result) = self
            .panel
            .as_ref()
            .and_then(|panel| self.menus.handle(event, panel, session, elements, commands))
            .or_else(|| settings_search::handle(event, session, &mut self.clear_focus))
        {
            return Some(result);
        }
        if event.authored_id() == range::ID {
            let row = self.row(event).cloned();
            let value = self.fields.ranges.handle(event, row.as_ref(), commands);
            return Some(match value.zip(row) {
                Some((value, row)) => commit(
                    session,
                    Draft::new(
                        Edit::Field {
                            stamp: row.stamp,
                            channel: None,
                        },
                        value,
                        String::new(),
                    ),
                ),
                None => Ok(()),
            });
        }
        let id = event.authored_id();
        let text_field = matches!(id, "inspector-name" | "inspector-labels" | "field-value")
            || id.starts_with("field-channel-");
        if event.changed() == Some(UiPropertyId::TEXT) && text_field {
            let edit = if id == "inspector-name" {
                Edit::Name(self.panel.as_ref()?.target.stamp.clone())
            } else if id == "inspector-labels" {
                Edit::Labels(self.panel.as_ref()?.target.stamp.clone())
            } else {
                Edit::Field {
                    stamp: self.row(event)?.stamp.clone(),
                    channel: id
                        .strip_prefix("field-channel-")
                        .and_then(|index| index.parse().ok()),
                }
            };
            let panel = self.panel.as_ref()?;
            let bound = match &edit {
                Edit::Name(_) => panel.target.name.clone(),
                Edit::Labels(_) => panel.target.asset_labels.clone(),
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
        if matches!(
            event.what(),
            (UiEventId::Focus, UiEventPhase::End) | (UiEventId::Submit, UiEventPhase::End)
        ) && self
            .draft
            .as_ref()
            .is_some_and(|(source, _)| *source == event.source())
        {
            return self.finish(
                if event.what() == (UiEventId::Submit, UiEventPhase::End) {
                    FieldEvent::Accept
                } else {
                    FieldEvent::Blur
                },
                session,
            );
        }
        // Escape restores an edited value and always leaves the field, as
        // Slint's FlatField cancels and then clears its focus.
        if event.what() == (UiEventId::Submit, UiEventPhase::Cancel) && text_field {
            if let Some((source, mut draft)) =
                self.draft.take_if(|(source, _)| *source == event.source())
                && let Some(value) = draft.transition(FieldEvent::Cancel).replacement
            {
                self.replacements.push((source, value));
            }
            self.clear_focus = Some(event.window());
            return Some(Ok(()));
        }
        if let Some(UiActionPayloadData::Value(value)) = event.payload() {
            let Ok(UiValueData::Boolean(value)) = value.data() else {
                return None;
            };
            let value = value.get();
            let result = match id {
                "field-section-enabled" => {
                    let row = self.row(event).filter(|row| {
                        !row.component.is_empty() && row.editor_kind == "section-header"
                    })?;
                    let stamp = self.panel.as_ref()?.target.stamp.clone();
                    let section = row.field_key.clone();
                    session.command(move |session| {
                        session.act_on_inspector_node(
                            &stamp,
                            InspectorNodeAction::SetSectionEnabled {
                                section: &section,
                                enabled: value,
                            },
                        )
                    })?
                }
                "field-toggle" => {
                    let stamp = self.row(event)?.stamp.clone();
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
        let row = self.row(event)?.clone();
        match id {
            "field-open-asset" => {
                Some(actions::result(session.command(move |session| {
                    session.select_asset(&row.raw_value)
                })?))
            }
            "field-picker" => {
                self.picker = Some(picker::Picker::field(
                    row,
                    self.panel.as_ref()?.target.stamp.clone(),
                    event.source(),
                ));
                self.reset_picker = true;
                Some(Ok(()))
            }
            "field-section" | "field-fold" | "field-ui-section" | "field-foldout" => {
                if row.editor_kind == "ui-section-header" {
                    session.with_session(|session| {
                        let view = &mut session.presentation_mut().inspector.asset_detail;
                        view.collapsed = !view.collapsed;
                    })?;
                    return Some(Ok(()));
                }
                Some(actions::result(session.command(move |session| {
                    session.toggle_section_fold(&row.field_key)
                })?))
            }
            "field-ui-prepare" => Some(actions::result(session.command(move |session| {
                session.act_on_inspector_row(&row.stamp, "prepare-authoring-ids")
            })?)),
            "field-ui-element" => {
                session.with_session(move |session| {
                    session
                        .presentation_mut()
                        .select_asset_element(&row.raw_value, &row.field_key);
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
            "field-array-add" | "field-array-remove" | "field-array-up" | "field-array-down" => {
                let operation = crate::list_field::operation(
                    id.strip_prefix("field-array-")?,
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
