use std::path::PathBuf;

use crate::asset_tree::{join_asset_folder, normalize_folder_arg};

use super::edit_context::{ASSET_EDIT_REFRESH_HINTS, ASSET_META_REFRESH_HINTS};
use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession, project};

impl EditorSession {
    pub fn delete_selected_asset(&mut self) -> EditorCommandResult {
        let asset_id = self.snapshot().selected_asset_id;
        self.delete_asset(&asset_id)
    }

    pub fn rename_asset(&mut self, asset_id: &str, new_name: &str) -> EditorCommandResult {
        let outcome = self
            .edit_context()
            .project(|service, state| project::rename_project_asset_journaled(service, state, asset_id, new_name));
        self.commit_asset_operation(
            outcome,
            &ASSET_META_REFRESH_HINTS,
            format!("Renamed asset {asset_id}."),
            format!("Asset {asset_id} already has that name."),
            "Asset rename failed",
            |session| {
                session.notify_session_lifecycle(crate::package::SessionEvent::AssetsChanged);
            },
        )
    }

    pub fn move_asset(&mut self, asset_id: &str, target_path: &str) -> EditorCommandResult {
        let outcome = self
            .edit_context()
            .project(|service, state| project::move_project_asset_journaled(service, state, asset_id, target_path));
        self.commit_asset_operation(
            outcome,
            &ASSET_META_REFRESH_HINTS,
            format!("Moved asset {asset_id}."),
            format!("Asset {asset_id} already at {target_path}."),
            "Asset move failed",
            |session| {
                session.notify_session_lifecycle(crate::package::SessionEvent::AssetsChanged);
            },
        )
    }

