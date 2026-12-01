use super::{
    EditorCommandResult, EditorRefreshHint, EditorSession, UiEditing, commit_ui_edit, commit_ui_edit_with,
    report_ui_error,
};
use crate::project;
use crate::ui_document::html_spans::InsertPosition;
use acacia_editor::state::DropPosition;

impl UiEditing for EditorSession {
    /// Edit a stable element in a UIDocument source file. This is intentionally
    /// separate from `set_asset_field`: UI element text/classes/styles are markup
    /// edits, not material/import parameters.
    fn set_ui_document_element_field(
        &mut self,
        asset_id: &str,
        element_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        let outcome = self.edit_context().project(|service, state| {
            project::edit_ui_document_element_field_journaled(service, state, asset_id, element_id, field, value)
        });
        commit_ui_edit(
            self,
            outcome,
            "ui",
            "UI document edit failed",
            format!("Edited UI element {element_id}.{field}."),
            format!("UI element {element_id}.{field} already has that value."),
        )
    }

    fn set_ui_document_stylesheet_field(
        &mut self,
        asset_id: &str,
        href: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        let outcome = self.edit_context().project(|service, state| {
            project::edit_ui_document_stylesheet_field_journaled(service, state, asset_id, href, field, value)
        });
        commit_ui_edit(
            self,
            outcome,
            "ui",
            "UI stylesheet edit failed",
            format!("Edited UI stylesheet {href}.{field}."),
            format!("UI stylesheet {href}.{field} already has that value."),
        )
    }

    fn set_ui_document_style_property(
        &mut self,
        asset_id: &str,
        element_id: &str,
        property: &str,
        value: &str,
    ) -> EditorCommandResult {
        let outcome = self.edit_context().project(|service, state| {
            project::set_ui_document_style_property_journaled(service, state, asset_id, element_id, property, value)
        });
        commit_ui_edit(
            self,
            outcome,
            "ui",
            "UI style edit failed",
            format!("Set UI style {element_id}.{property}."),
            format!("UI style {element_id}.{property} already has that value."),
        )
    }

    fn set_ui_document_style_properties(
        &mut self,
        asset_id: &str,
        element_id: &str,
        properties: &[(&str, &str)],
        action_label: &str,
    ) -> EditorCommandResult {
        let outcome = self.edit_context().project(|service, state| {
            project::set_ui_document_style_properties_journaled(
                service,
                state,
                asset_id,
                element_id,
                properties,
                action_label,
            )
        });
        commit_ui_edit(
            self,
            outcome,
            "ui",
            "UI style edit failed",
            format!("{action_label} on {element_id}."),
            format!("UI style on {element_id} is already up to date."),
        )
    }

    /// Insert an authored HTML/CSS element into a UIDocument. Known descriptor
    /// keys (`panel`, `label`, `button`, `image`, `input`, `toggle`, `slider`,
    /// `video`) receive built-in defaults; every other valid HTML/custom tag is
    /// inserted generically. The element always receives a generated stable
    /// `data-acacia-id` so the Inspector can edit it immediately.
    fn insert_ui_document_template(
        &mut self,
        asset_id: &str,
        parent_element_id: &str,
        template_key: &str,
    ) -> (EditorCommandResult, Option<String>) {
        let outcome = self.edit_context().project(|service, state| {
            project::insert_ui_document_element_template_journaled(
                service,
                state,
                asset_id,
                parent_element_id,
                template_key,
            )
        });
        commit_ui_edit_with(
            self,
            outcome,
            "ui",
            "UI template insert failed",
            |inserted_id| {
                (
                    format!("Inserted UI element {inserted_id}."),
                    format!("UI element {inserted_id} already exists."),
                )
            },
            |session, inserted_id| {
                session.presentation_mut().select_asset_element(asset_id, inserted_id);
            },
        )
    }

