use super::*;
use acacia_import_protocol::ImportFailureContext;

#[test]
fn project_registry_reports_preparation_failure_for_invalid_engine_identity() {
    let project = tempfile::tempdir().expect("project tempdir");
    std::fs::write(
        project.path().join("acacia.toml"),
        r#"
[project]
name = "invalid-engine"

[engine]
version = " invalid "

[engine.packages]
enabled = []
"#,
    )
    .expect("write project manifest");
    let target = ImportTarget::default();

    let failure = match project_importer_registry(project.path(), HostPluginRole::Client, &target) {
        Ok(_) => panic!("invalid engine identity must reject registry preparation"),
        Err(failure) => failure,
    };

    assert_eq!(failure.phase(), ImportFailurePhase::Preparation);
    assert_eq!(failure.kind(), ImportFailureKind::ImporterUnavailable);
    assert_eq!(failure.target(), &target);
    assert_eq!(
        failure.context(),
        &ImportFailureContext::Project {
            project_root: project.path().to_string_lossy().into_owned(),
        }
    );
    assert!(failure.message().contains("engine identity"));
}

#[test]
fn project_registry_rejects_native_host_role_target_mismatch() {
    let project = tempfile::tempdir().expect("project tempdir");
    let target = ImportTarget::standard("linux", ImportRole::Server).unwrap();

    let failure = match project_importer_registry(project.path(), HostPluginRole::Client, &target) {
        Ok(_) => panic!("client native artifacts must not serve a server target"),
        Err(failure) => failure,
    };

    assert_eq!(failure.phase(), ImportFailurePhase::Preparation);
    assert_eq!(failure.kind(), ImportFailureKind::ImporterUnavailable);
    assert_eq!(failure.target(), &target);
    assert!(failure.message().contains("host role `client`"));
    assert!(failure.message().contains("target role `server`"));
}
