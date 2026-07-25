use std::path::Path;

use acacia_asset::{AssetKey, AssetRegistryError, ImportActionIdentity, ImportTarget};
use acacia_core::AssetId;
use acacia_import_protocol::{
    ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase,
};

use crate::registry::ActionMaterializationFailure;

pub(crate) fn project_failure(
    project_root: &Path,
    target: &ImportTarget,
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    error: impl std::fmt::Display,
) -> ImportFailure {
    ImportFailure::new(
        phase,
        kind,
        target.clone(),
        ImportFailureContext::Project {
            project_root: display_path(project_root),
        },
        error.to_string(),
    )
    .expect("project import failures have valid structured context")
}

pub(super) fn source_failure(
    source_path: &Path,
    target: &ImportTarget,
    source_key: Option<&AssetKey>,
    asset_id: Option<AssetId>,
    importer_id: Option<&str>,
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    error: AssetRegistryError,
) -> ImportFailure {
    ImportFailure::new(
        phase,
        kind,
        target.clone(),
        ImportFailureContext::Source {
            source_path: display_path(source_path),
            source_key: source_key.cloned(),
            asset_id,
            importer_id: importer_id.map(ToOwned::to_owned),
        },
        error.to_string(),
    )
    .expect("source import failures have valid structured context")
}

pub(crate) fn action_failure(
    source_path: &Path,
    target: &ImportTarget,
    action: &ImportActionIdentity,
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    error: AssetRegistryError,
) -> ImportFailure {
    ImportFailure::new(
        phase,
        kind,
        target.clone(),
        ImportFailureContext::Action {
            source_path: display_path(source_path),
            action: action.clone(),
        },
        error.to_string(),
    )
    .expect("action import failures have valid structured context")
}

pub(crate) fn source_materialization_failure(
    source_path: &Path,
    target: &ImportTarget,
    source_key: &AssetKey,
    asset_id: AssetId,
    importer_id: &str,
    failure: ActionMaterializationFailure,
) -> ImportFailure {
    let (kind, error) = materialization_parts(failure);
    source_failure(
        source_path,
        target,
        Some(source_key),
        Some(asset_id),
        Some(importer_id),
        ImportFailurePhase::Analysis,
        kind,
        error,
    )
}

fn materialization_parts(
    failure: ActionMaterializationFailure,
) -> (ImportFailureKind, AssetRegistryError) {
    match failure {
        ActionMaterializationFailure::ImporterUnavailable(error) => {
            (ImportFailureKind::ImporterUnavailable, error)
        }
        ActionMaterializationFailure::ImporterRejected(error) => {
            (ImportFailureKind::ImporterRejected, error)
        }
        ActionMaterializationFailure::InvalidAction(error) => {
            (ImportFailureKind::InvalidAction, error)
        }
    }
}

fn display_path(path: &Path) -> String {
    let display = path.to_string_lossy();
    if display.is_empty() {
        return ".".to_string();
    }
    display
        .chars()
        .map(|character| {
            if character.is_control() {
                '\u{fffd}'
            } else {
                character
            }
        })
        .collect()
}