    /// Move a UI document element before/inside/after a target, mirroring the
    /// world hierarchy's `move_node` drop semantics so the shell can drive both
    /// trees the same way. One journaled command; byte-exact undo/redo.
    fn move_ui_element(
        &mut self,
        asset_id: &str,
        element_id: &str,
        target_id: &str,
        position: DropPosition,
    ) -> EditorCommandResult {
        let outcome = self.edit_context().project(|service, state| {
            project::move_ui_document_element_journaled(
                service,
                state,
                asset_id,
                element_id,
                target_id,
                insert_position_from_drop(position),
            )
        });
        commit_ui_edit(
            self,
            outcome,
            "ui",
            "UI element move failed",
            format!("Moved UI element {element_id}."),
            format!("UI element {element_id} already in that position."),
        )
    }

    /// Delete a UI document element (and its subtree) in one journaled command.
    fn delete_ui_element(&mut self, asset_id: &str, element_id: &str) -> EditorCommandResult {
        let outcome = self.edit_context().project(|service, state| {
            project::delete_ui_document_element_journaled(service, state, asset_id, element_id)
        });
        commit_ui_edit(
            self,
            outcome,
            "ui",
            "UI element delete failed",
            format!("Deleted UI element {element_id}."),
            format!("UI element {element_id} was already absent."),
        )
    }

    /// Duplicate a UI document element as its following sibling, with fresh
    /// `data-acacia-id`s on the copy. Returns the command result plus the copied
    /// root's new id so the shell can select it.
    fn duplicate_ui_element(&mut self, asset_id: &str, element_id: &str) -> (EditorCommandResult, Option<String>) {
        let outcome = self.edit_context().project(|service, state| {
            project::duplicate_ui_document_element_journaled(service, state, asset_id, element_id)
        });
        commit_ui_edit_with(
            self,
            outcome,
            "ui",
            "UI element duplicate failed",
            |new_id| {
                (
                    format!("Duplicated UI element {element_id} as {new_id}."),
                    format!("UI element {element_id} produced no copy."),
                )
            },
            |session, new_id| {
                session.presentation_mut().select_asset_element(asset_id, new_id);
            },
        )
    }

    /// Set the element's author-facing HTML `id` attribute, or remove it when
    /// `new_html_id` is empty. This never touches `data-acacia-id`, the immutable
    /// authoring identity. One journaled command.
    fn rename_ui_element_id(&mut self, asset_id: &str, element_id: &str, new_html_id: &str) -> EditorCommandResult {
        let outcome = self.edit_context().project(|service, state| {
            project::rename_ui_document_element_id_journaled(service, state, asset_id, element_id, new_html_id)
        });
        commit_ui_edit(
            self,
            outcome,
            "ui",
            "UI element rename failed",
            format!("Renamed UI element {element_id} id."),
            format!("UI element {element_id} id already has that value."),
        )
    }

    /// Prepare an imported UIDocument for strict editor authoring by writing
    /// explicit `data-acacia-id` attributes into the source file. This is not a
    /// fallback path: after this command, the normal parser/editor paths use the
    /// persisted ids.
    fn prepare_ui_document_authoring_ids(&mut self, asset_id: &str) -> EditorCommandResult {
        let outcome = self
            .edit_context()
            .project(|service, state| project::prepare_ui_document_authoring_ids_journaled(service, state, asset_id));
        commit_ui_edit_with(
            self,
            outcome,
            "ui",
            "UI authoring preparation failed",
            |inserted_count| {
                (
                    format!("Added {inserted_count} UI authoring ids."),
                    "UIDocument already has UI authoring ids.".to_string(),
                )
            },
            |_, _| {},
        )
        .0
    }

    /// Create a UI document asset from the default template. Returns the command
    /// result plus the new path.
    fn create_ui_document(&mut self, name: &str) -> (EditorCommandResult, Option<String>) {
        match self
            .edit_context()
            .project(|service, state| project::create_ui_document_asset(service, state, name))
        {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created UI document {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (report_ui_error(self, "Create UI document failed", "assets", err), None),
        }
    }
}

/// Translate the hierarchy shell's drop vocabulary to the HTML splice engine's
/// insert vocabulary; `Inside` becomes `Into` so element moves and node moves
/// share one drop model.
fn insert_position_from_drop(position: DropPosition) -> InsertPosition {
    match position {
        DropPosition::Before => InsertPosition::Before,
        DropPosition::Inside => InsertPosition::Into,
        DropPosition::After => InsertPosition::After,
    }
}

#[cfg(test)]
#[path = "../tests/session/ui_documents.rs"]
mod tests;
