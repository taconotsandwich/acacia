use std::collections::BTreeSet;
use std::path::Path;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportTarget, ImporterActionIdentity, ImporterImplementation,
    ImporterSettings, hash_bytes,
};
use acacia_core::AssetId;
use acacia_import::{ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase};

use super::*;
use crate::project::EditorProjectError;
use crate::state::{AssetEntry, EditorDiagnosticCode, EditorState, console_entries_with_diagnostics};

fn test_asset(asset_id: AssetId, path: &str) -> AssetEntry {
    AssetEntry::new(asset_id.to_string(), path, "TestAsset", path)
}

fn session_with_assets(project_root: &Path, assets: Vec<AssetEntry>) -> EditorSession {
    let mut state = EditorState::default();
    state.set_project("Import diagnostics", project_root.to_string_lossy(), "Ready");
    state.set_assets(assets);
    state.clear_console();
    EditorSession::from_state(state)
}

fn target() -> ImportTarget {
    ImportTarget::editor()
}

fn source_failure(
    source_path: impl Into<String>,
    source_key: Option<AssetKey>,
    asset_id: Option<AssetId>,
    message: &str,
) -> ImportFailure {
    ImportFailure::new(
        ImportFailurePhase::Preparation,
        ImportFailureKind::InvalidInput,
        target(),
        ImportFailureContext::Source {
            source_path: source_path.into(),
            source_key,
            asset_id,
            importer_id: None,
        },
        message,
    )
    .unwrap()
}

fn action_failure(
    asset_id: AssetId,
    source_key: AssetKey,
    source_path: impl Into<String>,
    message: &str,
) -> ImportFailure {
    let target = target();
    let primary = ImportPrimaryInput::new(asset_id, source_key, hash_bytes(b"primary-input")).unwrap();
    let importer = ImporterActionIdentity::new(
        "test.importer",
        "1",
        "test",
        "test-package",
        "test-engine",
        ImporterImplementation::BuiltIn,
    )
    .unwrap();
    let action = ImportActionIdentity::new(
        primary,
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        importer,
    )
    .unwrap();
    ImportFailure::new(
        ImportFailurePhase::Execution,
        ImportFailureKind::ImporterRejected,
        target,
        ImportFailureContext::Action {
            source_path: source_path.into(),
            action: Box::new(action),
        },
        message,
    )
    .unwrap()
}

#[test]
fn structured_import_failures_resolve_assets_by_identity_then_canonical_path() {
    let project = tempfile::tempdir().unwrap();
    let identity_id = AssetId::new();
    let key_id = AssetId::new();
    let path_id = AssetId::new();
    let action_id = AssetId::new();
    let identity_path = "assets/identity.test";
    let key_path = "assets/key.test";
    let path_path = "assets/path.test";
    let action_path = "assets/action.test";
    let mut session = session_with_assets(
        project.path(),
        vec![
            test_asset(identity_id, identity_path),
            test_asset(key_id, key_path),
            test_asset(path_id, path_path),
            test_asset(action_id, action_path),
        ],
    );

    assert!(session.report_import_failure(&source_failure(
        project.path().join(path_path).to_string_lossy(),
        Some(AssetKey::project(key_path).unwrap()),
        Some(identity_id),
        "identity wins",
    )));
    assert!(session.report_import_failure(&source_failure(
        "not-the-key-path.test",
        Some(AssetKey::project(key_path).unwrap()),
        Some(AssetId::new()),
        "source key fallback",
    )));
    assert!(session.report_import_failure(&source_failure(
        project.path().join(path_path).to_string_lossy(),
        None,
        None,
        "absolute path fallback",
    )));
    assert!(session.report_import_failure(&action_failure(
        action_id,
        AssetKey::project(action_path).unwrap(),
        project.path().join(path_path).to_string_lossy(),
        "action identity wins",
    )));

    let snapshot = session.snapshot();
    assert!(snapshot.console_entries.is_empty());
    assert_eq!(snapshot.diagnostics.len(), 4);
    assert!(
        snapshot
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code == EditorDiagnosticCode::AssetImportFailed)
    );
    assert_eq!(
        snapshot
            .diagnostics
            .iter()
            .filter_map(|diagnostic| diagnostic.asset_id())
            .collect::<BTreeSet<_>>(),
        [
            identity_id.to_string(),
            key_id.to_string(),
            path_id.to_string(),
            action_id.to_string(),
        ]
        .iter()
        .map(String::as_str)
        .collect()
    );

    assert!(session.report_import_failure(&source_failure(
        identity_path,
        None,
        Some(identity_id),
        "replacement failure",
    )));
    let snapshot = session.snapshot();
    assert_eq!(snapshot.diagnostics.len(), 4);
    let identity_diagnostic = snapshot
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.asset_id() == Some(identity_id.to_string().as_str()))
        .unwrap();
    assert!(identity_diagnostic.message.contains("replacement failure"));
    assert!(!identity_diagnostic.message.contains("identity wins"));
}

