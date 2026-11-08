use super::*;

#[test]
fn accepts_editor_dir_with_exact_managed_engine_identity() {
    let temp = tempfile::tempdir().expect("create editor dotnet fixture");
    write_editor_app_files(temp.path());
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
    write_editor_app_files(temp.path());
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
    write_editor_app_files(temp.path());
    std::fs::write(
        temp.path().join("Acacia.Engine.dll"),
        b"MZ PE BSJB Acacia.Engine ReloadBridge",
    )
    .expect("write marker-only engine fixture");

    assert!(!is_editor_dotnet_dir(temp.path()));
}

fn write_editor_app_files(path: &Path) {
    std::fs::write(path.join("Acacia.Editor.dll"), b"editor")
        .expect("write editor assembly marker");
    std::fs::write(path.join("Acacia.Editor.runtimeconfig.json"), b"{}")
        .expect("write editor runtime config");
}

#[test]
fn a_configured_editor_build_wins_over_discovery() {
    let temp = tempfile::tempdir().expect("create configured editor fixture");
    write_editor_app_files(temp.path());
    std::fs::write(
        temp.path().join("Acacia.Engine.dll"),
        managed_engine_test_fixture::editor_managed_engine_fixture(),
    )
    .expect("write editor engine fixture");

    assert_eq!(
        editor_dotnet_dir(Some(temp.path())),
        Some(temp.path().to_path_buf())
    );
}

#[test]
fn a_configured_directory_without_an_editor_build_is_passed_over() {
    let temp = tempfile::tempdir().expect("create empty configured directory");

    assert_ne!(
        editor_dotnet_dir(Some(temp.path())),
        Some(temp.path().to_path_buf())
    );
}

#[test]
fn env_overrides_read_the_editor_build_through_the_given_lookup() {
    let overrides = EnvOverrides::read(|name| {
        (name == EnvOverrides::EDITOR_DOTNET_DIR).then(|| "/editor/dotnet".into())
    });

    assert_eq!(
        overrides.editor_dotnet_dir,
        Some(PathBuf::from("/editor/dotnet"))
    );
    assert_eq!(EnvOverrides::read(|_| None), EnvOverrides::default());
}
