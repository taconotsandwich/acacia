use super::*;

use acacia_paths::install::{Bundle, Tool, INSTALL_IDENTITY_FILE};

#[test]
fn an_installed_editor_reads_the_manifest_its_bundle_ships() {
    let temp = tempfile::tempdir().unwrap();
    for bundle in [
        Bundle::macos(temp.path().join("acacia.app/Contents")),
        Bundle::prefix(temp.path().join("acacia-ubuntu")),
    ] {
        std::fs::create_dir_all(bundle.resources_dir()).unwrap();
        std::fs::write(bundle.resources_dir().join(INSTALL_IDENTITY_FILE), b"{}").unwrap();

        assert_eq!(
            startup_editor_package_manifest_path(&bundle.tool(Tool::Editor)),
            Some(bundle.resources_dir().join(EDITOR_BUILD_MANIFEST_FILE))
        );
    }
}

#[test]
fn a_cargo_built_editor_has_no_package_manifest() {
    let temp = tempfile::tempdir().unwrap();

    assert_eq!(
        startup_editor_package_manifest_path(&temp.path().join("target/debug/acacia-editor-app")),
        None
    );
}