#[test]
fn unscoped_import_failures_append_one_console_entry_without_asset_diagnostics() {
    let project = tempfile::tempdir().unwrap();
    let known_id = AssetId::new();
    let failures = [
        ImportFailure::new(
            ImportFailurePhase::Preparation,
            ImportFailureKind::IO,
            target(),
            ImportFailureContext::Project {
                project_root: project.path().to_string_lossy().into_owned(),
            },
            "project failure",
        )
        .unwrap(),
        ImportFailure::new(
            ImportFailurePhase::Analysis,
            ImportFailureKind::ImporterUnavailable,
            target(),
            ImportFailureContext::Importer {
                importer_id: "test.importer".to_string(),
            },
            "importer failure",
        )
        .unwrap(),
        source_failure(
            project.path().join("assets/unknown.test").to_string_lossy(),
            None,
            None,
            "unknown source failure",
        ),
    ];

    for failure in failures {
        let mut session = session_with_assets(project.path(), vec![test_asset(known_id, "assets/known.test")]);

        assert!(!session.report_import_failure(&failure));
        let snapshot = session.snapshot();
        assert!(snapshot.diagnostics.is_empty());
        assert_eq!(snapshot.console_entries.len(), 1);
        assert_eq!(console_entries_with_diagnostics(&snapshot).len(), 1);
        assert!(snapshot.console_entries[0].message.contains(failure.message()));
    }
}

#[test]
fn mapped_project_import_error_derives_one_diagnostic_without_console_duplication() {
    let project = tempfile::tempdir().unwrap();
    let asset_id = AssetId::new();
    let asset_path = "assets/mapped.test";
    let mut session = session_with_assets(project.path(), vec![test_asset(asset_id, asset_path)]);
    let failure = source_failure(asset_path, None, Some(asset_id), "mapped import failure");

    let result = session.report_project_error("Asset import failed", "assets", EditorProjectError::Import(failure));

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(
        result.refresh_hints,
        vec![EditorRefreshHint::Inspector, EditorRefreshHint::Console]
    );
    let snapshot = session.snapshot();
    assert!(snapshot.console_entries.is_empty());
    assert_eq!(snapshot.diagnostics.len(), 1);
    assert_eq!(snapshot.diagnostics[0].asset_id(), Some(asset_id.to_string().as_str()));
    assert_eq!(console_entries_with_diagnostics(&snapshot).len(), 1);
}

#[test]
fn asset_import_diagnostics_replace_prune_and_reset_with_asset_lifecycle() {
    let project = tempfile::tempdir().unwrap();
    let first_id = AssetId::new();
    let second_id = AssetId::new();
    let first = test_asset(first_id, "assets/first.test");
    let second = test_asset(second_id, "assets/second.test");
    let mut state = EditorState::default();
    state.set_project("Import diagnostics", project.path().to_string_lossy(), "Ready");
    state.set_assets(vec![first.clone(), second.clone()]);
    state.set_asset_import_diagnostic(
        &first,
        &source_failure(&first.path, None, Some(first_id), "first failure"),
    );
    state.set_asset_import_diagnostic(
        &first,
        &source_failure(&first.path, None, Some(first_id), "replacement failure"),
    );
    state.set_asset_import_diagnostic(
        &second,
        &source_failure(&second.path, None, Some(second_id), "second failure"),
    );

    let before_prune = state.snapshot();
    assert_eq!(before_prune.diagnostics.len(), 2);
    assert!(
        before_prune
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.asset_id() == Some(first.id.as_str()))
            .unwrap()
            .message
            .contains("replacement failure")
    );

    state.set_refreshed_assets(vec![second.clone()], false);
    let after_prune = state.snapshot();
    assert_eq!(after_prune.diagnostics.len(), 1);
    assert_eq!(after_prune.diagnostics[0].asset_id(), Some(second.id.as_str()));

    state.set_project("Replacement project", "/replacement/project", "Ready");
    assert!(state.snapshot().diagnostics.is_empty());
}

