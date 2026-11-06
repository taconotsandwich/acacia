use std::fs;

use acacia_import_cli::{ImportCliError, cmd_import_model_with_service};

use super::support::{PublicationProjection, TestDirectory, worker_service, write_text_fixture};

#[test]
fn unsupported_external_model_typed_cause_remains_generic_at_the_command_boundary() {
    assert_generic_command_failure(
        "unsupported-command",
        "reviewed.unsupported",
        None,
        GenericCommandError::Other,
        ".unsupported",
    );
}

#[test]
fn malformed_external_model_typed_cause_remains_generic_at_the_command_boundary() {
    assert_generic_command_failure(
        "malformed-command",
        "malformed.gltf",
        Some("malformed.gltf"),
        GenericCommandError::AssetRegistry,
        "glTF parse error",
    );
}

#[test]
fn missing_external_dependency_typed_cause_remains_generic_at_the_command_boundary() {
    assert_generic_command_failure(
        "missing-command",
        "missing-dependency.gltf",
        Some("missing-dependency.gltf"),
        GenericCommandError::AssetRegistry,
        "missing-reviewed-buffer.bin",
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
    let before = PublicationProjection::capture(project.path()).unwrap();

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
        PublicationProjection::capture(project.path()).unwrap(),
        before,
        "generic command rejection must still publish nothing"
    );
}
