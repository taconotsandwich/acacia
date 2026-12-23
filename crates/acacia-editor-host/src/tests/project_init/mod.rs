use super::*;

#[test]
fn recovery_session_has_authoring_metadata_without_an_open_project() {
    let (_, session) = empty_editor().unwrap();
    let snapshot = session.snapshot();
    assert!(snapshot.project_path.is_empty());
    assert!(snapshot.component_manifest_available);
    assert!(!snapshot.component_descriptors.is_empty());
}

#[test]
fn missing_project_returns_an_actionable_open_error() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing");
    let error = match open_project(&missing) {
        Ok(_) => panic!("missing project must fail to open"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("could not open editor project"));
    assert!(error.contains(missing.to_str().unwrap()));
}

#[test]
fn project_settings_categories_expose_provider_defaults_for_unset_keys() {
    let (_, session) = empty_editor().unwrap();
    let defaults = acacia_app::PlayerSettings::default();
    assert_eq!(defaults.present_mode, acacia_app::PresentMode::On);
    assert_eq!(
        session.project_setting("player/default_width").as_deref(),
        Some(defaults.default_width.to_string().as_str())
    );
    assert_eq!(session.project_setting("player/present_mode").as_deref(), Some("on"));
    assert_eq!(session.project_setting("editor/auto_refresh").as_deref(), Some("true"));
}

#[test]
fn report_native_script_refresh_logs_not_built_and_refresh_errors() {
    crate::initialize_editor_registry();
    let (_, mut session) = empty_editor().unwrap();
    let baseline = session.snapshot().console_entries.len();

    report_native_script_refresh(
        &mut session,
        Ok(NativeScriptManifestRefresh::NotBuilt {
            plugin: "demo".to_string(),
        }),
    );
    report_native_script_refresh(
        &mut session,
        Err(NativeRefreshError::ReadScriptManifest {
            path: std::path::PathBuf::from("manifest.json"),
            source: std::io::Error::other("manifest unreadable"),
        }),
    );

    let added = &session.snapshot().console_entries[baseline..];
    assert_eq!(added.len(), 2, "{added:?}");
    assert!(
        added[0]
            .message
            .contains("Rust plugin 'demo' has published no script manifest")
    );
    assert_eq!(added[0].source, "scripting");
    assert_eq!(
        added[1].message,
        "Rust script manifest refresh failed: manifest unreadable"
    );
    assert_eq!(added[1].source, "scripting");
}