#[test]
fn compiled_asset_diagnostic_attaches_once_replaces_on_change_and_clears_on_delete() {
    let project = tempfile::tempdir().unwrap();
    let shader_id = AssetId::new();
    let other_id = AssetId::new();
    let mut session = session_with_assets(
        project.path(),
        vec![
            test_asset(shader_id, "assets/shaders/surface.wgsl"),
            test_asset(other_id, "assets/models/cube.obj"),
        ],
    );

    let first = acacia_import::CompiledAssetDiagnostic {
        asset_id: shader_id,
        source_path: "assets/shaders/surface.wgsl".to_string(),
        message: "shader 'assets/shaders/surface.wgsl':\n:3:1: syntax error \
                  [assets/shaders/surface.wgsl:3]"
            .to_string(),
        input_sha256: acacia_asset::hash_bytes(b"first-broken"),
    };
    assert!(session.set_asset_import_diagnostic(&first));
    // Re-attaching the identical diagnostic produces zero duplicates.
    assert!(session.set_asset_import_diagnostic(&first));

    let snapshot = session.snapshot();
    assert!(snapshot.console_entries.is_empty());
    assert_eq!(snapshot.diagnostics.len(), 1);
    assert_eq!(console_entries_with_diagnostics(&snapshot).len(), 1);
    assert_eq!(snapshot.diagnostics[0].asset_id(), Some(shader_id.to_string().as_str()));
    assert!(snapshot.diagnostics[0].message.contains("syntax error"));

    // Updating the error message replaces the existing diagnostic in place.
    let second = acacia_import::CompiledAssetDiagnostic {
        asset_id: shader_id,
        source_path: "assets/shaders/surface.wgsl".to_string(),
        message: "unknown identifier 'foo'".to_string(),
        input_sha256: acacia_asset::hash_bytes(b"second-broken"),
    };
    assert!(session.set_asset_import_diagnostic(&second));
    let updated = session.snapshot();
    assert_eq!(updated.diagnostics.len(), 1);
    assert_eq!(console_entries_with_diagnostics(&updated).len(), 1);
    assert!(updated.diagnostics[0].message.contains("assets/shaders/surface.wgsl"));
    assert!(updated.diagnostics[0].message.contains("unknown identifier 'foo'"));

    // An unscoped diagnostic falls back to one Console entry instead of dropping silently.
    let unknown_id = AssetId::new();
    let unscoped = acacia_import::CompiledAssetDiagnostic {
        asset_id: unknown_id,
        source_path: "assets/shaders/unlisted.wgsl".to_string(),
        message: "unlisted failure".to_string(),
        input_sha256: acacia_asset::hash_bytes(b"unlisted"),
    };
    assert!(!session.set_asset_import_diagnostic(&unscoped));
    let after_unscoped = session.snapshot();
    assert_eq!(after_unscoped.console_entries.len(), 1);
    assert!(after_unscoped.console_entries[0].message.contains("unlisted failure"));

    // Deleting the asset prunes its diagnostic from both Inspector and Console.
    let mut state = EditorState::default();
    state.set_project("Compiled diagnostics", project.path().to_string_lossy(), "Ready");
    let shader = test_asset(shader_id, "assets/shaders/surface.wgsl");
    let other = test_asset(other_id, "assets/models/cube.obj");
    state.set_assets(vec![shader.clone(), other.clone()]);
    assert!(state.set_compiled_asset_diagnostic(&shader, &second));
    assert_eq!(state.snapshot().diagnostics.len(), 1);
    state.set_refreshed_assets(vec![other], false);
    assert!(state.snapshot().diagnostics.is_empty());
}
