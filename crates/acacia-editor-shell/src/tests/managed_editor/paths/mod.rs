
use super::*;

#[test]
fn accepts_editor_dir_with_exact_managed_engine_identity() {
    let temp = tempfile::tempdir().expect("create editor dotnet fixture");
    write_editor_shell_files(temp.path());
    std::fs::write(
        temp.path().join("Acacia.Engine.dll"),
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .expect("write editor engine fixture");

    assert!(is_editor_dotnet_dir(temp.path()));
}

#[test]
fn rejects_editor_dir_with_plausible_non_editor_engine() {
    let temp = tempfile::tempdir().expect("create poisoned dotnet fixture");
    write_editor_shell_files(temp.path());
    std::fs::write(
        temp.path().join("Acacia.Engine.dll"),
        managed_engine_test_fixture::managed_pe_fixture(
            "Acacia.Engine",
            Some(("Acacia.Engine", "RuntimeBridge")),
        ),
    )
    .expect("write non-editor engine fixture");

    assert!(!is_editor_dotnet_dir(temp.path()));
}

#[test]
fn rejects_marker_text_disguised_as_managed_engine() {
    let temp = tempfile::tempdir().expect("create fake dotnet fixture");
    write_editor_shell_files(temp.path());
    std::fs::write(
        temp.path().join("Acacia.Engine.dll"),
        b"MZ PE BSJB Acacia.Engine ReloadBridge",
    )
    .expect("write marker-only engine fixture");

    assert!(!is_editor_dotnet_dir(temp.path()));
}

fn write_editor_shell_files(path: &Path) {
    std::fs::write(path.join("Acacia.Editor.dll"), b"editor")
        .expect("write editor assembly marker");
    std::fs::write(path.join("Acacia.Editor.runtimeconfig.json"), b"{}")
        .expect("write editor runtime config");
}
