use super::{project, EditorCommandResult, EditorCommandStatus, EditorRefreshHint, EditorService};

impl EditorService {
    pub fn refresh_assets(&mut self) -> EditorCommandResult {
        self.refresh_assets_with_options(project::ProjectAssetRefreshOptions::scan_only())
            .0
    }

    pub fn refresh_assets_with_options(
        &mut self,
        options: project::ProjectAssetRefreshOptions,
    ) -> (
        EditorCommandResult,
        Option<project::ProjectAssetRefreshOutcome>,
    ) {
        match project::refresh_project_assets_with_options(&mut self.state, options) {
            Ok(outcome) => {
                let message = match options.mode {
                    project::ProjectAssetRefreshMode::ScanOnly => {
                        "Asset registry refreshed.".to_string()
                    }
                    project::ProjectAssetRefreshMode::ImportStale
                        if outcome.imported_count == 0 =>
                    {
                        "Asset registry refreshed; no stale assets to reimport.".to_string()
                    }
                    project::ProjectAssetRefreshMode::ImportStale => format!(
                        "Asset registry refreshed and reimported {} stale assets.",
                        outcome.imported_count
                    ),
                };
                (
                    EditorCommandResult::succeeded(
                        message,
                        "assets",
                        vec![
                            EditorRefreshHint::Assets,
                            EditorRefreshHint::Console,
                            EditorRefreshHint::Jobs,
                        ],
                    ),
                    Some(outcome),
                )
            }
            Err(err) => (
                self.report_project_error("Asset refresh failed", "assets", err),
                None,
            ),
        }
    }

    pub fn register_asset(&mut self, path: &str) -> EditorCommandResult {
        let result = project::register_project_asset(&mut self.state, path);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Registered asset {path}."),
                "assets",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Err(err) => self.report_project_error("Asset register failed", "assets", err),
        }
    }

    pub fn register_managed_asset_output(
        &mut self,
        asset_id: &str,
        path: &str,
        type_name: &str,
    ) -> EditorCommandResult {
        let result =
            project::register_managed_project_asset(&mut self.state, asset_id, path, type_name);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Registered managed asset {path}."),
                "assets",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Err(err) => self.report_project_error("Managed asset register failed", "assets", err),
        }
    }

    pub fn register_managed_asset_outputs(
        &mut self,
        outputs: &[project::ManagedProjectAssetOutput],
    ) -> EditorCommandResult {
        let result = project::register_managed_project_assets(&mut self.state, outputs);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                "Registered managed asset outputs.",
                "assets",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Err(err) => self.report_project_error("Managed asset register failed", "assets", err),
        }
    }

    pub fn import_asset(&mut self, path: &str) -> EditorCommandResult {
        self.import_asset_with_options(path, false, None)
    }

    pub fn import_asset_with_options(
        &mut self,
        path: &str,
        force: bool,
        importer_id: Option<&str>,
    ) -> EditorCommandResult {
        let mut options = project::ProjectImportOptions::new(force);
        if let Some(importer_id) = importer_id {
            options = options.with_importer(importer_id);
        }
        match project::import_project_asset_with_options(&mut self.state, path, options) {
            Ok(outcome) => EditorCommandResult::succeeded(
                format!(
                    "Imported asset {path} with importer {}.",
                    outcome.importer_id
                ),
                "assets",
                vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::Jobs,
                ],
            ),
            Err(err) => self.report_project_error("Asset import failed", "assets", err),
        }
    }

    pub fn reimport_asset(&mut self, asset_id: &str) -> EditorCommandResult {
        match project::reimport_project_asset(&mut self.state, asset_id) {
            Ok(_) => EditorCommandResult::succeeded(
                format!("Reimported asset {asset_id}."),
                "assets",
                vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::Jobs,
                ],
            ),
            Err(err) => self.report_project_error("Asset reimport failed", "assets", err),
        }
    }

    pub fn reimport_stale_assets(&mut self) -> EditorCommandResult {
        match project::reimport_stale_project_assets(&mut self.state) {
            Ok(imported) => {
                let status = if imported.is_empty() {
                    EditorCommandStatus::NoOp
                } else {
                    EditorCommandStatus::Succeeded
                };
                EditorCommandResult {
                    status,
                    message: format!("Reimported {} stale assets.", imported.len()),
                    source: "assets".to_string(),
                    error_kind: None,
                    refresh_hints: vec![
                        EditorRefreshHint::Assets,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::Jobs,
                    ],
                }
            }
            Err(err) => self.report_project_error("Stale asset reimport failed", "assets", err),
        }
    }

    pub fn delete_selected_asset(&mut self) -> EditorCommandResult {
        let asset_id = self.snapshot().selected_asset_id;
        self.delete_asset(&asset_id)
    }

    pub fn rename_asset(&mut self, asset_id: &str, new_name: &str) -> EditorCommandResult {
        match project::rename_project_asset_journaled(&mut self.state, asset_id, new_name) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.asset_journal.push(operation);
                    EditorCommandResult::succeeded(
                        format!("Renamed asset {asset_id}."),
                        "assets",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("Asset {asset_id} already has that name."),
                        "assets",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("Asset rename failed", "assets", err),
        }
    }

    pub fn move_asset(&mut self, asset_id: &str, target_path: &str) -> EditorCommandResult {
        match project::move_project_asset_journaled(&mut self.state, asset_id, target_path) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.asset_journal.push(operation);
                    EditorCommandResult::succeeded(
                        format!("Moved asset {asset_id}."),
                        "assets",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("Asset {asset_id} already at {target_path}."),
                        "assets",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("Asset move failed", "assets", err),
        }
    }

    pub fn delete_asset(&mut self, asset_id: &str) -> EditorCommandResult {
        match project::delete_project_asset_journaled(&mut self.state, asset_id) {
            Ok(operation) => {
                if operation.has_effect() {
                    self.asset_journal.push(operation);
                }
                EditorCommandResult::succeeded(
                    "Deleted selected asset.",
                    "assets",
                    vec![
                        EditorRefreshHint::Assets,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => self.report_project_error("Asset delete failed", "assets", err),
        }
    }

    pub fn set_asset_labels(&mut self, asset_id: &str, labels: Vec<String>) -> EditorCommandResult {
        match project::set_project_asset_labels(&mut self.state, asset_id, labels) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Updated labels for asset {asset_id}."),
                "assets",
                vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => self.report_project_error("Asset label update failed", "assets", err),
        }
    }

    /// Edit one parameter of an editable asset (currently material `.acaciadata`
    /// sources). `field_key` is the inspector row's `field_key` (the TOML key in
    /// the material file); the "Material" section is implied because every
    /// editable asset field is flat. The edit is journaled for undo/redo and
    /// reimports the asset on apply/undo/redo so a running viewport updates.
    pub fn set_asset_field(
        &mut self,
        asset_id: &str,
        field_key: &str,
        value: &str,
    ) -> EditorCommandResult {
        match project::set_project_asset_field_journaled(
            &mut self.state,
            asset_id,
            field_key,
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
                        format!("Edited {asset_id}.{field_key}."),
                        "assets",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("Asset {asset_id}.{field_key} already has that value."),
                        "assets",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("Asset field edit failed", "assets", err),
        }
    }
}
