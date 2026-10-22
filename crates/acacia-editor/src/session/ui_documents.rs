use super::{project, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::state::DropPosition;
use crate::ui_document::html_spans::InsertPosition;

impl EditorSession {
    /// Edit a stable element in a UIDocument source file. This is intentionally
    /// separate from `set_asset_field`: UI element text/classes/styles are markup
    /// edits, not material/import parameters.
    pub fn set_ui_document_element_field(
        &mut self,
        asset_id: &str,
        element_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("UI document edit failed", "ui", error);
            }
        };
        match project::edit_ui_document_element_field_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            element_id,
            field,
            value,
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    EditorCommandResult::succeeded(
                        format!("Edited UI element {element_id}.{field}."),
                        "ui",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("UI element {element_id}.{field} already has that value."),
                        "ui",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("UI document edit failed", "ui", err),
        }
    }

    pub fn set_ui_document_stylesheet_field(
        &mut self,
        asset_id: &str,
        href: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("UI stylesheet edit failed", "ui", error);
            }
        };
        match project::edit_ui_document_stylesheet_field_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            href,
            field,
            value,
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    EditorCommandResult::succeeded(
                        format!("Edited UI stylesheet {href}.{field}."),
                        "ui",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("UI stylesheet {href}.{field} already has that value."),
                        "ui",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("UI stylesheet edit failed", "ui", err),
        }
    }

    pub fn set_ui_document_style_property(
        &mut self,
        asset_id: &str,
        element_id: &str,
        property: &str,
        value: &str,
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("UI style edit failed", "ui", error);
            }
        };
        match project::set_ui_document_style_property_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            element_id,
            property,
            value,
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    EditorCommandResult::succeeded(
                        format!("Set UI style {element_id}.{property}."),
                        "ui",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("UI style {element_id}.{property} already has that value."),
                        "ui",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("UI style edit failed", "ui", err),
        }
    }

    /// Insert an authored HTML/CSS element into a UIDocument. Known descriptor
    /// keys (`panel`, `label`, `button`, `image`, `input`, `toggle`, `slider`,
    /// `video`) receive built-in defaults; every other valid HTML/custom tag is
    /// inserted generically. The element always receives a generated stable
    /// `data-acacia-id` so the Inspector can edit it immediately.
    pub fn insert_ui_document_template(
        &mut self,
        asset_id: &str,
        parent_element_id: &str,
        template_key: &str,
    ) -> (EditorCommandResult, Option<String>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("UI template insert failed", "ui", error),
                    None,
                );
            }
        };
        match project::insert_ui_document_element_template_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            parent_element_id,
            template_key,
        ) {
            Ok((operation, inserted_id)) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    self.presentation.select_ui_element(asset_id, &inserted_id);
                    (
                        EditorCommandResult::succeeded(
                            format!("Inserted UI element {inserted_id}."),
                            "ui",
                            refresh_hints,
                        ),
                        Some(inserted_id),
                    )
                } else {
                    (
                        EditorCommandResult::no_op(
                            format!("UI element {inserted_id} already exists."),
                            "ui",
                            refresh_hints,
                        ),
                        Some(inserted_id),
                    )
                }
            }
            Err(err) => (
                self.report_project_error("UI template insert failed", "ui", err),
                None,
            ),
        }
    }

    /// Move a UI document element before/inside/after a target, mirroring the
    /// world hierarchy's `move_node` drop semantics so the shell can drive both
    /// trees the same way. One journaled command; byte-exact undo/redo.
    pub fn move_ui_element(
        &mut self,
        asset_id: &str,
        element_id: &str,
        target_id: &str,
        position: DropPosition,
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("UI element move failed", "ui", error);
            }
        };
        match project::move_ui_document_element_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            element_id,
            target_id,
            insert_position_from_drop(position),
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    EditorCommandResult::succeeded(
                        format!("Moved UI element {element_id}."),
                        "ui",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("UI element {element_id} already in that position."),
                        "ui",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("UI element move failed", "ui", err),
        }
    }

    /// Delete a UI document element (and its subtree) in one journaled command.
    pub fn delete_ui_element(&mut self, asset_id: &str, element_id: &str) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("UI element delete failed", "ui", error);
            }
        };
        match project::delete_ui_document_element_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            element_id,
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    EditorCommandResult::succeeded(
                        format!("Deleted UI element {element_id}."),
                        "ui",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("UI element {element_id} was already absent."),
                        "ui",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("UI element delete failed", "ui", err),
        }
    }

    /// Duplicate a UI document element as its following sibling, with fresh
    /// `data-acacia-id`s on the copy. Returns the command result plus the copied
    /// root's new id so the shell can select it.
    pub fn duplicate_ui_element(
        &mut self,
        asset_id: &str,
        element_id: &str,
    ) -> (EditorCommandResult, Option<String>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("UI element duplicate failed", "ui", error),
                    None,
                );
            }
        };
        match project::duplicate_ui_document_element_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            element_id,
        ) {
            Ok((operation, new_id)) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    self.presentation.select_ui_element(asset_id, &new_id);
                    (
                        EditorCommandResult::succeeded(
                            format!("Duplicated UI element {element_id} as {new_id}."),
                            "ui",
                            refresh_hints,
                        ),
                        Some(new_id),
                    )
                } else {
                    (
                        EditorCommandResult::no_op(
                            format!("UI element {element_id} produced no copy."),
                            "ui",
                            refresh_hints,
                        ),
                        Some(new_id),
                    )
                }
            }
            Err(err) => (
                self.report_project_error("UI element duplicate failed", "ui", err),
                None,
            ),
        }
    }

    /// Set the element's author-facing HTML `id` attribute, or remove it when
    /// `new_html_id` is empty. This never touches `data-acacia-id`, the immutable
    /// authoring identity. One journaled command.
    pub fn rename_ui_element_id(
        &mut self,
        asset_id: &str,
        element_id: &str,
        new_html_id: &str,
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("UI element rename failed", "ui", error);
            }
        };
        match project::rename_ui_document_element_id_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            element_id,
            new_html_id,
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    EditorCommandResult::succeeded(
                        format!("Renamed UI element {element_id} id."),
                        "ui",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("UI element {element_id} id already has that value."),
                        "ui",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("UI element rename failed", "ui", err),
        }
    }

    /// Prepare an imported UIDocument for strict editor authoring by writing
    /// explicit `data-acacia-id` attributes into the source file. This is not a
    /// fallback path: after this command, the normal parser/editor paths use the
    /// persisted ids.
    pub fn prepare_ui_document_authoring_ids(&mut self, asset_id: &str) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("UI authoring preparation failed", "ui", error);
            }
        };
        match project::prepare_ui_document_authoring_ids_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
        ) {
            Ok((operation, inserted_count)) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    EditorCommandResult::succeeded(
                        format!("Added {inserted_count} UI authoring ids."),
                        "ui",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        "UIDocument already has UI authoring ids.".to_string(),
                        "ui",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("UI authoring preparation failed", "ui", err),
        }
    }

    /// Create a UI document asset from the default template. Returns the command
    /// result plus the new path.
    pub fn create_ui_document(&mut self, name: &str) -> (EditorCommandResult, Option<String>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Create UI document failed", "assets", error),
                    None,
                );
            }
        };
        match project::create_ui_document_asset(&service, &mut self.workspace.state, name) {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created UI document {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (
                self.report_project_error("Create UI document failed", "assets", err),
                None,
            ),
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
