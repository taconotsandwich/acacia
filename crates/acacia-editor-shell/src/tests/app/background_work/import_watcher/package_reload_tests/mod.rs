use super::*;

use super::test_support::fixture_project_import_service;

#[test]
fn failed_package_manifest_reload_is_observed_once_and_recovers() {
    let project = tempfile::tempdir().expect("create project temp dir");
    let project_dir = project.path();
    std::fs::create_dir(project_dir.join("assets")).expect("create assets directory");
    let manifest_path = project_dir.join("acacia.toml");
    let initial = b"[project]\nname = \"watcher-reload\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = []\n";
    std::fs::write(&manifest_path, initial).expect("write initial manifest");
    let service = fixture_project_import_service(project_dir);
    let mut observed = initial.to_vec();

    let invalid = b"[project\nname = \"broken\"\n".to_vec();
    std::fs::write(&manifest_path, &invalid).expect("write invalid manifest");
    importable_extensions_if_packages_changed(&service, project_dir, &mut observed)
        .expect_err("invalid changed manifest must fail reload");
    assert_eq!(observed, invalid);

    assert!(
        importable_extensions_if_packages_changed(&service, project_dir, &mut observed)
            .expect("already-observed invalid bytes must not retry reload")
            .is_none()
    );

    let corrected = b"[project]\nname = \"watcher-recovered\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = []\n";
    std::fs::write(&manifest_path, corrected).expect("write corrected manifest");
    let extensions =
        importable_extensions_if_packages_changed(&service, project_dir, &mut observed)
            .expect("corrected manifest must recover importer catalog")
            .expect("corrected bytes must be observed as a change");
    assert!(extensions.contains("txt"));
    assert_eq!(observed, corrected);
}
