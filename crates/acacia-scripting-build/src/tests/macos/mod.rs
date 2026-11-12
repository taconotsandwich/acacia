use super::*;

#[test]
fn generated_coreclr_entitlements_contain_every_required_key() {
    let xml = coreclr_hardened_runtime_entitlements_xml();
    for key in CORECLR_HARDENED_RUNTIME_ENTITLEMENTS {
        assert!(xml.contains(&format!("<key>{key}</key>\n\t<true/>")));
    }
}

#[test]
fn the_editor_may_load_plugins_no_team_signed() {
    // Library validation would refuse the native plugins the editor builds on
    // the user's machine.
    assert!(
        CORECLR_HARDENED_RUNTIME_ENTITLEMENTS
            .contains(&"com.apple.security.cs.disable-library-validation")
    );
}
