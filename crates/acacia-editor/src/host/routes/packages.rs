use crate::session::EditorSession;
use acacia_editor_protocol::{
    routes::PackagesRoute, EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
    EditorHostValue,
};

use std::path::PathBuf;

use acacia_engine_packages::{
    catalog, resolve_engine_packages, EnginePackageDomain, EnginePackageKind,
};
use acacia_project::manifest::ProjectManifest;

use crate::host::{engine_packages_manifest_bytes, list_string_arg, object};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: PackagesRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        PackagesRoute::PackagesEnginePackagesGetPackages => host.get_engine_packages_route(),
        PackagesRoute::PackagesEnginePackagesSetEnabled => host.set_engine_packages_route(request),
    }
}

impl EditorSession {
    fn rollback_package_manifest_only(
        &mut self,
        transaction: crate::project::PackageManifestRefresh,
        cause: impl Into<String>,
    ) -> String {
        match transaction.rollback_manifest_only(cause) {
            Ok(message) => message,
            Err(message) => {
                self.record_package_refresh_recovery_error(message.clone());
                message
            }
        }
    }

    fn recover_package_refresh_route_state(
        &mut self,
        project_root: &std::path::Path,
    ) -> Result<(), String> {
        self.retry_pending_package_refresh_recovery()?;
        let reload_pending = self.package_refresh_recovery_pending();
        self.clear_package_refresh_recovery_error();
        let outcome = crate::project::recover_interrupted_package_refresh(project_root)?;
        if reload_pending || outcome != crate::project::PackageRefreshRecoveryOutcome::None {
            self.reload_package_refresh_state()?;
        }
        Ok(())
    }

    /// Run interrupted-package-refresh recovery before the session publishes a
    /// snapshot for a package query.
    ///
    /// The query itself is a pure read of the published snapshot, so the
    /// recovery attempt that `Acacia.EnginePackages.GetPackages` used to make
    /// on its way through the session happens here instead, on the session side
    /// of publishing. A query that follows a recovering command therefore still
    /// observes the recovered state, and a failed recovery still surfaces
    /// through the snapshot's package-refresh recovery fields.
    pub(in crate::host) fn recover_package_refresh_before_query(&mut self) {
        let project_root = PathBuf::from(self.project_path());
        if project_root.as_os_str().is_empty() {
            return;
        }
        if let Err(error) = self.recover_package_refresh_route_state(&project_root) {
            self.record_package_refresh_recovery_error(error);
        }
    }

