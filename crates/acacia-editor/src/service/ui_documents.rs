use super::{project, EditorCommandResult, EditorRefreshHint, EditorService};

impl EditorService {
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
        match project::edit_ui_document_element_field_journaled(
            &mut self.state,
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
                    self.asset_journal.push(operation);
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
        match project::edit_ui_document_stylesheet_field_journaled(
            &mut self.state,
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
                    self.asset_journal.push(operation);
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

    pub fn set_css_stylesheet_field(
        &mut self,
        asset_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match project::edit_css_stylesheet_field_journaled(&mut self.state, asset_id, field, value)
        {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.asset_journal.push(operation);
                    EditorCommandResult::succeeded(
                        format!("Edited CSS stylesheet {asset_id}.{field}."),
                        "assets",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("CSS stylesheet {asset_id}.{field} already has that value."),
                        "assets",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("CSS stylesheet edit failed", "assets", err),
        }
    }

    pub fn set_ui_document_style_property(
        &mut self,
        asset_id: &str,
        element_id: &str,
        property: &str,
        value: &str,
    ) -> EditorCommandResult {
        match project::set_ui_document_style_property_journaled(
            &mut self.state,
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
                    self.asset_journal.push(operation);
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

    /// Insert an authored HTML/CSS template into a UIDocument. The
    /// template key is explicit (`panel`, `label`, `button`, `image`, `video`) and the inserted
    /// element receives a generated `data-acacia-id` so the Inspector hierarchy
    /// can select and edit it immediately.
    pub fn insert_ui_document_template(
        &mut self,
        asset_id: &str,
        parent_element_id: &str,
        template_key: &str,
    ) -> (EditorCommandResult, Option<String>) {
        match project::insert_ui_document_element_template_journaled(
            &mut self.state,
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
                    self.asset_journal.push(operation);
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

    /// Prepare an imported UIDocument for strict editor authoring by writing
    /// explicit `data-acacia-id` attributes into the source file. This is not a
    /// fallback path: after this command, the normal parser/editor paths use the
    /// persisted ids.
    pub fn prepare_ui_document_authoring_ids(&mut self, asset_id: &str) -> EditorCommandResult {
        match project::prepare_ui_document_authoring_ids_journaled(&mut self.state, asset_id) {
            Ok((operation, inserted_count)) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.asset_journal.push(operation);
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

    /// Edit one local node field inside a Node asset source file. This is the
    /// Asset Structure counterpart to UIDocument element edits: the source asset
    /// is rewritten directly and journaled for undo/redo.
    pub fn set_node_asset_node_field(
        &mut self,
        asset_id: &str,
        node_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match project::edit_node_asset_node_field_journaled(
            &mut self.state,
            asset_id,
            node_id,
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
                    self.asset_journal.push(operation);
                    EditorCommandResult::succeeded(
                        format!("Edited Node asset node {node_id}.{field}."),
                        "assets",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("Node asset node {node_id}.{field} already has that value."),
                        "assets",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("Node asset edit failed", "assets", err),
        }
    }

    /// Create a UI document asset from the default template. Returns the command
    /// result plus the new path.
    pub fn create_ui_document(&mut self, name: &str) -> (EditorCommandResult, Option<String>) {
        match project::create_ui_document_asset(&mut self.state, name) {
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