    pub fn delete_asset(&mut self, asset_id: &str) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Asset delete failed", "assets", error);
            }
        };
        let rows = self.previewed_asset_rows();
        match project::delete_project_asset_journaled(&service, &mut self.workspace.state, asset_id) {
            Ok(operation) => {
                if operation.has_effect() {
                    self.record_asset_removal(operation, rows);
                }
                self.notify_session_lifecycle(crate::package::SessionEvent::AssetsChanged);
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
        match project::set_project_asset_labels(&service, &mut self.workspace.state, asset_id, labels) {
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

    /// Edit one importer setting, package field, typed data field, or material
    /// field of an asset. `field_key` is the inspector row's source field key.
    /// The edit is journaled for undo/redo and reimports the asset on
    /// apply/undo/redo so a running viewport updates. A field a package keeps
    /// in the session is set there instead, unjournaled.
    pub fn set_asset_field(&mut self, asset_id: &str, field_key: &str, value: &str) -> EditorCommandResult {
        if let Some(fields) = crate::package::session_field(field_key) {
            return (fields.set)(self, asset_id, field_key, value);
        }
        let edit = self.edit_context().project(|service, state| {
            project::set_project_asset_field_journaled(service, state, asset_id, field_key, value)
        });
        self.commit_asset_operation(
            edit,
            &ASSET_EDIT_REFRESH_HINTS,
            format!("Edited {asset_id}.{field_key}."),
            format!("Asset {asset_id}.{field_key} already has that value."),
            "Asset field edit failed",
            |_| {},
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
            &[project::DataFieldEdit::Array { path: field_path, op }],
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
        let edit = self.edit_context().project(|service, state| {
            project::edit_project_data_fields_journaled(service, state, asset_id, expected, label, edits)
        });
        self.commit_asset_operation(
            edit,
            &ASSET_EDIT_REFRESH_HINTS,
            format!("{label}."),
            format!("{label} changed nothing."),
            "Asset field edit failed",
            |_| {},
        )
    }

    /// Journal an asset source edit for undo/redo, or report why it failed.
    fn commit_asset_operation(
        &mut self,
        edit: Result<project::AssetFilesystemOperation, project::EditorProjectError>,
        refresh_hints: &[EditorRefreshHint],
        succeeded: String,
        unchanged: String,
        failed: &str,
        on_effect: impl FnOnce(&mut EditorSession),
    ) -> EditorCommandResult {
        self.edit_context()
            .commit_with(
                edit.map(|operation| (operation, ())),
                "assets",
                refresh_hints,
                |_, ()| (succeeded, unchanged),
                |session, ()| on_effect(session),
                |session, err| session.report_project_error(failed, "assets", err),
            )
            .0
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
        EditorCommandResult::no_op("No asset selected.", "assets", vec![EditorRefreshHint::Console])
    }

    pub fn create_primitive_mesh(&mut self, shape: &str, name: &str) -> (EditorCommandResult, Option<String>) {
        let Some(provider) = crate::package::new_asset_template("primitive-mesh") else {
            return (
                self.report_project_error(
                    "Primitive create failed",
                    "assets",
                    project::EditorProjectError::EnginePackageDisabled("acacia-rendering3d"),
                ),
                None,
            );
        };
        let (result, path) = (provider.create)(self, shape, name);
        (result, path.and_then(|path| self.asset_id_for_path(&path)))
    }

    pub fn create_material(&mut self, name: &str, base_color: [f32; 4]) -> (EditorCommandResult, Option<String>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Material create failed", "assets", error),
                    None,
                );
            }
        };
        match project::create_material_asset(&service, &mut self.workspace.state, name, base_color) {
            Ok((path, id)) => (
                EditorCommandResult::succeeded(
                    format!("Created material asset {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(id.to_string()),
            ),
            Err(err) => (self.report_project_error("Material create failed", "assets", err), None),
        }
    }

    /// Create a data asset of the harvested type `type_name` at `assets/data/<name>`
    /// and return the new asset's id. Mirrors [`Self::create_material`]: the project
    /// layer validates the type against the built schema and rolls the file back on
    /// import failure.
    pub fn create_data_asset(&mut self, type_name: &str, name: &str) -> (EditorCommandResult, Option<String>) {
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
    /// the normalized join of `parent` and `name` (no `assets/` prefix), and
    /// the folders it makes are one undo step. Returns the command result; the
    /// folder path is carried in the message.
    pub fn create_asset_folder(&mut self, parent: &str, name: &str) -> EditorCommandResult {
        let folder = normalize_folder_arg(&join_asset_folder(parent, name));
        let folder_path = match self.resolve_asset_folder_path(&folder) {
            Ok(path) => path,
            Err(result) => return result,
        };
        let created = project::create_asset_folder_journaled(
            &mut self.workspace.state,
            &folder_path,
            format!("Create asset folder {folder}"),
        );
        self.commit_asset_operation(
            created,
            &[EditorRefreshHint::Assets, EditorRefreshHint::History],
            format!("Created asset folder {folder}."),
            format!("Asset folder {folder} already exists."),
            "Create asset folder failed",
            |_| {},
        )
    }

    /// Delete the empty asset folder `path` (project-relative, no `assets/`
    /// prefix) as one undo step: it moves into the editor trash, and undo
    /// moves it back.
    pub fn delete_asset_folder(&mut self, path: &str) -> EditorCommandResult {
        let folder = normalize_folder_arg(path);
        let folder_path = match self.resolve_asset_folder_path(&folder) {
            Ok(path) => path,
            Err(result) => return result,
        };
        let deleted = project::delete_asset_folder_journaled(
            &mut self.workspace.state,
            &folder_path,
            format!("Delete asset folder {folder}"),
        );
        self.commit_asset_operation(
            deleted,
            &[EditorRefreshHint::Assets, EditorRefreshHint::History],
            format!("Deleted asset folder {folder}."),
            String::new(),
            "Delete asset folder failed",
            |_| {},
        )
    }

    /// Record the asset folder `path` (project-relative, no `assets/`
    /// prefix), which other code already made (`made`) or deleted, as one
    /// undo step labelled `label`.
    pub(crate) fn record_asset_folder(&mut self, path: &str, made: bool, label: &str) -> EditorCommandResult {
        let folder = normalize_folder_arg(path);
        let folder_path = match self.resolve_asset_folder_path(&folder) {
            Ok(path) => path,
            Err(result) => return result,
        };
        let recorded =
            project::record_asset_folder_journaled(&mut self.workspace.state, &folder_path, made, label.to_string());
        self.commit_asset_operation(
            recorded,
            &[EditorRefreshHint::History],
            format!("Recorded {label}."),
            String::new(),
            "Record failed",
            |_| {},
        )
    }

    /// Resolve a normalized project-relative asset `folder` (no `assets/`
    /// prefix) to an absolute filesystem path under the open project's `assets/`
    /// directory. Rejects empty folders, missing projects, and `.`/`..`
    /// segments, mirroring the headless `Session.Assets.CreateFolder` route.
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