    fn get_engine_packages_route(&mut self) -> EditorHostResponse {
        let project_root = PathBuf::from(self.project_path());
        if project_root.as_os_str().is_empty() {
            return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
        }
        if let Err(error) = self.recover_package_refresh_route_state(&project_root) {
            self.record_package_refresh_recovery_error(error.clone());
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Failed to recover interrupted package refresh: {error}"),
            );
        }
        let manifest = match ProjectManifest::load(&project_root) {
            Ok(manifest) => manifest,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to load project manifest: {err}"),
                );
            }
        };
        let packages = match manifest.resolve_engine_packages() {
            Ok(packages) => packages,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to resolve engine packages: {err}"),
                );
            }
        };

        EditorHostResponse::success(Some(engine_packages_value(&packages)))
    }

    fn set_engine_packages_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let requested = match list_string_arg(request, "enabled") {
            Ok(requested) => requested,
            Err(response) => return response,
        };
        let resolved = match resolve_engine_packages(requested.iter().map(String::as_str)) {
            Ok(resolved) => resolved,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    err.to_string(),
                );
            }
        };
        let project_root = PathBuf::from(self.project_path());
        if project_root.as_os_str().is_empty() {
            return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
        }
        if let Err(error) = self.recover_package_refresh_route_state(&project_root) {
            self.record_package_refresh_recovery_error(error.clone());
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Failed to recover interrupted package refresh: {error}"),
            );
        }
        if let Err(err) = self.preflight_package_refresh() {
            return EditorHostResponse::error(EditorHostErrorKind::State, err);
        }
        if let Err(err) = ProjectManifest::load(&project_root) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Failed to load project manifest: {err}"),
            );
        }
        let transaction = match crate::project::PackageManifestRefresh::begin(
            &project_root,
            |original_manifest| {
                engine_packages_manifest_bytes(
                    &project_root,
                    original_manifest,
                    resolved.requested(),
                )
            },
        ) {
            Ok(transaction) => transaction,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to begin project package refresh: {err}"),
                );
            }
        };
        if let Err(err) = transaction.publish_candidate() {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!(
                    "Failed to apply project package refresh: {}",
                    self.rollback_package_manifest_only(transaction, err)
                ),
            );
        }
        let refresh = match self.prepare_package_refresh(&transaction) {
            Ok(refresh) => refresh,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!(
                        "Failed to apply project package refresh: {}",
                        self.rollback_package_manifest_only(transaction, err)
                    ),
                );
            }
        };
        if let Err(err) = transaction.require_import_base(refresh.base_generation_sha256()) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!(
                    "Failed to apply project package refresh: {}",
                    self.rollback_package_manifest_only(transaction, err)
                ),
            );
        }
        let expected_generation_sha256 = match refresh.expected_generation_sha256() {
            Ok(generation_sha256) => generation_sha256,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!(
                        "Failed to apply project package refresh: {}",
                        self.rollback_package_manifest_only(transaction, err)
                    ),
                );
            }
        };
        if let Err(err) = transaction.record_candidate_head(expected_generation_sha256.as_ref()) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!(
                    "Failed to apply project package refresh: {}",
                    self.rollback_package_manifest_only(transaction, err)
                ),
            );
        }
        let mut committed = match self.persist_package_refresh(refresh) {
            Ok(committed) => committed,
            Err(failure) => {
                let (err, import_lease) = failure.into_message_and_lease();
                let rollback = match transaction.rollback_with_import_lease(err, import_lease) {
                    Ok(message) => message,
                    Err(pending) => {
                        let message = pending.message();
                        self.retain_pending_package_refresh_recovery(pending);
                        message
                    }
                };
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to apply project package refresh: {}", rollback),
                );
            }
        };
        #[cfg(test)]
        let mark_result = if self.take_package_refresh_commit_marker_fault() {
            transaction.mark_committed_with_fault(committed.generation_sha256())
        } else if self.take_package_refresh_commit_marker_sync_fault() {
            transaction.mark_committed_with_sync_fault(committed.generation_sha256())
        } else {
            transaction.mark_committed(committed.generation_sha256())
        };
        #[cfg(not(test))]
        let mark_result = transaction.mark_committed(committed.generation_sha256());
        let commit_warning = match mark_result {
            Ok(warning) => warning,
            Err(err) => {
                let import_lease = committed.take_import_lease();
                let rollback = match transaction.rollback_with_import_lease(err, import_lease) {
                    Ok(message) => message,
                    Err(pending) => {
                        let message = pending.message();
                        self.retain_pending_package_refresh_recovery(pending);
                        message
                    }
                };
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to apply project package refresh: {}", rollback),
                );
            }
        };
        let import_lease = committed.take_import_lease();
        #[cfg(test)]
        let retirement_result = if self.take_package_refresh_retirement_fault() {
            transaction.finish_with_import_lease_before_retirement_fault(import_lease)
        } else {
            transaction.finish_with_import_lease(import_lease)
        };
        #[cfg(not(test))]
        let retirement_result = transaction.finish_with_import_lease(import_lease);
        let cleanup_warning = match retirement_result {
            Ok(import_lease) => {
                self.install_package_refresh(committed);
                drop(import_lease);
                commit_warning
            }
            Err(pending) => {
                let retirement = pending.message();
                self.retain_pending_package_refresh_recovery(pending);
                self.install_package_refresh(committed);
                if let Some(commit) = commit_warning {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::State,
                        format!(
                            "Project package refresh is visible but not durably qualified: \
                             {commit}; {retirement}"
                        ),
                    );
                }
                Some(retirement)
            }
        };
        let mut response = [
            (
                "requested",
                EditorHostValue::List(
                    resolved
                        .requested()
                        .iter()
                        .cloned()
                        .map(EditorHostValue::String)
                        .collect(),
                ),
            ),
            (
                "enabled",
                EditorHostValue::List(
                    resolved
                        .enabled()
                        .iter()
                        .cloned()
                        .map(EditorHostValue::String)
                        .collect(),
                ),
            ),
        ]
        .into_iter()
        .collect::<Vec<_>>();
        if let Some(warning) = cleanup_warning {
            response.push(("cleanupWarning", warning.into()));
        }
        EditorHostResponse::success(Some(object(response)))
    }
}

/// Build the `Acacia.EnginePackages.GetPackages` payload from resolved packages.
///
/// The snapshot path and the session path share this so the two answers cannot
/// drift; it reads nothing but its argument and the static package catalog.
pub(in crate::host) fn engine_packages_value(
    packages: &acacia_engine_packages::ResolvedEnginePackages,
) -> EditorHostValue {
    let requested = packages
        .requested()
        .iter()
        .cloned()
        .map(EditorHostValue::String)
        .collect::<Vec<_>>();
    let enabled = packages
        .enabled()
        .iter()
        .cloned()
        .map(EditorHostValue::String)
        .collect::<Vec<_>>();
    let package_values = catalog()
        .iter()
        .filter(|package| package.domain != EnginePackageDomain::Editor)
        .map(|package| {
            object([
                ("id", package.id.to_string().into()),
                ("displayName", package.display_name.to_string().into()),
                ("description", package.description.to_string().into()),
                (
                    "required",
                    (package.kind == EnginePackageKind::Required).into(),
                ),
                (
                    "requested",
                    packages
                        .requested()
                        .iter()
                        .any(|id| id == package.id)
                        .into(),
                ),
                ("enabled", packages.contains(package.id).into()),
                (
                    "requires",
                    EditorHostValue::List(
                        package
                            .requires
                            .iter()
                            .map(|id| (*id).to_string().into())
                            .collect(),
                    ),
                ),
            ])
        })
        .collect::<Vec<_>>();

    object([
        ("requested", EditorHostValue::List(requested)),
        ("enabled", EditorHostValue::List(enabled)),
        ("packages", EditorHostValue::List(package_values)),
    ])
}
