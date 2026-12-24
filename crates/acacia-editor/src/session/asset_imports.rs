use acacia_core::AssetId;

use super::{EditorCommandResult, EditorCommandStatus, EditorRefreshHint, EditorSession, project};

impl EditorSession {
    pub fn refresh_assets(&mut self) -> EditorCommandResult {
        self.refresh_assets_with_options(project::ProjectAssetRefreshOptions::scan_only())
            .0
    }

    pub fn refresh_assets_with_options(
        &mut self,
        options: project::ProjectAssetRefreshOptions,
    ) -> (EditorCommandResult, Option<project::ProjectAssetRefreshOutcome>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (self.report_project_error("Asset refresh failed", "assets", error), None);
            }
        };
        let rows = self.previewed_asset_rows();
        match project::refresh_project_assets_with_options(&service, &mut self.workspace.state, options) {
            Ok(outcome) => {
                self.notify_session_lifecycle(crate::package::SessionEvent::AssetsChanged);
                self.previews_rows_changed(rows);
                let message = match options.mode {
                    project::ProjectAssetRefreshMode::ScanOnly => "Asset registry refreshed.".to_string(),
                    project::ProjectAssetRefreshMode::ImportStale if outcome.imported_count == 0 => {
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
            Err(err) => (self.report_project_error("Asset refresh failed", "assets", err), None),
        }
    }

    /// The refresh for a filesystem change the watcher saw, which keeps the
    /// undo steps it leaves valid. See [`project::rescan_project_assets`].
    pub fn rescan_assets(&mut self) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Asset refresh failed", "assets", error);
            }
        };
        let rows = self.previewed_asset_rows();
        let replays_from = self.workspace.asset_replays_from();
        match project::rescan_project_assets(&service, &mut self.workspace.state, replays_from.as_ref()) {
            Ok(()) => {
                self.notify_session_lifecycle(crate::package::SessionEvent::AssetsChanged);
                self.previews_rows_changed(rows);
                EditorCommandResult::succeeded(
                    "Asset registry refreshed.",
                    "assets",
                    vec![
                        EditorRefreshHint::Assets,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::Jobs,
                    ],
                )
            }
            Err(err) => self.report_project_error("Asset refresh failed", "assets", err),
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
        self.import_assets(&[path.to_string()], false).0
    }

    /// Import `paths` in one batch, from scratch when `force` holds, as one
    /// undo step, and answer with the asset each was imported to, in their
    /// order. A path that cannot be imported leaves every asset as it was.
    pub fn import_assets(&mut self, paths: &[String], force: bool) -> (EditorCommandResult, Option<Vec<AssetId>>) {
        if self.hold_asset_import(paths, force) {
            let message = "The import waits for StopAssetEditing.";
            return (
                EditorCommandResult::succeeded(message, "assets", vec![EditorRefreshHint::Console]),
                None,
            );
        }
        let imported = self.project_import_service().and_then(|service| {
            project::import_project_asset_sources(&service, &mut self.workspace.state, paths, force)
        });
        match imported {
            Ok((operation, imported)) => {
                if let Some(operation) = operation {
                    self.record_import(operation);
                }
                self.previews_imports_replaced(&imported);
                let message = match paths {
                    [path] => format!("Imported asset {path}."),
                    many => format!("Imported {} assets.", many.len()),
                };
                self.workspace.state.report_info(message.clone(), "assets");
                (
                    EditorCommandResult::succeeded(
                        message,
                        "assets",
                        vec![
                            EditorRefreshHint::Assets,
                            EditorRefreshHint::Console,
                            EditorRefreshHint::Jobs,
                            EditorRefreshHint::History,
                        ],
                    ),
                    Some(imported),
                )
            }
            Err(err) => (self.report_project_error("Asset import failed", "assets", err), None),
        }
    }

    /// Journal an import someone asked for. One that changed nothing is no
    /// undo step, so there is nothing to journal.
    fn record_import(&mut self, operation: project::AssetFilesystemOperation) {
        if operation.has_effect() {
            self.workspace.record_asset_operation(operation);
        }
    }

    /// Check an import of `paths` before a worker takes it, answering with the
    /// source files it will read.
    pub fn asset_import_sources(&mut self, paths: &[String]) -> Result<Vec<String>, EditorCommandResult> {
        paths
            .iter()
            .map(|path| project::project_asset_import_source(&self.workspace.state, path))
            .collect::<Result<_, _>>()
            .map_err(|error| self.report_project_error("Asset import failed", "assets", error))
    }

    /// The asset each of `sources` was imported to, in their order.
    pub fn imported_asset_ids(&mut self, sources: &[String]) -> Result<Vec<AssetId>, EditorCommandResult> {
        self.project_import_service()
            .and_then(|service| project::imported_project_asset_ids(&service, &self.workspace.state, sources))
            .map_err(|error| self.report_project_error("Asset import failed", "assets", error))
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
            Ok((operation, reimported)) => {
                self.record_import(operation);
                self.previews_imports_replaced(&[reimported]);
                EditorCommandResult::succeeded(
                    format!("Reimported asset {asset_id}."),
                    "assets",
                    vec![
                        EditorRefreshHint::Assets,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::Jobs,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => self.report_project_error("Asset reimport failed", "assets", err),
        }
    }

    /// Read every source again and answer with those whose assets are out of
    /// date, for a worker to import.
    pub fn stale_asset_sources(&mut self) -> Result<Vec<String>, EditorCommandResult> {
        self.project_import_service()
            .and_then(|service| project::stale_project_asset_sources(&service, &mut self.workspace.state))
            .map_err(|error| self.report_project_error("Stale asset reimport failed", "assets", error))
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
            Ok((operation, imported)) => {
                if let Some(operation) = operation {
                    self.record_import(operation);
                }
                self.previews_imports_replaced(&imported);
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
                        EditorRefreshHint::History,
                    ],
                    history_replay: None,
                }
            }
            Err(err) => self.report_project_error("Stale asset reimport failed", "assets", err),
        }
    }

    /// Fold a completed background import of `sources` someone asked for,
    /// which published `generation_sha256` on `base_generation_sha256`, into
    /// editor state as one undo step, as [`Self::import_assets`] records it.
    /// When the step could not replay, because the project's imports moved
    /// on while it ran, it applies as [`Self::apply_background_import`] does
    /// and the console says it left no undo step.
    pub fn apply_requested_import(
        &mut self,
        sources: &[String],
        outcomes: &[acacia_import::ImportOutcome],
        generation_sha256: &acacia_asset::Sha256Digest,
        base_generation_sha256: Option<&acacia_asset::Sha256Digest>,
    ) -> EditorCommandResult {
        let replays_from = self.workspace.asset_replays_from();
        let journaled = self.project_import_service().and_then(|service| {
            project::journal_background_import(
                &service,
                &mut self.workspace.state,
                sources,
                outcomes,
                generation_sha256,
                base_generation_sha256,
                replays_from.as_ref(),
            )
        });
        let operation = match journaled {
            Ok(Some(operation)) => operation,
            Ok(None) => {
                self.workspace.state.report_warn(
                    "The import left no undo step: the project's imports changed while it ran.",
                    "assets",
                );
                return self.apply_background_import(outcomes, generation_sha256);
            }
            Err(error) => return self.report_project_error("Background import apply failed", "assets", error),
        };
        self.record_import(operation);
        let replaced: Vec<_> = outcomes.iter().map(|outcome| outcome.asset_id).collect();
        self.previews_imports_replaced(&replaced);
        let message = match sources {
            [source] => format!("Imported asset {source}."),
            many => format!("Imported {} assets.", many.len()),
        };
        self.workspace.state.report_info(message.clone(), "assets");
        EditorCommandResult::succeeded(
            message,
            "assets",
            vec![
                EditorRefreshHint::Assets,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    /// Fold a completed background auto-import into editor state on the UI
    /// thread. The shell's worker has already run the import(s) and published a
    /// project-import generation off-thread; this reloads one immutable store
    /// snapshot, keeps the undo steps it leaves valid and phrases the console
    /// line. No writer lock is taken because this path only reads the published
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
                return self.report_project_error("Background auto-import apply failed", "assets", error);
            }
        };
        if let Err(error) = self.workspace.preserve_independent_imports() {
            return self.report_project_error("Background history refresh failed", "assets", error);
        }
        let replays_from = self.workspace.asset_replays_from();
        match project::apply_background_import_outcome(
            &service,
            &mut self.workspace.state,
            outcomes,
            generation_sha256,
            replays_from.as_ref(),
        ) {
            Ok(()) => {
                let replaced: Vec<_> = outcomes.iter().map(|outcome| outcome.asset_id).collect();
                self.previews_imports_replaced(&replaced);
                EditorCommandResult::succeeded(
                    "Applied background auto-import.",
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                )
            }
            Err(err) => self.report_project_error("Background auto-import apply failed", "assets", err),
        }
    }
}
