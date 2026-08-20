use super::managed_bootstrap_detail;

#[test]
fn bootstrap_detail_reports_managed_exception_text_once() {
    std::env::remove_var("ACACIA_MANAGED_BOOTSTRAP_ERROR");
    let fallback = acacia_script_cs::hosting::runtime::ScriptingError::LoadFailed(-1);
    assert_eq!(
        managed_bootstrap_detail(fallback),
        acacia_script_cs::hosting::runtime::ScriptingError::LoadFailed(-1).to_string()
    );

    std::env::set_var(
        "ACACIA_MANAGED_BOOTSTRAP_ERROR",
        "  System.TypeInitializationException: registration failed\n   at Register()  ",
    );
    assert_eq!(
        managed_bootstrap_detail(
            acacia_script_cs::hosting::runtime::ScriptingError::LoadFailed(-1)
        ),
        "System.TypeInitializationException: registration failed\n   at Register()"
    );
    assert!(std::env::var_os("ACACIA_MANAGED_BOOTSTRAP_ERROR").is_none());
}
