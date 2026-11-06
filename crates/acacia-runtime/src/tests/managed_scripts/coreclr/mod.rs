use super::managed_bootstrap_detail;

#[test]
fn bootstrap_detail_reports_managed_exception_text_once() {
    // FIXME: Audit that the environment access only happens in single-threaded code.
    unsafe { std::env::remove_var("ACACIA_MANAGED_BOOTSTRAP_ERROR") };
    let fallback = acacia_script_cs::hosting::runtime::ScriptingError::LoadFailed(-1);
    assert_eq!(
        managed_bootstrap_detail(fallback),
        acacia_script_cs::hosting::runtime::ScriptingError::LoadFailed(-1).to_string()
    );

    // FIXME: Audit that the environment access only happens in single-threaded code.
    unsafe {
        std::env::set_var(
            "ACACIA_MANAGED_BOOTSTRAP_ERROR",
            "  System.TypeInitializationException: registration failed\n   at Register()  ",
        )
    };
    assert_eq!(
        managed_bootstrap_detail(
            acacia_script_cs::hosting::runtime::ScriptingError::LoadFailed(-1)
        ),
        "System.TypeInitializationException: registration failed\n   at Register()"
    );
    assert!(std::env::var_os("ACACIA_MANAGED_BOOTSTRAP_ERROR").is_none());
}

#[test]
fn runtime_configuration_requires_one_entry_and_reports_ambiguity() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(super::coreclr_runtime_config(dir.path()).unwrap(), None);
    let entry = dir.path().join("Moment.Gameplay.runtimeconfig.json");
    std::fs::write(&entry, "{}").unwrap();
    std::fs::write(
        dir.path().join("Moment.Gameplay.runtimeconfig.dev.json"),
        "{}",
    )
    .unwrap();
    assert_eq!(
        super::coreclr_runtime_config(dir.path()).unwrap(),
        Some(entry.clone())
    );
    std::fs::write(dir.path().join("Moment.Core.runtimeconfig.json"), "{}").unwrap();
    let error = super::coreclr_runtime_config(dir.path()).unwrap_err();
    assert!(error.contains("ambiguous CoreCLR entry"));
    assert!(error.contains("Moment.Core.runtimeconfig.json"));
    assert!(error.contains("Moment.Gameplay.runtimeconfig.json"));
    assert!(
        super::coreclr_runtime_config(&entry)
            .unwrap_err()
            .contains("failed to inspect")
    );
}
