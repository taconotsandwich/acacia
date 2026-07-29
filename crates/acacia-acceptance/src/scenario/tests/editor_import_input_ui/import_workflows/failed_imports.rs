use std::fs;

use acacia_import::{ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase};
use acacia_import_cli::{cmd_import_model_with_service, ImportCliError};

use super::support::{worker_service, write_text_fixture, PublicationProjection, TestDirectory};

#[test]
fn unsupported_extension_returns_typed_host_failure_without_publication() {
    let project = TestDirectory::project("unsupported-model", &["acacia-import-gltf"]);
    let source = project.assets().join("reviewed.unsupported");
    fs::write(&source, b"not owned by an importer").expect("write unsupported source");
    let service = worker_service(project.path());
    let before = PublicationProjection::capture(project.path());

    let failure = service
        .import_file(&source)
        .expect_err("unsupported extension must fail");
    service.finish();

    assert_source_failure(
        &failure,
        ImportFailurePhase::Preparation,
        ImportFailureKind::InvalidInput,
        None,
        None,
        false,
    );
    assert_eq!(
        PublicationProjection::capture(project.path()),
        before,
        "unsupported input must publish no registry, manifest, object, staging, or imported file"
    );
}

#[test]
fn malformed_gltf_returns_typed_worker_failure_without_publication() {
    assert_rejected_gltf(
        "malformed-model",
        "malformed.gltf",
        "project://assets/malformed.gltf",
    );
}

#[test]
fn missing_gltf_dependency_returns_typed_worker_failure_without_publication() {
    assert_rejected_gltf(
        "missing-dependency",
        "missing-dependency.gltf",
        "project://assets/missing-dependency.gltf",
    );
}

#[test]
fn unsupported_external_model_typed_cause_remains_disputed_at_the_command_boundary() {
    assert_generic_command_failure(
        "unsupported-command",
        "reviewed.unsupported",
        None,
        GenericCommandError::Other,
        ".unsupported",
    );
}

#[test]
fn malformed_external_model_typed_cause_remains_disputed_at_the_command_boundary() {
    assert_generic_command_failure(
        "malformed-command",
        "malformed.gltf",
        Some("malformed.gltf"),
        GenericCommandError::AssetRegistry,
        "glTF parse error",
    );
}

#[test]
fn missing_external_dependency_typed_cause_remains_disputed_at_the_command_boundary() {
    assert_generic_command_failure(
        "missing-command",
        "missing-dependency.gltf",
        Some("missing-dependency.gltf"),
        GenericCommandError::AssetRegistry,
        "missing-reviewed-buffer.bin",
    );
}

fn assert_rejected_gltf(label: &str, fixture: &str, expected_key: &str) {
    let project = TestDirectory::project(label, &["acacia-import-gltf"]);
    let source = project.assets().join(fixture);
    write_text_fixture(&source, fixture);
    let service = worker_service(project.path());
    let before = PublicationProjection::capture(project.path());

    let failure = service
        .import_file(&source)
        .expect_err("reviewed invalid glTF must fail");
    service.finish();
    assert_source_failure(
        &failure,
        ImportFailurePhase::Analysis,
        ImportFailureKind::ImporterRejected,
        Some(expected_key),
        Some("gltf"),
        true,
    );
    assert_eq!(
        PublicationProjection::capture(project.path()),
        before,
        "rejected glTF must publish no registry, manifest, object, staging, or imported file"
    );
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GenericCommandError {
    AssetRegistry,
    Other,
}

fn assert_generic_command_failure(
    label: &str,
    file_name: &str,
    fixture: Option<&str>,
    expected: GenericCommandError,
    message_fragment: &str,
) {
    let project = TestDirectory::project(label, &["acacia-import-gltf"]);
    let external = TestDirectory::empty(label);
    let source = external.path().join(file_name);
    match fixture {
        Some(fixture) => write_text_fixture(&source, fixture),
        None => fs::write(&source, b"unsupported model").expect("write unsupported model"),
    }
    let service = worker_service(project.path());
    let before = PublicationProjection::capture(project.path());

    let error = cmd_import_model_with_service(project.path(), &source, &service)
        .expect_err("reviewed external command input must fail");
    service.finish();
    let actual = match &error {
        ImportCliError::AssetRegistry(_) => GenericCommandError::AssetRegistry,
        ImportCliError::Other(_) => GenericCommandError::Other,
        other => panic!("unexpected command error variant: {other:?}"),
    };
    assert_eq!(
        actual, expected,
        "the command boundary exposes only a generic outer category, not the reviewed cause"
    );
    assert!(
        error.to_string().contains(message_fragment),
        "generic command error must retain diagnostic context `{message_fragment}`: {error}"
    );
    assert_eq!(
        PublicationProjection::capture(project.path()),
        before,
        "generic command rejection must still publish nothing"
    );
}

fn assert_source_failure(
    failure: &ImportFailure,
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    source_key: Option<&str>,
    importer_id: Option<&str>,
    has_asset_id: bool,
) {
    assert_eq!(failure.phase(), phase);
    assert_eq!(failure.kind(), kind);
    let ImportFailureContext::Source {
        source_key: actual_key,
        asset_id,
        importer_id: actual_importer,
        ..
    } = failure.context()
    else {
        panic!(
            "expected a source-scoped failure, got {:?}",
            failure.context()
        );
    };
    assert_eq!(
        actual_key.as_ref().map(ToString::to_string).as_deref(),
        source_key
    );
    assert_eq!(asset_id.is_some(), has_asset_id);
    assert_eq!(actual_importer.as_deref(), importer_id);
}
