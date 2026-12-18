use super::*;
use acacia_asset::ImportRole;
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

    let failure = match project_importer_registry(
        project.path(),
        RuntimeRole::Client,
        &target,
        &ImportPreparationControl::default(),
        None,
    ) {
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
fn project_registry_starts_the_named_worker() {
    let project = tempfile::tempdir().expect("project tempdir");
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"named-worker\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = []\n",
    )
    .expect("write project manifest");
    let worker = project.path().join("missing-import-worker");
    let control = ImportPreparationControl {
        worker: Some(worker.clone()),
        ..ImportPreparationControl::default()
    };

    let failure = match project_importer_registry(
        project.path(),
        RuntimeRole::Client,
        &ImportTarget::default(),
        &control,
        None,
    ) {
        Ok(_) => panic!("a missing named worker must reject registry preparation"),
        Err(failure) => failure,
    };

    assert_eq!(failure.kind(), ImportFailureKind::ImporterUnavailable);
    assert!(
        failure.message().contains(&worker.display().to_string()),
        "{}",
        failure.message()
    );
}

#[test]
fn project_registry_rejects_native_host_role_target_mismatch() {
    let project = tempfile::tempdir().expect("project tempdir");
    let target = ImportTarget::standard("linux", ImportRole::Server).unwrap();

    let failure = match project_importer_registry(
        project.path(),
        RuntimeRole::Client,
        &target,
        &ImportPreparationControl::default(),
        None,
    ) {
        Ok(_) => panic!("client native artifacts must not serve a server target"),
        Err(failure) => failure,
    };

    assert_eq!(failure.phase(), ImportFailurePhase::Preparation);
    assert_eq!(failure.kind(), ImportFailureKind::ImporterUnavailable);
    assert_eq!(failure.target(), &target);
    assert!(failure.message().contains("host role `client`"));
    assert!(failure.message().contains("target role `server`"));
}

#[test]
fn project_preparation_retains_cancellation_before_loading_the_manifest() {
    use std::{
        sync::{Arc, atomic::AtomicBool},
        time::Instant,
    };
    let project = tempfile::tempdir().unwrap();
    for (canceled, deadline, expected) in [
        (true, None, acacia_process_supervisor::ProcessRunErrorKind::Canceled),
        (
            false,
            Some(Instant::now()),
            acacia_process_supervisor::ProcessRunErrorKind::Deadline,
        ),
    ] {
        let control = ImportPreparationControl {
            deadline,
            canceled: Arc::new(AtomicBool::new(canceled)),
            worker: None,
            cache_retry: None,
        };
        let failure = crate::ProjectImportService::open_with_registry_validation_mode(
            project.path(),
            RuntimeRole::Client,
            &ImportTarget::default(),
            crate::RegistryValidationMode::Strict,
            control,
        )
        .unwrap_err();
        assert_eq!(failure.phase(), ImportFailurePhase::Preparation);
        let process = failure.into_process().unwrap();
        assert_eq!(process.kind, expected);
        assert!(process.cleanup_complete);
        assert!(!project.path().join("caches").exists());
    }
}

#[test]
fn worker_initialization_names_the_script_crates_below_the_assets() {
    let project = tempfile::tempdir().expect("project tempdir");
    for directory in ["assets/scripts/rust", "assets/tools", "scripts"] {
        std::fs::create_dir_all(project.path().join(directory)).unwrap();
    }
    std::fs::write(
        project.path().join("acacia.toml"),
        r#"
[project]
name = "script-crates"

[engine]
version = "acacia-test-engine"

[engine.packages]
enabled = []

[native_plugins]
game = { path = ".", importers = false }
ui = { path = "./assets/scripts/rust/", importers = false }
tools = { path = "assets/tools", importers = false }
shared = { path = "scripts", importers = false }
missing = { path = "assets/missing", importers = false }
"#,
    )
    .expect("write project manifest");

    let initialization = project_worker_initialization(
        project.path(),
        RuntimeRole::Client,
        &ImportTarget::default(),
        &ImportPreparationControl::default(),
    )
    .unwrap();

    assert_eq!(
        initialization.script_crates(),
        [
            acacia_asset::AssetKey::project("assets/scripts/rust").unwrap(),
            acacia_asset::AssetKey::project("assets/tools").unwrap(),
        ]
    );
}

#[test]
fn server_host_plugins_require_server_import_target() {
    let server_target = ImportTarget::standard("linux", ImportRole::Server).unwrap();
    validate_host_role(RuntimeRole::Server, &server_target).expect("server host plugins match server targets");
    validate_host_role(RuntimeRole::Server, &ImportTarget::default())
        .expect_err("server host plugins must not run on editor targets");
}

#[test]
fn host_plugins_serve_the_import_targets_of_their_runtime() {
    for host_role in [RuntimeRole::Client, RuntimeRole::Server] {
        for import_role in [ImportRole::Editor, ImportRole::Client, ImportRole::Server] {
            let target = ImportTarget::standard("linux", import_role).unwrap();
            let result = validate_host_role(host_role, &target);
            if import_role.runtime_role() == host_role {
                result.unwrap();
            } else {
                assert_eq!(
                    result.unwrap_err().to_string(),
                    ProjectImporterCatalogError::PluginRoleTargetMismatch {
                        host_role: host_role.as_str(),
                        target_role: import_role.as_str(),
                    }
                    .to_string()
                );
            }
        }
    }
}
