use std::path::PathBuf;

use crate::asset_tree::{join_asset_folder, normalize_folder_arg};

use super::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint,
    EditorSession, project,
};

impl EditorSession {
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
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Asset refresh failed", "assets", error),
                    None,
                );
            }
        };
        match project::refresh_project_assets_with_options(
            &service,
            &mut self.workspace.state,
            options,
        ) {
            Ok(outcome) => {
                #[cfg(feature = "editor-package-acacia-graph")]
                self.sync_graph_session_after_assets_changed();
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
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Asset register failed", "assets", error);
            }
        };
        let result = project::register_project_asset(&service, &mut self.workspace.state, path);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Registered asset {path}."),
                "assets",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Err(err) => self.report_project_error("Asset register failed", "assets", err),
        }
    }

    pub fn import_asset(&mut self, path: &str) -> EditorCommandResult {
        self.import_asset_with_options(path, false)
    }

    pub fn import_asset_with_options(&mut self, path: &str, force: bool) -> EditorCommandResult {
        let options = project::ProjectImportOptions::new(force);
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Asset import failed", "assets", error);
            }
        };
        let result = project::import_project_asset_with_options(
            &service,
            &mut self.workspace.state,
            path,
            options,
        );
        match result {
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
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Asset reimport failed", "assets", error);
            }
        };
        let result = project::reimport_project_asset(&service, &mut self.workspace.state, asset_id);
        match result {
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
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Stale asset reimport failed", "assets", error);
            }
        };
        let result = project::reimport_stale_project_assets(&service, &mut self.workspace.state);
        match result {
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
                    history_replay: None,
                }
            }
            Err(err) => self.report_project_error("Stale asset reimport failed", "assets", err),
        }
    }

    /// Fold a completed background auto-import into editor state on the UI
    /// thread. The shell's worker has already run the import(s) and published a
    /// project-import generation off-thread; this reloads one immutable store
    /// snapshot while preserving history and phrases the console line. No
    /// writer lock is taken because this path only reads the published
    /// generation. `outcomes` is the debounced batch the worker reimported in
    /// one cycle.
    pub fn apply_background_import(
        &mut self,
        outcomes: &[acacia_import::ImportOutcome],
        generation_sha256: &acacia_asset::Sha256Digest,
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error(
                    "Background auto-import apply failed",
                    "assets",
                    error,
                );
            }
        };
        match project::apply_background_import_outcome(
            &service,
            &mut self.workspace.state,
            outcomes,
            generation_sha256,
        ) {
            Ok(()) => EditorCommandResult::succeeded(
                "Applied background auto-import.",
                "assets",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Err(err) => {
                self.report_project_error("Background auto-import apply failed", "assets", err)
            }
        }
    }

    pub fn delete_selected_asset(&mut self) -> EditorCommandResult {
        let asset_id = self.snapshot().selected_asset_id;
        self.delete_asset(&asset_id)
    }

    pub fn rename_asset(&mut self, asset_id: &str, new_name: &str) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Asset rename failed", "assets", error);
            }
        };
        match project::rename_project_asset_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            new_name,
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    #[cfg(feature = "editor-package-acacia-graph")]
                    self.sync_graph_session_after_assets_changed();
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
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Asset move failed", "assets", error);
            }
        };
        match project::move_project_asset_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            target_path,
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    #[cfg(feature = "editor-package-acacia-graph")]
                    self.sync_graph_session_after_assets_changed();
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
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Asset delete failed", "assets", error);
            }
        };
        match project::delete_project_asset_journaled(&service, &mut self.workspace.state, asset_id)
        {
            Ok(operation) => {
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                }
                #[cfg(feature = "editor-package-acacia-graph")]
                self.sync_graph_session_after_assets_changed();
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
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Asset label update failed", "assets", error);
            }
        };
        match project::set_project_asset_labels(
            &service,
            &mut self.workspace.state,
            asset_id,
            labels,
        ) {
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

    /// Edit one importer setting, timeline field, typed data field, or material
    /// field of an asset. `field_key` is the inspector row's source field key.
    /// The edit is journaled for undo/redo and reimports the asset on
    /// apply/undo/redo so a running viewport updates.
    pub fn set_asset_field(
        &mut self,
        asset_id: &str,
        field_key: &str,
        value: &str,
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Asset field edit failed", "assets", error);
            }
        };
        let edit = project::set_project_asset_field_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            field_key,
            value,
        );
        self.record_asset_edit(
            edit,
            format!("Edited {asset_id}.{field_key}."),
            format!("Asset {asset_id}.{field_key} already has that value."),
            "Asset field edit failed",
        )
    }

    /// Insert, remove or move an element of the array at `field_path` in the
    /// data asset `asset_id`. The edit is journaled for undo/redo and
    /// reimports the asset.
    pub fn edit_asset_array(
        &mut self,
        asset_id: &str,
        field_path: &str,
        op: crate::state::ComponentArrayOp,
    ) -> EditorCommandResult {
        self.edit_asset_fields(
            asset_id,
            None,
            &format!("Edit data {asset_id}.{field_path}"),
            &[project::DataFieldEdit::Array {
                path: field_path,
                op,
            }],
        )
    }

    /// Apply `edits` to the fields of the data asset `asset_id` as one undo
    /// step labelled `label`. With `expected`, they are refused once the
    /// asset's source no longer holds that revision.
    pub fn edit_asset_fields(
        &mut self,
        asset_id: &str,
        expected: Option<&acacia_asset::Sha256Digest>,
        label: &str,
        edits: &[project::DataFieldEdit<'_>],
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Asset field edit failed", "assets", error);
            }
        };
        let edit = project::edit_project_data_fields_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            expected,
            label,
            edits,
        );
        self.record_asset_edit(
            edit,
            format!("{label}."),
            format!("{label} changed nothing."),
            "Asset field edit failed",
        )
    }

    /// Journal an asset source edit for undo/redo, or report why it failed.
    fn record_asset_edit(
        &mut self,
        edit: Result<project::AssetFilesystemOperation, project::EditorProjectError>,
        succeeded: String,
        unchanged: String,
        failed: &str,
    ) -> EditorCommandResult {
        let operation = match edit {
            Ok(operation) => operation,
            Err(err) => return self.report_project_error(failed, "assets", err),
        };
        let refresh_hints = vec![
            EditorRefreshHint::World,
            EditorRefreshHint::Assets,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Console,
            EditorRefreshHint::History,
        ];
        if operation.has_effect() {
            self.workspace.record_asset_operation(operation);
            EditorCommandResult::succeeded(succeeded, "assets", refresh_hints)
        } else {
            EditorCommandResult::no_op(unchanged, "assets", refresh_hints)
        }
    }

    pub fn open_selected_asset(&mut self) -> EditorCommandResult {
        let snapshot = self.snapshot();
        if let Some(asset) = snapshot
            .assets
            .iter()
            .find(|asset| asset.id == snapshot.selected_asset_id)
        {
            self.workspace
                .state
                .report_info(format!("Selected asset path: {}", asset.path), "assets");
            return EditorCommandResult::succeeded(
                format!("Selected asset path: {}", asset.path),
                "assets",
                vec![EditorRefreshHint::Console],
            );
        }
        EditorCommandResult::no_op(
            "No asset selected.",
            "assets",
            vec![EditorRefreshHint::Console],
        )
    }

    pub fn create_primitive_mesh(
        &mut self,
        shape: &str,
        name: &str,
    ) -> (EditorCommandResult, Option<String>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Primitive create failed", "assets", error),
                    None,
                );
            }
        };
        match project::create_primitive_mesh_asset(&service, &mut self.workspace.state, shape, name)
        {
            Ok((path, id)) => (
                EditorCommandResult::succeeded(
                    format!("Created {shape} mesh asset {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(id.to_string()),
            ),
            Err(err) => (
                self.report_project_error("Primitive create failed", "assets", err),
                None,
            ),
        }
    }

    pub fn create_material(
        &mut self,
        name: &str,
        base_color: [f32; 4],
    ) -> (EditorCommandResult, Option<String>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Material create failed", "assets", error),
                    None,
                );
            }
        };
        match project::create_material_asset(&service, &mut self.workspace.state, name, base_color)
        {
            Ok((path, id)) => (
                EditorCommandResult::succeeded(
                    format!("Created material asset {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(id.to_string()),
            ),
            Err(err) => (
                self.report_project_error("Material create failed", "assets", err),
                None,
            ),
        }
    }

    /// Create a data asset of the harvested type `type_name` at `assets/data/<name>`
    /// and return the new asset's id. Mirrors [`Self::create_material`]: the project
    /// layer validates the type against the built schema and rolls the file back on
    /// import failure.
    pub fn create_data_asset(
        &mut self,
        type_name: &str,
        name: &str,
    ) -> (EditorCommandResult, Option<String>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Data asset create failed", "assets", error),
                    None,
                );
            }
        };
        match project::create_data_asset(&service, &mut self.workspace.state, type_name, name) {
            Ok((path, id)) => (
                EditorCommandResult::succeeded(
                    format!("Created data asset {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(id.to_string()),
            ),
            Err(err) => (
                self.report_project_error("Data asset create failed", "assets", err),
                None,
            ),
        }
    }

    /// Create an asset folder named `name` under the project-relative `parent`
    /// folder, creating intermediate folders as needed. The resolved folder is
    /// the normalized join of `parent` and `name` (no `assets/` prefix). Returns
    /// the command result; the folder path is carried in the message.
    pub fn create_asset_folder(&mut self, parent: &str, name: &str) -> EditorCommandResult {
        let folder = normalize_folder_arg(&join_asset_folder(parent, name));
        let folder_path = match self.resolve_asset_folder_path(&folder) {
            Ok(path) => path,
            Err(result) => return result,
        };
        match std::fs::create_dir_all(&folder_path) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Created asset folder {folder}."),
                "assets",
                vec![EditorRefreshHint::Assets],
            ),
            Err(err) => EditorCommandResult::failed(
                format!("Create asset folder failed: {err}"),
                "assets",
                EditorCommandErrorKind::Io,
                Vec::new(),
            ),
        }
    }

    /// Resolve a normalized project-relative asset `folder` (no `assets/`
    /// prefix) to an absolute filesystem path under the open project's `assets/`
    /// directory. Rejects empty folders, missing projects, and `.`/`..`
    /// segments, mirroring the headless `EditorAssets.CreateFolder` route.
    fn resolve_asset_folder_path(&self, folder: &str) -> Result<PathBuf, EditorCommandResult> {
        if folder.is_empty() {
            return Err(EditorCommandResult::failed(
                "Asset folder path cannot be empty.",
                "assets",
                EditorCommandErrorKind::Validation,
                Vec::new(),
            ));
        }
        let project_path = self.workspace.state.project_path();
        if project_path.is_empty() {
            return Err(EditorCommandResult::failed(
                "No project is open.",
                "assets",
                EditorCommandErrorKind::Project,
                Vec::new(),
            ));
        }
        if folder
            .split('/')
            .any(|part| !part.is_empty() && (part == "." || part == ".."))
        {
            return Err(EditorCommandResult::failed(
                format!("Invalid asset folder path '{folder}'."),
                "assets",
                EditorCommandErrorKind::Validation,
                Vec::new(),
            ));
        }
        Ok(PathBuf::from(project_path).join("assets").join(folder))
    }
}
