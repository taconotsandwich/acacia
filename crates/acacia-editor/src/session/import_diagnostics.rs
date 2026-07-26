use std::path::Path;

use acacia_asset::AssetKey;
use acacia_import::{ImportFailure, ImportFailureContext};

use super::EditorSession;
use crate::state::{AssetEntry, ConsoleEntry};

impl EditorSession {
    pub fn report_import_failure(&mut self, failure: &ImportFailure) -> bool {
        if self.record_import_failure_diagnostic(failure) {
            return true;
        }
        self.workspace
            .state
            .push_console_entry(ConsoleEntry::warn(failure.to_string(), "assets"));
        false
    }

    pub(super) fn record_import_failure_diagnostic(&mut self, failure: &ImportFailure) -> bool {
        let asset = import_failure_asset(
            self.workspace.state.assets(),
            self.workspace.state.project_path(),
            failure,
        )
        .cloned();
        let Some(asset) = asset else {
            return false;
        };
        self.workspace
            .state
            .set_asset_import_diagnostic(&asset, failure);
        true
    }

    pub fn clear_import_diagnostics_for_sources(&mut self, source_paths: &[String]) -> bool {
        self.workspace
            .state
            .clear_asset_import_diagnostics_for_paths(source_paths)
    }
}

fn import_failure_asset<'a>(
    assets: &'a [AssetEntry],
    project_root: &str,
    failure: &ImportFailure,
) -> Option<&'a AssetEntry> {
    match failure.context() {
        ImportFailureContext::Source {
            source_path,
            source_key,
            asset_id,
            ..
        } => find_asset(
            assets,
            asset_id.map(|asset_id| asset_id.to_string()).as_deref(),
            source_key.as_ref(),
            project_relative_path(project_root, source_path).as_deref(),
        ),
        ImportFailureContext::Action {
            source_path,
            action,
        } => find_asset(
            assets,
            Some(action.primary().asset_id().to_string()).as_deref(),
            Some(action.primary().source_key()),
            project_relative_path(project_root, source_path).as_deref(),
        ),
        ImportFailureContext::Project { .. } | ImportFailureContext::Importer { .. } => None,
    }
}

fn find_asset<'a>(
    assets: &'a [AssetEntry],
    asset_id: Option<&str>,
    source_key: Option<&AssetKey>,
    source_path: Option<&str>,
) -> Option<&'a AssetEntry> {
    asset_id
        .and_then(|asset_id| assets.iter().find(|asset| asset.id == asset_id))
        .or_else(|| {
            source_key
                .filter(|key| key.scheme() == "project")
                .and_then(|key| {
                    assets
                        .iter()
                        .find(|asset| asset.path == key.path_without_scheme())
                })
        })
        .or_else(|| {
            source_path
                .and_then(|source_path| assets.iter().find(|asset| asset.path == source_path))
        })
}

fn project_relative_path(project_root: &str, source_path: &str) -> Option<String> {
    let source = Path::new(source_path);
    let relative = if source.is_absolute() {
        source.strip_prefix(project_root).ok()?
    } else {
        source
    };
    let relative = relative.to_string_lossy().replace('\\', "/");
    (!relative.is_empty()).then_some(relative)
}
