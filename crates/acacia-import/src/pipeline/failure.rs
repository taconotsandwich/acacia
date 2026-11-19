use std::path::Path;

use acacia_asset::{AssetKey, AssetRegistryError, ImportActionIdentity, ImportTarget};
use acacia_core::AssetId;
use acacia_import_protocol::{
    ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase,
};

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

/// The source an import failure is about, as far as the pipeline has resolved
/// it: preparation only knows a path, while later phases can name the key, the
/// asset and the importer that was going to run.
pub(super) struct FailingSource<'a> {
    pub(super) path: &'a Path,
    pub(super) key: Option<&'a AssetKey>,
    pub(super) asset_id: Option<AssetId>,
    pub(super) importer_id: Option<&'a str>,
}

impl<'a> FailingSource<'a> {
    /// A source known only by its path.
    pub(super) fn at(path: &'a Path) -> Self {
        Self {
            path,
            key: None,
            asset_id: None,
            importer_id: None,
        }
    }
}

pub(super) fn source_failure(
    source: FailingSource<'_>,
    target: &ImportTarget,
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    error: AssetRegistryError,
) -> ImportFailure {
    let failure = ImportFailure::new(
        phase,
        kind,
        target.clone(),
        ImportFailureContext::Source {
            source_path: display_path(source.path),
            source_key: source.key.cloned(),
            asset_id: source.asset_id,
            importer_id: source.importer_id.map(ToOwned::to_owned),
        },
        error.to_string(),
    )
    .expect("source import failures have valid structured context");
    with_import_field(failure, &error)
}

pub(crate) fn action_failure(
    source_path: &Path,
    target: &ImportTarget,
    action: &ImportActionIdentity,
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    error: AssetRegistryError,
) -> ImportFailure {
    let failure = ImportFailure::new(
        phase,
        kind,
        target.clone(),
        ImportFailureContext::Action {
            source_path: display_path(source_path),
            action: Box::new(action.clone()),
        },
        error.to_string(),
    )
    .expect("action import failures have valid structured context");
    with_import_field(failure, &error)
}

/// `failure`, about the source field `error` names, when it names one.
pub(crate) fn with_import_field(
    failure: ImportFailure,
    error: &AssetRegistryError,
) -> ImportFailure {
    match error.import_field() {
        Some(field) => failure.with_field(field),
        None => failure,
    }
}

pub(super) fn inputs_changed_failure(
    source_path: &Path,
    action: &ImportActionIdentity,
    message: impl Into<String>,
) -> ImportFailure {
    action_failure(
        source_path,
        action.target(),
        action,
        ImportFailurePhase::Evaluation,
        ImportFailureKind::InputsChanged,
        AssetRegistryError::Import(message.into()),
    )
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
