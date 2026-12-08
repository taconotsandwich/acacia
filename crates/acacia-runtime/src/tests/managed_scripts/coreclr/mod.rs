use super::managed_bootstrap_detail;

/// Behavior change 8: the CoreCLR host reads the reported failure from the
/// bootstrap error slot, once.
#[test]
fn bootstrap_detail_reports_managed_exception_text_once() {
    use acacia_script_cs::bootstrap_error;
    use acacia_script_cs::hosting::runtime::ScriptingError;

    bootstrap_error::take();
    assert_eq!(
        managed_bootstrap_detail(ScriptingError::LoadFailed(-1)),
        ScriptingError::LoadFailed(-1).to_string()
    );

    let message = "  System.TypeInitializationException: registration failed\n   at Register()  ";
    // SAFETY: `message` is a live UTF-8 buffer of its length.
    unsafe { bootstrap_error::acacia_managed_report_bootstrap_error(message.as_ptr(), message.len() as i32) };
    assert_eq!(
        managed_bootstrap_detail(ScriptingError::LoadFailed(-1)),
        "System.TypeInitializationException: registration failed\n   at Register()"
    );
    assert_eq!(
        managed_bootstrap_detail(ScriptingError::LoadFailed(-1)),
        ScriptingError::LoadFailed(-1).to_string()
    );
}

#[test]
fn runtime_configuration_requires_one_entry_and_reports_ambiguity() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(super::coreclr_runtime_config(dir.path()).unwrap(), None);
    assert_eq!(
        super::coreclr_runtime_config(&dir.path().join("missing")).unwrap(),
        None
    );
    let entry = dir.path().join("Moment.Gameplay.runtimeconfig.json");
    std::fs::write(&entry, "{}").unwrap();
    std::fs::write(dir.path().join("Moment.Gameplay.runtimeconfig.dev.json"), "{}").unwrap();
    assert_eq!(super::coreclr_runtime_config(dir.path()).unwrap(), Some(entry.clone()));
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
