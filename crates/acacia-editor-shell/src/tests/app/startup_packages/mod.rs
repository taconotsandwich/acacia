use super::*;

#[test]
fn helper_app_manifest_candidates_start_at_outer_resources() {
    let executable = Path::new(
        "/Applications/Acacia.app/Contents/Library/Helpers/Renamed Editor.app/Contents/MacOS/acacia-editor-shell",
    );

    assert_eq!(
        startup_editor_package_manifest_candidates(executable).first(),
        Some(&PathBuf::from(
            "/Applications/Acacia.app/Contents/Resources/editor-package-build.json"
        ))
    );
}
