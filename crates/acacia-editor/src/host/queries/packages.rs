//! The engine package query, answered from a published snapshot.
//!
//! The query itself never recovers an interrupted package refresh. The session
//! attempts that before it publishes, so by the time this runs the snapshot
//! already carries either the resolved package selection or the reason recovery
//! could not produce one.

use acacia_editor_protocol::routes::PackagesRoute;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse};

use crate::host::routes::packages::engine_packages_value;
use crate::state::EditorPanelSnapshot;

pub(in crate::host) fn answer(
    snapshot: &EditorPanelSnapshot,
    route: PackagesRoute,
) -> Option<EditorHostResponse> {
    match route {
        PackagesRoute::PackagesEnginePackagesGetPackages => Some(engine_packages(snapshot)),
        _ => None,
    }
}

fn engine_packages(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    if snapshot.project_path.is_empty() {
        return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
    }
    if snapshot.package_refresh_recovery_pending {
        return EditorHostResponse::error(
            EditorHostErrorKind::State,
            format!(
                "Failed to recover interrupted package refresh: {}",
                snapshot.package_refresh_recovery_message
            ),
        );
    }
    match &snapshot.engine_packages {
        Ok(packages) => EditorHostResponse::success(Some(engine_packages_value(packages))),
        Err(message) => EditorHostResponse::error(EditorHostErrorKind::State, message.clone()),
    }
}
