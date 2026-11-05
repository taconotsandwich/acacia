use super::*;

#[test]
fn managed_editor_bundle_does_not_copy_the_build_machine_hostfxr_marker() {
    let temp = tempfile::tempdir().unwrap();
    let editor_dir = temp.path().join("managed-editor");
    let bundle_dir = temp.path().join("bundle");
    std::fs::create_dir_all(&editor_dir).unwrap();
    for name in [
        "Acacia.Editor.dll",
        "Acacia.Editor.deps.json",
        "Acacia.Editor.runtimeconfig.json",
    ] {
        std::fs::write(editor_dir.join(name), name).unwrap();
    }
    std::fs::write(
        editor_dir.join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE),
        "/build-machine/private/libhostfxr\n",
    )
    .unwrap();

    copy_managed_editor_bundle(&editor_dir, &bundle_dir).unwrap();

    assert!(
        bundle_dir
            .join("Acacia.Editor.runtimeconfig.json")
            .is_file()
    );
    assert!(
        !bundle_dir
            .join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE)
            .exists()
    );
}
